//! `phyre`: PhyreEngine `.dds.phyre` textures (FFXII TZA) to PNG and back.
//!
//! Layout (verified against the retex samples): the file is a PhyreEngine cluster header, then
//! the raw pixels of every mip level to the end of the file. The PTexture2D instance data sits
//! just before the "PTexture2D\0" class name string: mip count - 1 at -20, width and height
//! (u32 le) at -8 and -4; the format string follows the name; the pixels start 37 bytes after
//! the format string's terminator. Formats: ARGB8 (4 bytes per pixel, B G R A order) and BC5
//! (4x4 blocks of two BC4 halves, X in the first, Y in the second).
//!
//! `pack` keeps the original file as its template. When the PNG decodes to exactly the
//! template's mip 0, the original bytes are returned unchanged (byte-identical round trip,
//! also for BC5, whose encoder is lossy). When the PNG was edited, all mips are regenerated.

use std::path::{Path, PathBuf};

pub struct Meta {
    pub w: usize,
    pub h: usize,
    pub mips: usize,
    pub fmt: String,
    pub off: usize,
}

pub fn parse(d: &[u8]) -> Result<Meta, String> {
    let key = b"PTexture2D\0";
    let idx = d.windows(key.len()).rposition(|w| w == key).ok_or("no PTexture2D marker (not a texture?)")?;
    if idx < 20 {
        return Err("truncated header".into());
    }
    let u = |p: usize| u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]]) as usize;
    let mips = u(idx - 20) + 1;
    let (w, h) = (u(idx - 8), u(idx - 4));
    let fs = idx + key.len();
    let fe = d[fs..].iter().position(|&b| b == 0).ok_or("no format string")? + fs;
    let fmt = String::from_utf8_lossy(&d[fs..fe]).into_owned();
    Ok(Meta { w, h, mips, fmt, off: fe + 1 + 37 })
}

fn mip_dims(m: &Meta) -> Vec<(usize, usize)> {
    let (mut w, mut h) = (m.w, m.h);
    (0..m.mips)
        .map(|_| {
            let r = (w, h);
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            r
        })
        .collect()
}

fn level_bytes(fmt: &str, w: usize, h: usize) -> Option<usize> {
    match fmt {
        "ARGB8" => Some(w * h * 4),
        "BC5" => Some(w.div_ceil(4).max(1) * h.div_ceil(4).max(1) * 16),
        _ => None,
    }
}

/// Expected total pixel bytes for the whole chain; None for an unknown format.
fn chain_bytes(m: &Meta) -> Option<usize> {
    mip_dims(m).iter().map(|&(w, h)| level_bytes(&m.fmt, w, h)).sum()
}

fn bc4_palette(c0: u8, c1: u8) -> [u8; 8] {
    let (a, b) = (c0 as u32, c1 as u32);
    if c0 > c1 {
        [c0, c1, ((6 * a + b) / 7) as u8, ((5 * a + 2 * b) / 7) as u8, ((4 * a + 3 * b) / 7) as u8, ((3 * a + 4 * b) / 7) as u8, ((2 * a + 5 * b) / 7) as u8, ((a + 6 * b) / 7) as u8]
    } else {
        [c0, c1, ((4 * a + b) / 5) as u8, ((3 * a + 2 * b) / 5) as u8, ((2 * a + 3 * b) / 5) as u8, ((a + 4 * b) / 5) as u8, 0, 255]
    }
}

fn bc4_decode(block: &[u8], out: &mut [u8; 16]) {
    let pal = bc4_palette(block[0], block[1]);
    let mut bits = 0u64;
    for (i, b) in block[2..8].iter().enumerate() {
        bits |= (*b as u64) << (8 * i);
    }
    for (i, o) in out.iter_mut().enumerate() {
        *o = pal[((bits >> (3 * i)) & 7) as usize];
    }
}

fn bc4_encode(v: &[u8; 16]) -> [u8; 8] {
    let (c0, c1) = (*v.iter().max().unwrap(), *v.iter().min().unwrap());
    if c0 == c1 {
        return [c0, c1, 0, 0, 0, 0, 0, 0];
    }
    let pal = bc4_palette(c0, c1);
    let mut bits = 0u64;
    for (i, &x) in v.iter().enumerate() {
        let best = (0..8).min_by_key(|&j| (x as i32 - pal[j] as i32).abs()).unwrap();
        bits |= (best as u64) << (3 * i);
    }
    let mut o = [0u8; 8];
    o[0] = c0;
    o[1] = c1;
    o[2..8].copy_from_slice(&bits.to_le_bytes()[..6]);
    o
}

