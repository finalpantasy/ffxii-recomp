//! `texmap`: engine texture hash of every `.dds.phyre`, computed offline.
//!
//! The recomp's texture loader (SwARc texture_override.cpp) names a texture by
//! XXH64{ XXH64(mip 0 rows packed), DXGI format, (width << 32) | height }, each value a
//! little-endian u64. A phyre file's mip 0 is already packed, so the hash needs only the file.
//! The game uses B8G8R8A8_UNORM (87) for ARGB8 and BC5_UNORM (83) for BC5; both are checked
//! against a FFXII_TEX_DUMP index when one is given.

use crate::phyre;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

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

/// Engine hash from mip 0 bytes (rows packed), DXGI format and size.
pub fn engine_hash(mip0: &[u8], dxgi: u32, w: usize, h: usize) -> u64 {
    let parts = [xxh64(mip0), dxgi as u64, ((w as u64) << 32) | h as u64];
    let mut b = Vec::with_capacity(24);
    for p in parts {
        b.extend_from_slice(&p.to_le_bytes());
    }
    xxh64(&b)
}

pub fn dxgi_for(fmt: &str) -> Option<u32> {
    match fmt {
        "ARGB8" => Some(87),
        "BC5" => Some(83),
        _ => None,
    }
}

/// Hash of a phyre file's texture as the engine will see it.
pub fn phyre_hash(data: &[u8]) -> Result<(u64, phyre::Meta, u32), String> {
    let m = phyre::parse(data)?;
    let dx = dxgi_for(&m.fmt).ok_or(format!("unsupported format {}", m.fmt))?;
    let n = match m.fmt.as_str() {
        "ARGB8" => m.w * m.h * 4,
        _ => m.w.div_ceil(4) * m.h.div_ceil(4) * 16,
    };
    let px = data.get(m.off..m.off + n).ok_or("file shorter than mip 0")?;
    Ok((engine_hash(px, dx, m.w, m.h), m, dx))
}

fn walk(dir: &Path, v: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut es: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        es.sort();
        for p in es {
            if p.is_dir() {
                walk(&p, v);
            } else if p.to_string_lossy().ends_with(".dds.phyre") {
                v.push(p);
            }
        }
    }
}

pub const HELP: &str = "texmap <root> [--dump DIR] [--out texmap.tsv]
  Hashes every .dds.phyre under <root> the way the engine does (XXH64, B8G8R8A8 for ARGB8, BC5_UNORM for BC5)
  and writes texmap.tsv: path (relative to root), hash, dxgi format, width, height, mips, in_dump (yes/no/-).
  --dump DIR (repeatable) is a FFXII_TEX_DUMP folder; its index.tsv tells which hashes the game really created.
  texmap hash <file>   prints one file's hash
  texmap xxh64-test    checks the XXH64 implementation against reference vectors";

pub fn run(args: &[String]) -> Result<String, String> {
    if args.first().map(String::as_str) == Some("xxh64-test") {
        let ok = xxh64(b"") == 0xEF46DB3751D8E999 && xxh64(b"a") == 0xD24EC4F1A98C6E5B && xxh64(b"abc") == 0x44BC2CF5AD770999;
        return if ok { Ok("xxh64 reference vectors ok\n".into()) } else { Err("xxh64 mismatch".into()) };
    }
    if args.first().map(String::as_str) == Some("hash") {
        let f = args.get(1).ok_or("texmap hash <file>")?;
        let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let (h, m, dx) = phyre_hash(&d)?;
        return Ok(format!("{h:016X} dxgi {dx} {}x{} mips {}\n", m.w, m.h, m.mips));
    }
    let (mut root, mut dump, mut out) = (None::<String>, Vec::<String>::new(), "texmap.tsv".to_string());
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dump" => { dump.push(args.get(i + 1).cloned().ok_or("--dump needs a value")?); i += 1 }
            "--out" => { out = args.get(i + 1).cloned().ok_or("--out needs a value")?; i += 1 }
            a => root = Some(a.to_string()),
        }
        i += 1;
    }
    let Some(root) = root else { return Ok(format!("{HELP}\n")) };
    let dumped: Option<HashSet<String>> = if dump.is_empty() {
        None
    } else {
        let mut set = HashSet::new();
        for d in &dump {
            let t = std::fs::read_to_string(Path::new(d).join("index.tsv")).map_err(|e| format!("{d}/index.tsv: {e}"))?;
            set.extend(t.lines().filter_map(|l| l.split('\t').next()).map(|s| s.to_uppercase()));
        }
        Some(set)
    };
    let mut files = Vec::new();
    walk(Path::new(&root), &mut files);
    let mut tsv = String::from("path\thash\tdxgi\twidth\theight\tmips\tin_dump\n");
    let (mut hit, mut miss, mut bad) = (0, 0, 0);
    let mut missed = Vec::new();
    for f in &files {
        let d = std::fs::read(f).map_err(|e| e.to_string())?;
        let rel = f.strip_prefix(&root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        match phyre_hash(&d) {
            Ok((h, m, dx)) => {
                let hs = format!("{h:016X}");
                let st = match &dumped {
                    Some(set) if set.contains(&hs) => { hit += 1; "yes" }
                    Some(_) => { miss += 1; missed.push(rel.clone()); "no" }
                    None => "-",
                };
                tsv.push_str(&format!("{rel}\t{hs}\t{dx}\t{}\t{}\t{}\t{st}\n", m.w, m.h, m.mips));
            }
            Err(e) => {
                bad += 1;
                tsv.push_str(&format!("{rel}\t\t\t\t\t\terror: {e}\n"));
            }
        }
    }
    std::fs::write(&out, tsv).map_err(|e| format!("{out}: {e}"))?;
    let mut s = format!("{} textures hashed -> {out}\n", files.len());
    if dumped.is_some() {
        s.push_str(&format!("in the game's dump: {hit}; not in the dump: {miss} (not loaded in that run, or hashed differently); unreadable: {bad}\n"));
        for m in missed.iter().take(5) {
            s.push_str(&format!("  e.g. not dumped: {m}\n"));
        }
    }
    Ok(s)
}

