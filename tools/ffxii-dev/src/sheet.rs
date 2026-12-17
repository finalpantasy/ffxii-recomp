//! Offline frame-capture helpers: `sheet` turns the rt-*.ppm render-target dumps
//! (FFXII_DUMP_TARGETS) into one labeled PNG contact sheet, `passes` prints the
//! `[passlog]` pass inventory (FFXII_D3D_PASSLOG) from a game log as a table.

use std::path::{Path, PathBuf};

// 5x7 font, uppercase only (lowercase is folded). Each glyph: 7 rows, low 5 bits.
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 2, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        ',' => [0, 0, 0, 0, 12, 4, 8],
        ':' => [0, 12, 12, 0, 12, 12, 0],
        '%' => [24, 25, 2, 4, 8, 19, 3],
        '/' => [1, 1, 2, 4, 8, 16, 16],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '=' => [0, 0, 31, 0, 31, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        '#' => [10, 10, 31, 10, 31, 10, 10],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        ' ' => [0; 7],
        _ => [31, 17, 17, 17, 17, 17, 31],
    }
}

pub struct Img {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

impl Img {
    pub fn new(w: usize, h: usize, bg: u8) -> Img {
        Img { w, h, rgb: vec![bg; w * h * 3] }
    }
    fn put(&mut self, x: usize, y: usize, c: [u8; 3]) {
        if x < self.w && y < self.h {
            let i = (y * self.w + x) * 3;
            self.rgb[i..i + 3].copy_from_slice(&c);
        }
    }
    pub fn text(&mut self, x: usize, y: usize, s: &str, c: [u8; 3]) {
        for (n, ch) in s.chars().enumerate() {
            let g = glyph(ch);
            for (r, bits) in g.iter().enumerate() {
                for col in 0..5 {
                    if bits >> (4 - col) & 1 == 1 {
                        self.put(x + n * 6 + col, y + r, c);
                    }
                }
            }
        }
    }
}

pub fn read_ppm(path: &Path) -> Result<Img, String> {
    let d = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut f = Vec::new();
    let mut i = 0;
    while f.len() < 4 {
        while i < d.len() && d[i].is_ascii_whitespace() {
            i += 1;
        }
        let s = i;
        while i < d.len() && !d[i].is_ascii_whitespace() {
            i += 1;
        }
        if s == i {
            return Err("short PPM".into());
        }
        f.push(String::from_utf8_lossy(&d[s..i]).into_owned());
    }
    i += 1;
    let w: usize = f[1].parse().map_err(|_| "bad PPM")?;
    let h: usize = f[2].parse().map_err(|_| "bad PPM")?;
    if f[0] != "P6" || d.len() < i + w * h * 3 {
        return Err(format!("{}: bad PPM", path.display()));
    }
    Ok(Img { w, h, rgb: d[i..i + w * h * 3].to_vec() })
}

/// Box-filter resize to fit (cw, ch), keeping aspect ratio.
pub fn fit(src: &Img, cw: usize, ch: usize) -> Img {
    let s = (cw as f64 / src.w as f64).min(ch as f64 / src.h as f64);
    let (ow, oh) = (((src.w as f64 * s) as usize).max(1), ((src.h as f64 * s) as usize).max(1));
    let mut o = Img::new(ow, oh, 0);
    for y in 0..oh {
        let (y0, y1) = (y * src.h / oh, ((y + 1) * src.h / oh).max(y * src.h / oh + 1));
        for x in 0..ow {
            let (x0, x1) = (x * src.w / ow, ((x + 1) * src.w / ow).max(x * src.w / ow + 1));
            let mut sum = [0u32; 3];
            let mut n = 0;
            for yy in y0..y1.min(src.h) {
                for xx in x0..x1.min(src.w) {
                    let p = (yy * src.w + xx) * 3;
                    for k in 0..3 {
                        sum[k] += src.rgb[p + k] as u32;
                    }
                    n += 1;
                }
            }
            for k in 0..3 {
                o.rgb[(y * ow + x) * 3 + k] = (sum[k] / n.max(1)) as u8;
            }
        }
    }
    o
}

pub fn write_png(path: &Path, im: &Img) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), im.w as u32, im.h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&im.rgb).map_err(|e| e.to_string())
}

/// Parses "0,3,5-9" into a list of indices.
fn parse_set(s: &str) -> Vec<u32> {
    let mut v = Vec::new();
    for part in s.split(',') {
        if let Some((a, b)) = part.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                v.extend(a..=b);
            }
        } else if let Ok(n) = part.trim().parse() {
            v.push(n);
        }
    }
    v
}

/// Log lines "rt N: WxH format F samples S, P% not black, mean ..., max ... -> name".
fn rt_info(log: &str) -> std::collections::HashMap<u32, String> {
    let mut m = std::collections::HashMap::new();
    for l in log.lines() {
        let Some(p) = l.find("rt ") else { continue };
        let rest = &l[p + 3..];
        let Some((n, tail)) = rest.split_once(':') else { continue };
        let Ok(n) = n.trim().parse::<u32>() else { continue };
        if !tail.contains("not black") {
            continue;
        }
        let t = tail.trim();
        let size = t.split_whitespace().next().unwrap_or("");
        let fmt = t.split("format ").nth(1).and_then(|s| s.split_whitespace().next()).unwrap_or("?");
        let lit = t.split(',').nth(1).and_then(|s| s.split('%').next()).unwrap_or("?").trim();
        let max = t.split("max ").nth(1).and_then(|s| s.split(',').next()).unwrap_or("?").trim();
        m.insert(n, format!("{size} f{fmt} lit {lit}% max {max}"));
    }
    m
}

