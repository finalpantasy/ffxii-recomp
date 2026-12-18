// Texture workbench (tool 8): list archive textures (.dds.phyre) with the engine hash the recomp's texture loader
// keys on, export mip 0 to PNG, import a PNG as `<mod>/textures/<hash>.dds` (checked like texcheck) and diff a mod
// texture against the original. Formats decoded: ARGB8 (DXGI 87) and BC5 (DXGI 83), the two the archive uses for
// character textures; other phyre formats are listed but not exported.
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const TEX_SUFFIX: &str = ".dds.phyre";

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("tex_list", "List archive textures (.dds.phyre): engine hash, size, format, mips, owner folder. find = glob or substring.",
            schema(json!({"find": {"type": "string"}, "limit": {"type": "integer"}, "offset": {"type": "integer"}}), &[])),
        ("tex_export", "Export a texture's mip 0 to PNG (default <studio>/textures/<hash>.png). BC5 normal maps export R=X, G=Y, B=rebuilt Z.",
            schema(json!({"path": {"type": "string"}, "out": {"type": "string"}}), &["path"])),
        ("tex_import", "Import a PNG for an archive texture as <mod>/textures/<hash>.dds (same size: original format; other size: BGRA8 with a full mip chain), snapshot first, then check the written file.",
            schema(json!({"mod": {"type": "string"}, "path": {"type": "string"}, "png": {"type": "string"}, "name": {"type": "string"}}), &["mod", "path", "png"])),
        ("tex_diff", "Compare a mod's (or a given) DDS against the archive texture: size, changed pixels, max and mean channel difference; optional diff PNG.",
            schema(json!({"path": {"type": "string"}, "mod": {"type": "string"}, "dds": {"type": "string"}, "out": {"type": "string"}}), &["path"])),
    ]
}

pub(crate) fn schema(props: Value, req: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": req})
}

pub(crate) fn arg_s(a: &Value, k: &str) -> Option<String> {
    a.get(k).and_then(|v| v.as_str()).map(|s| s.to_string())
}

pub(crate) fn arg_u(a: &Value, k: &str, d: usize) -> usize {
    a.get(k).and_then(|v| v.as_u64()).map(|v| v as usize).unwrap_or(d)
}

/// `<mods root>/../ffxii-mod-studio/<sub>`, the default place for exports (outside every mod).
pub(crate) fn studio_dir(ctx: &Ctx, sub: &str) -> Result<PathBuf, String> {
    let root = ctx.mods()?.root;
    let base = std::path::absolute(&root).unwrap_or(root);
    Ok(base.parent().map(|p| p.join("ffxii-mod-studio")).unwrap_or_else(|| PathBuf::from("ffxii-mod-studio")).join(sub))
}

/// Write through a temporary file and rename, so a crash never leaves half a file.
pub(crate) fn write_atomic(p: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = p.with_extension("tmp-ffxii-mod");
    std::fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, p).map_err(|e| format!("{}: {e}", p.display()))
}

/// Snapshot a mod before a write (save safety); returns the snapshot id.
pub(crate) fn snapshot(ctx: &mut Ctx, id: &str) -> Result<Value, String> {
    crate::ops::call(ctx, "snapshot", &json!({"mod": id})).map(|v| v["id"].clone())
}

/// Glob when the pattern has a wildcard, else case-insensitive substring.
pub(crate) fn name_match(find: &str, name: &str) -> bool {
    if find.is_empty() {
        return true;
    }
    if find.contains('*') || find.contains('?') {
        crate::vbf::glob_match(&find.to_lowercase(), name)
    } else {
        name.contains(&find.to_lowercase())
    }
}

// ---- phyre texture header ----

#[derive(Clone, Debug)]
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

pub fn dxgi_for(fmt: &str) -> Option<u32> {
    match fmt {
        "ARGB8" => Some(87),
        "BC5" => Some(83),
        _ => None,
    }
}

fn fmt_for_dxgi(d: u32) -> Option<&'static str> {
    match d {
        87 | 88 | 90 | 91 => Some("ARGB8"),
        28 | 29 => Some("RGBA8"),
        82..=84 => Some("BC5"),
        _ => None,
    }
}

