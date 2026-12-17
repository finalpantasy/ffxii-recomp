//! `pbrmaps`: character companion maps for the PBR shader, generated from each texture set.
//!
//! For every `<base>.dds.phyre` that has a `<base>_n` normal map the tool writes, keyed by the hash of the
//! game's base color texture (the one texpack replaces):
//!   `<HASH>_orm.dds`  BC7, linear: R = ambient occlusion, G = roughness, B = metalness, A = 255
//!   `<HASH>_h.dds`    BC4, linear: height (0.5 = mean surface)
//! Height is the least-squares integral of the normal map (Frankot-Chellappa in the Fourier domain on a
//! mirrored extension, so the borders do not wrap), AO is a multi-scale cavity term of the height, roughness
//! is `1 - spec.G` as the game's shader derives it, and metal comes from a master, else from the spec map
//! (flagged `heuristic` in the report).

use crate::phyre::{self, decode0, read_png};
use crate::texmap::phyre_hash;
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_TEXCONV: &str = "A:/AI/ffxii-win/deps/texconv/texconv.exe";

pub const HELP: &str = "pbrmaps <original root> --mod <mod dir> [--masters DIR] [--only c1001,c1002] [--size N] [--solve N]
        [--green down|up] [--metal heuristic|none] [--ao-strength S] [--jobs N] [--cpu]
  For each <orig>/**/<cNNNN>/tex/<base>.dds.phyre with a <base>_n companion writes
  <mod>/textures/<HASH>_orm.dds (BC7: R AO, G roughness, B metal) and <HASH>_h.dds (BC4 height), HASH = the
  texture-override hash of the base color. Roughness = 1 - spec.G (spec map <base>_spec, or 0.5 when absent).
  Height = Poisson integral of the normal map solved on a mirrored grid at --solve (1024) pixels, resampled
  to the output size (--size, default the color size, at most 2048). AO = multi-scale cavity of the height.
  Metal = heuristic from the spec map unless --metal none or a master supplies it; every channel's source is
  listed in <mod>/pbrmaps.tsv (gen, master, heuristic, default).
  Masters (--masters, same cNNNN/<base>/ layout as texpack): normal.png and spec.png replace the decoded
  originals; ao.png, roughness.png, metal.png (gray, R channel) and height.png replace single channels;
  orm.png (R AO, G roughness, B metal) replaces the whole pack. --green says which way the normal map's green
  points: down (+v, image down; default) or up.
  Output names must not be taken for base replacements: the texture loader treats <HASH>_<anything>.dds as a
  replacement, so it has to skip the stems _orm and _h (texcheck already does).";

// ---------------------------------------------------------------- FFT

fn fft(re: &mut [f64], im: &mut [f64], inv: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = 2.0 * std::f64::consts::PI / len as f64 * if inv { 1.0 } else { -1.0 };
        let (wr, wi) = (ang.cos(), ang.sin());
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let (a, b) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
    if inv {
        for i in 0..n {
            re[i] /= n as f64;
            im[i] /= n as f64;
        }
    }
}

fn fft2(re: &mut [f64], im: &mut [f64], w: usize, h: usize, inv: bool) {
    let (mut rr, mut ri) = (vec![0.0; w], vec![0.0; w]);
    for y in 0..h {
        rr.copy_from_slice(&re[y * w..(y + 1) * w]);
        ri.copy_from_slice(&im[y * w..(y + 1) * w]);
        fft(&mut rr, &mut ri, inv);
        re[y * w..(y + 1) * w].copy_from_slice(&rr);
        im[y * w..(y + 1) * w].copy_from_slice(&ri);
    }
    let (mut cr, mut ci) = (vec![0.0; h], vec![0.0; h]);
    for x in 0..w {
        for y in 0..h {
            cr[y] = re[y * w + x];
            ci[y] = im[y * w + x];
        }
        fft(&mut cr, &mut ci, inv);
        for y in 0..h {
            re[y * w + x] = cr[y];
            im[y * w + x] = ci[y];
        }
    }
}

