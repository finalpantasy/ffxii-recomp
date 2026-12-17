//! gtx lifter-diff: diff two SwARc lift output folders (`gen_*.cpp`, `table.cpp`) by function.
//!
//! Every function body (`void f_XXXXXXXX(::recomp::Ctx& c) {` up to the closing `}` at column 0)
//! is hashed in one pass over the bytes, together with a few counters (sites, spills, XMM locals,
//! probes). Changed functions are grouped by cause from those counters. `table.cpp` is compared
//! for function rows, body rows, scalar counts and the `kXmmClean` flags.
//! Usage: `gtx lifter-diff OLD_DIR NEW_DIR [--examples N] [--max-list N]`.
use gtx_core::{flag, opt, positional, Report};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Counters taken from one function body; compared to name the cause of a change.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Feat {
    pub lines: u32,
    pub sites: u32,
    pub spill: u32,
    pub spill_nf: u32,
    pub reload: u32,
    pub reload_nf: u32,
    pub xmm_ctx: u32,
    pub xmm_decl: u32,
    pub xhk: u32,
    pub lz: u32,
    pub probe: u32,
}

impl Feat {
    fn to_json(self) -> Value {
        json!({"lines": self.lines, "sites": self.sites, "spill": self.spill, "spill_nf": self.spill_nf,
               "reload": self.reload, "reload_nf": self.reload_nf, "xmm_ctx": self.xmm_ctx,
               "xmm_decl": self.xmm_decl, "xhk": self.xhk, "lz": self.lz, "probe": self.probe})
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FnRec {
    pub hash: u64,
    pub site_hash: u64,
    pub feat: Feat,
    pub file: u32,
    pub start: u32,
    pub end: u32,
}

#[derive(Default, Debug)]
pub struct Table {
    pub present: bool,
    pub functions: Vec<(u32, String)>,
    pub bodies: Vec<(u32, String)>,
    pub clean: Vec<bool>,
    pub scalars: BTreeMap<String, String>,
}

pub struct Lift {
    pub files: Vec<PathBuf>,
    pub funcs: HashMap<String, FnRec>,
    pub duplicates: usize,
    pub bytes: u64,
    pub table: Table,
}

const FNV: u64 = 0xcbf29ce484222325;
const FNV_P: u64 = 0x100000001b3;

fn fnv(mut h: u64, b: &[u8]) -> u64 {
    for &x in b {
        h = (h ^ x as u64).wrapping_mul(FNV_P);
    }
    h
}

fn trim_start(l: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < l.len() && (l[i] == b' ' || l[i] == b'\t') {
        i += 1;
    }
    &l[i..]
}

fn count_features(l: &[u8], f: &mut Feat) {
    let n = l.len();
    let mut i = 0;
    while i < n {
        match l[i] {
            b'L' => {
                let r = &l[i..];
                if r.starts_with(b"LIFT_SPILL") {
                    if r[10..].starts_with(b"_NF") {
                        f.spill_nf += 1;
                    } else {
                        f.spill += 1;
                    }
                } else if r.starts_with(b"LIFT_RELOAD") {
                    if r[11..].starts_with(b"_NF") {
                        f.reload_nf += 1;
                    } else {
                        f.reload += 1;
                    }
                } else if r.starts_with(b"LZ") {
                    f.lz += 1;
                }
            }
            b'c' => {
                if l[i..].starts_with(b"c.xmm[") {
                    f.xmm_ctx += 1;
                }
            }
            b':' => {
                let r = &l[i..];
                if r.starts_with(b"::recomp::Probe(") {
                    f.probe += 1;
                } else if r.starts_with(b"::recomp::Xmm X") {
                    f.xmm_decl += 1;
                }
            }
            b'X' => {
                if l[i..].starts_with(b"XHK") {
                    f.xhk += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// Parse one gen file: every function definition with its hash and counters.
pub fn parse_gen(data: &[u8], file: u32) -> Vec<(String, FnRec)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    // current function
    let mut cur: Option<(String, u32, u64, u64, Feat)> = None;
    while pos < data.len() {
        let end = data[pos..].iter().position(|&b| b == b'\n').map(|p| pos + p).unwrap_or(data.len());
        let mut line = &data[pos..end];
        if line.last() == Some(&b'\r') {
            line = &line[..line.len() - 1];
        }
        let next = end + 1;
        match cur.as_mut() {
            None => {
                if line.starts_with(b"void ") && line.ends_with(b"(::recomp::Ctx& c) {") {
                    let name = &line[5..line.len() - b"(::recomp::Ctx& c) {".len()];
                    if let Ok(nm) = std::str::from_utf8(name) {
                        cur = Some((nm.to_string(), pos as u32, FNV, FNV, Feat::default()));
                    }
                }
            }
            Some((_, _, h, hs, f)) => {
                if line == b"}" {
                    let (name, start, h, hs, f) = cur.take().unwrap();
                    out.push((name, FnRec { hash: h, site_hash: hs, feat: f, file, start, end: next.min(data.len()) as u32 }));
                } else {
                    f.lines += 1;
                    let t = trim_start(line);
                    if t.starts_with(b"{ // ") {
                        f.sites += 1;
                        *hs = fnv(*hs, t);
                        *hs = fnv(*hs, b"\n");
                        *h = fnv(*h, line);
                    } else if t.starts_with(b"LIFT_ENTRY_HOOK(") {
                        // the index shifts when functions are added; it is not a body change
                        *h = fnv(*h, b"LIFT_ENTRY_HOOK");
                    } else {
                        count_features(t, f);
                        *h = fnv(*h, line);
                    }
                    *h = fnv(*h, b"\n");
                }
            }
        }
        pos = next;
    }
    out
}

fn hex_u32(s: &[u8]) -> Option<u32> {
    let mut v: u32 = 0;
    if s.is_empty() {
        return None;
    }
    for &c in s {
        let d = (c as char).to_digit(16)?;
        v = v.checked_mul(16)?.checked_add(d)?;
    }
    Some(v)
}

/// Row `{0x00121000u, &gen::f_00121000},` -> (va, name).
fn table_row(t: &str) -> Option<(u32, String)> {
    let r = t.strip_prefix("{0x")?;
    let u = r.find("u,")?;
    let va = hex_u32(r[..u].as_bytes())?;
    let rest = r[u + 2..].trim_start().strip_prefix("&gen::")?;
    let e = rest.find('}')?;
    Some((va, rest[..e].trim_end_matches(',').trim().to_string()))
}

pub fn parse_table(text: &str) -> Table {
    let mut t = Table { present: true, ..Default::default() };
    #[derive(PartialEq)]
    enum S {
        None,
        Fn,
        Body,
        Clean,
    }
    let mut s = S::None;
    for line in text.lines() {
        let tl = line.trim();
        if tl.contains("kLiftedFunctions[]") {
            s = S::Fn;
            continue;
        }
        if tl.contains("kLiftedBodies[]") {
            s = S::Body;
            continue;
        }
        if tl.contains("kXmmClean[]") {
            s = S::Clean;
            continue;
        }
        if tl.starts_with("};") {
            s = S::None;
            continue;
        }
        match s {
            S::Fn => {
                if let Some(r) = table_row(tl) {
                    t.functions.push(r);
                }
            }
            S::Body => {
                if let Some(r) = table_row(tl) {
                    t.bodies.push(r);
                }
            }
            S::Clean => {
                for tok in tl.split(',') {
                    match tok.trim() {
                        "1" => t.clean.push(true),
                        "0" => t.clean.push(false),
                        _ => {}
                    }
                }
            }
            S::None => {
                for key in ["kLiftedFunctionCount", "kLiftedBodyCount", "kLiftedEntryHooks"] {
                    if let Some(p) = tl.find(&format!("{key} = ")) {
                        let v = tl[p + key.len() + 3..].trim_end_matches(';').trim();
                        t.scalars.insert(key.to_string(), v.to_string());
                    }
                }
                if let Some(p) = tl.find("g_entry_hooks[") {
                    if let Some(e) = tl[p..].find(']') {
                        t.scalars.insert("g_entry_hooks".into(), tl[p + 14..p + e].to_string());
                    }
                }
                if let Some(p) = tl.find("RegisterXmmClean(kXmmClean, ") {
                    if let Some(e) = tl[p..].find(')') {
                        t.scalars.insert("kXmmClean_registered".into(), tl[p + 28..p + e].to_string());
                    }
                }
            }
        }
    }
    t
}

pub fn scan_dir(dir: &Path) -> Result<Lift, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            n.starts_with("gen_") && n.ends_with(".cpp")
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("{}: no gen_*.cpp files", dir.display()));
    }
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(String, FnRec)>> = Mutex::new(Vec::new());
    let bytes = std::sync::atomic::AtomicU64::new(0);
    let err: Mutex<Option<String>> = Mutex::new(None);
    let nthreads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(files.len());
    std::thread::scope(|sc| {
        for _ in 0..nthreads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= files.len() {
                    break;
                }
                match std::fs::read(&files[i]) {
                    Ok(d) => {
                        bytes.fetch_add(d.len() as u64, Ordering::Relaxed);
                        let v = parse_gen(&d, i as u32);
                        results.lock().unwrap().extend(v);
                    }
                    Err(e) => *err.lock().unwrap() = Some(format!("{}: {e}", files[i].display())),
                }
            });
        }
    });
    if let Some(e) = err.into_inner().unwrap() {
        return Err(e);
    }
    let mut funcs = HashMap::new();
    let mut duplicates = 0;
    for (n, r) in results.into_inner().unwrap() {
        if funcs.insert(n, r).is_some() {
            duplicates += 1;
        }
    }
    let tp = dir.join("table.cpp");
    let table = match std::fs::read(&tp) {
        Ok(d) => parse_table(&String::from_utf8_lossy(&d)),
        Err(_) => Table::default(),
    };
    Ok(Lift { files, funcs, duplicates, bytes: bytes.load(Ordering::Relaxed), table })
}