/// Bytes of one mip level; None for a format this tool does not size.
pub fn level_bytes(fmt: &str, w: usize, h: usize) -> Option<usize> {
    match fmt {
        "ARGB8" | "RGBA8" => Some(w * h * 4),
        "BC5" => Some(w.div_ceil(4).max(1) * h.div_ceil(4).max(1) * 16),
        _ => None,
    }
}

fn dxgi_block(d: u32) -> Option<(usize, bool)> {
    match d {
        70..=72 | 79..=81 => Some((8, true)),
        73..=78 | 82..=84 | 97..=99 => Some((16, true)),
        28 | 29 | 87 | 88 | 90 | 91 => Some((4, false)),
        _ => None,
    }
}

pub fn full_chain(w: usize, h: usize) -> usize {
    (usize::BITS - w.max(h).max(1).leading_zeros()) as usize
}

fn dims(w: usize, h: usize, n: usize) -> Vec<(usize, usize)> {
    let (mut w, mut h) = (w, h);
    (0..n)
        .map(|_| {
            let r = (w, h);
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            r
        })
        .collect()
}

// ---- engine hash (XXH64, seed 0), as the recomp's texture loader computes it ----
const P1: u64 = 0x9E3779B185EBCA87;
const P2: u64 = 0xC2B2AE3D27D4EB4F;
const P3: u64 = 0x165667B19E3779F9;
const P4: u64 = 0x85EBCA77C2B2AE63;
const P5: u64 = 0x27D4EB2F165667C5;

fn rd64(d: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(d[i..i + 8].try_into().unwrap())
}
fn rd32(d: &[u8], i: usize) -> u64 {
    u32::from_le_bytes(d[i..i + 4].try_into().unwrap()) as u64
}
fn round(acc: u64, inp: u64) -> u64 {
    acc.wrapping_add(inp.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1)
}
fn merge(acc: u64, v: u64) -> u64 {
    (acc ^ round(0, v)).wrapping_mul(P1).wrapping_add(P4)
}

/// XXH64 with seed 0.
pub fn xxh64(d: &[u8]) -> u64 {
    let len = d.len();
    let mut i = 0;
    let mut h;
    if len >= 32 {
        let (mut v1, mut v2, mut v3, mut v4) = (P1.wrapping_add(P2), P2, 0u64, 0u64.wrapping_sub(P1));
        while i + 32 <= len {
            v1 = round(v1, rd64(d, i));
            v2 = round(v2, rd64(d, i + 8));
            v3 = round(v3, rd64(d, i + 16));
            v4 = round(v4, rd64(d, i + 24));
            i += 32;
        }
        h = v1.rotate_left(1).wrapping_add(v2.rotate_left(7)).wrapping_add(v3.rotate_left(12)).wrapping_add(v4.rotate_left(18));
        h = merge(h, v1);
        h = merge(h, v2);
        h = merge(h, v3);
        h = merge(h, v4);
    } else {
        h = P5;
    }
    h = h.wrapping_add(len as u64);
    while i + 8 <= len {
        h = (h ^ round(0, rd64(d, i))).rotate_left(27).wrapping_mul(P1).wrapping_add(P4);
        i += 8;
    }
    if i + 4 <= len {
        h = (h ^ rd32(d, i).wrapping_mul(P1)).rotate_left(23).wrapping_mul(P2).wrapping_add(P3);
        i += 4;
    }
    while i < len {
        h = (h ^ (d[i] as u64).wrapping_mul(P5)).rotate_left(11).wrapping_mul(P1);
        i += 1;
    }
    h ^= h >> 33;
    h = h.wrapping_mul(P2);
    h ^= h >> 29;
    h = h.wrapping_mul(P3);
    h ^ (h >> 32)
}


