//! Hook point catalog: `hookpoints build` writes analysis/maps/hookpoints.tsv, and
//! `hooks search|info|list|add` read it (add edits lifter.manifest). No game bytes
//! go into the catalog: only addresses, names the project gave them and short notes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const TEXT_LO: u32 = 0x120000;
const TEXT_HI: u32 = 0x900000;

#[derive(Default, Clone)]
pub struct Row {
    pub va: u32,
    pub kinds: BTreeSet<String>,
    pub names: Vec<String>,
    pub function: Option<u32>,
    pub notes: Vec<String>,
    pub sources: BTreeSet<String>,
    pub probe: bool,
    pub xmm_clean: Option<bool>,
    pub calls: u64,
}

fn parse_va(s: &str) -> Option<u32> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    if t.is_empty() || t.len() > 8 {
        return None;
    }
    u32::from_str_radix(t, 16).ok()
}

fn find_root() -> Result<PathBuf, String> {
    if let Ok(r) = std::env::var("FFXII_REPO_ROOT") {
        return Ok(PathBuf::from(r));
    }
    let mut starts: Vec<PathBuf> = vec![];
    if let Ok(c) = std::env::current_dir() {
        starts.push(c);
    }
    if let Ok(e) = std::env::current_exe() {
        starts.push(e);
    }
    for s in starts {
        let mut p: Option<&Path> = Some(&s);
        while let Some(d) = p {
            if d.join("analysis/maps/lifter.manifest").exists() {
                return Ok(d.to_path_buf());
            }
            p = d.parent();
        }
    }
    Err("repo root not found (run inside the repository or set FFXII_REPO_ROOT)".into())
}

fn gen_dir(root: &Path) -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = vec![];
    if let Ok(d) = std::env::var("FFXII_GENERATED_DIR") {
        c.push(PathBuf::from(d));
    }
    c.push(root.join("generated/full"));
    c.push(PathBuf::from("F:/AI/Recomps/final-fantasy-xii/generated/full"));
    c.into_iter().find(|p| p.join("table.cpp").exists())
}

struct Func {
    entry: u32,
    max: u32,
    name: String,
}

fn read_functions(root: &Path) -> Vec<Func> {
    let txt = std::fs::read_to_string(root.join("analysis/maps/functions.tsv")).unwrap_or_default();
    let mut v = vec![];
    for l in txt.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 8 {
            continue;
        }
        if let (Some(e), Some(mx)) = (parse_va(f[0]), parse_va(f[2])) {
            v.push(Func { entry: e, max: mx, name: f[7].to_string() });
        }
    }
    v.sort_by_key(|f| f.entry);
    v
}

fn containing(funcs: &[Func], va: u32) -> Option<&Func> {
    let i = funcs.partition_point(|f| f.entry <= va);
    (0..i).rev().take(4).map(|k| &funcs[k]).find(|f| va >= f.entry && va <= f.max)
}

fn row<'a>(rows: &'a mut BTreeMap<u32, Row>, va: u32) -> &'a mut Row {
    rows.entry(va).or_insert_with(|| Row { va, ..Default::default() })
}

fn add_name(r: &mut Row, n: &str) {
    if !n.is_empty() && !r.names.iter().any(|x| x == n) {
        r.names.push(n.to_string());
    }
}

fn add_note(r: &mut Row, n: &str) {
    let n = n.trim();
    if !n.is_empty() && r.notes.len() < 3 && !r.notes.iter().any(|x| x == n) {
        r.notes.push(n.to_string());
    }
}

/// A short window of the line around `0xVA` (the address and the words next to it).
fn phrase(line: &str, at: usize, len: usize) -> String {
    let mut lo = at.saturating_sub(36);
    while !line.is_char_boundary(lo) {
        lo -= 1;
    }
    let mut hi = (at + len + 64).min(line.len());
    while !line.is_char_boundary(hi) {
        hi -= 1;
    }
    let w: String = line[lo..hi].chars().filter(|c| !matches!(c, '`' | '*' | '|' | '\t')).collect();
    let w = w.trim_matches(|c: char| !c.is_alphanumeric());
    // Start at a word boundary, but not inside the first few words before the address.
    let w = if lo > 0 { w.split_once(' ').map(|x| x.1).unwrap_or(w) } else { w };
    w.trim().to_string()
}

