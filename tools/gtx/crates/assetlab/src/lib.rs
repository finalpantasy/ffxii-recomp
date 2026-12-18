//! `gtx assetlab`: round-trip checker for game assets.
//!
//! For every file matching a glob (from a VBF archive or a plain folder) it extracts the file,
//! converts it to an open format through the converter registered for its type, converts it back
//! with the original as template, and compares the bytes. Each file lands in one category:
//! `identical`, `differs` (with a reason) or `no_converter`. The coverage table groups the result
//! by file type so the gaps are visible. `replace-test` puts the converted-back file into a test
//! mod folder the recomp can load.
//!
//! Converters come from an adapter file (`--game FILE.json`, key `assetlab`): a builtin
//! (`phyre-tex`, `ff12-text`, `plain-text`) or external commands with `{in}`, `{out}`,
//! `{template}` placeholders, so Spira (glTF/KTX2) and GAW (FF9 workbench) plug in their own.
mod phyre_tex;
mod textconv;
mod cubemap;
#[allow(dead_code)]
mod textfmt;
mod vbf;

use gtx_core::{flag, opt, FINDINGS, PASS, USAGE};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

pub const HELP: &str = "usage: gtx assetlab coverage (--vbf ARCHIVE | --dir FOLDER) --glob PATTERN [--max N] [--out DIR] [--game ADAPTER.json] [--keep] [--threads N]\n       gtx assetlab replace-test (--vbf ARCHIVE | --dir FOLDER) --path ARCHIVE_PATH --mods-out DIR [--id NAME] [--edit invert] [--recomp EXE [--game-dir DIR]] [--game ADAPTER.json]\n  glob: * matches any run, {a,b} alternatives, case-insensitive; example 'chara/**/*.dds.phyre' -> '*.dds.phyre'\n  exit 0 all converted files identical, 1 differs or converter failures, 2 bad usage";

/// One converter: how a file type goes to an open format and back.
#[derive(Clone, Debug)]
pub enum Kind {
    Builtin(String),
    /// `to`/`from` are argv templates; `{in}`, `{out}`, `{template}` (the original) are replaced.
    External { to: Vec<String>, to_ext: String, from: Vec<String> },
}

#[derive(Clone, Debug)]
pub struct Conv {
    pub ext: String,
    pub name: String,
    pub kind: Kind,
}

/// Converters of the adapter; with no adapter only the builtin converters are used.
pub fn load_converters(game: &Value) -> Result<Vec<Conv>, String> {
    let list = game["assetlab"]["converters"].as_array();
    let mut v = Vec::new();
    match list {
        None => {
            for (ext, b) in [(".dds.phyre", "phyre-tex"), (".ebp", "ff12-text"), (".bin", "ff12-text"), (".txt", "plain-text"), (".json", "plain-text")] {
                v.push(Conv { ext: ext.into(), name: b.into(), kind: Kind::Builtin(b.into()) });
            }
        }
        Some(a) => {
            for c in a {
                let ext = c["ext"].as_str().ok_or("converter without ext")?.to_lowercase();
                let name = c["name"].as_str().unwrap_or(&ext).to_string();
                let kind = if let Some(b) = c["builtin"].as_str() {
                    if !["phyre-tex", "ff12-text", "plain-text"].contains(&b) {
                        return Err(format!("unknown builtin converter {b}"));
                    }
                    Kind::Builtin(b.into())
                } else {
                    let argv = |k: &str| -> Result<Vec<String>, String> {
                        c[k].as_array()
                            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>())
                            .filter(|a| !a.is_empty())
                            .ok_or(format!("converter {name}: `{k}` must be a non-empty argv list"))
                    };
                    Kind::External { to: argv("to")?, to_ext: c["to_ext"].as_str().unwrap_or(".bin").into(), from: argv("from")? }
                };
                v.push(Conv { ext, name, kind });
            }
        }
    }
    Ok(v)
}

fn find_conv<'a>(convs: &'a [Conv], path: &str) -> Option<&'a Conv> {
    let p = path.to_lowercase();
    convs.iter().filter(|c| p.ends_with(&c.ext)).max_by_key(|c| c.ext.len())
}

