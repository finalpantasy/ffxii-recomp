//! Shot analysis helpers: letterbox measurement (`bars`), image comparison (`diff`) and
//! contact sheets of shot series (`strip`). All offline; they read PNG or PPM files.

use crate::sheet::{fit, read_ppm, write_png, Img};
use std::path::{Path, PathBuf};

pub fn load(path: &Path) -> Result<Img, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if ext == "ppm" {
        return read_ppm(path);
    }
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
    let (w, h) = (info.width as usize, info.height as usize);
    let n = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        _ => return Err(format!("{}: unsupported PNG color type", path.display())),
    };
    let mut rgb = Vec::with_capacity(w * h * 3);
    for p in buf[..w * h * n].chunks(n) {
        match n {
            1 | 2 => rgb.extend_from_slice(&[p[0], p[0], p[0]]),
            _ => rgb.extend_from_slice(&p[..3]),
        }
    }
    Ok(Img { w, h, rgb })
}

fn lum_max(im: &Img, x: usize, y: usize) -> u8 {
    let p = (y * im.w + x) * 3;
    im.rgb[p].max(im.rgb[p + 1]).max(im.rgb[p + 2])
}

/// `bars <img...> [--thresh 12]`: edge rows/columns whose pixels are all at or below the
/// threshold (a 0.5% stray-pixel allowance, for HUD marks or compression noise).
pub fn bars(args: &[String]) -> Result<String, String> {
    let mut thresh = 12u8;
    let mut files = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--thresh" {
            thresh = args.get(i + 1).and_then(|s| s.parse().ok()).ok_or("bars: bad --thresh")?;
            i += 1;
        } else {
            files.push(args[i].clone());
        }
        i += 1;
    }
    if files.is_empty() {
        return Err("bars: usage: bars <img...> [--thresh 12]".into());
    }
    let mut out = String::new();
    for f in &files {
        let im = load(Path::new(f))?;
        let row_dark = |y: usize| (0..im.w).filter(|&x| lum_max(&im, x, y) > thresh).count() * 200 <= im.w;
        let col_dark = |x: usize| (0..im.h).filter(|&y| lum_max(&im, x, y) > thresh).count() * 200 <= im.h;
        let top = (0..im.h).take_while(|&y| row_dark(y)).count();
        let (bot, left, right);
        if top == im.h {
            (bot, left, right) = (0, 0, 0);
        } else {
            bot = (0..im.h).rev().take_while(|&y| row_dark(y)).count();
            left = (0..im.w).take_while(|&x| col_dark(x)).count();
            right = (0..im.w).rev().take_while(|&x| col_dark(x)).count();
        }
        let name = Path::new(f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if top == im.h {
            out.push_str(&format!("{name}: {}x{} all black\n", im.w, im.h));
        } else {
            let (cw, chh) = (im.w - left - right, im.h - top - bot);
            out.push_str(&format!(
                "{name}: {}x{} top {top} bottom {bot} left {left} right {right} -> content {cw}x{chh} at {left},{top} (aspect {:.3})\n",
                im.w, im.h, cw as f64 / chh as f64
            ));
        }
    }
    Ok(out)
}

