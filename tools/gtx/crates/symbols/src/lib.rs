//! gtx symbols: one store of names with provenance. See README.md.
//!
//! Commands: import, search, info, conflicts, export-functions, export-ghidra.
//! The store is one JSON file (`--store PATH`, default `gtx-symbols.json` in the working
//! directory). Importing is idempotent: a source+file pair replaces its earlier entries.
use gtx_core::{flag, opt, positional, usage, Game, Report};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// One naming claim: a source says address `addr` is called `name`.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub addr: u64,
    /// Empty for trace evidence that names nothing.
    pub name: String,
    pub source: String,
    pub file: String,
    /// "function", "global", "label", "site" or "trace".
    pub kind: String,
    pub confidence: u32,
    pub end: Option<u64>,
    pub calls: Option<u64>,
    /// Extra columns kept so `export-functions` can rewrite a row.
    pub meta: Map<String, Value>,
}

impl Entry {
    fn new(addr: u64, name: &str, source: &str, file: &str, kind: &str, confidence: u32) -> Entry {
        Entry {
            addr,
            name: name.to_string(),
            source: source.to_string(),
            file: file.to_string(),
            kind: kind.to_string(),
            confidence,
            end: None,
            calls: None,
            meta: Map::new(),
        }
    }
    fn to_json(&self) -> Value {
        let mut v = json!({"addr": self.addr, "name": self.name, "source": self.source, "file": self.file,
            "kind": self.kind, "confidence": self.confidence});
        if let Some(e) = self.end {
            v["end"] = json!(e);
        }
        if let Some(c) = self.calls {
            v["calls"] = json!(c);
        }
        if !self.meta.is_empty() {
            v["meta"] = Value::Object(self.meta.clone());
        }
        v
    }
    fn from_json(v: &Value) -> Option<Entry> {
        Some(Entry {
            addr: v["addr"].as_u64()?,
            name: v["name"].as_str()?.to_string(),
            source: v["source"].as_str()?.to_string(),
            file: v["file"].as_str().unwrap_or("").to_string(),
            kind: v["kind"].as_str().unwrap_or("label").to_string(),
            confidence: v["confidence"].as_u64().unwrap_or(0) as u32,
            end: v["end"].as_u64(),
            calls: v["calls"].as_u64(),
            meta: v["meta"].as_object().cloned().unwrap_or_default(),
        })
    }
}

#[derive(Default, Debug)]
pub struct Store {
    pub entries: Vec<Entry>,
}

/// Placeholder names a disassembler invents; they never conflict with a real name.
pub fn is_auto(name: &str) -> bool {
    let n = name.strip_prefix("thunk_").unwrap_or(name);
    for p in ["FUN_", "DAT_", "LAB_", "SUB_", "sub_", "loc_", "off_", "PTR_", "UNK_"] {
        if let Some(r) = n.strip_prefix(p) {
            return !r.is_empty() && r.chars().all(|c| c.is_ascii_hexdigit() || c == '_');
        }
    }
    false
}

impl Store {
    pub fn load(path: &Path) -> Result<Store, String> {
        if !path.exists() {
            return Ok(Store::default());
        }
        let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let v: Value = serde_json::from_str(&t).map_err(|e| format!("{}: {e}", path.display()))?;
        let entries = v["entries"].as_array().ok_or("store has no entries array")?;
        Ok(Store { entries: entries.iter().filter_map(Entry::from_json).collect() })
    }
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let v = json!({"version": 1, "entries": self.entries.iter().map(Entry::to_json).collect::<Vec<_>>()});
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string(&v).unwrap()).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
    }
    /// Replace everything the same source and file contributed earlier.
    pub fn replace(&mut self, source: &str, file: &str, new: Vec<Entry>) {
        self.entries.retain(|e| !(e.source == source && e.file == file));
        self.entries.extend(new);
    }
    pub fn by_addr(&self) -> BTreeMap<u64, Vec<&Entry>> {
        let mut m: BTreeMap<u64, Vec<&Entry>> = BTreeMap::new();
        for e in &self.entries {
            m.entry(e.addr).or_default().push(e);
        }
        m
    }
}