/// File type key: everything after the first dot of the file name (`c1001.dds.phyre` -> `dds.phyre`).
pub fn type_of(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.split_once('.') {
        Some((_, e)) if !e.is_empty() => e.to_lowercase(),
        _ => "(none)".into(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Identical,
    Differs(String),
    NoConverter,
    /// A converter exists but this variant of the type is outside what it handles (reported with the reason).
    Unsupported(String),
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub path: String,
    pub ty: String,
    pub size: u64,
    pub status: Status,
    pub converter: String,
    /// Builtin texture check beyond the template path: the mip chain regenerated from mip 0 equals the original.
    pub regen: Option<bool>,
    /// Text converters: strings written as readable text, out of all strings.
    pub decoded: Option<(u64, u64)>,
}

fn subst(argv: &[String], inp: &Path, out: &Path, tpl: &Path) -> Vec<String> {
    argv.iter()
        .map(|a| a.replace("{in}", &inp.to_string_lossy()).replace("{out}", &out.to_string_lossy()).replace("{template}", &tpl.to_string_lossy()))
        .collect()
}

/// Runs an argv with a time limit; stdout and stderr go to files, so there is no pipe to fill up.
/// Only the child started here is ever killed.
fn run_cmd(argv: &[String], work: &Path, secs: u64) -> Result<(), String> {
    let log = work.join("cmd.log");
    let f = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let f2 = f.try_clone().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .stdout(f)
        .stderr(f2)
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", argv[0]))?;
    let t0 = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None if t0.elapsed() > Duration::from_secs(secs) => {
                child.kill().ok();
                child.wait().ok();
                return Err(format!("timed out after {secs} s"));
            }
            None => std::thread::sleep(Duration::from_millis(15)),
        }
    };
    if status.success() {
        return Ok(());
    }
    let t = std::fs::read_to_string(&log).unwrap_or_default();
    let line = t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    Err(format!("exit {}: {}", status.code().unwrap_or(-1), line.chars().take(160).collect::<String>()))
}

pub fn first_diff(a: &[u8], b: &[u8]) -> String {
    if a.len() != b.len() {
        let n = a.iter().zip(b).position(|(x, y)| x != y);
        return match n {
            Some(i) => format!("size {} -> {}, first byte diff at {i:#x}", a.len(), b.len()),
            None => format!("size {} -> {} (one is a prefix of the other)", a.len(), b.len()),
        };
    }
    let i = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(0);
    let n = a.iter().zip(b).filter(|(x, y)| x != y).count();
    format!("same size {}, {n} bytes differ, first at {i:#x}", a.len())
}

/// Result of one conversion: the converted-back bytes plus the builtin's extra check.
pub struct Back {
    pub bytes: Vec<u8>,
    pub regen: Option<bool>,
    pub decoded: Option<(u64, u64)>,
}