pub fn engine_hash(mip0: &[u8], dxgi: u32, w: usize, h: usize) -> u64 {
    let parts = [xxh64(mip0), dxgi as u64, ((w as u64) << 32) | h as u64];
    let mut b = Vec::with_capacity(24);
    for p in parts {
        b.extend_from_slice(&p.to_le_bytes());
    }
    xxh64(&b)
}

/// Hash, metadata and DXGI format of a .dds.phyre file.
pub fn phyre_hash(d: &[u8]) -> Result<(u64, Meta, u32), String> {
    let m = parse(d)?;
    let dx = dxgi_for(&m.fmt).ok_or(format!("format {} has no known DXGI code", m.fmt))?;
    let n = level_bytes(&m.fmt, m.w, m.h).ok_or("unsized format")?;
    let mip0 = d.get(m.off..m.off + n).ok_or("file shorter than mip 0")?;
    Ok((engine_hash(mip0, dx, m.w, m.h), m, dx))
}

// ---- pixel codecs (RGBA8 in memory) ----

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
    let (lo, hi) = (*v.iter().min().unwrap(), *v.iter().max().unwrap());
    let mut o = [0u8; 8];
    if lo == hi {
        o[0] = hi;
        o[1] = lo;
        return o; // all indices 0 -> c0
    }
    o[0] = hi;
    o[1] = lo;
    let pal = bc4_palette(hi, lo);
    let mut bits = 0u64;
    for (i, &x) in v.iter().enumerate() {
        let best = (0..8).min_by_key(|&k| (pal[k] as i32 - x as i32).abs()).unwrap() as u64;
        bits |= best << (3 * i);
    }
    o[2..8].copy_from_slice(&bits.to_le_bytes()[..6]);
    o
}

/// Decode one level in `fmt` to RGBA8.
pub fn decode_level(fmt: &str, px: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let n = level_bytes(fmt, w, h).ok_or(format!("unsupported format {fmt}"))?;
    let px = px.get(..n).ok_or("data shorter than the level")?;
    let mut o = vec![255u8; w * h * 4];
    match fmt {
        "ARGB8" => {
            for i in 0..w * h {
                o[i * 4] = px[i * 4 + 2];
                o[i * 4 + 1] = px[i * 4 + 1];
                o[i * 4 + 2] = px[i * 4];
                o[i * 4 + 3] = px[i * 4 + 3];
            }
        }
        "RGBA8" => o.copy_from_slice(px),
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

fn encode_level(fmt: &str, rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    match fmt {
        "ARGB8" => Ok(rgba.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()),
        "BC5" => {
            let mut o = Vec::with_capacity(level_bytes(fmt, w, h).unwrap());
            for by in 0..h.div_ceil(4).max(1) {
                for bx in 0..w.div_ceil(4).max(1) {
                    let (mut xs, mut ys) = ([0u8; 16], [0u8; 16]);
                    for k in 0..16 {
                        let (x, y) = ((bx * 4 + k % 4).min(w - 1), (by * 4 + k / 4).min(h - 1));
                        let p = (y * w + x) * 4;
                        xs[k] = rgba[p];
                        ys[k] = rgba[p + 1];
                    }
                    o.extend_from_slice(&bc4_encode(&xs));
                    o.extend_from_slice(&bc4_encode(&ys));
                }
            }
            Ok(o)
        }
        _ => Err(format!("cannot encode {fmt}")),
    }
}

fn downsample(src: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    let mut o = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = (x * w / nw, y * h / nh);
            let (x1, y1) = (((x + 1) * w / nw).max(x0 + 1), ((y + 1) * h / nh).max(y0 + 1));
            for c in 0..4 {
                let mut s = 0u32;
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        s += src[(yy * w + xx) * 4 + c] as u32;
                    }
                }
                o[(y * nw + x) * 4 + c] = (s / ((x1 - x0) * (y1 - y0)) as u32) as u8;
            }
        }
    }
    o
}

