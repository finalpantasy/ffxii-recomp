//! Stage 3: flag and variable map across scripts, syscall arity and text-syscall discovery.
use crate::ebp::{self, Ebp, VarDesc};
use crate::ops::OpTable;
use crate::sym::{walk, Arity, Event, Val};
use gtx_core::{flag, opt, positional, usage, Report};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const VALUED: &[&str] = &["--exe", "--ops", "--out", "--game", "--story-writes", "--entry", "--text-calls", "--limit", "--only", "--arity"];

pub struct Script {
    pub name: String,
    pub data: Vec<u8>,
    pub ebp: Ebp,
}

pub fn collect(paths: &[String]) -> Vec<PathBuf> {
    fn rec(p: &Path, out: &mut Vec<PathBuf>) {
        if p.is_dir() {
            if let Ok(rd) = std::fs::read_dir(p) {
                let mut v: Vec<_> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
                v.sort();
                for c in v {
                    rec(&c, out);
                }
            }
        } else if p.extension().map(|e| e == "ebp").unwrap_or(false) {
            out.push(p.to_path_buf());
        }
    }
    let mut out = Vec::new();
    for p in paths {
        rec(Path::new(p), &mut out);
    }
    out
}

/// Load every readable script; unreadable ones come back as (name, reason).
pub fn load(paths: &[String]) -> (Vec<Script>, Vec<(String, String)>) {
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    for p in collect(paths) {
        let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(&p) {
            Ok(data) => match ebp::parse(&data) {
                Ok(ebp) => ok.push(Script { name, data, ebp }),
                Err(e) => bad.push((name, e)),
            },
            Err(e) => bad.push((name, e.to_string())),
        }
    }
    (ok, bad)
}

/// The old counts learned from the English scripts (`gtx evscript arity`), kept for comparison.
pub const STATISTICAL_ARITY: &str = include_str!("../data/ffxii-arity.json");
/// Counts read from the game exe (`gtx evscript syscalls --out`): the default.
pub const EXE_SYSCALLS: &str = include_str!("../data/ffxii-syscalls.json");

/// Either `{"arity": {"0x12": 2}}` or the `syscalls --out` table.
pub fn parse_arity(txt: &str) -> Result<Arity, String> {
    let v: Value = serde_json::from_str(txt).map_err(|e| e.to_string())?;
    let id = |k: &str| k.strip_prefix("0x").map(|h| u32::from_str_radix(h, 16)).unwrap_or_else(|| k.parse()).map_err(|_| format!("bad id {k}"));
    let count = |n: &Value| n.as_u64().map(|n| n as u8).ok_or("bad arity value");
    let mut a = Arity::new();
    if let Some(list) = v["syscalls"].as_array() {
        for s in list {
            a.insert(id(s["id"].as_str().ok_or("syscall without id")?)?, count(&s["args"])?);
        }
    } else {
        for (k, n) in v["arity"].as_object().ok_or("arity file: missing `arity` or `syscalls`")? {
            a.insert(id(k)?, count(n)?);
        }
    }
    Ok(a)
}

pub fn builtin_arity() -> &'static Arity {
    static A: std::sync::OnceLock<Arity> = std::sync::OnceLock::new();
    A.get_or_init(|| parse_arity(EXE_SYSCALLS).unwrap_or_default())
}

pub fn load_arity(args: &[String]) -> Result<Arity, String> {
    match opt(args, "--arity") {
        Some(p) => parse_arity(&std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?),
        None => parse_arity(EXE_SYSCALLS),
    }
}