/// Least-squares height from gradients p = dh/dx, q = dh/dy (per pixel) on a w x h grid (powers of two).
/// The fields are mirrored to 2w x 2h (p odd across x, q odd across y) so the solve is periodic.
fn poisson_height(p: &[f32], q: &[f32], w: usize, h: usize) -> Vec<f32> {
    let (ew, eh) = (2 * w, 2 * h);
    let mut pr = vec![0.0f64; ew * eh];
    let mut qr = vec![0.0f64; ew * eh];
    for y in 0..eh {
        let (sy, fy) = if y < h { (y, 1.0) } else { (2 * h - 1 - y, -1.0) };
        for x in 0..ew {
            let (sx, fx) = if x < w { (x, 1.0) } else { (2 * w - 1 - x, -1.0) };
            pr[y * ew + x] = p[sy * w + sx] as f64 * fx;
            qr[y * ew + x] = q[sy * w + sx] as f64 * fy;
        }
    }
    let (mut pi, mut qi) = (vec![0.0f64; ew * eh], vec![0.0f64; ew * eh]);
    fft2(&mut pr, &mut pi, ew, eh, false);
    fft2(&mut qr, &mut qi, ew, eh, false);
    let mut zr = vec![0.0f64; ew * eh];
    let mut zi = vec![0.0f64; ew * eh];
    for v in 0..eh {
        let wy = 2.0 * std::f64::consts::PI * (if v <= eh / 2 { v as f64 } else { v as f64 - eh as f64 }) / eh as f64;
        for u in 0..ew {
            let wx = 2.0 * std::f64::consts::PI * (if u <= ew / 2 { u as f64 } else { u as f64 - ew as f64 }) / ew as f64;
            let d = wx * wx + wy * wy;
            if d == 0.0 {
                continue;
            }
            let i = v * ew + u;
            // Z = (-j wx P - j wy Q) / (wx^2 + wy^2)
            zr[i] = (wx * pi[i] + wy * qi[i]) / d;
            zi[i] = (-wx * pr[i] - wy * qr[i]) / d;
        }
    }
    fft2(&mut zr, &mut zi, ew, eh, true);
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = zr[y * ew + x] as f32;
        }
    }
    out
}

// ---------------------------------------------------------------- image helpers

/// Separable gaussian blur with clamped borders.
fn blur(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let r = (sigma * 3.0).ceil().max(1.0) as isize;
    let k: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let ks: f32 = k.iter().sum();
    let mut tmp = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut a = 0.0;
            for (i, kv) in k.iter().enumerate() {
                let sx = (x as isize + i as isize - r).clamp(0, w as isize - 1) as usize;
                a += src[y * w + sx] * kv;
            }
            tmp[y * w + x] = a / ks;
        }
    }
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut a = 0.0;
            for (i, kv) in k.iter().enumerate() {
                let sy = (y as isize + i as isize - r).clamp(0, h as isize - 1) as usize;
                a += tmp[sy * w + x] * kv;
            }
            out[y * w + x] = a / ks;
        }
    }
    out
}

fn resize(src: &[f32], w: usize, h: usize, nw: usize, nh: usize) -> Vec<f32> {
    if (w, h) == (nw, nh) {
        return src.to_vec();
    }
    let mut out = vec![0.0f32; nw * nh];
    // Area average when shrinking, bilinear when growing.
    let (sx, sy) = (w as f32 / nw as f32, h as f32 / nh as f32);
    for y in 0..nh {
        for x in 0..nw {
            if sx > 1.0 || sy > 1.0 {
                let (x0, x1) = ((x as f32 * sx) as usize, (((x + 1) as f32 * sx).ceil() as usize).min(w).max((x as f32 * sx) as usize + 1));
                let (y0, y1) = ((y as f32 * sy) as usize, (((y + 1) as f32 * sy).ceil() as usize).min(h).max((y as f32 * sy) as usize + 1));
                let mut a = 0.0;
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        a += src[yy * w + xx];
                    }
                }
                out[y * nw + x] = a / ((x1 - x0) * (y1 - y0)) as f32;
            } else {
                let fx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, w as f32 - 1.0);
                let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, h as f32 - 1.0);
                let (x0, y0) = (fx as usize, fy as usize);
                let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
                let top = src[y0 * w + x0] * (1.0 - tx) + src[y0 * w + x1] * tx;
                let bot = src[y1 * w + x0] * (1.0 - tx) + src[y1 * w + x1] * tx;
                out[y * nw + x] = top * (1.0 - ty) + bot * ty;
            }
        }
    }
    out
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn channel(rgba: &[u8], c: usize) -> Vec<f32> {
    rgba.chunks(4).map(|p| p[c] as f32 / 255.0).collect()
}