fn scan_labels(root: &Path, rows: &mut BTreeMap<u32, Row>, funcs: &[Func], in_text: &dyn Fn(u32) -> bool) {
    let mut files: Vec<(PathBuf, String)> = vec![];
    for (dir, exts, tag) in [("analysis", &["md"][..], "doc"), ("src", &["cpp", "h"][..], "src")] {
        let mut stack = vec![root.join(dir)];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if p.file_name().map(|n| n != "maps").unwrap_or(true) {
                        stack.push(p);
                    }
                } else if p.extension().and_then(|x| x.to_str()).map(|x| exts.contains(&x)).unwrap_or(false) {
                    let name = p.file_name().unwrap().to_string_lossy().to_string();
                    files.push((p, format!("{tag}:{name}")));
                }
            }
        }
    }
    files.sort();
    for (p, tag) in files {
        let Ok(txt) = std::fs::read_to_string(&p) else { continue };
        for line in txt.lines() {
            let hooks_here = line.contains("SetEntryHook") || line.contains("Hook<") || line.contains("hook(") || line.contains("replace ");
            let b = line.as_bytes();
            let mut i = 0;
            while i + 3 < b.len() {
                if b[i] == b'0' && (b[i + 1] == b'x' || b[i + 1] == b'X') {
                    let mut j = i + 2;
                    while j < b.len() && b[j].is_ascii_hexdigit() {
                        j += 1;
                    }
                    let digits = j - (i + 2);
                    if (5..=8).contains(&digits) {
                        if let Some(va) = parse_va(&line[i + 2..j]) {
                            if in_text(va) {
                                let r = row(rows, va);
                                r.sources.insert(tag.clone());
                                if tag.starts_with("src:") && hooks_here {
                                    r.sources.insert(format!("{tag}(hook)"));
                                }
                                if tag.starts_with("doc:") {
                                    let ph = phrase(line, i, j - i);
                                    if ph.chars().filter(|c| c.is_alphabetic()).count() >= 6 {
                                        add_note(r, &ph);
                                    }
                                }
                                if r.function.is_none() {
                                    r.function = containing(funcs, va).map(|f| f.entry);
                                }
                                r.kinds.insert("known".into());
                            }
                        }
                    }
                    i = j;
                } else {
                    i += 1;
                }
            }
        }
    }
}