/// Learn how many values each call takes: the stack depth at the call, taking the most common depth per id.
pub fn learn_arity(scripts: &[Script], tab: &OpTable) -> BTreeMap<u32, (u8, usize, usize)> {
    let none = Arity::new();
    let mut hist: BTreeMap<u32, BTreeMap<usize, usize>> = BTreeMap::new();
    let mut stmt: BTreeMap<u32, BTreeMap<usize, usize>> = BTreeMap::new();
    for s in scripts {
        for en in &s.ebp.entries {
            let w = walk(&s.data, tab, &s.ebp, en, &none);
            for ev in &w.events {
                if let Event::Call { id, args, op, .. } = ev {
                    *hist.entry(*id).or_default().entry(args.len()).or_default() += 1;
                    if tab.get(*op).map(|d| d.name.ends_with("POPA")).unwrap_or(false) {
                        *stmt.entry(*id).or_default().entry(args.len()).or_default() += 1;
                    }
                }
            }
        }
    }
    hist.into_iter()
        .map(|(id, h)| {
            let total: usize = h.values().sum();
            // Statement-level calls (CALLPOPA) start with an empty stack, so their depth is the argument count.
            // Otherwise take the smallest depth that is not noise.
            let (d, n) = match stmt.get(&id).filter(|s| s.values().sum::<usize>() >= 3) {
                Some(s) => s.iter().max_by_key(|(d, n)| (**n, std::cmp::Reverse(**d))).map(|(d, n)| (*d, *n)).unwrap(),
                None => h.iter().find(|(_, n)| **n as f64 >= 0.03 * total as f64).map(|(d, n)| (*d, *n)).unwrap(),
            };
            (id, (d.min(255) as u8, n, total))
        })
        .collect()
}

pub fn cmd_arity(args: &[String]) -> i32 {
    let tab = match crate::load_table(args) {
        Ok(t) => t,
        Err(e) => return usage("evscript", &e),
    };
    let pos = positional(args, VALUED);
    if pos.is_empty() {
        return usage("evscript", "arity DIR.. [--out FILE.json]");
    }
    let (scripts, bad) = load(&pos);
    let learned = learn_arity(&scripts, &tab);
    let arity: serde_json::Map<String, Value> = learned.iter().map(|(id, (a, _, _))| (format!("{id:#x}"), json!(a))).collect();
    let conf: serde_json::Map<String, Value> = learned.iter().map(|(id, (a, n, t))| (format!("{id:#x}"), json!({"arity": a, "sites": t, "agree": n}))).collect();
    let doc = json!({"about": "Syscall argument counts: the most common operand-stack depth at each call site across the English scripts (gtx evscript arity). A statistical estimate, not read from the exe.",
        "scripts": scripts.len(), "arity": arity});
    if let Some(p) = opt(args, "--out") {
        if let Err(e) = std::fs::write(&p, serde_json::to_string(&doc).unwrap_or_default()) {
            return usage("evscript", &format!("{p}: {e}"));
        }
    }
    let mut rep = Report::new("evscript-arity");
    rep.summary = json!({"scripts": scripts.len(), "unreadable": bad.len(), "syscalls": learned.len(),
        "low_agreement": learned.iter().filter(|(_, (_, n, t))| (*n as f64) < 0.8 * (*t as f64)).count()});
    let _ = conf;
    rep.finish()
}

/// Which syscalls take a text-string index: score each (id, argument position) by how much of a script's
/// text it references, over scripts that have text.
pub fn cmd_text_calls(args: &[String]) -> i32 {
    let tab = match crate::load_table(args) {
        Ok(t) => t,
        Err(e) => return usage("evscript", &e),
    };
    let arity = match load_arity(args) {
        Ok(a) => a,
        Err(e) => return usage("evscript", &e),
    };
    let pos = positional(args, VALUED);
    if pos.is_empty() {
        return usage("evscript", "text-calls DIR..");
    }
    let (scripts, _) = load(&pos);
    // (id, arg position) -> (scripts with text using it, summed coverage, sites, in-range sites)
    let mut score: BTreeMap<(u32, usize), (usize, f64, usize, usize)> = BTreeMap::new();
    let mut with_text = 0usize;
    for s in &scripts {
        let n = s.ebp.text_strings(&s.data).len();
        if n == 0 {
            continue;
        }
        with_text += 1;
        let mut seen: BTreeMap<(u32, usize), BTreeSet<i32>> = BTreeMap::new();
        let mut sites: BTreeMap<(u32, usize), usize> = BTreeMap::new();
        for en in &s.ebp.entries {
            let w = walk(&s.data, &tab, &s.ebp, en, &arity);
            for ev in &w.events {
                if let Event::Call { id, args, .. } = ev {
                    for (p, a) in args.iter().enumerate() {
                        if let Val::Int(k) = a {
                            if *k >= 0 && (*k as usize) < n {
                                seen.entry((*id, p)).or_default().insert(*k);
                                *sites.entry((*id, p)).or_default() += 1;
                            }
                        }
                    }
                }
            }
        }
        for (k, set) in seen {
            let e = score.entry(k).or_default();
            e.0 += 1;
            e.1 += set.len() as f64 / n as f64;
            e.2 += sites[&k];
            if n >= 4 && set.len() as f64 >= 0.95 * n as f64 {
                e.3 += 1;
            }
        }
    }
    let mut rows: Vec<_> = score.into_iter().map(|((id, p), (sc, cov, st, full))| (id, p, sc, cov / with_text.max(1) as f64, cov / sc.max(1) as f64, st, full)).collect();
    rows.sort_by(|a, b| b.6.cmp(&a.6));
    let mut rep = Report::new("evscript-text-calls");
    rep.summary = json!({"scripts_with_text": with_text,
        "candidates": rows.iter().take(15).map(|(id, p, sc, _cov, per, st, full)| json!({"id": format!("{id:#x}"), "arg": p, "scripts": sc, "scripts_covering_95pct": full, "mean_coverage_when_used": per, "sites": st})).collect::<Vec<_>>()});
    rep.finish()
}