fn write_gray_png(path: &Path, w: usize, h: usize, v: &[f32]) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_color(png::ColorType::Grayscale);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    let b: Vec<u8> = v.iter().map(|x| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
    wr.write_image_data(&b).map_err(|e| e.to_string())
}

fn write_rgb_png(path: &Path, w: usize, h: usize, rgb: &[u8]) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_color(png::ColorType::Rgb);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(rgb).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- generation

pub struct Opts {
    pub solve: usize,
    pub size_cap: usize,
    pub green_down: bool,
    pub metal_heuristic: bool,
    pub ao_strength: f32,
    pub cpu: bool,
}

pub struct Maps {
    pub w: usize,
    pub h: usize,
    pub ao: Vec<f32>,
    pub rough: Vec<f32>,
    pub metal: Vec<f32>,
    pub height: Vec<f32>,
    pub sources: String,
}

fn next_pow2(n: usize) -> usize {
    n.next_power_of_two()
}

/// Height (0..1, 0.5 mean) from a normal image (RGBA, xy in R and G), at the solve size then resampled to (ow, oh).
pub fn height_from_normal(nrm: &[u8], nw: usize, nh: usize, ow: usize, oh: usize, solve: usize, green_down: bool) -> Vec<f32> {
    let sw = next_pow2(nw.min(solve).max(2)).min(solve.next_power_of_two());
    let sh = next_pow2(nh.min(solve).max(2)).min(solve.next_power_of_two());
    let nx = resize(&channel(nrm, 0), nw, nh, sw, sh);
    let ny = resize(&channel(nrm, 1), nw, nh, sw, sh);
    let (mut p, mut q) = (vec![0.0f32; sw * sh], vec![0.0f32; sw * sh]);
    for i in 0..sw * sh {
        let (x, y) = (nx[i] * 2.0 - 1.0, ny[i] * 2.0 - 1.0);
        let z = (1.0 - x * x - y * y).max(0.0).sqrt().max(0.2);
        p[i] = -x / z;
        q[i] = if green_down { -y / z } else { y / z };
    }
    let mut hgt = poisson_height(&p, &q, sw, sh);
    // Remove the slow, large-scale drift the integral accumulates (it would tilt parallax across the whole texture).
    let low = blur(&hgt, sw, sh, sw.max(sh) as f32 * 0.04);
    for i in 0..hgt.len() {
        hgt[i] -= 0.85 * low[i];
    }
    // Normalize: median-centered, 2nd..98th percentile to +-0.5, clamp.
    let mut s = hgt.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let (lo, hi, med) = (s[s.len() * 2 / 100], s[s.len() * 98 / 100], s[s.len() / 2]);
    let span = (hi - lo).max(1e-6);
    for v in hgt.iter_mut() {
        *v = ((*v - med) / span + 0.5).clamp(0.0, 1.0);
    }
    resize(&hgt, sw, sh, ow, oh)
}

/// Cavity AO from a height map: how far the surface lies below its blurred surroundings at three scales.
pub fn ao_from_height(h: &[f32], w: usize, ht: usize, strength: f32) -> Vec<f32> {
    let scale = (w.max(ht) as f32 / 1024.0).max(0.25);
    let mut cav = vec![0.0f32; w * ht];
    for (sigma, wt) in [(2.0f32, 0.5f32), (6.0, 0.3), (16.0, 0.2)] {
        let b = blur(h, w, ht, sigma * scale);
        for i in 0..w * ht {
            cav[i] += (b[i] - h[i]).max(0.0) * wt;
        }
    }
    cav.iter().map(|c| (1.0 - (c * strength * 6.0)).clamp(0.3, 1.0)).collect()
}

fn gray_master(dir: &Path, name: &str, w: usize, h: usize) -> Option<Vec<f32>> {
    let (mw, mh, px) = read_png(&dir.join(name)).ok()?;
    Some(resize(&channel(&px, 0), mw, mh, w, h))
}