pub fn build(root: &Path) -> Result<(String, Vec<Row>), String> {
    let funcs = read_functions(root);
    let mut rows: BTreeMap<u32, Row> = BTreeMap::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    // Entries: every lifted function (the generated table), else functions.tsv.
    let mut entries: BTreeSet<u32> = funcs.iter().map(|f| f.entry).collect();
    let mut from_table = 0;
    // XMM-clean flags: the lifter writes `kXmmClean[i]` for row i of `kLiftedFunctions` in table.cpp.
    let mut table_order: Vec<u32> = Vec::new();
    let mut table_clean: Option<BTreeSet<u32>> = None;
    if let Some(g) = gen_dir(root) {
        if let Ok(t) = std::fs::read_to_string(g.join("table.cpp")) {
            let flags = xmm_clean_flags(&t);
            // kLiftedFunctions rows are the entries; kLiftedBodies (replace bodies) follows and is not.
            let mut in_fns = false;
            for l in t.lines() {
                if l.contains("kLiftedFunctions[] = {") {
                    in_fns = true;
                } else if in_fns && l.starts_with("};") {
                    in_fns = false;
                }
                if !in_fns {
                    continue;
                }
                if let Some(rest) = l.trim().strip_prefix("{0x") {
                    if let Some(v) = rest.get(..8).and_then(parse_va) {
                        if entries.insert(v) {
                            from_table += 1;
                        }
                        row(&mut rows, v).sources.insert("table".into());
                        table_order.push(v);
                    }
                }
            }
            if !flags.is_empty() && flags.len() == table_order.len() {
                table_clean = Some(table_order.iter().zip(&flags).filter(|(_, &c)| c).map(|(&v, _)| v).collect());
            } else if !flags.is_empty() {
                eprintln!("hookpoints: kXmmClean has {} flags but the table has {} rows; xmm_clean left unknown", flags.len(), table_order.len());
            }
        }
    }
    let _ = from_table;
    for f in &funcs {
        let r = row(&mut rows, f.entry);
        r.sources.insert("functions".into());
        if !f.name.eq_ignore_ascii_case(&format!("FUN_{:08X}", f.entry)) {
            add_name(r, &f.name);
        }
    }
    for &e in &entries {
        let r = row(&mut rows, e);
        r.kinds.insert("entry".into());
        r.function = Some(e);
    }
    // Manifest lines.
    let man = std::fs::read_to_string(root.join("analysis/maps/lifter.manifest")).map_err(|e| format!("lifter.manifest: {e}"))?;
    for l in man.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() < 2 || w[0].starts_with('#') {
            continue;
        }
        let Some(va) = parse_va(w[1]) else { continue };
        let name = w.get(2).copied().unwrap_or("");
        match w[0] {
            "hook" | "probe" => {
                let r = row(&mut rows, va);
                r.kinds.insert("probe".into());
                r.probe = true;
                r.sources.insert("manifest".into());
                add_name(r, name);
                if r.function.is_none() {
                    r.function = containing(&funcs, va).map(|f| f.entry);
                }
            }
            "replace" | "crt" => {
                let r = row(&mut rows, va);
                r.kinds.insert(w[0].into());
                r.sources.insert("manifest".into());
                add_name(r, name);
                if r.function.is_none() {
                    r.function = containing(&funcs, va).map(|f| f.entry);
                }
            }
            "entry" => {
                let r = row(&mut rows, va);
                r.kinds.insert("entry".into());
                r.sources.insert("manifest".into());
                add_name(r, name);
                r.function = Some(va);
            }
            _ => {}
        }
    }
    // Dispatch census.
    if let Ok(t) = std::fs::read_to_string(root.join("analysis/maps/dispatch-targets-load2.tsv")) {
        for l in t.lines().skip(1) {
            let f: Vec<&str> = l.split('\t').collect();
            if let (Some(va), Some(c)) = (f.first().and_then(|x| parse_va(x)), f.get(1).and_then(|x| x.parse::<u64>().ok())) {
                let r = row(&mut rows, va);
                r.kinds.insert("dispatch".into());
                r.calls = c;
                r.sources.insert("dispatch".into());
                if r.function.is_none() {
                    r.function = containing(&funcs, va).map(|f| f.entry);
                }
            }
        }
    }
    // XMM-clean list: an optional override file (one VA per line), else the lifter's own table.
    let override_clean: Option<BTreeSet<u32>> = std::fs::read_to_string(root.join("analysis/maps/xmm-clean.tsv"))
        .ok()
        .map(|t| t.lines().filter_map(|l| parse_va(l.split('\t').next().unwrap_or(""))).collect());
    if let Some(clean) = override_clean.or(table_clean) {
        for &e in &entries {
            row(&mut rows, e).xmm_clean = Some(clean.contains(&e));
        }
    }
    // Globals from guest_globals.h.
    if let Ok(t) = std::fs::read_to_string(root.join("src/guest_globals.h")) {
        for l in t.lines() {
            let l = l.trim();
            if let Some(p) = l.find("Global<") {
                let after = &l[p + 7..];
                let (Some(gt), Some(br)) = (after.find('>'), after.find('{')) else { continue };
                let ty = after[..gt].trim();
                let name = after[gt + 1..br].trim();
                let hex = after[br + 1..].split(|c| c == '}' || c == ',').next().unwrap_or("");
                if let Some(va) = parse_va(hex) {
                    let r = row(&mut rows, va);
                    r.kinds.insert("global".into());
                    r.sources.insert("guest_globals".into());
                    add_name(r, name);
                    add_note(r, &format!("global {ty}"));
                }
            }
        }
    }
    let in_text = |va: u32| (TEXT_LO..TEXT_HI).contains(&va);
    scan_labels(root, &mut rows, &funcs, &in_text);
    // Task handlers: a label that calls a function a task handler.
    for r in rows.values_mut() {
        if r.notes.iter().any(|n| n.to_lowercase().contains("task") && n.to_lowercase().contains("handler")) {
            r.kinds.insert("task".into());
        }
    }
    // Known-only rows that were never a point of anything else keep kind `known`.
    // Rows whose only kind came from a bare mention but have nothing to say are dropped.
    let rows: Vec<Row> = rows
        .into_values()
        .filter(|r| {
            if r.kinds.is_empty() {
                return false;
            }
            if r.kinds.len() == 1 && r.kinds.contains("known") && r.notes.is_empty() && r.names.is_empty() && !r.sources.iter().any(|s| s.ends_with("(hook)")) {
                return false;
            }
            true
        })
        .collect();
    for r in &rows {
        for k in &r.kinds {
            *counts.entry(k.clone()).or_default() += 1;
        }
    }
    let mut out = String::from("va\tkind\tname\tfunction\tprobe\txmm_clean\tcalls\tnotes\tsources\n");
    for r in &rows {
        let flag = |b: Option<bool>| match b {
            Some(true) => "yes",
            Some(false) => "no",
            None => "",
        };
        out.push_str(&format!(
            "{:08X}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            r.va,
            r.kinds.iter().cloned().collect::<Vec<_>>().join(","),
            r.names.join("|"),
            r.function.map(|f| format!("{f:08X}")).unwrap_or_default(),
            if r.probe { "yes" } else { "" },
            flag(r.xmm_clean),
            if r.calls > 0 { r.calls.to_string() } else { String::new() },
            r.notes.join(" | "),
            r.sources.iter().filter(|s| !s.ends_with("(hook)")).cloned().collect::<Vec<_>>().join(","),
        ));
    }
    let path = root.join("analysis/maps/hookpoints.tsv");
    std::fs::write(&path, &out).map_err(|e| e.to_string())?;
    let mut s = format!("wrote {} ({} rows, {} bytes)\n", path.display(), rows.len(), out.len());
    for (k, n) in &counts {
        s.push_str(&format!("  {k}: {n}\n"));
    }
    Ok((s, rows))
}