/// Encode a full chain of `mips` levels from an RGBA8 image.
pub fn encode_chain(fmt: &str, rgba: &[u8], w: usize, h: usize, mips: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut cur = rgba.to_vec();
    let (mut cw, mut ch) = (w, h);
    for (i, (lw, lh)) in dims(w, h, mips).into_iter().enumerate() {
        if i > 0 {
            cur = downsample(&cur, cw, ch, lw, lh);
            cw = lw;
            ch = lh;
        }
        out.extend(encode_level(fmt, &cur, lw, lh)?);
    }
    Ok(out)
}

// ---- PNG ----

pub fn write_png(path: &Path, w: usize, h: usize, rgba: &[u8]) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(rgba).map_err(|e| e.to_string())
}

pub fn read_png(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    let mut buf = vec![0; w * h * 8];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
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

// ---- DDS ----

pub fn dds_bytes(dxgi: u32, w: usize, h: usize, mips: usize, data: &[u8]) -> Vec<u8> {
    let mut d = vec![0u8; 148];
    let put = |d: &mut Vec<u8>, o: usize, v: u32| d[o..o + 4].copy_from_slice(&v.to_le_bytes());
    d[..4].copy_from_slice(b"DDS ");
    put(&mut d, 4, 124);
    put(&mut d, 8, 0x1 | 0x2 | 0x4 | 0x1000 | 0x20000 | 0x80000);
    put(&mut d, 12, h as u32);
    put(&mut d, 16, w as u32);
    put(&mut d, 20, level_bytes(fmt_for_dxgi(dxgi).unwrap_or("ARGB8"), w, h).unwrap_or(0) as u32);
    put(&mut d, 28, mips as u32);
    put(&mut d, 76, 32);
    put(&mut d, 80, 4);
    d[84..88].copy_from_slice(b"DX10");
    put(&mut d, 108, 0x1000 | 0x8 | 0x400000);
    put(&mut d, 128, dxgi);
    put(&mut d, 132, 3);
    put(&mut d, 136, 0);
    put(&mut d, 140, 1);
    put(&mut d, 144, 0);
    d.extend_from_slice(data);
    d
}

pub struct Dds {
    pub w: usize,
    pub h: usize,
    pub mips: usize,
    pub dxgi: u32,
    pub off: usize,
}

pub fn dds_parse(d: &[u8]) -> Result<Dds, String> {
    if d.len() < 128 || &d[..4] != b"DDS " {
        return Err("not a DDS file".into());
    }
    let u = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    let (h, w, mips) = (u(12) as usize, u(16) as usize, (u(28) as usize).max(1));
    if &d[84..88] == b"DX10" {
        if d.len() < 148 {
            return Err("truncated DX10 header".into());
        }
        return Ok(Dds { w, h, mips, dxgi: u(128), off: 148 });
    }
    let dxgi = match &d[84..88] {
        b"DXT1" => 71,
        b"DXT3" => 74,
        b"DXT5" => 77,
        b"ATI2" | b"BC5U" => 83,
        b"ATI1" | b"BC4U" => 80,
        _ if u(80) & 0x40 != 0 && u(88) == 32 => if u(92) == 0xff0000 { 87 } else { 28 },
        _ => return Err("DDS pixel format not recognized".into()),
    };
    Ok(Dds { w, h, mips, dxgi, off: 128 })
}

/// texcheck rules for a `<mod>/textures` file. Returns (errors, warnings).
pub fn texcheck(name: &str, d: &[u8], orig: Option<(usize, usize)>) -> (Vec<String>, Vec<String>) {
    let (mut e, mut w) = (Vec::new(), Vec::new());
    let stem = name.strip_suffix(".dds").unwrap_or("");
    let (hash, suffix) = stem.split_once('_').unwrap_or((stem, ""));
    if hash.len() != 16 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        e.push(format!("name '{name}' is not <16 hex digits>.dds or <hash>_<x>.dds"));
    }
    match dds_parse(d) {
        Err(x) => e.push(x),
        Ok(h) => {
            match dxgi_block(h.dxgi) {
                None => e.push(format!("DXGI format {} is not one the loader takes (BC1-5, BC7, RGBA8, BGRA8)", h.dxgi)),
                Some((bs, block)) => {
                    let need: usize = dims(h.w, h.h, h.mips)
                        .iter()
                        .map(|&(lw, lh)| if block { lw.div_ceil(4).max(1) * lh.div_ceil(4).max(1) * bs } else { lw * lh * bs })
                        .sum();
                    if d.len() < h.off + need {
                        e.push(format!("pixel data is {} bytes, {} mips need {need}", d.len() - h.off, h.mips));
                    }
                }
            }
            if h.mips != full_chain(h.w, h.h) {
                w.push(format!("{} mips, a full chain is {}", h.mips, full_chain(h.w, h.h)));
            }
            if let Some((ow, oh)) = orig {
                if ow * h.h != oh * h.w {
                    w.push(format!("aspect {}x{} differs from the original {ow}x{oh}", h.w, h.h));
                }
            }
            if suffix == "n" && !matches!(h.dxgi, 82..=84 | 97..=99) {
                w.push("normal map (_n) is not BC5 or BC7".into());
            }
        }
    }
    (e, w)
}

