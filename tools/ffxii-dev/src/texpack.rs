//! `texpack`: master PNG + original phyre path -> `<mod>/textures/<hash>_<base>.dds`.
//!
//! The hash comes from the original phyre (see texmap.rs). Encoding is done by Microsoft
//! texconv (DirectXTex, MIT; A:/AI/ffxii-win/deps/texconv/texconv.exe, FFXII_TEXCONV overrides):
//! BC7_UNORM for color and spec, BC5_UNORM for normals, full mip chain, any size. The engine pairs
//! the replacement's typeless format with the guest view's sRGB-ness, so the PNG bytes are
//! encoded unchanged (no colorspace conversion) unless --srgb asks for sRGB-aware mip filtering.

use crate::texmap::phyre_hash;
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_TEXCONV: &str = "A:/AI/ffxii-win/deps/texconv/texconv.exe";

pub const HELP: &str = "texpack <master.png> <original.dds.phyre> --mod <mod dir> [--kind color|normal|spec] [--srgb] [--bc7-normal]
  Writes <mod>/textures/<hash>_<phyre base name>.dds (kind defaults from the name: _n is normal,
  _spec is spec, else color). BC7 for color and spec, BC5 for normals (--bc7-normal for BC7), full mips.
texpack --masters <dir> --orig <original root> --mod <mod dir> [--srgb] [--bc7-normal]
  Whole-folder mode: <masters>/<cNNNN>/<base>/legacy_color.png (and normal.png, spec.png) are packed for
  <orig>/**/<cNNNN>/tex/<base>.dds.phyre (and <base>_n / <base>_spec). Existing outputs newer than their
  PNG are skipped, as are color masters identical to the original.
Options: --jobs N texconv processes at once (3), --cpu forces the CPU encoder (default uses texconv's DirectCompute GPU path), --init-mod <id> writes <mod>/mod.ini (id, name, version, priority 10, enabled 1) if missing.
FFXII_TEXCONV overrides the texconv.exe path.";

fn find_phyre(orig: &Path, chr: &str, name: &str) -> Option<PathBuf> {
    fn walk(dir: &Path, chr: &str, name: &str) -> Option<PathBuf> {
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(f) = walk(&p, chr, name) {
                    return Some(f);
                }
            } else if p.file_name().map_or(false, |n| n.to_string_lossy() == name) && p.to_string_lossy().replace('\\', "/").contains(&format!("/{chr}/")) {
                return Some(p);
            }
        }
        None
    }
    walk(orig, chr, name)
}

struct Opts {
    srgb: bool,
    cpu: bool,
    bc7_normal: bool,
}