/// Distinct real (non-auto, non-empty) names with the sources that gave them.
/// Real names at one address. `a|b` lists aliases, and a short name (`memcpy`) is the same name as its
/// qualified form (`X.DLL::memcpy`), so neither counts as a conflict.
pub fn names_of(es: &[&Entry]) -> BTreeMap<String, BTreeSet<String>> {
    let mut m: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for e in es {
        for n in e.name.split('|').filter(|n| !n.is_empty() && !is_auto(n)) {
            m.entry(n.to_string()).or_default().insert(e.source.clone());
        }
    }
    let short: Vec<String> = m
        .keys()
        .filter(|n| m.keys().any(|q| q.ends_with(&format!("::{n}"))))
        .cloned()
        .collect();
    for n in short {
        let from = m.remove(&n).unwrap_or_default();
        if let Some((_, sources)) = m.iter_mut().find(|(q, _)| q.ends_with(&format!("::{n}"))) {
            sources.extend(from);
        }
    }
    m
}

/// The name to use at an address: highest-confidence real name, else an auto name, else none.
pub fn best_name(es: &[&Entry]) -> Option<(String, u32, String)> {
    let pick = |auto: bool| {
        es.iter()
            .filter(|e| !e.name.is_empty() && is_auto(&e.name) == auto)
            .max_by(|a, b| a.confidence.cmp(&b.confidence).then_with(|| b.name.cmp(&a.name)))
            .map(|e| (e.name.clone(), e.confidence, e.source.clone()))
    };
    pick(false).or_else(|| pick(true))
}

// ---------------------------------------------------------------- parsing helpers

pub fn parse_hex(s: &str) -> Option<u64> {
    let s = s.trim().trim_matches('"');
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    if s.is_empty() || s.len() > 16 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(s, 16).ok()
}

fn split_row(line: &str, delim: char) -> Vec<String> {
    if delim == ',' {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut q = false;
        for c in line.chars() {
            match c {
                '"' => q = !q,
                ',' if !q => out.push(std::mem::take(&mut cur)),
                _ => cur.push(c),
            }
        }
        out.push(cur);
        out
    } else {
        line.split(delim).map(|s| s.to_string()).collect()
    }
}

fn delim_of(line: &str) -> char {
    if line.contains('\t') {
        '\t'
    } else if line.contains(',') {
        ','
    } else {
        ' '
    }
}

fn col(header: &[String], names: &[&str]) -> Option<usize> {
    header.iter().position(|h| names.contains(&h.trim().to_ascii_lowercase().as_str()))
}

/// `analysis/maps/functions.tsv`: entry min max chunks thunk noreturn callconv name.
pub fn parse_functions(text: &str, file: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for l in text.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 8 {
            continue;
        }
        let Some(a) = parse_hex(f[0]) else { continue };
        let name = f[7].trim();
        let mut e = Entry::new(a, name, "functions", file, "function", if is_auto(name) { 20 } else { 70 });
        e.end = parse_hex(f[2]);
        for (k, i) in [("min", 1), ("max", 2), ("chunks", 3), ("thunk", 4), ("noreturn", 5), ("callconv", 6)] {
            e.meta.insert(k.to_string(), json!(f[i]));
        }
        out.push(e);
    }
    out
}

/// `analysis/maps/hookpoints.tsv`: va kind name function probe xmm_clean calls notes sources.
pub fn parse_hookpoints(text: &str, file: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for l in text.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 3 {
            continue;
        }
        let name = f[2].trim();
        if name.is_empty() {
            continue;
        }
        let Some(a) = parse_hex(f[0]) else { continue };
        let kind = if f[1].contains("entry") { "function" } else { "site" };
        let mut e = Entry::new(a, name, "hookpoints", file, kind, if is_auto(name) { 20 } else { 60 });
        e.calls = f.get(6).and_then(|c| c.trim().parse().ok());
        out.push(e);
    }
    out
}