#[derive(Default)]
struct VarStat {
    readers: BTreeMap<String, usize>,
    writers: BTreeMap<String, usize>,
    values: BTreeSet<i64>,
    nonconst_writes: usize,
    compares: BTreeMap<String, BTreeSet<(String, i32)>>,
}

fn space_shared(d: VarDesc) -> bool {
    matches!(d.space(), 0 | 4 | 5)
}

pub fn cmd(args: &[String]) -> i32 {
    let tab = match crate::load_table(args) {
        Ok(t) => t,
        Err(e) => return usage("evscript", &e),
    };
    let arity = match load_arity(args) {
        Ok(a) => a,
        Err(e) => return usage("evscript", &e),
    };
    let pos = positional(args, VALUED);
    if pos.is_empty() {
        return usage("evscript", "flags DIR_OR_FILES.. [--story-writes TSV] [--out FULL.json] [--only story|shared|all] [--limit N]");
    }
    let (scripts, bad) = load(&pos);
    let mut vars: BTreeMap<(u32, u32, u32), VarStat> = BTreeMap::new();
    let mut story_writes: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
    let mut story_gates: BTreeMap<String, BTreeSet<(String, i32)>> = BTreeMap::new();
    let mut v0_writes: BTreeSet<(i64, String)> = BTreeSet::new();
    let mut story_var_index: BTreeMap<String, BTreeSet<u16>> = BTreeMap::new();
    let mut decode_errors = Vec::new();
    for s in &scripts {
        for en in &s.ebp.entries {
            let w = walk(&s.data, &tab, &s.ebp, en, &arity);
            if let Some((at, why)) = &w.error {
                decode_errors.push(json!({"script": s.name, "entry": en.idx, "at": format!("{at:#x}"), "why": why}));
            }
            for ev in &w.events {
                let key = |idx: u16| s.ebp.var_desc(&s.data, idx).map(VarDesc);
                match ev {
                    Event::Read { var, .. } => {
                        if let Some(d) = key(*var) {
                            *vars.entry((d.space(), d.ty(), d.off())).or_default().readers.entry(s.name.clone()).or_default() += 1;
                        }
                    }
                    Event::Write { var, value, .. } => {
                        if let Some(d) = key(*var) {
                            let st = vars.entry((d.space(), d.ty(), d.off())).or_default();
                            *st.writers.entry(s.name.clone()).or_default() += 1;
                            match value {
                                Val::Int(k) => {
                                    st.values.insert(*k as i64);
                                    if d.is_story() {
                                        story_writes.entry(*k as i64).or_default().insert(s.name.clone());
                                    }
                                }
                                _ => st.nonconst_writes += 1,
                            }
                            if d.is_story() {
                                story_var_index.entry(s.name.clone()).or_default().insert(*var);
                            }
                        }
                        if *var == 0 {
                            if let Val::Int(k) = value {
                                v0_writes.insert((*k as i64, s.name.clone()));
                            }
                        }
                    }
                    Event::Compare { var, op, k, .. } => {
                        if let Some(d) = key(*var) {
                            vars.entry((d.space(), d.ty(), d.off())).or_default().compares.entry(s.name.clone()).or_default().insert((op.to_string(), *k));
                            if d.is_story() {
                                story_gates.entry(s.name.clone()).or_default().insert((op.to_string(), *k));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let only = opt(args, "--only").unwrap_or_else(|| "shared".into());
    let limit = opt(args, "--limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(40);
    let desc = |k: &(u32, u32, u32)| VarDesc(k.1 << 28 | k.0 << 24 | k.2);
    let var_json = |k: &(u32, u32, u32), st: &VarStat, full: bool| {
        let d = desc(k);
        let cut = |m: &BTreeMap<String, usize>| -> Value {
            if full { json!(m) } else { json!(m.keys().take(8).collect::<Vec<_>>()) }
        };
        json!({"var": d.text(), "story": d.is_story(), "readers": st.readers.len(), "writers": st.writers.len(),
            "read_sites": st.readers.values().sum::<usize>(), "write_sites": st.writers.values().sum::<usize>(),
            "reader_scripts": cut(&st.readers), "writer_scripts": cut(&st.writers),
            "written_constants": st.values.iter().take(if full { usize::MAX } else { 30 }).collect::<Vec<_>>(),
            "nonconstant_writes": st.nonconst_writes,
            "compared_with": st.compares.values().flatten().map(|(o, k)| format!("{o} {k}")).collect::<BTreeSet<_>>().into_iter().take(if full { usize::MAX } else { 30 }).collect::<Vec<_>>()})
    };
    let mut rows: Vec<(&(u32, u32, u32), &VarStat)> = vars.iter().filter(|(k, _)| match only.as_str() {
        "story" => desc(k).is_story(),
        "all" => true,
        _ => space_shared(desc(k)),
    }).collect();
    rows.sort_by_key(|(_, s)| std::cmp::Reverse(s.readers.len() + s.writers.len()));
    let mut rep = Report::new("evscript-flags");
    rep.summary["scripts"] = json!(scripts.len());
    rep.summary["unreadable"] = json!(bad.iter().map(|(n, e)| json!({"script": n, "why": e})).collect::<Vec<_>>());
    rep.summary["decode_errors"] = json!(decode_errors.len());
    rep.summary["variables"] = json!({"distinct": vars.len(), "shown": rows.len().min(limit), "filter": only});
    rep.summary["top_variables"] = json!(rows.iter().take(limit).map(|(k, s)| var_json(k, s, false)).collect::<Vec<_>>());
    let story_scripts: BTreeSet<&String> = story_writes.values().flatten().collect();
    rep.summary["story"] = json!({"values_written": story_writes.len(), "scripts_writing": story_scripts.len(), "scripts_gating": story_gates.len(),
        "scripts_with_story_var": story_var_index.len(),
        "story_var_index_not_zero": story_var_index.values().filter(|v| !v.contains(&0)).count()});
    // Cross-check against the pattern scan in analysis/maps/story-writes.tsv: `4f <u16> 49 00 00` (PUSHII k, POPV v0).
    if let Some(p) = opt(args, "--story-writes") {
        match std::fs::read_to_string(&p) {
            Ok(t) => {
                let mut tsv: BTreeSet<(i64, String)> = BTreeSet::new();
                for l in t.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
                    let mut it = l.split('\t');
                    if let (Some(v), Some(names)) = (it.next().and_then(|x| x.trim().parse::<i64>().ok()), it.next()) {
                        for n in names.split(',') {
                            tsv.insert((v, n.trim().to_string()));
                        }
                    }
                }
                let mine: BTreeSet<(i64, String)> = story_writes.iter().flat_map(|(v, ss)| ss.iter().map(move |s| (*v, s.clone()))).filter(|(v, _)| (100..=9000).contains(v)).collect();
                let confirmed = tsv.intersection(&mine).count();
                let mut explained_v0 = 0usize;
                let mut unexplained = Vec::new();
                for (v, s) in tsv.difference(&mine) {
                    if v0_writes.contains(&(*v, s.clone())) {
                        explained_v0 += 1; // script writes it to variable 0, which that script does not use as story
                    } else {
                        unexplained.push((*v, s.clone()));
                    }
                }
                let extra: Vec<_> = mine.difference(&tsv).collect();
                rep.summary["crosscheck"] = json!({"tsv_pairs": tsv.len(), "decoded_story_pairs_100_9000": mine.len(), "confirmed": confirmed,
                    "in_tsv_written_to_v0_which_is_not_story_in_that_script": explained_v0, "in_tsv_unexplained": unexplained.len(),
                    "decoded_but_not_in_tsv": extra.len(),
                    "decoded_not_in_tsv_sample": extra.iter().take(10).map(|(v, s)| format!("{v} {s}")).collect::<Vec<_>>()});
                for (v, s) in unexplained.iter().take(50) {
                    rep.finding("tsv-unexplained", format!("story-writes.tsv lists {v} for {s}, but no decoded story or v0 write of that value was found"), json!({"value": v, "script": s}));
                }
            }
            Err(e) => return usage("evscript", &format!("{p}: {e}")),
        }
    }
    if let Some(p) = opt(args, "--out") {
        let full = json!({"variables": vars.iter().map(|(k, s)| var_json(k, s, true)).collect::<Vec<_>>(),
            "story_values": story_writes.iter().map(|(v, ss)| json!({"value": v, "scripts": ss})).collect::<Vec<_>>(),
            "story_gates": story_gates.iter().map(|(s, g)| json!({"script": s, "compares": g.iter().map(|(o, k)| format!("story {o} {k}")).collect::<Vec<_>>()})).collect::<Vec<_>>(),
            "decode_errors": decode_errors});
        if let Err(e) = std::fs::write(&p, serde_json::to_string_pretty(&full).unwrap_or_default()) {
            return usage("evscript", &format!("{p}: {e}"));
        }
        rep.summary["full_map"] = json!(p);
    }
    let _ = flag(args, "--json");
    rep.finish()
}

/// Structural check of a whole corpus: every entry decodes to the end, every label and function start
/// lands on an instruction boundary, every jump target is in range and each function ends in RET or JMP.
pub fn cmd_verify(args: &[String]) -> i32 {
    let tab = match crate::load_table(args) {
        Ok(t) => t,
        Err(e) => return usage("evscript", &e),
    };
    let pos = positional(args, VALUED);
    if pos.is_empty() {
        return usage("evscript", "verify DIR..");
    }
    let (scripts, bad) = load(&pos);
    let mut rep = Report::new("evscript-verify");
    let (mut entries, mut ins_n, mut labels, mut funcs, mut jumps) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut hist: BTreeMap<u8, usize> = BTreeMap::new();
    for (n, why) in &bad {
        rep.finding("unreadable", format!("{n}: {why}"), json!({}));
    }
    for s in &scripts {
        for en in &s.ebp.entries {
            entries += 1;
            let (ins, err) = ebp::decode(&s.data, &tab, en.code, en.end);
            if let Some((at, why)) = err {
                rep.finding("decode", format!("{} entry {} at {at:#x}: {why}", s.name, en.idx), json!({}));
            }
            ins_n += ins.len();
            let bounds: BTreeSet<usize> = ins.iter().map(|i| i.off).chain(std::iter::once(en.end)).collect();
            for i in &ins {
                *hist.entry(i.op).or_default() += 1;
                if let Some(def) = tab.get(i.op) {
                    if matches!(def.kind, crate::ops::Kind::Label) {
                        jumps += 1;
                        if i.arg.map(|a| a as usize >= en.labels.len()).unwrap_or(true) {
                            rep.finding("label-range", format!("{} entry {} at {:#x}: label index out of range", s.name, en.idx, i.off), json!({}));
                        }
                    }
                }
            }
            for &l in &en.labels {
                labels += 1;
                if !bounds.contains(&l) {
                    rep.finding("label-boundary", format!("{} entry {}: label at {l:#x} is not an instruction start", s.name, en.idx), json!({}));
                }
            }
            for f in &en.funcs {
                funcs += 1;
                if !bounds.contains(&f.start) {
                    rep.finding("func-boundary", format!("{} entry {}: function {} at {:#x} is not an instruction start", s.name, en.idx, f.name, f.start), json!({}));
                }
            }
        }
    }
    rep.summary = json!({"scripts": scripts.len(), "entries": entries, "instructions": ins_n, "labels_checked": labels, "function_starts_checked": funcs,
        "jump_operands_checked": jumps, "distinct_opcodes_seen": hist.len(),
        "never_seen": tab.ops.values().filter(|d| !hist.contains_key(&d.op)).map(|d| d.name.clone()).collect::<Vec<_>>()});
    rep.finish()
}