/// `diff <a> <b> [--out d.png] [--amp 8] [--thresh 8]`.
pub fn diff(args: &[String]) -> Result<String, String> {
    let (mut out, mut amp, mut thresh) = (None::<String>, 8u32, 8i32);
    let mut files = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--out" => { out = v; i += 1 }
            "--amp" => { amp = v.and_then(|s| s.parse().ok()).ok_or("diff: bad --amp")?; i += 1 }
            "--thresh" => { thresh = v.and_then(|s| s.parse().ok()).ok_or("diff: bad --thresh")?; i += 1 }
            a => files.push(a.to_string()),
        }
        i += 1;
    }
    if files.len() != 2 {
        return Err("diff: usage: diff <a> <b> [--out d.png] [--amp 8] [--thresh 8]".into());
    }
    let (a, b) = (load(Path::new(&files[0]))?, load(Path::new(&files[1]))?);
    if (a.w, a.h) != (b.w, b.h) {
        return Err(format!("diff: sizes differ: {}x{} vs {}x{}", a.w, a.h, b.w, b.h));
    }
    let mut d = Img::new(a.w, a.h, 0);
    let (mut sum, mut sq, mut changed) = (0f64, 0f64, 0u64);
    let (mut x0, mut y0, mut x1, mut y1) = (a.w, a.h, 0usize, 0usize);
    for y in 0..a.h {
        for x in 0..a.w {
            let p = (y * a.w + x) * 3;
            let mut m = 0i32;
            for k in 0..3 {
                let e = a.rgb[p + k] as i32 - b.rgb[p + k] as i32;
                sum += e.abs() as f64;
                sq += (e * e) as f64;
                m = m.max(e.abs());
                d.rgb[p + k] = (e.unsigned_abs() * amp).min(255) as u8;
            }
            if m > thresh {
                changed += 1;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    let n = (a.w * a.h * 3) as f64;
    let mse = sq / n;
    let psnr = if mse == 0.0 { f64::INFINITY } else { 10.0 * (255.0 * 255.0 / mse).log10() };
    let mut s = format!(
        "{}x{} mean abs error {:.3}/255, PSNR {:.2} dB, {:.3}% pixels differ by more than {thresh}",
        a.w, a.h, sum / n, psnr, 100.0 * changed as f64 / (a.w * a.h) as f64
    );
    if changed > 0 {
        s.push_str(&format!(", changed box {x0},{y0} to {x1},{y1}"));
    }
    s.push('\n');
    if let Some(o) = out {
        write_png(Path::new(&o), &d)?;
        s.push_str(&format!("{o} (differences x{amp})\n"));
    }
    Ok(s)
}

/// `strip <dir|img...> [--match s] [--cols 4] [--cell 480] [--out f.png]`.
pub fn strip(args: &[String]) -> Result<String, String> {
    let (mut cols, mut cell, mut out, mut pat) = (4usize, 480usize, None::<String>, None::<String>);
    let mut inputs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--cols" => { cols = v.and_then(|s| s.parse().ok()).ok_or("strip: bad --cols")?; i += 1 }
            "--cell" => { cell = v.and_then(|s| s.parse().ok()).ok_or("strip: bad --cell")?; i += 1 }
            "--out" => { out = v; i += 1 }
            "--match" => { pat = v; i += 1 }
            a => inputs.push(a.to_string()),
        }
        i += 1;
    }
    let mut files: Vec<PathBuf> = Vec::new();
    let mut first_dir = None;
    for inp in &inputs {
        let p = PathBuf::from(inp);
        if p.is_dir() {
            first_dir.get_or_insert(p.clone());
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
                .map_err(|e| format!("{inp}: {e}"))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("png" | "ppm")))
                .filter(|p| p.file_name().map_or(false, |n| n != "strip.png" && n != "sheet.png"))
                .collect();
            v.sort();
            files.extend(v);
        } else {
            files.push(p);
        }
    }
    if let Some(m) = &pat {
        files.retain(|p| p.file_name().map_or(false, |n| n.to_string_lossy().contains(m.as_str())));
    }
    if files.is_empty() {
        return Err("strip: usage: strip <dir|img...> [--match s] [--cols 4] [--cell 480] [--out f.png]".into());
    }
    let (label_h, pad) = (12usize, 4usize);
    let ch = cell * 9 / 16 + 8;
    let rows = (files.len() + cols - 1) / cols;
    let (cwid, chei) = (cell + pad, ch + label_h + pad);
    let mut sheet = Img::new(cols * cwid + pad, rows * chei + pad, 24);
    for (k, f) in files.iter().enumerate() {
        let (cx, cy) = (pad + (k % cols) * cwid, pad + (k / cols) * chei);
        let im = load(f)?;
        let th = fit(&im, cell, ch);
        for y in 0..th.h {
            let d = ((cy + label_h + y) * sheet.w + cx) * 3;
            sheet.rgb[d..d + th.w * 3].copy_from_slice(&th.rgb[y * th.w * 3..(y + 1) * th.w * 3]);
        }
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let label: String = format!("{name} {}x{}", im.w, im.h).chars().take(cell / 6).collect();
        sheet.text(cx, cy + 2, &label, [255, 255, 0]);
    }
    let out = out.map(PathBuf::from).unwrap_or_else(|| {
        first_dir.unwrap_or_else(|| PathBuf::from(".")).join("strip.png")
    });
    write_png(&out, &sheet)?;
    Ok(format!("{} ({} shots, {}x{})\n", out.display(), files.len(), sheet.w, sheet.h))
}