/// Original bytes -> open format -> back. `edit` is a builtin-only visible change for replace-test.
pub fn round_trip(conv: &Conv, orig: &[u8], work: &Path, edit: Option<&str>, secs: u64) -> Result<Back, String> {
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    match &conv.kind {
        Kind::Builtin(b) if b == "ff12-text" || b == "plain-text" => {
            if edit.is_some() {
                return Err("--edit works only with the builtin texture converter".into());
            }
            if b == "plain-text" {
                return Ok(Back { bytes: textconv::plain_round_trip(orig, work)?, regen: None, decoded: None });
            }
            let t = textconv::round_trip(orig, work)?;
            Ok(Back { bytes: t.bytes, regen: None, decoded: Some(t.decoded) })
        }
        Kind::Builtin(_) if cubemap::is_cube(orig) => {
            if edit.is_some() {
                return Err("--edit works only on 2D textures".into());
            }
            let c = cubemap::parse(orig).map_err(|e| format!("unsupported: {e}"))?;
            let dds = work.join("open.dds");
            std::fs::write(&dds, cubemap::to_dds(&c, orig)).map_err(|e| format!("to-open: {e}"))?;
            let read = std::fs::read(&dds).map_err(|e| format!("from-open: {e}"))?;
            let bytes = cubemap::from_dds(&c, orig, &read).map_err(|e| format!("from-open: {e}"))?;
            Ok(Back { bytes, regen: None, decoded: None })
        }
        Kind::Builtin(_) => {
            let m = phyre_tex::parse(orig).map_err(|e| format!("unsupported: {e}"))?;
            let mut rgba = phyre_tex::decode0(&m, orig).map_err(|e| format!("unsupported: {e}"))?;
            let regen = (m.fmt == "ARGB8").then(|| phyre_tex::encode_chain(&m, &rgba).map(|c| orig[m.off..] == c[..]).unwrap_or(false));
            if edit == Some("invert") {
                for px in rgba.chunks_mut(4) {
                    px[0] = 255 - px[0];
                    px[1] = 255 - px[1];
                    px[2] = 255 - px[2];
                }
            }
            let png = work.join("open.png");
            phyre_tex::write_png(&png, m.w, m.h, &rgba, m.fmt != "BC5").map_err(|e| format!("to-open: {e}"))?;
            let (w, h, back) = phyre_tex::read_png(&png).map_err(|e| format!("from-open: {e}"))?;
            let (bytes, _) = phyre_tex::pack_bytes(orig, w, h, &back).map_err(|e| format!("from-open: {e}"))?;
            Ok(Back { bytes, regen, decoded: None })
        }
        Kind::External { to, to_ext, from } => {
            if edit.is_some() {
                return Err("--edit works only with the builtin texture converter".into());
            }
            let tpl = work.join("original.bin");
            std::fs::write(&tpl, orig).map_err(|e| e.to_string())?;
            let open = work.join(format!("open{to_ext}"));
            let back = work.join("back.bin");
            run_cmd(&subst(to, &tpl, &open, &tpl), work, secs).map_err(|e| format!("to-open: {e}"))?;
            if !open.exists() {
                return Err("to-open: converter wrote no output".into());
            }
            run_cmd(&subst(from, &open, &back, &tpl), work, secs).map_err(|e| format!("from-open: {e}"))?;
            let bytes = std::fs::read(&back).map_err(|_| "from-open: converter wrote no output".to_string())?;
            Ok(Back { bytes, regen: None, decoded: None })
        }
    }
}

pub enum Source {
    Vbf(vbf::Vbf),
    Dir(PathBuf),
}

impl Source {
    pub fn open(args: &[String]) -> Result<Source, String> {
        match (opt(args, "--vbf"), opt(args, "--dir")) {
            (Some(p), None) => Ok(Source::Vbf(vbf::Vbf::open(&p)?)),
            (None, Some(d)) => Ok(Source::Dir(PathBuf::from(d))),
            _ => Err("give exactly one of --vbf ARCHIVE or --dir FOLDER".into()),
        }
    }
    pub fn names(&self) -> Vec<String> {
        match self {
            Source::Vbf(v) => v.names(),
            Source::Dir(d) => {
                let mut out = Vec::new();
                walk(d, d, &mut out);
                out.sort();
                out
            }
        }
    }
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        match self {
            Source::Vbf(v) => v.read(path),
            Source::Dir(d) => std::fs::read(d.join(path)).map_err(|e| format!("{path}: {e}")),
        }
    }
}