/// Builds all maps for one set. `normal`/`spec` are RGBA8 images (from the original or a master).
pub fn build(normal: Option<(usize, usize, Vec<u8>)>, spec: Option<(usize, usize, Vec<u8>)>, color_wh: (usize, usize), master: Option<&Path>, o: &Opts) -> Result<Maps, String> {
    let (cw, ch) = color_wh;
    let k = (cw.max(ch) as f32 / o.size_cap as f32).max(1.0);
    let (w, h) = (((cw as f32 / k) as usize).max(4), ((ch as f32 / k) as usize).max(4));
    let mut src = Vec::<String>::new();
    // Packed override.
    let packed = master.and_then(|d| read_png(&d.join("orm.png")).ok());
    let height = if let Some(m) = master.and_then(|d| gray_master(d, "height.png", w, h)) {
        src.push("height:master".into());
        m
    } else if let Some((nw, nh, n)) = &normal {
        src.push("height:gen".into());
        height_from_normal(n, *nw, *nh, w, h, o.solve, o.green_down)
    } else {
        src.push("height:none".into());
        vec![0.5; w * h]
    };
    let (mut ao, mut rough, mut metal);
    if let Some((pw, ph, px)) = packed {
        ao = resize(&channel(&px, 0), pw, ph, w, h);
        rough = resize(&channel(&px, 1), pw, ph, w, h);
        metal = resize(&channel(&px, 2), pw, ph, w, h);
        src.push("orm:master".into());
    } else {
        ao = if let Some(m) = master.and_then(|d| gray_master(d, "ao.png", w, h)) {
            src.push("ao:master".into());
            m
        } else if normal.is_some() {
            src.push("ao:gen".into());
            ao_from_height(&height, w, h, o.ao_strength)
        } else {
            src.push("ao:default".into());
            vec![1.0; w * h]
        };
        let sp = spec.as_ref().map(|(sw, sh, px)| (*sw, *sh, px));
        rough = if let Some(m) = master.and_then(|d| gray_master(d, "roughness.png", w, h)) {
            src.push("rough:master".into());
            m
        } else if let Some((sw, sh, px)) = sp {
            src.push("rough:gen(1-spec.G)".into());
            let g = resize(&channel(px, 1), sw, sh, w, h);
            g.iter().map(|g| ((1.0 - g) * 0.99 + 0.01).clamp(0.01, 1.0)).collect()
        } else {
            src.push("rough:default".into());
            vec![0.5; w * h]
        };
        metal = if let Some(m) = master.and_then(|d| gray_master(d, "metal.png", w, h)) {
            src.push("metal:master".into());
            m
        } else if let (true, Some((sw, sh, px))) = (o.metal_heuristic, sp) {
            src.push("metal:heuristic".into());
            let x = resize(&channel(px, 0), sw, sh, w, h);
            let y = resize(&channel(px, 1), sw, sh, w, h);
            let z = resize(&channel(px, 2), sw, sh, w, h);
            (0..w * h).map(|i| smoothstep(0.45, 0.75, x[i]) * smoothstep(0.4, 0.7, y[i]) * if z[i] > 0.5 { 0.0 } else { 1.0 }).collect()
        } else {
            src.push("metal:none".into());
            vec![0.0; w * h]
        };
        if let Some(m) = master.and_then(|d| gray_master(d, "ao.png", w, h)) {
            ao = m;
        }
    }
    let _ = (&mut ao, &mut rough, &mut metal);
    Ok(Maps { w, h, ao, rough, metal, height, sources: src.join(" ") })
}