/// `regress <baseline dir> <new dir> [--match s] [--max-changed 1.0] [--min-psnr 35] [--thresh 8] [--out report.png] [--bless]`
/// Pairs the PNG/PPM shots of two runs by file name and compares each pair. Exit text starts
/// with PASS or FAIL; a pair fails when more than --max-changed percent of pixels differ by more
/// than --thresh, or its PSNR is under --min-psnr, or the sizes differ, or a shot is missing.
/// With --out, a contact sheet of the failing pairs (baseline, new, diff x8) is written.
/// --bless copies the new shots over the baseline.
pub fn regress(args: &[String]) -> Result<String, String> {
    let (mut max_changed, mut min_psnr, mut thresh) = (1.0f64, 35.0f64, 8i32);
    let (mut pat, mut out, mut bless) = (None::<String>, None::<String>, false);
    let mut dirs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--max-changed" => { max_changed = v.and_then(|s| s.parse().ok()).ok_or("bad --max-changed")?; i += 1 }
            "--min-psnr" => { min_psnr = v.and_then(|s| s.parse().ok()).ok_or("bad --min-psnr")?; i += 1 }
            "--thresh" => { thresh = v.and_then(|s| s.parse().ok()).ok_or("bad --thresh")?; i += 1 }
            "--match" => { pat = v; i += 1 }
            "--out" => { out = v; i += 1 }
            "--bless" => bless = true,
            a => dirs.push(PathBuf::from(a)),
        }
        i += 1;
    }
    if dirs.len() != 2 {
        return Err("regress: usage: regress <baseline dir> <new dir> [--match s] [--max-changed 1.0] [--min-psnr 35] [--thresh 8] [--out report.png] [--bless]".into());
    }
    let list = |d: &Path| -> Result<Vec<String>, String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .map_err(|e| format!("{}: {e}", d.display()))?
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| (n.ends_with(".png") || n.ends_with(".ppm")) && n != "strip.png" && n != "sheet.png")
            .filter(|n| pat.as_ref().map_or(true, |p| n.contains(p.as_str())))
            .collect();
        v.sort();
        Ok(v)
    };
    if bless {
        std::fs::create_dir_all(&dirs[0]).map_err(|e| e.to_string())?;
        let names = list(&dirs[1])?;
        for n in &names {
            std::fs::copy(dirs[1].join(n), dirs[0].join(n)).map_err(|e| e.to_string())?;
        }
        return Ok(format!("blessed {} shots into {}\n", names.len(), dirs[0].display()));
    }
    let base = list(&dirs[0])?;
    let mut report = String::new();
    let (mut fails, mut sheet_imgs) = (0, Vec::new());
    for n in &base {
        let np = dirs[1].join(n);
        if !np.exists() {
            report.push_str(&format!("FAIL {n}: missing in new run\n"));
            fails += 1;
            continue;
        }
        let (a, b) = (load(&dirs[0].join(n))?, load(&np)?);
        if (a.w, a.h) != (b.w, b.h) {
            report.push_str(&format!("FAIL {n}: size {}x{} vs {}x{}\n", a.w, a.h, b.w, b.h));
            fails += 1;
            continue;
        }
        let (mut sq, mut changed) = (0f64, 0u64);
        let mut d = Img::new(a.w, a.h, 0);
        for p in 0..a.w * a.h {
            let mut m = 0i32;
            for k in 0..3 {
                let e = a.rgb[p * 3 + k] as i32 - b.rgb[p * 3 + k] as i32;
                sq += (e * e) as f64;
                m = m.max(e.abs());
                d.rgb[p * 3 + k] = (e.unsigned_abs() * 8).min(255) as u8;
            }
            changed += (m > thresh) as u64;
        }
        let mse = sq / (a.w * a.h * 3) as f64;
        let psnr = if mse == 0.0 { 99.0 } else { 10.0 * (255.0 * 255.0 / mse).log10() };
        let pct = 100.0 * changed as f64 / (a.w * a.h) as f64;
        let bad = pct > max_changed || psnr < min_psnr;
        report.push_str(&format!("{} {n}: {pct:.3}% changed, PSNR {psnr:.1} dB\n", if bad { "FAIL" } else { "ok  " }));
        if bad {
            fails += 1;
            sheet_imgs.push((n.clone(), a, b, d));
        }
    }
    for n in list(&dirs[1])? {
        if !base.contains(&n) {
            report.push_str(&format!("note {n}: new shot with no baseline\n"));
        }
    }
    if let (Some(o), false) = (&out, sheet_imgs.is_empty()) {
        let cell = 360usize;
        let (lh, pad) = (12usize, 4usize);
        let ch = cell * 9 / 16 + 8;
        let mut sh = Img::new(3 * (cell + pad) + pad, sheet_imgs.len() * (ch + lh + pad) + pad, 24);
        for (r, (n, a, b, d)) in sheet_imgs.iter().enumerate() {
            let y0 = pad + r * (ch + lh + pad);
            sh.text(pad, y0 + 2, &format!("{n}  baseline | new | diff x8"), [255, 255, 0]);
            for (c, im) in [a, b, d].iter().enumerate() {
                let th = fit(im, cell, ch);
                for y in 0..th.h {
                    let dst = ((y0 + lh + y) * sh.w + pad + c * (cell + pad)) * 3;
                    sh.rgb[dst..dst + th.w * 3].copy_from_slice(&th.rgb[y * th.w * 3..(y + 1) * th.w * 3]);
                }
            }
        }
        write_png(Path::new(o), &sh)?;
        report.push_str(&format!("{o} (failing pairs)\n"));
    }
    Ok(format!("{} ({} of {} shots failed)\n{report}", if fails == 0 { "PASS" } else { "FAIL" }, fails, base.len()))
}