/// Decodes mip 0 to RGBA8. BC5 gives X, Y and a reconstructed Z in blue, alpha 255.
pub(crate) fn decode0(m: &Meta, d: &[u8]) -> Result<Vec<u8>, String> {
    let (w, h) = (m.w, m.h);
    let n = level_bytes(&m.fmt, w, h).ok_or(format!("unsupported format {}", m.fmt))?;
    let px = d.get(m.off..m.off + n).ok_or("file shorter than mip 0")?;
    let mut o = vec![255u8; w * h * 4];
    match m.fmt.as_str() {
        "ARGB8" => {
            for i in 0..w * h {
                o[i * 4] = px[i * 4 + 2];
                o[i * 4 + 1] = px[i * 4 + 1];
                o[i * 4 + 2] = px[i * 4];
                o[i * 4 + 3] = px[i * 4 + 3];
            }
        }
        _ => {
            let bw = w.div_ceil(4);
            for (bi, blk) in px.chunks(16).enumerate() {
                let (bx, by) = (bi % bw, bi / bw);
                let (mut xs, mut ys) = ([0u8; 16], [0u8; 16]);
                bc4_decode(&blk[..8], &mut xs);
                bc4_decode(&blk[8..], &mut ys);
                for k in 0..16 {
                    let (x, y) = (bx * 4 + k % 4, by * 4 + k / 4);
                    if x < w && y < h {
                        let (nx, ny) = (xs[k] as f32 / 255.0 * 2.0 - 1.0, ys[k] as f32 / 255.0 * 2.0 - 1.0);
                        let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                        let p = (y * w + x) * 4;
                        o[p] = xs[k];
                        o[p + 1] = ys[k];
                        o[p + 2] = ((nz * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
    Ok(o)
}

fn downsample(src: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    let mut o = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = ((x * 2).min(w - 1), (y * 2).min(h - 1));
            let (x1, y1) = ((x * 2 + 1).min(w - 1), (y * 2 + 1).min(h - 1));
            for k in 0..4 {
                let s = src[(y0 * w + x0) * 4 + k] as u32 + src[(y0 * w + x1) * 4 + k] as u32 + src[(y1 * w + x0) * 4 + k] as u32 + src[(y1 * w + x1) * 4 + k] as u32;
                o[(y * nw + x) * 4 + k] = ((s + 2) / 4) as u8;
            }
        }
    }
    o
}

/// Encodes an RGBA8 mip chain (box filter from `rgba` at the base size) in the texture's format.
fn encode_chain(m: &Meta, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut cur = rgba.to_vec();
    let dims = mip_dims(m);
    for (lv, &(w, h)) in dims.iter().enumerate() {
        if lv > 0 {
            let (pw, ph) = dims[lv - 1];
            cur = downsample(&cur, pw, ph, w, h);
        }
        match m.fmt.as_str() {
            "ARGB8" => {
                for p in cur.chunks(4) {
                    out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
            "BC5" => {
                let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
                for by in 0..bh {
                    for bx in 0..bw {
                        let (mut xs, mut ys) = ([0u8; 16], [0u8; 16]);
                        for k in 0..16 {
                            let (x, y) = ((bx * 4 + k % 4).min(w - 1), (by * 4 + k / 4).min(h - 1));
                            xs[k] = cur[(y * w + x) * 4];
                            ys[k] = cur[(y * w + x) * 4 + 1];
                        }
                        out.extend_from_slice(&bc4_encode(&xs));
                        out.extend_from_slice(&bc4_encode(&ys));
                    }
                }
            }
            f => return Err(format!("unsupported format {f}")),
        }
    }
    Ok(out)
}

fn write_png(path: &Path, w: usize, h: usize, rgba: &[u8], alpha: bool) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr;
    if alpha {
        enc.set_color(png::ColorType::Rgba);
        wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(rgba).map_err(|e| e.to_string())
    } else {
        enc.set_color(png::ColorType::Rgb);
        wr = enc.write_header().map_err(|e| e.to_string())?;
        let rgb: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        wr.write_image_data(&rgb).map_err(|e| e.to_string())
    }
}

pub fn read_png(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    let n = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        _ => return Err("unsupported PNG color type".into()),
    };
    let mut o = Vec::with_capacity(w * h * 4);
    for p in buf[..w * h * n].chunks(n) {
        match n {
            1 => o.extend_from_slice(&[p[0], p[0], p[0], 255]),
            2 => o.extend_from_slice(&[p[0], p[0], p[0], p[1]]),
            3 => o.extend_from_slice(&[p[0], p[1], p[2], 255]),
            _ => o.extend_from_slice(p),
        }
    }
    Ok((w, h, o))
}

/// Builds a phyre file from `template` bytes and an RGBA image of the same size.
pub fn pack_bytes(template: &[u8], w: usize, h: usize, rgba: &[u8]) -> Result<(Vec<u8>, bool), String> {
    let m = parse(template)?;
    if (w, h) != (m.w, m.h) {
        return Err(format!("PNG is {w}x{h}, texture is {}x{}", m.w, m.h));
    }
    // Unchanged image: keep every original byte.
    let orig0 = decode0(&m, template)?;
    let cmp_alpha = m.fmt == "ARGB8";
    let same = orig0.chunks(4).zip(rgba.chunks(4)).all(|(a, b)| a[..3] == b[..3] && (!cmp_alpha || a[3] == b[3]));
    if same {
        return Ok((template.to_vec(), true));
    }
    let mut out = template[..m.off].to_vec();
    out.extend(encode_chain(&m, rgba)?);
    Ok((out, false))
}

fn expand(inputs: &[String], ext: &str) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    // (file, root it was found under) for a relative output path
    let mut v = Vec::new();
    fn walk(dir: &Path, root: &Path, ext: &str, v: &mut Vec<(PathBuf, PathBuf)>) -> Result<(), String> {
        let mut es: Vec<_> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten().collect();
        es.sort_by_key(|e| e.path());
        for e in es {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, ext, v)?;
            } else if p.to_string_lossy().ends_with(ext) {
                v.push((p, root.to_path_buf()));
            }
        }
        Ok(())
    }
    for i in inputs {
        let p = PathBuf::from(i);
        if p.is_dir() {
            walk(&p, &p, ext, &mut v)?;
        } else {
            let parent = p.parent().map(Path::to_path_buf).unwrap_or_default();
            v.push((p, parent));
        }
    }
    Ok(v)
}

pub const HELP: &str = "phyre <info|png|pack|verify> ...
  info <file|dir>...                 size, format, mips, pixel offset, and whether the file length matches
  png <file|dir> <out file|dir>      mip 0 to PNG (ARGB8 keeps alpha; BC5 gives X, Y and reconstructed Z)
  pack <png> <template.dds.phyre> <out.dds.phyre>
                                     same-size PNG to texture, header from the template; unchanged PNG
                                     reproduces the template byte for byte, edited ones regenerate all mips
  masters <original root> <masters dir> [--all]
                                     writes missing <masters>/cNNNN/<base>/legacy_color.png (--all: also legacy_normal.png and
                                     legacy_spec.png); never overwrites an existing file
  verify <file|dir>...               PNG round trip must be byte-identical; also reports whether a
                                     regenerated mip chain matches the original's";

pub fn run(args: &[String]) -> Result<String, String> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    let rest = &args[args.len().min(1)..];
    match sub {
        "info" => {
            let mut o = String::new();
            for (f, _) in expand(rest, ".dds.phyre")? {
                let d = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?;
                match parse(&d) {
                    Ok(m) => {
                        let want = chain_bytes(&m).map(|c| m.off + c);
                        let st = match want {
                            Some(w) if w == d.len() => "length ok".to_string(),
                            Some(w) => format!("LENGTH MISMATCH (expected {w}, file {})", d.len()),
                            None => "unknown format".into(),
                        };
                        o.push_str(&format!("{}: {}x{} {} mips {} pixels at {} ({st})\n", f.display(), m.w, m.h, m.fmt, m.mips, m.off));
                    }
                    Err(e) => o.push_str(&format!("{}: {e}\n", f.display())),
                }
            }
            Ok(o)
        }
        "png" => {
            let [inp, outp] = rest else { return Err("phyre png <file|dir> <out file|dir>".into()) };
            let files = expand(std::slice::from_ref(inp), ".dds.phyre")?;
            let single = files.len() == 1 && !Path::new(inp).is_dir();
            let mut n = 0;
            for (f, root) in &files {
                let d = std::fs::read(f).map_err(|e| e.to_string())?;
                let m = parse(&d).map_err(|e| format!("{}: {e}", f.display()))?;
                let rgba = decode0(&m, &d).map_err(|e| format!("{}: {e}", f.display()))?;
                let target = if single && !Path::new(outp).is_dir() {
                    PathBuf::from(outp)
                } else {
                    let rel = f.strip_prefix(root).unwrap_or(f).to_string_lossy().into_owned();
                    Path::new(outp).join(rel.trim_end_matches(".dds.phyre").to_string() + ".png")
                };
                write_png(&target, m.w, m.h, &rgba, m.fmt == "ARGB8")?;
                n += 1;
            }
            Ok(format!("{n} PNG written to {outp}\n"))
        }
        "masters" => {
            let mut pos = Vec::new();
            let mut all = false;
            for a in rest {
                if a == "--all" { all = true } else { pos.push(a.clone()) }
            }
            let [orig, mdir] = &pos[..] else { return Err("phyre masters <original root> <masters dir> [--all]".into()) };
            let (mut made, mut kept, mut skipped) = (0, 0, 0);
            for (f, _) in expand(std::slice::from_ref(orig), ".dds.phyre")? {
                let name = f.file_name().unwrap().to_string_lossy().into_owned();
                let base = name.trim_end_matches(".dds.phyre");
                let (cbase, out) = if let Some(b) = base.strip_suffix("_n") { (b, "legacy_normal.png") }
                    else if let Some(b) = base.strip_suffix("_spec") { (b, "legacy_spec.png") }
                    else if base.ends_with("_diffusecorrection") { skipped += 1; continue }
                    else { (base, "legacy_color.png") };
                if out != "legacy_color.png" && !all { skipped += 1; continue }
                let norm = f.to_string_lossy().replace('\\', "/");
                let Some(chr) = norm.split('/').rev().nth(2) else { continue };
                if !(chr.len() == 5 && chr.starts_with('c')) { skipped += 1; continue }
                let target = Path::new(mdir).join(chr).join(cbase).join(out);
                if target.exists() { kept += 1; continue }
                let d = std::fs::read(&f).map_err(|e| e.to_string())?;
                let m = parse(&d).map_err(|e| format!("{}: {e}", f.display()))?;
                let rgba = decode0(&m, &d).map_err(|e| format!("{}: {e}", f.display()))?;
                write_png(&target, m.w, m.h, &rgba, m.fmt == "ARGB8")?;
                made += 1;
            }
            Ok(format!("{made} legacy PNGs written, {kept} already present (never overwritten), {skipped} skipped\n"))
        }
        "pack" => {
            let [png_p, tpl, outp] = rest else { return Err("phyre pack <png> <template> <out>".into()) };
            let t = std::fs::read(tpl).map_err(|e| format!("{tpl}: {e}"))?;
            let (w, h, rgba) = read_png(Path::new(png_p))?;
            let (bytes, same) = pack_bytes(&t, w, h, &rgba)?;
            if let Some(p) = Path::new(outp).parent() {
                std::fs::create_dir_all(p).ok();
            }
            std::fs::write(outp, &bytes).map_err(|e| e.to_string())?;
            Ok(format!("{outp} ({} bytes, {})\n", bytes.len(), if same { "unchanged image: template bytes" } else { "mips regenerated" }))
        }
        "verify" => {
            let (mut ok, mut bad, mut regen_same, mut o) = (0, 0, 0, String::new());
            let tmp = std::env::temp_dir().join("ffxii-dev-phyre-verify.png");
            let files = expand(rest, ".dds.phyre")?;
            for (f, _) in &files {
                let d = std::fs::read(f).map_err(|e| e.to_string())?;
                let m = parse(&d).map_err(|e| format!("{}: {e}", f.display()))?;
                let rgba = decode0(&m, &d)?;
                write_png(&tmp, m.w, m.h, &rgba, m.fmt == "ARGB8")?;
                let (w, h, back) = read_png(&tmp)?;
                let (packed, _) = pack_bytes(&d, w, h, &back)?;
                if packed == d {
                    ok += 1;
                } else {
                    bad += 1;
                    o.push_str(&format!("NOT IDENTICAL {}\n", f.display()));
                }
                if let Ok(c) = encode_chain(&m, &rgba) {
                    if m.fmt == "ARGB8" && d[m.off..] == c[..] {
                        regen_same += 1;
                    }
                }
            }
            let argb = files.iter().filter(|(f, _)| std::fs::read(f).ok().and_then(|d| parse(&d).ok()).map_or(false, |m| m.fmt == "ARGB8")).count();
            o.push_str(&format!(
                "{ok} of {} round trips byte-identical, {bad} not\nARGB8 files whose original mip chain equals a box-filter regeneration from mip 0: {regen_same} of {argb}\n",
                files.len()
            ));
            std::fs::remove_file(&tmp).ok();
            Ok(o)
        }
        _ => Ok(format!("{HELP}\n")),
    }
}