/// Causes of a body change, from the counters. A function can have several.
pub fn causes(a: &FnRec, b: &FnRec) -> Vec<&'static str> {
    let (x, y) = (&a.feat, &b.feat);
    let mut c = Vec::new();
    if y.sites > x.sites {
        c.push("sites_added");
    } else if y.sites < x.sites {
        c.push("sites_removed");
    } else if a.site_hash != b.site_hash {
        c.push("site_text");
    }
    if (x.spill, x.spill_nf, x.reload, x.reload_nf) != (y.spill, y.spill_nf, y.reload, y.reload_nf) {
        c.push("flag_pack");
    }
    if (x.xmm_ctx, x.xmm_decl, x.xhk, x.lz) != (y.xmm_ctx, y.xmm_decl, y.xhk, y.lz) {
        c.push("xmm_locals");
    }
    if x.probe != y.probe {
        c.push("probe");
    }
    if c.is_empty() {
        c.push("other");
    }
    c
}

fn body<'a>(cache: &'a mut HashMap<PathBuf, Vec<u8>>, l: &Lift, r: &FnRec) -> Vec<String> {
    let p = &l.files[r.file as usize];
    let d = cache.entry(p.clone()).or_insert_with(|| std::fs::read(p).unwrap_or_default());
    let s = &d[(r.start as usize).min(d.len())..(r.end as usize).min(d.len())];
    String::from_utf8_lossy(s).lines().map(|x| x.to_string()).collect()
}