/// Ghidra rename export: CSV or TSV with a header naming an address and a name column
/// ("Name"/"Location" from the Symbol Table export, or "address"/"name"), or headerless
/// `address,name` / `name,address` rows. `offset` is added to every address.
pub fn parse_ghidra(text: &str, file: &str, offset: i64) -> Vec<Entry> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#') && !l.starts_with("//"));
    let Some(first) = lines.next() else { return vec![] };
    let d = delim_of(first);
    let h = split_row(first, d);
    let mut ai = col(&h, &["address", "addr", "location", "va", "entry", "start"]);
    let mut ni = col(&h, &["name", "symbol", "label", "new_name", "newname"]);
    let mut headerless = false;
    if ai.is_none() || ni.is_none() {
        headerless = true;
        if h.len() < 2 {
            return vec![];
        }
        if parse_hex(&h[0]).is_some() && (parse_hex(&h[1]).is_none() || h[0].trim().len() >= 6) {
            ai = Some(0);
            ni = Some(1);
        } else {
            ai = Some(1);
            ni = Some(0);
        }
    }
    let (ai, ni) = (ai.unwrap(), ni.unwrap());
    let mut out = Vec::new();
    let rows = std::iter::once(first).filter(|_| headerless).chain(lines);
    for l in rows {
        let f = split_row(l, d);
        if f.len() <= ai.max(ni) {
            continue;
        }
        let Some(a) = parse_hex(&f[ai]) else { continue };
        let name = f[ni].trim().trim_matches('"');
        if name.is_empty() {
            continue;
        }
        let a = (a as i64).wrapping_add(offset) as u64;
        out.push(Entry::new(a, name, "ghidra", file, "label", if is_auto(name) { 20 } else { 90 }));
    }
    out
}

/// `inline constexpr Global<T> kName{0xADDR};` lines of src/guest_globals.h.
pub fn parse_globals(text: &str, file: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for l in text.lines() {
        let Some(p) = l.find("{0x") else { continue };
        let before = l[..p].trim_end();
        let mut name: Vec<char> = before.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        name.reverse();
        let name: String = name.into_iter().collect();
        if name.is_empty() || (!before.contains("Global<") && !before.contains("Mat4")) {
            continue;
        }
        let hex: String = l[p + 3..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        if let Some(a) = parse_hex(&hex) {
            let mut e = Entry::new(a, &name, "globals", file, "global", 80);
            if let (Some(s), Some(t)) = (before.find("Global<"), before.rfind('>')) {
                if t > s + 7 {
                    e.meta.insert("type".into(), json!(&before[s + 7..t]));
                }
            }
            out.push(e);
        }
    }
    out
}

/// Runtime trace: `target calls` (dispatch census) with an optional name column. Rows without
/// a name only record that the address was hit; they never name or conflict.
pub fn parse_trace(text: &str, file: &str) -> Vec<Entry> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(first) = lines.next() else { return vec![] };
    let d = delim_of(first);
    let h = split_row(first, d);
    let ai = col(&h, &["target", "address", "addr", "va", "entry"]).unwrap_or(0);
    let ci = col(&h, &["calls", "count", "hits"]).unwrap_or(1);
    let ni = col(&h, &["name", "symbol"]);
    let mut out = Vec::new();
    for l in lines {
        let f = split_row(l, d);
        let Some(a) = f.get(ai).and_then(|s| parse_hex(s)) else { continue };
        let name = ni.and_then(|i| f.get(i)).map(|s| s.trim()).unwrap_or("");
        let mut e = Entry::new(a, name, "trace", file, "trace", 30);
        e.calls = f.get(ci).and_then(|c| c.trim().parse().ok());
        out.push(e);
    }
    out
}