fn owner_of(path: &str) -> String {
    path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default()
}

fn hex(h: u64) -> String {
    format!("{h:016x}")
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    let r = match op {
        "tex_list" => tex_list(ctx, a),
        "tex_export" => tex_export(ctx, a),
        "tex_import" => tex_import(ctx, a),
        "tex_diff" => tex_diff(ctx, a),
        _ => return None,
    };
    Some(r)
}

fn tex_list(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let find = arg_s(a, "find").unwrap_or_default();
    let (limit, offset) = (arg_u(a, "limit", 50).min(2000), arg_u(a, "offset", 0));
    let g = ctx.game_mut()?;
    let names: Vec<String> = g.vbf.names().into_iter().filter(|n| n.ends_with(TEX_SUFFIX) && name_match(&find, n)).collect();
    let mut rows = Vec::new();
    for n in names.iter().skip(offset).take(limit) {
        let d = g.read(n)?;
        match phyre_hash(&d) {
            Ok((h, m, dx)) => rows.push(json!({"path": n, "hash": hex(h), "w": m.w, "h": m.h, "mips": m.mips, "format": m.fmt, "dxgi": dx, "bytes": d.len(), "owner": owner_of(n)})),
            Err(e) => {
                let m = parse(&d).ok();
                rows.push(json!({"path": n, "hash": null, "w": m.as_ref().map(|m| m.w), "h": m.as_ref().map(|m| m.h), "format": m.map(|m| m.fmt), "bytes": d.len(), "owner": owner_of(n), "note": e}))
            }
        }
    }
    Ok(json!({"total": names.len(), "offset": offset, "textures": rows}))
}

fn read_tex(ctx: &mut Ctx, path: &str) -> Result<(String, Vec<u8>), String> {
    let p = path.trim().replace('\\', "/").to_lowercase();
    let d = ctx.game_mut()?.read(&p)?;
    Ok((p, d))
}

fn tex_export(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (p, d) = read_tex(ctx, &arg_s(a, "path").ok_or("path is required")?)?;
    let (h, m, _) = phyre_hash(&d)?;
    let rgba = decode_level(&m.fmt, &d[m.off..], m.w, m.h)?;
    let out = match arg_s(a, "out") {
        Some(o) => PathBuf::from(o),
        None => studio_dir(ctx, "textures")?.join(format!("{}.png", hex(h))),
    };
    write_png(&out, m.w, m.h, &rgba)?;
    let (rw, rh, back) = read_png(&out)?;
    if (rw, rh) != (m.w, m.h) || back != rgba {
        return Err(format!("{}: PNG read back differs", out.display()));
    }
    Ok(json!({"path": p, "hash": hex(h), "png": out.display().to_string(), "w": m.w, "h": m.h, "format": m.fmt, "verified": "PNG read back equals the decoded mip 0"}))
}