fn texconv(png: &Path, outdir: &Path, fmt: &str, cpu: bool) -> Result<(), String> {
    let exe = std::env::var("FFXII_TEXCONV").unwrap_or_else(|_| DEFAULT_TEXCONV.into());
    let mut c = Command::new(&exe);
    c.args(["-nologo", "-y", "-m", "0", "-f", fmt, "-dx10", "-o"]).arg(outdir);
    if cpu {
        c.arg("-nogpu");
    }
    c.arg(png);
    let out = c.output().map_err(|e| format!("{exe}: {e}"))?;
    if !out.status.success() {
        return Err(format!("texconv {}: {}{}", png.display(), String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

fn collect_sets(orig: &Path, only: &[String]) -> Vec<(String, String, PathBuf)> {
    fn walk(dir: &Path, v: &mut Vec<PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, v);
                } else if p.to_string_lossy().ends_with(".dds.phyre") {
                    v.push(p);
                }
            }
        }
    }
    let mut all = vec![];
    walk(orig, &mut all);
    let mut sets = vec![];
    for p in all {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let base = name.trim_end_matches(".dds.phyre").to_string();
        if base.ends_with("_n") || base.ends_with("_spec") {
            continue;
        }
        let ps = p.to_string_lossy().replace('\\', "/");
        let Some(i) = ps.rfind("/tex/") else { continue };
        let chr = ps[..i].rsplit('/').next().unwrap_or("").to_string();
        if !only.is_empty() && !only.contains(&chr) {
            continue;
        }
        if p.with_file_name(format!("{base}_n.dds.phyre")).exists() {
            sets.push((chr, base, p));
        }
    }
    sets.sort();
    sets
}