/// Doc labels: a backticked identifier next to a hex address in prose, e.g. "`par_fade_3a7050`
/// at 0x3A7050", "0x3A713D (`name`", "`name` (0x410BDA". Plain words and mnemonics are skipped.
pub fn parse_doc(text: &str, file: &str) -> Vec<Entry> {
    enum Tok {
        Id(String, usize, usize),
        Hex(u64, usize, usize),
    }
    let mut out = Vec::new();
    for l in text.lines() {
        let b = l.as_bytes();
        let mut toks: Vec<Tok> = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'`' {
                if let Some(j) = l[i + 1..].find('`') {
                    let id = &l[i + 1..i + 1 + j];
                    if looks_like_symbol(id) {
                        toks.push(Tok::Id(id.to_string(), i, i + j + 2));
                    }
                    i += j + 2;
                    continue;
                }
            } else if b[i] == b'0' && i + 1 < b.len() && (b[i + 1] == b'x' || b[i + 1] == b'X') && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
                let hx: String = l[i + 2..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
                if (5..=8).contains(&hx.len()) {
                    toks.push(Tok::Hex(u64::from_str_radix(&hx, 16).unwrap(), i, i + 2 + hx.len()));
                    i += 2 + hx.len();
                    continue;
                }
            }
            i += 1;
        }
        for w in toks.windows(2) {
            let (id, a, s, e) = match (&w[0], &w[1]) {
                (Tok::Id(n, _, e1), Tok::Hex(a, s2, _)) => (n, *a, *e1, *s2),
                (Tok::Hex(a, _, e1), Tok::Id(n, s2, _)) => (n, *a, *e1, *s2),
                _ => continue,
            };
            let mut g = l[s..e].to_string();
            for wd in ["hook at", "hook", "at", "VA", "is", "@"] {
                g = g.replace(wd, "");
            }
            if g.chars().all(|c| " (:=—–-,".contains(c)) {
                out.push(Entry::new(a, id, "doc", file, "label", 50));
            }
        }
    }
    out
}

fn looks_like_symbol(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    if c.len() < 4 || !(c[0].is_ascii_alphabetic() || c[0] == '_') || !c.iter().all(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ':') {
        return false;
    }
    let lower = c.iter().any(|c| c.is_ascii_lowercase());
    let upper = c.iter().any(|c| c.is_ascii_uppercase());
    s.contains('_') || (lower && upper) || (c[0] == 'k' && upper)
}

fn doc_files(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            v.sort();
            for q in v {
                doc_files(&q, out);
            }
        }
    } else if p.extension().map(|e| e == "md").unwrap_or(false) {
        out.push(p.to_path_buf());
    }
}

// ---------------------------------------------------------------- commands

fn hex8(a: u64) -> String {
    format!("{a:08X}")
}

fn store_path(args: &[String]) -> PathBuf {
    PathBuf::from(opt(args, "--store").unwrap_or_else(|| "gtx-symbols.json".into()))
}

const VALUED: &[&str] = &["--store", "--game", "--source", "--offset", "--out", "--limit", "--min-confidence", "--label"];

fn import_one(store: &mut Store, kind: &str, path: &Path, offset: i64, label: Option<&str>) -> Result<(String, usize), String> {
    let mut paths = vec![path.to_path_buf()];
    if kind == "docs" {
        paths.clear();
        doc_files(path, &mut paths);
    }
    let mut total = 0;
    let mut src = kind.to_string();
    for p in paths {
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let file = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let (source, mut es) = match kind {
            "functions" => ("functions", parse_functions(&t, &file)),
            "hookpoints" => ("hookpoints", parse_hookpoints(&t, &file)),
            "ghidra" => ("ghidra", parse_ghidra(&t, &file, offset)),
            "globals" => ("globals", parse_globals(&t, &file)),
            "trace" => ("trace", parse_trace(&t, &file)),
            "docs" => ("doc", parse_doc(&t, &file)),
            k => return Err(format!("unknown source kind {k} (functions, hookpoints, ghidra, globals, trace, docs)")),
        };
        let f = label.map(|s| s.to_string()).unwrap_or(file);
        for e in &mut es {
            e.file = f.clone();
        }
        let mut seen = BTreeSet::new();
        es.retain(|e| seen.insert((e.addr, e.name.clone(), e.kind.clone())));
        total += es.len();
        src = source.to_string();
        store.replace(source, &f, es);
    }
    Ok((src, total))
}