pub const COVERAGE_HELP: &str = "texmap coverage <original root> --base <data dir> --dump <dir> [--runs MAP[:ENT]@STORY,...] [--secs 80] [--out texmap.tsv]
  Runs one scenario per MAP@STORY with FFXII_TEX_DUMP=<dir> (hidden, muted; needs the scenario environment), then writes
  texmap.tsv against the merged dump and prints coverage per character id (matched / total color+normal+spec files).
  The dump folder accumulates across runs and across invocations. Default runs: Golmore 1BF:2@1700, 3F0@3000, 2AE@4000,
  29C@5500, 2C8@1900, 251@2050, 0C8@3070, 221@4100, 20A@5150. Use --runs '' --dump DIR to only re-score an existing dump.";

pub fn run_p(port: u16, args: &[String]) -> Result<String, String> {
    if args.first().map(String::as_str) != Some("coverage") {
        return run(args);
    }
    let rest = &args[1..];
    let (mut root, mut base, mut dump, mut out, mut runs, mut secs) = (None::<String>, None::<String>, None::<String>, "texmap.tsv".to_string(), None::<String>, "80".to_string());
    let mut i = 0;
    while i < rest.len() {
        let v = rest.get(i + 1).cloned();
        match rest[i].as_str() {
            "--base" => { base = v; i += 1 }
            "--dump" => { dump = v; i += 1 }
            "--out" => { out = v.ok_or("--out needs a value")?; i += 1 }
            "--runs" => { runs = v; i += 1 }
            "--secs" => { secs = v.ok_or("--secs needs a value")?; i += 1 }
            "--help" => return Ok(format!("{COVERAGE_HELP}\n")),
            a => root = Some(a.to_string()),
        }
        i += 1;
    }
    let (Some(root), Some(dump)) = (root, dump) else { return Ok(format!("{COVERAGE_HELP}\n")) };
    std::fs::create_dir_all(&dump).map_err(|e| e.to_string())?;
    let dump = std::fs::canonicalize(&dump).map_err(|e| e.to_string())?.to_string_lossy().trim_start_matches("\\\\?\\").replace('\\', "/");
    let runs = runs.unwrap_or_else(|| "1BF:2@1700,3F0@3000,2AE@4000,29C@5500,2C8@1900,251@2050,0C8@3070,221@4100,20A@5150".into());
    let mut s = String::new();
    for r in runs.split(',').filter(|r| !r.is_empty()) {
        let Some((map, story)) = r.split_once('@') else { return Err(format!("bad run '{r}', want MAP[:ENT]@STORY")) };
        let base = base.clone().ok_or("texmap coverage: --base <data dir> is required to run scenarios")?;
        let name = format!("cov-{}-{story}", map.replace(':', "e"));
        let a: Vec<String> = [name.as_str(), "--base", &base, "--map", map, "--story", story, "--shots", "1", "--gap", "1", "--secs", &secs, "--env", &format!("FFXII_TEX_DUMP={dump}")]
            .iter().map(|x| x.to_string()).collect();
        match crate::scenario::run(port, &a) {
            Ok(o) => s.push_str(&format!("run {r}: ok ({})\n", o.lines().last().unwrap_or(""))),
            Err(e) => s.push_str(&format!("run {r}: FAILED {e}\n")),
        }
    }
    s.push_str(&run(&[root.clone(), "--dump".into(), dump, "--out".into(), out.clone()])?);
    let t = std::fs::read_to_string(&out).map_err(|e| e.to_string())?;
    let mut per: std::collections::BTreeMap<String, (u32, u32)> = Default::default();
    for l in t.lines().skip(1) {
        let c: Vec<&str> = l.split('\t').collect();
        let Some(chr) = c[0].split('/').find(|p| p.len() == 5 && p.starts_with('c') && p[1..].chars().all(|x| x.is_ascii_digit())) else { continue };
        let e = per.entry(chr.to_string()).or_default();
        e.1 += 1;
        if c.get(6) == Some(&"yes") {
            e.0 += 1;
        }
    }
    s.push_str("coverage per character (matched/total):\n");
    for (c, (m, n)) in &per {
        s.push_str(&format!("  {c}: {m}/{n}{}\n", if *m == 0 { "  <- never loaded" } else { "" }));
    }
    Ok(s)
}