/// Text that marks the lines relevant to a cause, so an example shows the change that named it.
fn cause_needle(cause: &str) -> Option<&'static [&'static str]> {
    match cause {
        "probe" => Some(&["Probe("]),
        "xmm_locals" => Some(&["xmm[", "XHK", "Xmm X"]),
        "flag_pack" => Some(&["LIFT_SPILL", "LIFT_RELOAD"]),
        "sites_added" | "sites_removed" | "site_text" => Some(&["{ // "]),
        _ => None,
    }
}

fn first_diff(oc: &mut HashMap<PathBuf, Vec<u8>>, nc: &mut HashMap<PathBuf, Vec<u8>>, o: &Lift, n: &Lift, a: &FnRec, b: &FnRec, cause: &str) -> Value {
    let (mut x, mut y) = (body(oc, o, a), body(nc, n, b));
    if let Some(nd) = cause_needle(cause) {
        // probe lines sit inside spill lines: for "probe" compare only those; others filter likewise
        let keep = |v: &mut Vec<String>| v.retain(|l| nd.iter().any(|k| l.contains(k)));
        let (mut fx, mut fy) = (x.clone(), y.clone());
        keep(&mut fx);
        keep(&mut fy);
        if fx != fy {
            x = fx;
            y = fy;
        }
    }
    let norm = |s: &String| if s.trim_start().starts_with("LIFT_ENTRY_HOOK(") { "LIFT_ENTRY_HOOK".to_string() } else { s.clone() };
    let cut = |s: &str| -> String { s.trim().chars().take(200).collect() };
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).map(norm), y.get(i).map(norm));
        if p != q {
            return json!({"line": i + 1, "old": cut(&x.get(i).cloned().unwrap_or_default()), "new": cut(&y.get(i).cloned().unwrap_or_default())});
        }
    }
    Value::Null
}