fn cmd_import(args: &[String]) -> i32 {
    let game = match Game::load(args) {
        Ok(g) => g,
        Err(e) => return usage("symbols", &e),
    };
    let sp = store_path(args);
    let mut store = match Store::load(&sp) {
        Ok(s) => s,
        Err(e) => return usage("symbols", &e),
    };
    let offset = opt(args, "--offset").and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let mut jobs: Vec<(String, PathBuf, i64)> = Vec::new();
    let pos = positional(args, VALUED);
    if let Some(k) = opt(args, "--source") {
        for p in &pos {
            jobs.push((k.clone(), PathBuf::from(p), offset));
        }
    }
    if flag(args, "--from-game") {
        // Adapter: "symbols": [{"kind": "functions", "path": "analysis/maps/functions.tsv", "offset": 0}]
        let root = game.root.clone().unwrap_or_default();
        for s in game.raw["symbols"].as_array().cloned().unwrap_or_default() {
            let (Some(k), Some(p)) = (s["kind"].as_str(), s["path"].as_str()) else { continue };
            let pb = if Path::new(p).is_absolute() { PathBuf::from(p) } else { root.join(p) };
            jobs.push((k.to_string(), pb, s["offset"].as_i64().unwrap_or(0)));
        }
    }
    if jobs.is_empty() {
        return usage("symbols", "import --source functions|hookpoints|ghidra|globals|trace|docs FILE... [--offset N] [--label L] | import --from-game --game FILE.json");
    }
    let mut rep = Report::new("symbols");
    let mut imported = Vec::new();
    for (k, p, off) in jobs {
        match import_one(&mut store, &k, &p, off, opt(args, "--label").as_deref()) {
            Ok((s, n)) => imported.push(json!({"source": s, "path": p.display().to_string(), "entries": n})),
            Err(e) => return usage("symbols", &e),
        }
    }
    if let Err(e) = store.save(&sp) {
        return usage("symbols", &e);
    }
    let by = store.by_addr();
    let conflicts = by.values().filter(|es| names_of(es).len() > 1).count();
    // Importing never fails on conflicts; `conflicts` is the gate.
    rep.summary = json!({"store": sp.display().to_string(), "imported": imported, "entries": store.entries.len(),
        "addresses": by.len(), "conflicts": conflicts});
    rep.finish()
}

fn load(args: &[String]) -> Result<Store, i32> {
    Store::load(&store_path(args)).map_err(|e| usage("symbols", &e))
}

fn addr_json(a: u64, es: &[&Entry]) -> Value {
    let names = names_of(es);
    let best = best_name(es);
    json!({"addr": hex8(a), "name": best.as_ref().map(|b| b.0.clone()), "confidence": best.as_ref().map(|b| b.1),
        "source": best.as_ref().map(|b| b.2.clone()), "conflict": names.len() > 1,
        "claims": es.iter().map(|e| json!({"name": e.name, "source": e.source, "file": e.file, "kind": e.kind,
            "confidence": e.confidence, "calls": e.calls})).collect::<Vec<_>>()})
}

fn cmd_search(args: &[String]) -> i32 {
    let store = match load(args) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let pos = positional(args, VALUED);
    let Some(q) = pos.first() else { return usage("symbols", "search TEXT [--source S] [--limit N]") };
    let ql = q.to_ascii_lowercase();
    let qa = parse_hex(q).filter(|_| q.len() >= 4 || q.starts_with("0x"));
    let limit: usize = opt(args, "--limit").and_then(|s| s.parse().ok()).unwrap_or(50);
    let src = opt(args, "--source");
    let mut rep = Report::new("symbols");
    let by = store.by_addr();
    let mut hits = Vec::new();
    let mut total = 0;
    for (a, es) in &by {
        let es: Vec<&Entry> = es.iter().copied().filter(|e| src.as_ref().map(|s| &e.source == s).unwrap_or(true)).collect();
        let m = es.iter().any(|e| e.name.to_ascii_lowercase().contains(&ql)) || (qa == Some(*a) && !es.is_empty());
        if m {
            total += 1;
            if hits.len() < limit {
                hits.push(addr_json(*a, &es));
            }
        }
    }
    rep.summary = json!({"query": q, "matches": total, "shown": hits.len(), "results": hits});
    rep.finish()
}