pub fn load(root: &Path) -> Result<Vec<Row>, String> {
    let t = std::fs::read_to_string(root.join("analysis/maps/hookpoints.tsv")).map_err(|e| format!("hookpoints.tsv: {e} (run `ffxii-dev hookpoints build`)"))?;
    let mut v = vec![];
    for l in t.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 9 {
            continue;
        }
        let Some(va) = parse_va(f[0]) else { continue };
        v.push(Row {
            va,
            kinds: f[1].split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
            names: f[2].split('|').filter(|s| !s.is_empty()).map(String::from).collect(),
            function: parse_va(f[3]),
            probe: f[4] == "yes",
            xmm_clean: match f[5] {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            },
            calls: f[6].parse().unwrap_or(0),
            notes: f[7].split(" | ").filter(|s| !s.is_empty()).map(String::from).collect(),
            sources: f[8].split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
        });
    }
    Ok(v)
}

fn line(r: &Row) -> String {
    let mut s = format!("{:08X}  {:<14} {}", r.va, r.kinds.iter().cloned().collect::<Vec<_>>().join(","), r.names.join("|"));
    if let Some(f) = r.function {
        if f != r.va {
            s.push_str(&format!("  [in {f:08X}]"));
        }
    }
    if r.probe {
        s.push_str("  [probe]");
    }
    if r.calls > 0 {
        s.push_str(&format!("  calls={}", r.calls));
    }
    if !r.notes.is_empty() {
        s.push_str(&format!("  -- {}", r.notes.join(" | ")));
    }
    s
}

fn limit(lines: Vec<String>, total: usize, cap: usize) -> String {
    let mut s = lines.into_iter().take(cap).collect::<Vec<_>>().join("\n");
    if total > cap {
        s.push_str(&format!("\n... {} more ({} total); narrow the search or raise --limit", total - cap, total));
    }
    s
}