fn cap(v: &[String], max: usize) -> Value {
    if max == 0 || v.len() <= max {
        json!(v)
    } else {
        json!({"count": v.len(), "first": &v[..max]})
    }
}

pub struct Diff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
    pub unchanged: usize,
}

pub fn diff_funcs(o: &Lift, n: &Lift) -> Diff {
    let mut d = Diff { added: vec![], removed: vec![], changed: vec![], unchanged: 0 };
    for (k, a) in &o.funcs {
        match n.funcs.get(k) {
            None => d.removed.push(k.clone()),
            Some(b) => {
                if a.hash == b.hash {
                    d.unchanged += 1;
                } else {
                    d.changed.push(k.clone());
                }
            }
        }
    }
    for k in n.funcs.keys() {
        if !o.funcs.contains_key(k) {
            d.added.push(k.clone());
        }
    }
    d.added.sort();
    d.removed.sort();
    d.changed.sort();
    d
}

fn va_hex(v: u32) -> String {
    format!("{v:08X}")
}

/// Table comparison as JSON plus whether anything differs.
pub fn diff_table(o: &Table, n: &Table, max: usize) -> (Value, bool) {
    if !o.present || !n.present {
        return (json!({"compared": false, "old_present": o.present, "new_present": n.present}), false);
    }
    let om: HashMap<u32, &String> = o.functions.iter().map(|(v, s)| (*v, s)).collect();
    let nm: HashMap<u32, &String> = n.functions.iter().map(|(v, s)| (*v, s)).collect();
    let mut rows_added: Vec<String> = nm.keys().filter(|v| !om.contains_key(v)).map(|v| va_hex(*v)).collect();
    let mut rows_removed: Vec<String> = om.keys().filter(|v| !nm.contains_key(v)).map(|v| va_hex(*v)).collect();
    let mut renamed: Vec<String> = om.iter().filter_map(|(v, s)| nm.get(v).filter(|t| *t != s).map(|t| format!("{}: {} -> {}", va_hex(*v), s, t))).collect();
    rows_added.sort();
    rows_removed.sort();
    renamed.sort();
    let obs: BTreeSet<&(u32, String)> = o.bodies.iter().collect();
    let nbs: BTreeSet<&(u32, String)> = n.bodies.iter().collect();
    let b_added: Vec<String> = nbs.difference(&obs).map(|(v, s)| format!("{} {}", va_hex(*v), s)).collect();
    let b_removed: Vec<String> = obs.difference(&nbs).map(|(v, s)| format!("{} {}", va_hex(*v), s)).collect();
    let mut scalars = serde_json::Map::new();
    let keys: BTreeSet<&String> = o.scalars.keys().chain(n.scalars.keys()).collect();
    for k in keys {
        if o.scalars.get(k) != n.scalars.get(k) {
            scalars.insert(k.clone(), json!({"old": o.scalars.get(k), "new": n.scalars.get(k)}));
        }
    }
    // kXmmClean is indexed by position in kLiftedFunctions
    let cl = |t: &Table| -> HashMap<u32, bool> { t.functions.iter().enumerate().filter_map(|(i, (v, _))| t.clean.get(i).map(|c| (*v, *c))).collect() };
    let (oc, nc) = (cl(o), cl(n));
    let mut became_clean = vec![];
    let mut became_unclean = vec![];
    for (v, a) in &oc {
        if let Some(b) = nc.get(v) {
            if a != b {
                if *b { became_clean.push(va_hex(*v)) } else { became_unclean.push(va_hex(*v)) }
            }
        }
    }
    became_clean.sort();
    became_unclean.sort();
    let count = |t: &Table| t.clean.iter().filter(|c| **c).count();
    let differs = !rows_added.is_empty() || !rows_removed.is_empty() || !renamed.is_empty() || !b_added.is_empty() || !b_removed.is_empty() || !scalars.is_empty() || !became_clean.is_empty() || !became_unclean.is_empty() || count(o) != count(n);
    let v = json!({
        "compared": true,
        "function_rows": {"old": o.functions.len(), "new": n.functions.len()},
        "rows_added": cap(&rows_added, max), "rows_removed": cap(&rows_removed, max), "renamed": cap(&renamed, max),
        "body_rows": {"old": o.bodies.len(), "new": n.bodies.len(), "added": cap(&b_added, max), "removed": cap(&b_removed, max)},
        "scalars_changed": scalars,
        "xmm_clean": {"old_clean": count(o), "new_clean": count(n), "old_len": o.clean.len(), "new_len": n.clean.len(),
                       "became_clean": cap(&became_clean, max), "became_unclean": cap(&became_unclean, max),
                       "became_clean_count": became_clean.len(), "became_unclean_count": became_unclean.len()},
    });
    (v, differs)
}