fn walk(root: &Path, d: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(root, &p, out);
        } else if let Ok(r) = p.strip_prefix(root) {
            out.push(r.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Matching names, thinned to `max` entries spread evenly over the sorted list.
pub fn select(names: &[String], pat: &str, max: Option<usize>) -> Vec<String> {
    let all: Vec<&String> = names.iter().filter(|n| vbf::glob_match(pat, n)).collect();
    match max {
        Some(m) if m > 0 && all.len() > m => (0..m).map(|i| all[i * all.len() / m].clone()).collect(),
        _ => all.into_iter().cloned().collect(),
    }
}

fn check_one(convs: &[Conv], path: &str, orig: &[u8], work: &Path, keep: bool) -> Outcome {
    let ty = type_of(path);
    let size = orig.len() as u64;
    let Some(c) = find_conv(convs, path) else {
        return Outcome { path: path.into(), ty, size, status: Status::NoConverter, converter: String::new(), regen: None, decoded: None };
    };
    let res = round_trip(c, orig, work, None, 120);
    let decoded = res.as_ref().ok().and_then(|b| b.decoded);
    let (status, regen) = match res {
        Err(e) => match e.strip_prefix("unsupported: ") {
            Some(r) => (Status::Unsupported(r.to_string()), None),
            None => (Status::Differs(e), None),
        },
        Ok(b) if b.bytes == orig => (Status::Identical, b.regen),
        Ok(b) => {
            if keep {
                let _ = std::fs::write(work.join("back.out"), &b.bytes);
            }
            (Status::Differs(first_diff(orig, &b.bytes)), b.regen)
        }
    };
    if !keep && status == Status::Identical {
        let _ = std::fs::remove_dir_all(work);
    } else {
        let _ = std::fs::write(work.join("original.src"), orig);
    }
    Outcome { path: path.into(), ty, size, status, converter: c.name.clone(), regen, decoded }
}

/// Group differing reasons so the table stays short: text before the first digit or `:` run.
fn reason_key(r: &str) -> String {
    if r.starts_with("size ") {
        return "size changes".into();
    }
    if r.starts_with("same size") {
        return "same size, bytes differ".into();
    }
    {
        let head: String = r.split(':').take(2).collect::<Vec<_>>().join(":").chars().take(70).collect();
        // digit runs of 3 or more are sizes and offsets; shorter ones belong to names such as PTexture2D
        let mut out = String::new();
        let mut run = String::new();
        for c in head.chars().chain([' ']) {
            if c.is_ascii_digit() {
                run.push(c);
            } else {
                out.push_str(if run.len() >= 3 { "N" } else { &run });
                run.clear();
                out.push(c);
            }
        }
        out.trim_end().to_string()
    }
}

pub fn summarize(outs: &[Outcome]) -> Value {
    #[derive(Default)]
    struct T {
        files: u64,
        bytes: u64,
        identical: u64,
        differs: u64,
        none: u64,
        unsup: u64,
        conv: String,
        reasons: BTreeMap<String, u64>,
        regen_total: u64,
        regen_eq: u64,
        decoded: (u64, u64),
    }
    let mut by: BTreeMap<String, T> = BTreeMap::new();
    for o in outs {
        let t = by.entry(o.ty.clone()).or_default();
        t.files += 1;
        t.bytes += o.size;
        if !o.converter.is_empty() {
            t.conv = o.converter.clone();
        }
        match &o.status {
            Status::Identical => t.identical += 1,
            Status::Differs(r) => {
                t.differs += 1;
                *t.reasons.entry(reason_key(r)).or_default() += 1;
            }
            Status::NoConverter => t.none += 1,
            Status::Unsupported(r) => {
                t.unsup += 1;
                *t.reasons.entry(format!("unsupported: {}", reason_key(r))).or_default() += 1;
            }
        }
        if let Some(r) = o.regen {
            t.regen_total += 1;
            t.regen_eq += r as u64;
        }
        if let Some((a, b)) = o.decoded {
            t.decoded.0 += a;
            t.decoded.1 += b;
        }
    }
    let mut rows: Vec<Value> = by
        .iter()
        .map(|(k, t)| {
            let mut r = json!({"type": k, "files": t.files, "bytes": t.bytes, "converter": if t.conv.is_empty() { Value::Null } else { json!(t.conv) },
                "identical": t.identical, "differs": t.differs, "unsupported": t.unsup, "no_converter": t.none});
            if !t.reasons.is_empty() {
                r["differs_reasons"] = json!(t.reasons);
            }
            if t.decoded.1 > 0 {
                r["strings_decoded_as_text"] = json!(format!("{} of {}", t.decoded.0, t.decoded.1));
            }
            if t.regen_total > 0 {
                r["mip_chain_regenerates_exactly"] = json!(format!("{} of {}", t.regen_eq, t.regen_total));
            }
            r
        })
        .collect();
    rows.sort_by(|a, b| b["files"].as_u64().cmp(&a["files"].as_u64()));
    let n = |f: fn(&Status) -> bool| outs.iter().filter(|o| f(&o.status)).count();
    json!({
        "files": outs.len(),
        "identical": n(|s| *s == Status::Identical),
        "differs": n(|s| matches!(s, Status::Differs(_))),
        "unsupported": n(|s| matches!(s, Status::Unsupported(_))),
        "no_converter": n(|s| *s == Status::NoConverter),
        "by_type": rows,
    })
}

pub fn coverage_markdown(sum: &Value) -> String {
    let mut s = String::from("| type | files | MiB | converter | identical | differs | unsupported variant | no converter |\n|---|---:|---:|---|---:|---:|---:|---:|\n");
    for r in sum["by_type"].as_array().into_iter().flatten() {
        s.push_str(&format!(
            "| {} | {} | {:.1} | {} | {} | {} | {} | {} |\n",
            r["type"].as_str().unwrap_or(""),
            r["files"],
            r["bytes"].as_u64().unwrap_or(0) as f64 / 1048576.0,
            r["converter"].as_str().unwrap_or("none yet"),
            r["identical"],
            r["differs"],
            r["unsupported"],
            r["no_converter"]
        ));
    }
    s
}

fn default_out(tag: &str) -> PathBuf {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    PathBuf::from(format!("A:/AI/ffxii-win/lab-text/assetlab/{tag}-{t}"))
}

fn coverage(args: &[String], game: &Value) -> Result<i32, String> {
    let pat = opt(args, "--glob").ok_or("--glob PATTERN is required")?;
    let convs = load_converters(game)?;
    let mut src = Source::open(args)?;
    let max = opt(args, "--max").and_then(|s| s.parse().ok());
    let picked = select(&src.names(), &pat, max);
    if picked.is_empty() {
        return Err(format!("no file matches {pat}"));
    }
    let out = opt(args, "--out").map(PathBuf::from).unwrap_or_else(|| default_out("coverage"));
    let keep = flag(args, "--keep");
    let threads = opt(args, "--threads").and_then(|s| s.parse().ok()).unwrap_or(8usize).max(1);
    // Extract first (the archive handle is single-threaded), then convert in parallel.
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut unreadable: Vec<Outcome> = Vec::new();
    for p in &picked {
        match src.read(p) {
            Ok(b) => files.push((p.clone(), b)),
            Err(e) => unreadable.push(Outcome { path: p.clone(), ty: type_of(p), size: 0, status: Status::Differs(format!("extract: {e}")), converter: String::new(), regen: None, decoded: None }),
        }
    }
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some((p, b)) = files.get(i) else { break };
                let work = out.join("work").join(format!("{i:05}"));
                let o = check_one(&convs, p, b, &work, keep);
                results.lock().unwrap().push(o);
            });
        }
    });
    let mut outs = results.into_inner().unwrap();
    outs.extend(unreadable);
    outs.sort_by(|a, b| a.path.cmp(&b.path));
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let _ = std::fs::remove_dir(out.join("work"));
    let sum = summarize(&outs);
    let list: Vec<Value> = outs
        .iter()
        .map(|o| {
            let (st, why) = match &o.status {
                Status::Identical => ("identical", String::new()),
                Status::Differs(r) => ("differs", r.clone()),
                Status::NoConverter => ("no_converter", String::new()),
                Status::Unsupported(r) => ("unsupported", r.clone()),
            };
            json!({"path": o.path, "type": o.ty, "size": o.size, "status": st, "reason": why, "converter": o.converter})
        })
        .collect();
    let mut report = sum.clone();
    report["tool"] = json!("assetlab coverage");
    report["glob"] = json!(pat);
    report["out"] = json!(out.to_string_lossy());
    report["matched"] = json!(picked.len());
    report["entries"] = json!(list);
    std::fs::write(out.join("report.json"), serde_json::to_string_pretty(&report).unwrap()).map_err(|e| e.to_string())?;
    let md = coverage_markdown(&sum);
    std::fs::write(out.join("coverage.md"), &md).map_err(|e| e.to_string())?;
    eprintln!("{md}");
    let mut stdout = sum;
    stdout["tool"] = json!("assetlab coverage");
    stdout["glob"] = json!(pat);
    stdout["out"] = json!(out.to_string_lossy());
    let bad: Vec<&Value> = list.iter().filter(|e| e["status"] == "differs").take(25).collect();
    stdout["differs_examples"] = json!(bad);
    println!("{}", serde_json::to_string_pretty(&stdout).unwrap());
    Ok(if stdout["differs"].as_u64().unwrap_or(0) > 0 { FINDINGS } else { PASS })
}