/// Does `va` start an instruction in the generated code? Looks for the `{ // <VA> ` site comment.
fn instruction_start(gen: &Path, va: u32) -> Result<bool, String> {
    let pat = format!("{{ // {va:08X} ").into_bytes();
    let mut files: Vec<PathBuf> = std::fs::read_dir(gen).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("gen_")).unwrap_or(false)).collect();
    files.sort();
    let found = std::sync::atomic::AtomicBool::new(false);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..8 {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if i >= files.len() || found.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                let Ok(d) = std::fs::read(&files[i]) else { continue };
                let first = pat[0];
                let mut at = 0;
                while let Some(p) = d[at..].iter().position(|&b| b == first) {
                    let s = at + p;
                    if d[s..].starts_with(&pat) {
                        found.store(true, std::sync::atomic::Ordering::SeqCst);
                        return;
                    }
                    at = s + 1;
                }
            });
        }
    });
    Ok(found.load(std::sync::atomic::Ordering::SeqCst))
}

/// The `kXmmClean[]` initializer of a generated table.cpp as booleans (empty when absent).
fn xmm_clean_flags(table: &str) -> Vec<bool> {
    let Some(i) = table.find("const bool kXmmClean[] = {") else { return Vec::new() };
    let body = &table[i + "const bool kXmmClean[] = {".len()..];
    let body = &body[..body.find("};").unwrap_or(body.len())];
    body.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty()).map(|t| t != "0").collect()
}

pub struct AddResult {
    pub text: String,
    pub ok: bool,
}

/// Finds a bash that understands MSYS paths. A bare `bash` on Windows is often WSL's launcher,
/// which cannot run tools/relift.sh (it needs cygpath), so Git for Windows comes first.
fn find_bash() -> String {
    if let Ok(b) = std::env::var("FFXII_BASH") {
        return b;
    }
    for p in ["C:/Program Files/Git/bin/bash.exe", "A:/msys64/usr/bin/bash.exe", "C:/msys64/usr/bin/bash.exe"] {
        if Path::new(p).exists() {
            return p.to_string();
        }
    }
    "bash".to_string()
}

/// How `add` follows the manifest edit: nothing, a real relift, or a relift into a scratch copy.
#[derive(Clone, Copy, PartialEq)]
pub enum Relift {
    No,
    Real,
    Dry,
}

pub fn add(root: &Path, va: u32, name: &str, why: Option<&str>, dry: bool, relift: Relift) -> Result<AddResult, String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("the name must be letters, digits and underscores".into());
    }
    let funcs = read_functions(root);
    let Some(f) = containing(&funcs, va) else {
        return Err(format!("{va:08X} is not inside a function of functions.tsv"));
    };
    if f.entry == va {
        return Err(format!("{va:08X} is a function entry; entry hooks already cover it (SetEntryHook / native module hook), no probe needed"));
    }
    let man_path = root.join("analysis/maps/lifter.manifest");
    let man = std::fs::read_to_string(&man_path).map_err(|e| e.to_string())?;
    for l in man.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() >= 2 && matches!(w[0], "hook" | "probe") && parse_va(w[1]) == Some(va) {
            return Err(format!("{va:08X} already has a probe: {}", l.trim()));
        }
        if w.len() >= 3 && matches!(w[0], "hook" | "probe") && w[2] == name {
            return Err(format!("the name {name} is already used by {}", w[1]));
        }
    }
    let Some(g) = gen_dir(root) else {
        return Err("generated code not found (set FFXII_GENERATED_DIR to the lifted gen_*.cpp folder); cannot check the instruction start".into());
    };
    if !instruction_start(&g, va)? {
        return Err(format!("{va:08X} is not an instruction start (no site comment in the generated code); inside function {:08X}", f.entry));
    }
    let crlf = man.contains("\r\n");
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut add = String::new();
    if !man.ends_with('\n') {
        add.push_str(nl);
    }
    if let Some(w) = why {
        add.push_str(&format!("# {}{nl}", w.replace('\n', " ")));
    }
    add.push_str(&format!("hook {va:08X} {name}{nl}"));
    let mut text = format!("{va:08X} is an instruction start in function {:08X} ({}); no probe there yet.\n", f.entry, f.name);
    if dry {
        text.push_str(&format!("dry run: would append to analysis/maps/lifter.manifest:\n{}", add.replace('\r', "")));
    } else {
        std::fs::write(&man_path, format!("{man}{add}")).map_err(|e| e.to_string())?;
        text.push_str(&format!("appended to analysis/maps/lifter.manifest: hook {va:08X} {name}\n"));
        text.push_str("run `bash tools/relift.sh` (about a minute) to lift again; `ffxii-dev hookpoints build` refreshes the catalog\n");
        let mut ok = true;
        if relift != Relift::No {
            let mut c = std::process::Command::new(find_bash());
            c.arg("tools/relift.sh").current_dir(root);
            if relift == Relift::Dry {
                c.arg("--dry-run");
            }
            let o = c.output().map_err(|e| format!("could not start tools/relift.sh: {e}"))?;
            text.push_str(&String::from_utf8_lossy(&o.stdout));
            text.push_str(&String::from_utf8_lossy(&o.stderr));
            ok = o.status.success();
            text.push_str(&format!("relift {}\n", if ok { "finished" } else { "FAILED" }));
        }
        return Ok(AddResult { text, ok });
    }
    Ok(AddResult { text, ok: true })
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn opt(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn positional(args: &[String]) -> Vec<&String> {
    let mut out = vec![];
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
        } else if matches!(a.as_str(), "--why" | "--kind" | "--limit") {
            skip = true;
        } else if !a.starts_with("--") {
            out.push(a);
        }
    }
    out
}