pub fn run(args: &[String]) -> i32 {
    let pos = positional(args, &["--examples", "--max-list", "--game"]);
    if pos.len() != 2 || flag(args, "--help") {
        return gtx_core::usage("lifter-diff", "OLD_DIR NEW_DIR [--examples N=3] [--max-list N=40 (0 = all)]; folders hold gen_*.cpp and table.cpp from a SwARc lift");
    }
    let examples: usize = opt(args, "--examples").and_then(|s| s.parse().ok()).unwrap_or(3);
    let max: usize = opt(args, "--max-list").and_then(|s| s.parse().ok()).unwrap_or(40);
    let t0 = std::time::Instant::now();
    let (o, n) = match (scan_dir(Path::new(&pos[0])), scan_dir(Path::new(&pos[1]))) {
        (Ok(o), Ok(n)) => (o, n),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("gtx lifter-diff: {e}");
            return gtx_core::USAGE;
        }
    };
    let scan_ms = t0.elapsed().as_millis();
    let d = diff_funcs(&o, &n);
    // group changed functions by cause
    let mut by_cause: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut by_set: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for k in &d.changed {
        let cs = causes(&o.funcs[k], &n.funcs[k]);
        for c in &cs {
            by_cause.entry(c).or_default().push(k.clone());
        }
        by_set.entry(cs.join("+")).or_default().push(k.clone());
    }
    let (mut oc, mut nc) = (HashMap::new(), HashMap::new());
    let mut cause_json = serde_json::Map::new();
    for (c, names) in &by_cause {
        let ex: Vec<Value> = names
            .iter()
            .take(examples)
            .map(|k| {
                let (a, b) = (&o.funcs[k], &n.funcs[k]);
                json!({"function": k, "old": a.feat.to_json(), "new": b.feat.to_json(), "first_diff": first_diff(&mut oc, &mut nc, &o, &n, a, b, c)})
            })
            .collect();
        cause_json.insert(c.to_string(), json!({"count": names.len(), "examples": ex}));
    }
    let set_json: BTreeMap<&String, usize> = by_set.iter().map(|(k, v)| (k, v.len())).collect();
    let (tj, tdiff) = diff_table(&o.table, &n.table, max);
    let (mut sa, mut sr) = (0i64, 0i64);
    for k in &d.changed {
        let (x, y) = (o.funcs[k].feat.sites as i64, n.funcs[k].feat.sites as i64);
        sa += (y - x).max(0);
        sr += (x - y).max(0);
    }
    let mut r = Report::new("lifter-diff");
    r.summary = json!({
        "old": pos[0], "new": pos[1],
        "files": {"old": o.files.len(), "new": n.files.len()},
        "bytes": {"old": o.bytes, "new": n.bytes},
        "functions": {"old": o.funcs.len(), "new": n.funcs.len(), "unchanged": d.unchanged, "changed": d.changed.len(),
                      "added": d.added.len(), "removed": d.removed.len()},
        "sites_delta_in_changed": {"added": sa, "removed": sr},
        "duplicate_definitions": {"old": o.duplicates, "new": n.duplicates},
        "scan_ms": scan_ms,
    });
    if !d.added.is_empty() {
        r.finding("functions_added", format!("{} function(s) added", d.added.len()), json!({"functions": cap(&d.added, max)}));
    }
    if !d.removed.is_empty() {
        r.finding("functions_removed", format!("{} function(s) removed", d.removed.len()), json!({"functions": cap(&d.removed, max)}));
    }
    if !d.changed.is_empty() {
        let list: Vec<String> = d.changed.clone();
        r.finding(
            "functions_changed",
            format!("{} function(s) changed", d.changed.len()),
            json!({"by_cause": Value::Object(cause_json), "by_cause_set": set_json, "functions": cap(&list, max)}),
        );
    }
    if tdiff {
        r.finding("table_changed", "table.cpp differs", tj);
    } else if o.table.present && n.table.present {
        r.summary["table"] = json!("identical");
    }
    r.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn func(name: &str, idx: u32, sites: u32, spill_nf: u32, xmm: u32, probe: bool, tweak: &str) -> String {
        let mut s = format!("// {name}\nvoid {name}(::recomp::Ctx& c) {{\n  LIFT_ENTRY_HOOK({idx});\n  LIFT_ENTER\n");
        for i in 0..sites {
            s += &format!("  {{ // {:08X} mov eax, {tweak}\n    rax = {i}u;\n  }}\n", 0x1000 + i);
        }
        for _ in 0..spill_nf {
            s += "  { // 00001000 call 0x0\n    LIFT_SPILL_NF; f_00000001(c); LIFT_RELOAD_NF;\n  }\n";
        }
        for _ in 0..xmm {
            s += "  ::recomp::Xmm X0 = c.xmm[0];\n";
        }
        if probe {
            s += "  ::recomp::Probe(c, 0x10u, \"p\");\n";
        }
        s + "}\n\n"
    }

    fn table(rows: &[(u32, &str)], clean: &[u8], count: u32) -> String {
        let mut s = String::from("namespace recomp {\nextern const LiftedFn kLiftedFunctions[] = {\n");
        for (v, n) in rows {
            s += &format!("  {{0x{v:08X}u, &gen::{n}}},\n");
        }
        s += &format!("}};\nextern const uint32_t kLiftedFunctionCount = {count};\nextern const bool kLiftedEntryHooks = true;\nconst bool kXmmClean[] = {{\n");
        s += &clean.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(",");
        s + ",\n};\n"
    }

    fn mk(tag: &str, files: &[(&str, String)], tbl: Option<String>) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gtx_ld_{}_{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        for (n, t) in files {
            fs::write(d.join(n), t).unwrap();
        }
        if let Some(t) = tbl {
            fs::write(d.join("table.cpp"), t).unwrap();
        }
        d
    }

    fn base() -> Vec<(&'static str, String)> {
        vec![
            ("gen_000.cpp", func("f_00001000", 0, 3, 0, 0, false, "1") + &func("f_00002000", 1, 2, 0, 0, false, "1")),
            ("gen_001.cpp", func("f_00003000", 2, 2, 0, 0, false, "1")),
        ]
    }

    #[test]
    fn parses_functions_and_features() {
        let d = mk("p", &[("gen_000.cpp", func("f_00001000", 7, 3, 2, 1, true, "1"))], None);
        let l = scan_dir(&d).unwrap();
        let f = l.funcs["f_00001000"].feat;
        assert_eq!((f.sites, f.spill_nf, f.reload_nf, f.xmm_decl, f.xmm_ctx, f.probe), (5, 2, 2, 1, 1, 1));
    }

    #[test]
    fn identical_and_hook_index_shift_are_not_changes() {
        let a = mk("a1", &base(), None);
        // same bodies, different entry-hook indexes and a function moved to another file
        let b = mk(
            "a2",
            &[
                ("gen_000.cpp", func("f_00001000", 5, 3, 0, 0, false, "1")),
                ("gen_001.cpp", func("f_00002000", 6, 2, 0, 0, false, "1") + &func("f_00003000", 7, 2, 0, 0, false, "1")),
            ],
            None,
        );
        let (o, n) = (scan_dir(&a).unwrap(), scan_dir(&b).unwrap());
        let d = diff_funcs(&o, &n);
        assert_eq!((d.added.len(), d.removed.len(), d.changed.len(), d.unchanged), (0, 0, 0, 3));
    }

    #[test]
    fn added_removed_and_causes() {
        let a = mk("b1", &base(), None);
        let b = mk(
            "b2",
            &[
                ("gen_000.cpp", func("f_00001000", 0, 4, 0, 0, false, "1") + &func("f_00002000", 1, 2, 2, 0, false, "1")),
                ("gen_001.cpp", func("f_00004000", 2, 1, 0, 0, false, "1")),
            ],
            None,
        );
        let (o, n) = (scan_dir(&a).unwrap(), scan_dir(&b).unwrap());
        let d = diff_funcs(&o, &n);
        assert_eq!(d.added, vec!["f_00004000"]);
        assert_eq!(d.removed, vec!["f_00003000"]);
        assert_eq!(d.changed, vec!["f_00001000", "f_00002000"]);
        assert_eq!(causes(&o.funcs["f_00001000"], &n.funcs["f_00001000"]), vec!["sites_added"]);
        // two flag spills add two sites too, so both causes show
        let c = causes(&o.funcs["f_00002000"], &n.funcs["f_00002000"]);
        assert!(c.contains(&"flag_pack") && c.contains(&"sites_added"));
    }

    #[test]
    fn xmm_probe_site_text_and_other() {
        let a = mk("c1", &[("gen_000.cpp", func("f_1", 0, 2, 0, 0, false, "1") + &func("f_2", 1, 2, 0, 0, false, "1") + &func("f_3", 2, 2, 0, 0, false, "1") + &func("f_4", 3, 2, 0, 0, false, "1"))], None);
        let mut f4 = func("f_4", 3, 2, 0, 0, false, "1");
        f4 = f4.replace("rax = 1u;", "rax = 9u;");
        let b = mk("c2", &[("gen_000.cpp", func("f_1", 0, 2, 0, 1, false, "1") + &func("f_2", 1, 2, 0, 0, true, "1") + &func("f_3", 2, 2, 0, 0, false, "2") + &f4)], None);
        let (o, n) = (scan_dir(&a).unwrap(), scan_dir(&b).unwrap());
        assert_eq!(causes(&o.funcs["f_1"], &n.funcs["f_1"]), vec!["xmm_locals"]);
        assert_eq!(causes(&o.funcs["f_2"], &n.funcs["f_2"]), vec!["probe"]);
        assert_eq!(causes(&o.funcs["f_3"], &n.funcs["f_3"]), vec!["site_text"]);
        assert_eq!(causes(&o.funcs["f_4"], &n.funcs["f_4"]), vec!["other"]);
        let mut oc = HashMap::new();
        let mut nc = HashMap::new();
        let fd = first_diff(&mut oc, &mut nc, &o, &n, &o.funcs["f_4"], &n.funcs["f_4"], "other");
        assert_eq!(fd["new"], "rax = 9u;");
    }

    #[test]
    fn table_rows_scalars_and_xmm_clean() {
        let a = parse_table(&table(&[(0x1000, "f_00001000"), (0x2000, "f_00002000"), (0x3000, "f_00003000")], &[1, 0, 1], 3));
        let b = parse_table(&table(&[(0x1000, "f_00001000"), (0x2000, "f_00002000"), (0x4000, "f_00004000")], &[1, 1, 0], 3));
        assert_eq!(a.functions.len(), 3);
        assert_eq!(a.clean, vec![true, false, true]);
        let (v, differs) = diff_table(&a, &b, 10);
        assert!(differs);
        assert_eq!(v["rows_added"], json!(["00004000"]));
        assert_eq!(v["rows_removed"], json!(["00003000"]));
        assert_eq!(v["xmm_clean"]["became_clean"], json!(["00002000"]));
        assert_eq!(v["xmm_clean"]["became_unclean"], json!([]));
        let (_, same) = diff_table(&a, &a, 10);
        assert!(!same);
    }

    #[test]
    fn run_exit_codes() {
        let a = mk("d1", &base(), Some(table(&[(0x1000, "f_00001000")], &[1], 1)));
        let b = mk("d2", &base(), Some(table(&[(0x1000, "f_00001000")], &[1], 1)));
        let s = |p: &PathBuf| p.to_string_lossy().to_string();
        assert_eq!(run(&[s(&a), s(&b)]), 0);
        let c = mk("d3", &base(), Some(table(&[(0x1000, "f_00001000")], &[0], 1)));
        assert_eq!(run(&[s(&a), s(&c)]), 1);
        assert_eq!(run(&[s(&a)]), 2);
        assert_eq!(run(&[s(&a), "Z:/does/not/exist".into()]), 2);
    }
}