fn replace_test(args: &[String], game: &Value) -> Result<i32, String> {
    let path = opt(args, "--path").ok_or("--path ARCHIVE_PATH is required")?;
    let mods = PathBuf::from(opt(args, "--mods-out").ok_or("--mods-out DIR is required")?);
    let id = opt(args, "--id").unwrap_or_else(|| "assetlab-test".into());
    let convs = load_converters(game)?;
    let mut src = Source::open(args)?;
    let orig = src.read(&path)?;
    let conv = find_conv(&convs, &path).ok_or_else(|| format!("no converter for {path}"))?;
    let edit = opt(args, "--edit");
    let work = mods.join(".work");
    let back = round_trip(conv, &orig, &work, edit.as_deref(), 120)?;
    let _ = std::fs::remove_dir_all(&work);
    let dest = mods.join(&id).join("files").join(path.trim_start_matches('/'));
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&dest, &back.bytes).map_err(|e| e.to_string())?;
    std::fs::write(
        mods.join(&id).join("mod.ini"),
        format!("# made with gtx assetlab replace-test\nid = {id}\nname = assetlab replace test\nversion = 1.0\npriority = 100\nenabled = true\n"),
    )
    .map_err(|e| e.to_string())?;
    let same = back.bytes == orig;
    let mut res = json!({
        "tool": "assetlab replace-test", "path": path, "converter": conv.name, "edit": edit,
        "mod": mods.join(&id).to_string_lossy(), "written": dest.to_string_lossy(),
        "bytes": back.bytes.len(), "identical_to_original": same,
        "how_to_load": format!("run the recomp with --mods-dir {} ; the game reads the file when it opens it again (area, battle or cutscene loads)", mods.to_string_lossy()),
    });
    let mut code = if same || edit.is_some() { PASS } else { FINDINGS };
    if !same && edit.is_none() {
        res["difference"] = json!(first_diff(&orig, &back.bytes));
    }
    if let Some(exe) = opt(args, "--recomp") {
        // `--mods-list` prints the resolved mod report and exits without starting the game.
        let gd = opt(args, "--game-dir").or_else(|| game["assetlab"]["game_dir"].as_str().map(String::from)).unwrap_or_default();
        let o = std::process::Command::new(&exe).args(["--game-dir", &gd, "--mods-list", "--mods-dir"]).arg(&mods).output().map_err(|e| format!("{exe}: {e}"))?;
        let text = String::from_utf8_lossy(&o.stdout).to_string();
        res["mods_list_exit"] = json!(o.status.code());
        res["mods_list_mentions_file"] = json!(text.to_lowercase().contains(&path.to_lowercase()) || text.contains(&id));
        res["mods_list_tail"] = json!(text.lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>());
        if o.status.code() != Some(0) {
            code = FINDINGS;
        }
    }
    println!("{}", serde_json::to_string_pretty(&res).unwrap());
    Ok(code)
}

pub fn run(args: &[String]) -> i32 {
    let game = match gtx_core::Game::load(args) {
        Ok(g) => g.raw,
        Err(e) => {
            eprintln!("{e}");
            return USAGE;
        }
    };
    let r = match args.first().map(String::as_str) {
        Some("coverage") => coverage(&args[1..], &game),
        Some("replace-test") => replace_test(&args[1..], &game),
        _ => {
            eprintln!("{HELP}");
            return USAGE;
        }
    };
    match r {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n{HELP}");
            USAGE
        }
    }
}