pub fn run(args: &[String]) -> Result<String, String> {
    if args.is_empty() || args[0] == "--help" {
        return Ok(format!("{HELP}\n"));
    }
    let (mut modroot, mut masters, mut only) = (None::<String>, None::<String>, Vec::<String>::new());
    let mut o = Opts { solve: 1024, size_cap: 2048, green_down: true, metal_heuristic: true, ao_strength: 1.0, cpu: false };
    let mut jobs_n = 3usize;
    let mut pos = vec![];
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--mod" => { modroot = v; i += 1 }
            "--masters" => { masters = v; i += 1 }
            "--only" => { only = v.unwrap_or_default().split(',').map(String::from).collect(); i += 1 }
            "--size" => { o.size_cap = v.and_then(|s| s.parse().ok()).ok_or("--size needs a number")?; i += 1 }
            "--solve" => { o.solve = v.and_then(|s| s.parse().ok()).ok_or("--solve needs a number")?; i += 1 }
            "--green" => { o.green_down = v.as_deref() != Some("up"); i += 1 }
            "--metal" => { o.metal_heuristic = v.as_deref() != Some("none"); i += 1 }
            "--ao-strength" => { o.ao_strength = v.and_then(|s| s.parse().ok()).ok_or("--ao-strength needs a number")?; i += 1 }
            "--jobs" => { jobs_n = v.and_then(|s| s.parse().ok()).ok_or("--jobs needs a number")?; i += 1 }
            "--cpu" => o.cpu = true,
            a => pos.push(a.to_string()),
        }
        i += 1;
    }
    let [orig] = &pos[..] else { return Err(HELP.into()) };
    let modroot = PathBuf::from(modroot.ok_or("pbrmaps: --mod <mod dir> is required")?);
    let outdir = modroot.join("textures");
    std::fs::create_dir_all(&outdir).map_err(|e| e.to_string())?;
    let sets = collect_sets(Path::new(orig), &only);
    if sets.is_empty() {
        return Err("no texture set with a _n companion found".into());
    }
    let tmpdir = std::env::temp_dir().join(format!("ffxii-dev-pbrmaps-{}", std::process::id()));
    std::fs::create_dir_all(&tmpdir).map_err(|e| e.to_string())?;
    let queue = std::sync::Mutex::new(sets.iter().enumerate());
    let rows = std::sync::Mutex::new(Vec::<(usize, String)>::new());
    let errs = std::sync::Mutex::new(Vec::<String>::new());
    let claimed = std::sync::Mutex::new(std::collections::HashSet::<u64>::new());
    std::thread::scope(|s| {
        for _ in 0..jobs_n.max(1) {
            s.spawn(|| loop {
                let Some((idx, (chr, base, ph))) = queue.lock().unwrap().next() else { break };
                let r = (|| -> Result<String, String> {
                    let d = std::fs::read(ph).map_err(|e| e.to_string())?;
                    let (hash, meta, _) = phyre_hash(&d)?;
                    if !claimed.lock().unwrap().insert(hash) {
                        return Ok(String::new());
                    }
                    let mdir = masters.as_ref().map(|m| Path::new(m).join(chr).join(base)).filter(|p| p.is_dir());
                    let load = |suffix: &str, png: &str| -> Option<(usize, usize, Vec<u8>)> {
                        if let Some(m) = &mdir {
                            if let Ok(r) = read_png(&m.join(png)) {
                                return Some(r);
                            }
                        }
                        let p = ph.with_file_name(format!("{base}{suffix}.dds.phyre"));
                        let t = std::fs::read(&p).ok()?;
                        let m = phyre::parse(&t).ok()?;
                        let px = decode0(&m, &t).ok()?;
                        Some((m.w, m.h, px))
                    };
                    let normal = load("_n", "normal.png");
                    let spec = load("_spec", "spec.png");
                    let m = build(normal, spec, (meta.w, meta.h), mdir.as_deref(), &o)?;
                    let stem = format!("{hash:016X}");
                    let (orm_png, h_png) = (tmpdir.join(format!("{stem}_orm.png")), tmpdir.join(format!("{stem}_h.png")));
                    let mut rgb = Vec::with_capacity(m.w * m.h * 3);
                    for i in 0..m.w * m.h {
                        rgb.push((m.ao[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                        rgb.push((m.rough[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                        rgb.push((m.metal[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                    }
                    write_rgb_png(&orm_png, m.w, m.h, &rgb)?;
                    write_gray_png(&h_png, m.w, m.h, &m.height)?;
                    texconv(&orm_png, &outdir, "BC7_UNORM", o.cpu)?;
                    texconv(&h_png, &outdir, "BC4_UNORM", o.cpu)?;
                    let _ = std::fs::remove_file(&orm_png);
                    let _ = std::fs::remove_file(&h_png);
                    Ok(format!("{stem}\t{chr}\t{base}\t{}x{}\t{}", m.w, m.h, m.sources))
                })();
                match r {
                    Ok(l) if l.is_empty() => {}
                    Ok(l) => rows.lock().unwrap().push((idx, l)),
                    Err(e) => errs.lock().unwrap().push(format!("{chr}/{base}: {e}")),
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&tmpdir);
    let mut rows = rows.into_inner().unwrap();
    rows.sort();
    let mut tsv = String::from("hash\tchar\tbase\tsize\tsources\n");
    for (_, l) in &rows {
        tsv.push_str(l);
        tsv.push('\n');
    }
    std::fs::write(modroot.join("pbrmaps.tsv"), &tsv).map_err(|e| e.to_string())?;
    let mut out = format!("{} sets written to {} ({} errors); sources per channel in pbrmaps.tsv\n", rows.len(), outdir.display(), errs.lock().unwrap().len());
    for e in errs.lock().unwrap().iter().take(8) {
        out.push_str(&format!("ERROR {e}\n"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poisson_recovers_a_bump() {
        let (w, h) = (64usize, 64usize);
        let f = |x: f32, y: f32| (-((x - 30.0).powi(2) + (y - 34.0).powi(2)) / 90.0).exp() * 8.0 + (x / 10.0).sin() * 2.0;
        let mut p = vec![0.0f32; w * h];
        let mut q = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                p[y * w + x] = (f(x as f32 + 0.5, y as f32) - f(x as f32 - 0.5, y as f32)) as f32;
                q[y * w + x] = (f(x as f32, y as f32 + 0.5) - f(x as f32, y as f32 - 0.5)) as f32;
            }
        }
        let z = poisson_height(&p, &q, w, h);
        let truth: Vec<f32> = (0..w * h).map(|i| f((i % w) as f32, (i / w) as f32)).collect();
        let (mz, mt) = (z.iter().sum::<f32>() / z.len() as f32, truth.iter().sum::<f32>() / truth.len() as f32);
        let (mut sxy, mut sxx, mut syy) = (0.0f32, 0.0f32, 0.0f32);
        for i in 0..w * h {
            let (a, b) = (z[i] - mz, truth[i] - mt);
            sxy += a * b;
            sxx += a * a;
            syy += b * b;
        }
        let corr = sxy / (sxx * syy).sqrt();
        assert!(corr > 0.97, "correlation {corr}");
    }
}