pub fn sheet(args: &[String]) -> Result<String, String> {
    let mut dir: Option<String> = None;
    let (mut log, mut out, mut only) = (None::<String>, None::<String>, None::<Vec<u32>>);
    let (mut cols, mut cell) = (4usize, 480usize);
    let mut i = 0;
    while i < args.len() {
        let val = args.get(i + 1).cloned();
        let need = |v: Option<String>| v.ok_or(format!("{}: missing value", args[i]));
        match args[i].as_str() {
            "--log" => { log = Some(need(val)?); i += 1 }
            "--out" => { out = Some(need(val)?); i += 1 }
            "--only" => { only = Some(parse_set(&need(val)?)); i += 1 }
            "--cols" => { cols = need(val)?.parse().map_err(|_| "bad --cols")?; i += 1 }
            "--cell" => { cell = need(val)?.parse().map_err(|_| "bad --cell")?; i += 1 }
            a if dir.is_none() => dir = Some(a.to_string()),
            a => return Err(format!("sheet: unexpected {a}")),
        }
        i += 1;
    }
    let dir = PathBuf::from(dir.ok_or("sheet: usage: sheet <dir> [--log f] [--only 0,3-9] [--cols 4] [--cell 480] [--out sheet.png]")?);
    let mut files: Vec<(u32, PathBuf)> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let idx = n.strip_prefix("rt-")?.strip_suffix(".ppm")?.parse::<u32>().ok()?;
            Some((idx, e.path()))
        })
        .collect();
    files.sort();
    if let Some(o) = &only {
        files.retain(|(n, _)| o.contains(n));
    }
    if files.is_empty() {
        return Err("sheet: no rt-*.ppm files".into());
    }
    let info = match &log {
        Some(l) => rt_info(&std::fs::read_to_string(l).map_err(|e| format!("{l}: {e}"))?),
        None => Default::default(),
    };
    let (label_h, pad) = (12usize, 4usize);
    let rows = (files.len() + cols - 1) / cols;
    let ch = cell * 9 / 16 + 8; // image area height; wide targets shrink to fit
    let (cwid, chei) = (cell + pad, ch + label_h * 2 + pad);
    let mut sheet = Img::new(cols * cwid + pad, rows * chei + pad, 24);
    for (k, (idx, path)) in files.iter().enumerate() {
        let (cx, cy) = (pad + (k % cols) * cwid, pad + (k / cols) * chei);
        let im = read_ppm(path)?;
        let th = fit(&im, cell, ch);
        for y in 0..th.h {
            let s = y * th.w * 3;
            let d = ((cy + label_h * 2 + y) * sheet.w + cx) * 3;
            sheet.rgb[d..d + th.w * 3].copy_from_slice(&th.rgb[s..s + th.w * 3]);
        }
        sheet.text(cx, cy, &format!("#{idx} {}x{}", im.w, im.h), [255, 255, 0]);
        if let Some(t) = info.get(idx) {
            let t: String = t.chars().take(cell / 6).collect();
            sheet.text(cx, cy + 9, &t, [160, 200, 255]);
        }
    }
    let out = PathBuf::from(out.unwrap_or_else(|| dir.join("sheet.png").to_string_lossy().into_owned()));
    write_png(&out, &sheet)?;
    Ok(format!("{} ({} targets, {}x{})\n", out.display(), files.len(), sheet.w, sheet.h))
}

/// Pass-log table: `passes <log> [--frame N] [--detail] [--ps HASH]`. Lists every pass of
/// the logged frame with draws, targets and shader hashes; `--detail` adds the per-draw
/// viewport lines the log keeps for small passes.
pub fn passes(args: &[String]) -> Result<String, String> {
    let path = args.first().ok_or("passes: usage: passes <log> [--frame N] [--detail] [--ps HASH]")?;
    let mut frame: Option<String> = None;
    let (mut detail, mut ps) = (false, None::<String>);
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--frame" => { frame = args.get(i + 1).cloned(); i += 1 }
            "--detail" => detail = true,
            "--ps" => { ps = args.get(i + 1).map(|s| s.to_uppercase()); i += 1 }
            a => return Err(format!("passes: unexpected {a}")),
        }
        i += 1;
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut out = String::new();
    let mut keep = false;
    for l in text.lines() {
        let Some(p) = l.find("[passlog]") else { continue };
        let body = &l[p + 9..];
        if body.trim_start().starts_with("frame ") {
            let n = body.trim_start()[6..].split(':').next().unwrap_or("");
            keep = frame.as_deref().map_or(true, |f| f == n);
            if keep {
                out.push_str(&format!("== {}\n", body.trim()));
            }
        } else if keep {
            if body.starts_with("     ") {
                if detail {
                    out.push_str(&format!("      {}\n", body.trim()));
                }
            } else if ps.as_deref().map_or(true, |h| body.contains(&format!("ps {h}"))) {
                out.push_str(&format!("{}\n", body.trim()));
            }
        }
    }
    if out.is_empty() {
        return Err("passes: no [passlog] lines found".into());
    }
    Ok(out)
}