/// Function record (functions source, with a range) that contains `a`.
fn enclosing(store: &Store, a: u64) -> Option<&Entry> {
    store
        .entries
        .iter()
        .filter(|e| e.source == "functions" && e.end.is_some() && e.addr <= a && a <= e.end.unwrap())
        .min_by_key(|e| e.end.unwrap() - e.addr)
}

fn cmd_info(args: &[String]) -> i32 {
    let store = match load(args) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let pos = positional(args, VALUED);
    let Some(a) = pos.first().and_then(|s| parse_hex(s)) else { return usage("symbols", "info VA (hex)") };
    let by = store.by_addr();
    let mut rep = Report::new("symbols");
    let es: Vec<&Entry> = by.get(&a).cloned().unwrap_or_default();
    let mut v = addr_json(a, &es);
    if let Some(f) = enclosing(&store, a) {
        v["inside"] = json!({"addr": hex8(f.addr), "end": f.end.map(hex8), "name": f.name,
            "name_best": by.get(&f.addr).and_then(|x| best_name(x)).map(|b| b.0)});
    }
    if es.is_empty() && v.get("inside").is_none() {
        rep.finding("unknown", format!("no entry at {}", hex8(a)), json!({}));
    }
    rep.summary = v;
    rep.finish()
}

fn cmd_conflicts(args: &[String]) -> i32 {
    let store = match load(args) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let mut rep = Report::new("symbols");
    let by = store.by_addr();
    let mut n = 0;
    for (a, es) in &by {
        let names = names_of(es);
        if names.len() > 1 {
            n += 1;
            let d: Vec<Value> = names.iter().map(|(k, s)| json!({"name": k, "sources": s})).collect();
            rep.finding("conflict", format!("{} named {} ways", hex8(*a), names.len()), json!({"addr": hex8(*a), "names": d}));
        }
    }
    rep.summary = json!({"conflicts": n, "addresses": by.len()});
    rep.finish()
}

fn refuse_target(out: &Path) -> Option<String> {
    let s = out.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    if s.contains("analysis/maps/") {
        return Some("refusing to write under analysis/maps; write a new file elsewhere and diff it".into());
    }
    if out.exists() {
        return Some(format!("{} exists; exports only create new files", out.display()));
    }
    None
}

pub fn render_functions(store: &Store, min_conf: u32) -> (String, usize, usize) {
    let by = store.by_addr();
    let mut s = String::from("entry\tmin\tmax\tchunks\tthunk\tnoreturn\tcallconv\tname\n");
    let (mut rows, mut renamed) = (0, 0);
    for (a, es) in &by {
        let Some(f) = es.iter().find(|e| e.source == "functions") else { continue };
        let best = best_name(es).filter(|b| b.1 >= min_conf || is_auto(&b.0));
        let name = best.map(|b| b.0).unwrap_or_else(|| f.name.clone());
        if name != f.name {
            renamed += 1;
        }
        let m = |k: &str| f.meta.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        s.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", hex8(*a), m("min"), m("max"), m("chunks"), m("thunk"), m("noreturn"), m("callconv"), name));
        rows += 1;
    }
    (s, rows, renamed)
}

pub fn render_ghidra(store: &Store, min_conf: u32) -> (String, usize) {
    let by = store.by_addr();
    let mut s = String::from("# gtx symbols: Ghidra ImportSymbolsScript.py input, one `name address [f|l]` per line\n");
    let mut n = 0;
    for (a, es) in &by {
        let Some((name, conf, _)) = best_name(es) else { continue };
        if is_auto(&name) || conf < min_conf {
            continue;
        }
        let clean: String = name.chars().map(|c| if c.is_whitespace() { '_' } else { c }).collect();
        let t = if es.iter().any(|e| e.kind == "function") { "f" } else { "l" };
        s.push_str(&format!("{clean} {} {t}\n", hex8(*a)));
        n += 1;
    }
    (s, n)
}