pub fn run_build(args: &[String]) -> Result<String, String> {
    let _ = args;
    let root = find_root()?;
    build(&root).map(|x| x.0)
}

pub fn search(text: &str, limit_n: usize) -> Result<String, String> {
    let root = find_root()?;
    let rows = load(&root)?;
    let q = text.to_lowercase();
    let q = q.trim_start_matches("0x").to_string();
    // Best first: a hit in the name or the address, then the earliest hit in a note.
    let mut scored: Vec<(usize, &Row)> = rows
        .iter()
        .filter_map(|r| {
            let head = format!("{:08x} {}", r.va, r.names.join(" ")).to_lowercase();
            if head.contains(&q) {
                return Some((0, r));
            }
            r.notes.iter().filter_map(|n| n.to_lowercase().find(&q)).min().map(|p| (1 + p, r))
        })
        .collect();
    scored.sort_by_key(|(s, r)| (*s, !r.kinds.contains("entry"), r.va));
    let hits: Vec<&Row> = scored.into_iter().map(|x| x.1).collect();
    if hits.is_empty() {
        return Ok(format!("no hook point matches '{text}'"));
    }
    Ok(limit(hits.iter().map(|r| line(r)).collect(), hits.len(), limit_n))
}

pub fn list(kind: &str, limit_n: usize) -> Result<String, String> {
    let root = find_root()?;
    let rows = load(&root)?;
    let hits: Vec<&Row> = rows.iter().filter(|r| r.kinds.contains(kind)).collect();
    if hits.is_empty() {
        let mut all: BTreeMap<&str, usize> = BTreeMap::new();
        for r in &rows {
            for k in &r.kinds {
                *all.entry(k.as_str()).or_default() += 1;
            }
        }
        return Ok(format!("no rows of kind '{kind}'; kinds: {}", all.iter().map(|(k, n)| format!("{k} ({n})")).collect::<Vec<_>>().join(", ")));
    }
    Ok(limit(hits.iter().map(|r| line(r)).collect(), hits.len(), limit_n))
}