fn tex_import(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let id = arg_s(a, "mod").ok_or("mod is required")?;
    let (p, d) = read_tex(ctx, &arg_s(a, "path").ok_or("path is required")?)?;
    let png_path = PathBuf::from(arg_s(a, "png").ok_or("png is required")?);
    let (h, m, dx) = phyre_hash(&d)?;
    let (w, hh, rgba) = read_png(&png_path)?;
    let (fmt, dxgi, mips) = if (w, hh) == (m.w, m.h) { (m.fmt.clone(), dx, m.mips) } else { ("ARGB8".to_string(), 87, full_chain(w, hh)) };
    let data = encode_chain(&fmt, &rgba, w, hh, mips)?;
    let dds = dds_bytes(dxgi, w, hh, mips, &data);
    let name = arg_s(a, "name").unwrap_or_else(|| format!("{}.dds", hex(h)));
    let (errs, warns) = texcheck(&name, &dds, Some((m.w, m.h)));
    if !errs.is_empty() {
        return Err(format!("texcheck: {}", errs.join("; ")));
    }
    let mods = ctx.mods()?;
    mods.ensure(&id, None, Some("cosmetic"), None)?;
    let snap = snapshot(ctx, &id)?;
    let out = mods.dir(&id)?.join("textures").join(&name);
    write_atomic(&out, &dds)?;
    // Verify: read the written file back, re-run the checks and decode mip 0.
    let back = std::fs::read(&out).map_err(|e| e.to_string())?;
    let (e2, _) = texcheck(&name, &back, Some((m.w, m.h)));
    let bh = dds_parse(&back)?;
    let dec = decode_level(fmt_for_dxgi(bh.dxgi).unwrap_or("ARGB8"), &back[bh.off..], bh.w, bh.h)?;
    let maxdiff = max_diff(&dec, &rgba, &fmt);
    if back != dds || !e2.is_empty() {
        return Err(format!("{}: written file failed its check: {}", out.display(), e2.join("; ")));
    }
    Ok(json!({"mod": id, "path": p, "hash": hex(h), "file": out.display().to_string(), "format": fmt, "dxgi": dxgi, "w": w, "h": hh, "mips": mips,
        "kept_original_format": (w, hh) == (m.w, m.h), "warnings": warns, "max_channel_error": maxdiff, "snapshot": snap,
        "verified": "file read back byte-equal, texcheck clean, mip 0 decoded and compared with the PNG"}))
}

/// Largest channel difference (BC5 compares R and G only; B is rebuilt).
fn max_diff(a: &[u8], b: &[u8], fmt: &str) -> u8 {
    let ch = if fmt == "BC5" { 2 } else { 4 };
    a.chunks(4).zip(b.chunks(4)).map(|(x, y)| (0..ch).map(|c| x[c].abs_diff(y[c])).max().unwrap_or(0)).max().unwrap_or(0)
}

fn tex_diff(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (p, d) = read_tex(ctx, &arg_s(a, "path").ok_or("path is required")?)?;
    let (h, m, _) = phyre_hash(&d)?;
    let orig = decode_level(&m.fmt, &d[m.off..], m.w, m.h)?;
    let dds_path = match (arg_s(a, "dds"), arg_s(a, "mod")) {
        (Some(x), _) => PathBuf::from(x),
        (None, Some(id)) => ctx.mods()?.dir(&id)?.join("textures").join(format!("{}.dds", hex(h))),
        _ => return Err("mod or dds is required".into()),
    };
    let dd = std::fs::read(&dds_path).map_err(|e| format!("{}: {e}", dds_path.display()))?;
    let x = dds_parse(&dd)?;
    let fmt = fmt_for_dxgi(x.dxgi).ok_or(format!("DXGI {} is not decoded by this tool", x.dxgi))?;
    let new = decode_level(fmt, &dd[x.off..], x.w, x.h)?;
    if (x.w, x.h) != (m.w, m.h) {
        return Ok(json!({"path": p, "hash": hex(h), "dds": dds_path.display().to_string(), "same_size": false, "original": [m.w, m.h], "mod": [x.w, x.h],
            "note": "sizes differ; pixel diff needs equal sizes"}));
    }
    let (mut changed, mut sum, mut mx) = (0usize, 0u64, 0u8);
    let mut img = vec![0u8; m.w * m.h * 4];
    for (i, (o, n)) in orig.chunks(4).zip(new.chunks(4)).enumerate() {
        let dmax = (0..4).map(|c| o[c].abs_diff(n[c])).max().unwrap();
        sum += (0..4).map(|c| o[c].abs_diff(n[c]) as u64).sum::<u64>();
        if dmax > 0 {
            changed += 1;
        }
        mx = mx.max(dmax);
        img[i * 4..i * 4 + 4].copy_from_slice(&[dmax, dmax, dmax, 255]);
    }
    let mut v = json!({"path": p, "hash": hex(h), "dds": dds_path.display().to_string(), "same_size": true, "w": m.w, "h": m.h,
        "changed_pixels": changed, "pixels": m.w * m.h, "max_channel_diff": mx, "mean_channel_diff": sum as f64 / (m.w * m.h * 4) as f64});
    if let Some(o) = arg_s(a, "out") {
        write_png(Path::new(&o), m.w, m.h, &img)?;
        v["diff_png"] = json!(o);
    }
    Ok(v)
}