fn edges(im: &Img, thresh: u8) -> Option<(usize, usize, usize, usize)> {
    let row_dark = |y: usize| (0..im.w).filter(|&x| lum_max(im, x, y) > thresh).count() * 200 <= im.w;
    let col_dark = |x: usize| (0..im.h).filter(|&y| lum_max(im, x, y) > thresh).count() * 200 <= im.h;
    let top = (0..im.h).take_while(|&y| row_dark(y)).count();
    if top == im.h {
        return None;
    }
    let bot = (0..im.h).rev().take_while(|&y| row_dark(y)).count();
    let left = (0..im.w).take_while(|&x| col_dark(x)).count();
    let right = (0..im.w).rev().take_while(|&x| col_dark(x)).count();
    Some((top, bot, left, right))
}

/// `barscan <dir|img...> [--thresh 12] [--min-bar 4] [--match s]`: letterbox bars over a shot
/// series in file order (natural number order, so s2 comes before s10). Prints one line per shot
/// (a "*" marks a change in the bars) and a summary naming the first shot with bars of at least
/// --min-bar rows at top and bottom, and the first one without after that.
pub fn barscan(args: &[String]) -> Result<String, String> {
    let (mut thresh, mut min_bar, mut pat) = (12u8, 4usize, None::<String>);
    let mut inputs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--thresh" => { thresh = v.and_then(|s| s.parse().ok()).ok_or("bad --thresh")?; i += 1 }
            "--min-bar" => { min_bar = v.and_then(|s| s.parse().ok()).ok_or("bad --min-bar")?; i += 1 }
            "--match" => { pat = v; i += 1 }
            a => inputs.push(PathBuf::from(a)),
        }
        i += 1;
    }
    let mut files: Vec<PathBuf> = Vec::new();
    for p in inputs {
        if p.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&p)
                .map_err(|e| format!("{}: {e}", p.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("png" | "ppm")))
                .filter(|p| p.file_name().map_or(false, |n| n != "strip.png" && n != "sheet.png"))
                .collect();
            v.extend(Vec::new());
            files.extend(v);
        } else {
            files.push(p);
        }
    }
    if let Some(m) = &pat {
        files.retain(|p| p.file_name().map_or(false, |n| n.to_string_lossy().contains(m.as_str())));
    }
    // Natural order: split names into text and number runs.
    let key = |p: &PathBuf| -> Vec<(String, u64)> {
        let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (mut out, mut s, mut d) = (Vec::new(), String::new(), String::new());
        for c in n.chars() {
            if c.is_ascii_digit() {
                d.push(c);
            } else {
                if !d.is_empty() {
                    out.push((std::mem::take(&mut s), d.parse().unwrap_or(0)));
                    d.clear();
                }
                s.push(c);
            }
        }
        out.push((s, d.parse().unwrap_or(0)));
        out
    };
    files.sort_by_key(|p| key(p));
    if files.is_empty() {
        return Err("barscan: usage: barscan <dir|img...> [--thresh 12] [--min-bar 4] [--match s]".into());
    }
    let (mut out, mut prev, mut first_bars, mut first_clear_after) = (String::new(), None, None::<String>, None::<String>);
    for f in &files {
        let im = load(f)?;
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let e = edges(&im, thresh);
        let mark = if prev.is_some() && prev != Some(e) { "*" } else { " " };
        match e {
            None => out.push_str(&format!("{mark} {name}: all black\n")),
            Some((t, b, l, r)) => {
                out.push_str(&format!("{mark} {name}: top {t} bottom {b} left {l} right {r}\n"));
                let bars = t >= min_bar && b >= min_bar;
                if bars && first_bars.is_none() {
                    first_bars = Some(name.clone());
                } else if !bars && first_bars.is_some() && first_clear_after.is_none() {
                    first_clear_after = Some(name.clone());
                }
            }
        }
        prev = Some(e);
    }
    out.push_str(&match (first_bars, first_clear_after) {
        (None, _) => format!("no shot has bars of {min_bar}+ rows at top and bottom\n"),
        (Some(a), None) => format!("bars first appear at {a} and stay to the end\n"),
        (Some(a), Some(b)) => format!("bars first appear at {a}, gone again at {b}\n"),
    });
    Ok(out)
}