pub fn info(va_text: &str) -> Result<String, String> {
    let root = find_root()?;
    let va = parse_va(va_text).ok_or("bad address")?;
    let rows = load(&root)?;
    let funcs = read_functions(&root);
    let mut s = String::new();
    match rows.iter().find(|r| r.va == va) {
        Some(r) => s.push_str(&format!("{}\n  sources: {}\n  xmm_clean: {}\n", line(r), r.sources.iter().cloned().collect::<Vec<_>>().join(","), r.xmm_clean.map(|b| if b { "yes" } else { "no" }).unwrap_or("unknown"))),
        None => s.push_str(&format!("{va:08X}: no catalog row (not an entry, probe, replace, dispatch target or named point)\n")),
    }
    match containing(&funcs, va) {
        Some(f) => {
            s.push_str(&format!("function {:08X}..{:08X} ({} bytes) {}\n", f.entry, f.max, f.max - f.entry + 1, f.name));
            let others: Vec<String> = rows.iter().filter(|r| r.va != va && r.va > f.entry && r.va <= f.max).map(line).collect();
            if !others.is_empty() {
                s.push_str("other points in it:\n");
                for o in others.iter().take(40) {
                    s.push_str(&format!("  {o}\n"));
                }
            }
        }
        None => s.push_str("not inside a function of functions.tsv\n"),
    }
    let near: Vec<String> = rows.iter().filter(|r| r.probe && r.va != va && r.va.abs_diff(va) <= 0x100).map(line).collect();
    if !near.is_empty() {
        s.push_str("probes within 0x100:\n");
        for o in near {
            s.push_str(&format!("  {o}\n"));
        }
    }
    Ok(s)
}

pub fn add_args(va: &str, name: &str, why: Option<&str>, dry: bool) -> Result<String, String> {
    let root = find_root()?;
    let va = parse_va(va).ok_or("bad address")?;
    add(&root, va, name, why, dry, Relift::No).map(|r| r.text)
}

/// Installed hooks from a running game: lines `VA order via owner how`. With `catalog`, each row gets
/// the name the catalog has for its address.
pub fn live(port: u16, va: Option<&str>, catalog: bool) -> Result<String, String> {
    let mut c = crate::Client::connect(port)?;
    let reply = c.req(&match va { Some(v) => format!("hooks {}", v.trim_start_matches("0x")), None => "hooks".to_string() }, None)?;
    if reply.trim() == "no hooks" {
        return Ok(reply);
    }
    let names: BTreeMap<u32, String> = if catalog {
        let root = find_root()?;
        load(&root)?.into_iter().map(|r| (r.va, r.names.first().cloned().unwrap_or_default())).collect()
    } else {
        BTreeMap::new()
    };
    let mut out = String::from("VA        order  via     owner            how");
    out.push_str(if catalog { "       name\n" } else { "\n" });
    let mut n = 0;
    for l in reply.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        if w.len() < 5 {
            continue;
        }
        n += 1;
        out.push_str(&format!("{:<9} {:<6} {:<7} {:<16} {:<9}", w[0], w[1], w[2], w[3], w[4]));
        if catalog {
            out.push_str(&format!(" {}", parse_va(w[0]).and_then(|v| names.get(&v)).cloned().unwrap_or_default()));
        }
        out.push('\n');
    }
    out.push_str(&format!("{n} installed hooks\n"));
    Ok(out)
}

pub fn info_live(port: u16, va_text: &str) -> Result<String, String> {
    let mut s = info(va_text)?;
    if let Ok(l) = live(port, Some(va_text), false) {
        s.push_str("live installs:\n");
        s.push_str(&l);
    }
    Ok(s)
}

pub fn run_hooks(port: u16, args: &[String]) -> Result<String, String> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    let rest = if args.is_empty() { &args[..] } else { &args[1..] };
    let pos = positional(rest);
    let lim: usize = opt(rest, "--limit").and_then(|x| x.parse().ok()).unwrap_or(60);
    match sub {
        "search" if !pos.is_empty() => search(&pos.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" "), lim),
        "info" if !pos.is_empty() => info_live(port, pos[0]),
        "live" => live(port, pos.first().map(|s| s.as_str()), flag(rest, "--catalog")),
        "list" => list(&opt(rest, "--kind").unwrap_or_default(), lim),
        "add" if pos.len() >= 2 => {
            let root = find_root()?;
            let va = parse_va(pos[0]).ok_or("bad address")?;
            let rl = if flag(rest, "--relift-dry") { Relift::Dry } else if flag(rest, "--relift") { Relift::Real } else { Relift::No };
            add(&root, va, pos[1], opt(rest, "--why").as_deref(), flag(rest, "--dry-run"), rl).and_then(|r| if r.ok { Ok(r.text) } else { Err(r.text) })
        }
        _ => Err("usage: hooks search <text> | info <VA> | list --kind K | live [VA] [--catalog] | add <VA> <name> [--why text] [--dry-run] [--relift | --relift-dry]".into()),
    }
}