fn pack_one(png: &Path, phyre: &Path, modroot: &Path, kind: Option<&str>, o: &Opts) -> Result<String, String> {
    let d = std::fs::read(phyre).map_err(|e| format!("{}: {e}", phyre.display()))?;
    let (hash, meta, _) = phyre_hash(&d)?;
    let fname = phyre.file_name().unwrap().to_string_lossy().into_owned();
    let base = fname.trim_end_matches(".dds.phyre");
    let kind = kind.map(String::from).unwrap_or_else(|| {
        if base.ends_with("_n") { "normal" } else if base.ends_with("_spec") { "spec" } else { "color" }.into()
    });
    let fmt = match (kind.as_str(), o.bc7_normal) {
        ("normal", false) => "BC5_UNORM",
        _ => "BC7_UNORM",
    };
    let outdir = modroot.join("textures");
    std::fs::create_dir_all(&outdir).map_err(|e| e.to_string())?;
    let stem = format!("{hash:016X}_{base}");
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let tmp = std::env::temp_dir().join(format!("ffxii-dev-texpack-{}-{}", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let tmp_png = tmp.join(format!("{stem}.png"));
    std::fs::copy(png, &tmp_png).map_err(|e| format!("{}: {e}", png.display()))?;
    let exe = std::env::var("FFXII_TEXCONV").unwrap_or_else(|_| DEFAULT_TEXCONV.into());
    let mut c = Command::new(&exe);
    c.args(["-nologo", "-y", "-m", "0", "-f", fmt, "-dx10", "-o"]).arg(&outdir);
    if o.cpu {
        c.arg("-nogpu");
    }
    if o.srgb {
        c.arg("-srgbi");
    }
    c.arg(&tmp_png);
    let out = c.output().map_err(|e| format!("{exe}: {e}"))?;
    std::fs::remove_dir_all(&tmp).ok();
    let dds = outdir.join(format!("{stem}.dds"));
    if !out.status.success() || !dds.exists() {
        return Err(format!("texconv failed for {}: {}{}", png.display(), String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(format!("{} ({kind}, {fmt}; replaces {hash:016X} {}x{} {})\n", dds.display(), meta.w, meta.h, meta.fmt))
}

pub fn run(args: &[String]) -> Result<String, String> {
    if args.is_empty() || args[0] == "--help" {
        return Ok(format!("{HELP}\n"));
    }
    let (mut modroot, mut kind, mut masters, mut orig, mut init) = (None::<String>, None::<String>, None::<String>, None::<String>, None::<String>);
    let mut o = Opts { srgb: false, cpu: false, bc7_normal: false };
    let mut jobs_n = 3usize;
    let mut pos = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--mod" => { modroot = v; i += 1 }
            "--kind" => { kind = v; i += 1 }
            "--masters" => { masters = v; i += 1 }
            "--orig" => { orig = v; i += 1 }
            "--init-mod" => { init = v; i += 1 }
            "--srgb" => o.srgb = true,
            "--cpu" => o.cpu = true,
            "--jobs" => { jobs_n = v.and_then(|s| s.parse().ok()).ok_or("--jobs needs a number")?; i += 1 }
            "--bc7-normal" => o.bc7_normal = true,
            a => pos.push(a.to_string()),
        }
        i += 1;
    }
    let modroot = PathBuf::from(modroot.ok_or("texpack: --mod <mod dir> is required")?);
    let mut out = String::new();
    if let Some(id) = init {
        let ini = modroot.join("mod.ini");
        if !ini.exists() {
            std::fs::create_dir_all(&modroot).map_err(|e| e.to_string())?;
            std::fs::write(&ini, format!("id = {id}\nname = {id}\nversion = 0.1\npriority = 10\nenabled = 1\n")).map_err(|e| e.to_string())?;
            out.push_str(&format!("wrote {}\n", ini.display()));
        }
    }
    if let Some(m) = masters {
        let orig = PathBuf::from(orig.ok_or("texpack: --orig <original root> is required with --masters")?);
        let (mut done, mut skipped, mut unchanged, mut missing) = (0, 0, 0, Vec::new());
        let mut todo: Vec<(PathBuf, PathBuf, &str)> = Vec::new();
        let mut chars: Vec<_> = std::fs::read_dir(&m).map_err(|e| format!("{m}: {e}"))?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        chars.sort();
        for cdir in chars {
            let chr = cdir.file_name().unwrap().to_string_lossy().into_owned();
            let mut bases: Vec<_> = std::fs::read_dir(&cdir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            bases.sort();
            for bdir in bases {
                let base = bdir.file_name().unwrap().to_string_lossy().into_owned();
                for (png, suffix, k) in [("legacy_color.png", "", "color"), ("normal.png", "_n", "normal"), ("spec.png", "_spec", "spec")] {
                    let src = bdir.join(png);
                    if !src.exists() {
                        continue;
                    }
                    let want = format!("{base}{suffix}.dds.phyre");
                    let Some(ph) = find_phyre(&orig, &chr, &want) else {
                        missing.push(format!("{chr}/{want}"));
                        continue;
                    };
                    let (hash, _, _) = phyre_hash(&std::fs::read(&ph).map_err(|e| e.to_string())?)?;
                    let dds = modroot.join("textures").join(format!("{hash:016X}_{base}{suffix}.dds"));
                    let fresh = match (std::fs::metadata(&dds).and_then(|m| m.modified()), std::fs::metadata(&src).and_then(|m| m.modified())) {
                        (Ok(d), Ok(s)) => d > s,
                        _ => false,
                    };
                    if fresh {
                        skipped += 1;
                        continue;
                    }
                    if k == "color" {
                        let t = std::fs::read(&ph).map_err(|e| e.to_string())?;
                        if let Ok((w, h, px)) = crate::phyre::read_png(&src) {
                            if let Ok((_, true)) = crate::phyre::pack_bytes(&t, w, h, &px) {
                                unchanged += 1;
                                continue;
                            }
                        }
                    }
                    todo.push((src, ph, k));
                }
            }
        }
        let queue = std::sync::Mutex::new(todo.into_iter());
        let errs = std::sync::Mutex::new(Vec::<String>::new());
        let cnt = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..jobs_n.max(1) {
                s.spawn(|| loop {
                    let Some((src, ph, k)) = queue.lock().unwrap().next() else { break };
                    match pack_one(&src, &ph, &modroot, Some(k), &o) {
                        Ok(_) => { cnt.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
                        Err(e) => errs.lock().unwrap().push(e),
                    }
                });
            }
        });
        done += cnt.load(std::sync::atomic::Ordering::Relaxed);
        for e in errs.lock().unwrap().iter() {
            out.push_str(&format!("ERROR {e}\n"));
        }
        out.push_str(&format!("{done} textures packed, {skipped} up to date, {unchanged} unchanged from the original (not packed), {} without an original\n", missing.len()));
        for m in missing.iter().take(8) {
            out.push_str(&format!("  no original for {m}\n"));
        }
        return Ok(out);
    }
    let [png, phyre] = &pos[..] else { return Err("texpack: <master.png> <original.dds.phyre> --mod <dir>".into()) };
    out.push_str(&pack_one(Path::new(png), Path::new(phyre), &modroot, kind.as_deref(), &o)?);
    Ok(out)
}