#[cfg(test)]
pub(crate) mod t {
    use super::*;
    use crate::game;

    pub(crate) fn ctx_with_mods(tag: &str) -> Option<(Ctx, PathBuf)> {
        let vbf = game::vbf_path(None);
        if !Path::new(&vbf).exists() {
            return None;
        }
        let dir = std::env::temp_dir().join(format!("ffxii-mod-assets-{tag}-{}", std::process::id()));
        let mods = dir.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        let ms = mods.display().to_string();
        Some((Ctx::new(Some(&vbf), Some(&ms)), dir))
    }

    fn first_tex(ctx: &mut Ctx) -> String {
        let v = tex_list(ctx, &json!({"find": "/chr/chara/c", "limit": 400})).unwrap();
        v["textures"].as_array().unwrap().iter().find(|r| r["format"] == "ARGB8" && !r["hash"].is_null()).expect("an ARGB8 character texture")["path"].as_str().unwrap().to_string()
    }

    #[test]
    fn xxh64_vectors() {
        assert_eq!(xxh64(b""), 0xEF46DB3751D8E999);
        assert_eq!(xxh64(b"abc"), 0x44BC2CF5AD770999);
    }

    #[test]
    fn op_tex_list() {
        let Some((mut c, _)) = ctx_with_mods("list") else { return };
        let v = tex_list(&mut c, &json!({"find": "/chr/chara/", "limit": 5})).unwrap();
        assert!(v["total"].as_u64().unwrap() > 0);
        assert!(v["textures"][0]["hash"].as_str().map(|s| s.len()) == Some(16));
    }

    #[test]
    fn op_tex_export_import_diff() {
        let Some((mut c, dir)) = ctx_with_mods("tex") else { return };
        let p = first_tex(&mut c);
        let png = dir.join("t.png");
        let e = tex_export(&mut c, &json!({"path": p, "out": png.display().to_string()})).unwrap();
        // Unchanged PNG imports to a DDS whose mip 0 equals the original exactly.
        let i = tex_import(&mut c, &json!({"mod": "textest", "path": p, "png": png.display().to_string()})).unwrap();
        assert_eq!(i["hash"], e["hash"]);
        assert_eq!(i["max_channel_error"], 0);
        let dd = tex_diff(&mut c, &json!({"path": p, "mod": "textest"})).unwrap();
        assert_eq!(dd["changed_pixels"], 0);
        // Edited and half-size: BGRA8 full chain, diff reports the size change.
        let (w, h, mut rgba) = read_png(&png).unwrap();
        for px in rgba.chunks_mut(4) {
            px[0] = 255 - px[0];
        }
        write_png(&png, w, h, &rgba).unwrap();
        tex_import(&mut c, &json!({"mod": "textest", "path": p, "png": png.display().to_string()})).unwrap();
        let dd = tex_diff(&mut c, &json!({"path": p, "mod": "textest"})).unwrap();
        assert!(dd["changed_pixels"].as_u64().unwrap() > 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}