fn cmd_export(args: &[String], ghidra: bool) -> i32 {
    let store = match load(args) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let Some(out) = opt(args, "--out") else { return usage("symbols", "export-* --out NEWFILE [--min-confidence N]") };
    let out = PathBuf::from(out);
    if let Some(e) = refuse_target(&out) {
        return usage("symbols", &e);
    }
    let mc: u32 = opt(args, "--min-confidence").and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut rep = Report::new("symbols");
    let (text, rows, renamed) = if ghidra {
        let (t, n) = render_ghidra(&store, mc);
        (t, n, n)
    } else {
        render_functions(&store, mc)
    };
    if let Err(e) = std::fs::write(&out, text) {
        return usage("symbols", &format!("{}: {e}", out.display()));
    }
    rep.summary = json!({"out": out.display().to_string(), "rows": rows, "renamed": renamed, "format":
        if ghidra { "Ghidra Scripts/Data ImportSymbolsScript.py: `name address [f|l]` lines" } else { "functions.tsv" }});
    rep.finish()
}

pub fn run(args: &[String]) -> i32 {
    let Some(cmd) = args.first() else {
        return usage("symbols", "import|search|info|conflicts|export-functions|export-ghidra [--store PATH]");
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "import" => cmd_import(rest),
        "search" => cmd_search(rest),
        "info" => cmd_info(rest),
        "conflicts" => cmd_conflicts(rest),
        "export-functions" => cmd_export(rest, false),
        "export-ghidra" => cmd_export(rest, true),
        _ => usage("symbols", "unknown command; import|search|info|conflicts|export-functions|export-ghidra"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_of(v: Vec<Vec<Entry>>) -> Store {
        Store { entries: v.into_iter().flatten().collect() }
    }

    #[test]
    fn functions_and_hookpoints() {
        let f = "entry\tmin\tmax\tchunks\tthunk\tnoreturn\tcallconv\tname\n00121000\t00121000\t00121027\t1\t0\t0\tunknown\tFUN_00121000\n0017D2E0\t0017D2E0\t0017D33A\t1\t0\t0\t__cdecl\tsprintf\n";
        let es = parse_functions(f, "functions.tsv");
        assert_eq!(es.len(), 2);
        assert_eq!(es[1].end, Some(0x17D33A));
        let h = "va\tkind\tname\tfunction\tprobe\txmm_clean\tcalls\tnotes\tsources\n0017D2E0\tentry\tsprintf\t0017D2E0\t\tno\t12\t\tx\n00121000\tentry\t\t00121000\t\t\t\t\t\n";
        let hs = parse_hookpoints(h, "hookpoints.tsv");
        assert_eq!(hs.len(), 1);
        assert_eq!(hs[0].calls, Some(12));
        let st = store_of(vec![es, hs]);
        assert!(st.by_addr().values().all(|e| names_of(e).len() <= 1));
    }

    #[test]
    fn auto_names_do_not_conflict_but_real_ones_do() {
        assert!(is_auto("FUN_00121000") && is_auto("thunk_FUN_005c5230") && !is_auto("sprintf"));
        let a = Entry::new(0x100, "FUN_00000100", "functions", "f", "function", 20);
        let b = Entry::new(0x100, "alpha", "ghidra", "g", "label", 90);
        let c = Entry::new(0x100, "beta", "doc", "d", "label", 50);
        let st = store_of(vec![vec![a.clone(), b.clone()], vec![c]]);
        let es: Vec<&Entry> = st.entries.iter().collect();
        assert_eq!(names_of(&es).len(), 2);
        assert_eq!(best_name(&es).unwrap().0, "alpha");
        let only: Vec<&Entry> = vec![&a, &b];
        assert_eq!(names_of(&only).len(), 1);
    }

    #[test]
    fn aliases_and_qualified_names_are_one_name() {
        let a = Entry::new(0x200, "X.DLL::memcpy", "functions", "f", "function", 70);
        let b = Entry::new(0x200, "X.DLL::memcpy|memcpy", "hookpoints", "h", "label", 60);
        assert_eq!(names_of(&[&a, &b]).len(), 1);
        let c = Entry::new(0x200, "memset", "doc", "d", "label", 50);
        assert_eq!(names_of(&[&a, &c]).len(), 2);
    }

    #[test]
    fn ghidra_formats() {
        let t = "\"Name\",\"Location\",\"Type\"\n\"Foo_bar\",\"00121000\",\"Function\"\n\"FUN_00121030\",\"00121030\",\"Function\"\n";
        let es = parse_ghidra(t, "x.csv", 0);
        assert_eq!((es[0].addr, es[0].name.as_str(), es[0].confidence), (0x121000, "Foo_bar", 90));
        assert_eq!(es[1].confidence, 20);
        let t2 = "00121000\tmy_func\n0x121040\tother\n";
        let e2 = parse_ghidra(t2, "x.tsv", 0x10);
        assert_eq!((e2.len(), e2[0].addr, e2[1].addr), (2, 0x121010, 0x121050));
        assert_eq!(parse_ghidra("my_func,121000\n", "x", 0)[0].addr, 0x121000);
    }

    #[test]
    fn globals_trace_docs() {
        let g = "inline constexpr Global<int32_t> kFramesPerTick{0x1DFE0B4};\ninline constexpr uint64_t kSettingFrameLimit = 0x48;\ninline constexpr Global<uint64_t> kSettings{0x1F82D20};\n";
        let es = parse_globals(g, "g.h");
        assert_eq!(es.len(), 2);
        assert_eq!((es[0].name.as_str(), es[0].addr), ("kFramesPerTick", 0x1DFE0B4));
        assert_eq!(es[0].meta["type"], "int32_t");
        let t = parse_trace("target\tcalls\n00133B40\t742465\n", "d.tsv");
        assert_eq!((t[0].addr, t[0].calls, t[0].name.as_str()), (0x133B40, Some(742465), ""));
        let d = "The `par_fade_3a7050` hook at 0x3A713D; also 0x410BDA (`par_osc_40ff30`) and `divss` at 0x2C5FC9 and `par_ramp` (0x5189C4 here.";
        let names: Vec<_> = parse_doc(d, "d.md").into_iter().map(|e| (e.name, e.addr)).collect();
        assert!(names.contains(&("par_fade_3a7050".to_string(), 0x3A713D)), "{names:?}");
        assert!(names.contains(&("par_osc_40ff30".to_string(), 0x410BDA)), "{names:?}");
        assert!(!names.iter().any(|n| n.0 == "divss"));
    }

    #[test]
    fn import_is_idempotent_and_exports() {
        let mut st = Store::default();
        let f = "entry\tmin\tmax\tchunks\tthunk\tnoreturn\tcallconv\tname\n00121000\t00121000\t00121027\t1\t0\t0\tunknown\tFUN_00121000\n00121030\t00121030\t0012109E\t1\t0\t0\tunknown\tFUN_00121030\n";
        st.replace("functions", "functions.tsv", parse_functions(f, "functions.tsv"));
        st.replace("functions", "functions.tsv", parse_functions(f, "functions.tsv"));
        assert_eq!(st.entries.len(), 2);
        st.replace("ghidra", "r.csv", parse_ghidra("00121000,init_thing\n00999999,not_a_function\n", "r.csv", 0));
        let (tsv, rows, renamed) = render_functions(&st, 0);
        assert_eq!((rows, renamed), (2, 1));
        assert!(tsv.contains("00121000\t00121000\t00121027\t1\t0\t0\tunknown\tinit_thing\n"));
        assert!(tsv.contains("\tFUN_00121030\n"));
        let (g, n) = render_ghidra(&st, 0);
        assert_eq!(n, 2);
        assert!(g.contains("init_thing 00121000 f\n") && g.contains("not_a_function 00999999 l\n"));
        assert_eq!(render_ghidra(&st, 95).1, 0);
    }

    #[test]
    fn store_roundtrip_and_guard() {
        let dir = std::env::temp_dir().join(format!("gtx-sym-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("s.json");
        let mut st = Store::default();
        st.replace("doc", "a.md", vec![Entry::new(0x10, "some_name", "doc", "a.md", "label", 50)]);
        st.save(&p).unwrap();
        assert_eq!(Store::load(&p).unwrap().entries, st.entries);
        assert!(refuse_target(&p).is_some());
        assert!(refuse_target(Path::new("analysis/maps/functions.tsv")).is_some());
        assert!(refuse_target(&dir.join("new.tsv")).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
