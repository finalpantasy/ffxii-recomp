// Conflict viewer: rebuilds the recomp's mods-report picture on the host from the mod folders alone (no archive,
// no game): which mods are on, who wins each file, and where mods overlap on a patch line, grouped per mod pair
// with a suggested fix. Mirrors src/mod_index.cpp and src/text_merge.cpp (rank, requires, conflicts, patches).
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let t = |d: &str| json!({"type": "string", "description": d});
    vec![
        ("mods_conflicts", "Show which mods are on, who wins each file, and every overlap between mods (identical, priority, operation, needs-patch), grouped per mod pair with a suggested fix", s(json!({"disable": json!({"type":"array","description":"mod ids to treat as off"})}), &[])),
        ("mods_patch_new", "Create a compatibility patch mod (patches = a, b) that ranks above both mods; you then put the merged lines in it", s(json!({"a": t("first mod id"), "b": t("second mod id"), "id": t("new mod id (default a-b-patch)")}), &["a", "b"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "mods_conflicts" => ctx.mods().and_then(|m| {
            let off: Vec<String> = a["disable"].as_array().map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            Ok(report(&m.root, &off))
        }),
        "mods_patch_new" => patch_new(ctx, a),
        _ => return None,
    })
}

// --- mod.ini ----------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct ModIni {
    pub id: String,
    pub name: String,
    pub version: String,
    pub priority: i64,
    pub enabled: bool,
    pub requires: Vec<(String, Option<String>)>,
    pub conflicts: Vec<String>,
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub patches: Vec<String>,
    pub dir: PathBuf,
    /// every key = value line in file order (settings repeat)
    pub keys: Vec<(String, String)>,
}

impl ModIni {
    pub fn get(&self, k: &str) -> Option<&str> { self.keys.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str()) }
}

fn list(v: &str) -> Vec<String> { v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect() }

pub fn parse_ini(text: &str, dir: &Path) -> ModIni {
    let mut m = ModIni { enabled: true, dir: dir.to_path_buf(), id: dir.file_name().map(|s| s.to_string_lossy().into()).unwrap_or_default(), ..Default::default() };
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('#') || l.starts_with(';') { continue; }
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim().to_string(), v.trim().to_string());
        match k.as_str() {
            "id" => m.id = v.clone(),
            "name" => m.name = v.clone(),
            "version" => m.version = v.clone(),
            "priority" => m.priority = v.parse().unwrap_or(0),
            "enabled" => m.enabled = !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"),
            "requires" => m.requires = list(&v).into_iter().map(|r| match r.find(">=") { Some(i) => (r[..i].trim().to_string(), Some(r[i + 2..].trim().to_string())), None => (r, None) }).collect(),
            "conflicts" => m.conflicts = list(&v),
            "load_after" => m.load_after = list(&v),
            "load_before" => m.load_before = list(&v),
            "patches" => m.patches = list(&v),
            _ => {}
        }
        m.keys.push((k, v));
    }
    m
}

pub fn load_mods(root: &Path) -> Vec<ModIni> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            if let Ok(t) = std::fs::read_to_string(e.path().join("mod.ini")) { v.push(parse_ini(&t, &e.path())); }
        }
    }
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

pub fn version_ge(have: &str, need: &str) -> bool {
    let p = |s: &str| -> Vec<u64> { s.split('.').map(|x| x.trim().parse().unwrap_or(0)).collect() };
    let (a, b) = (p(have), p(need));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y { return x > y; }
    }
    true
}

/// Which mods are on and why not (requires cascade, declared conflicts, patch mods whose targets are off).
pub fn resolve(mods: &[ModIni], extra_off: &[String]) -> BTreeMap<String, Option<String>> {
    let mut st: BTreeMap<String, Option<String>> = mods.iter().map(|m| (m.id.clone(), if !m.enabled || extra_off.contains(&m.id) { Some("turned off".to_string()) } else { None })).collect();
    let by: BTreeMap<&str, &ModIni> = mods.iter().map(|m| (m.id.as_str(), m)).collect();
    let rk = ranks(mods);
    loop {
        let mut changed = false; let mut kill: Vec<(String, String)> = Vec::new();
        for m in mods {
            if st[&m.id].is_some() { continue; }
            let mut why = None;
            for (r, ver) in &m.requires {
                match by.get(r.as_str()) {
                    None => why = Some(format!("requires {r}, which is missing")),
                    Some(o) if st[&o.id].is_some() => why = Some(format!("requires {r}, which is off")),
                    Some(o) => if let Some(v) = ver { if !version_ge(&o.version, v) { why = Some(format!("requires {r} >= {v}, found {}", o.version)); } },
                }
                if why.is_some() { break; }
            }
            if why.is_none() {
                for p in &m.patches {
                    if by.get(p.as_str()).map_or(true, |o| st[&o.id].is_some()) { why = Some(format!("patch mod: {p} is not active")); break; }
                }
            }
            if why.is_none() {
                for c in &m.conflicts {
                    if let Some(o) = by.get(c.as_str()) {
                        if st[&o.id].is_none() { if rk[&m.id] > rk[&o.id] { why = Some(format!("conflicts with {c}, which ranks higher")); break; } else { kill.push((o.id.clone(), format!("conflicts with {}, which ranks higher", m.id))); } }
                    }
                }
            }
            if let Some(w) = why { st.insert(m.id.clone(), Some(w)); changed = true; }
            else if let Some((o, w)) = kill.pop() { st.insert(o, Some(w)); changed = true; }
        }
        if !changed { return st; }
    }
}

/// Rank position per mod id: 0 is the winner. Higher priority first, then smaller id; a patch mod ranks above the
/// mods it patches; load_after/load_before then reorder pairs.
pub fn ranks(mods: &[ModIni]) -> BTreeMap<String, usize> {
    let prio = |m: &ModIni| -> i64 {
        let mut p = m.priority * 2;
        for t in &m.patches { if let Some(o) = mods.iter().find(|o| &o.id == t) { p = p.max(o.priority * 2 + 1); } }
        p
    };
    let mut order: Vec<&ModIni> = mods.iter().collect();
    order.sort_by(|a, b| prio(b).cmp(&prio(a)).then(a.id.cmp(&b.id)));
    let mut ids: Vec<String> = order.iter().map(|m| m.id.clone()).collect();
    // "A load_after B": A loads later, so A outranks B. Settle with a few passes.
    for _ in 0..mods.len() + 1 {
        let mut moved = false;
        for m in mods {
            let pairs = m.load_after.iter().map(|b| (m.id.clone(), b.clone())).chain(m.load_before.iter().map(|b| (b.clone(), m.id.clone())));
            for (hi, lo) in pairs {
                let (Some(h), Some(l)) = (ids.iter().position(|x| *x == hi), ids.iter().position(|x| *x == lo)) else { continue };
                if h > l { let x = ids.remove(h); ids.insert(l, x); moved = true; }
            }
        }
        if !moved { break; }
    }
    ids.into_iter().enumerate().map(|(i, id)| (id, i)).collect()
}

// --- overlaps ---------------------------------------------------------------------------------------------------

fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, base, out); } else if let Ok(r) = p.strip_prefix(base) { out.push(r.to_string_lossy().replace('\\', "/")); }
        }
    }
}

fn op_of(l: &str) -> &'static str {
    for op in ["=?", "+=", "-=", "*=", "|=", "&~=", "="] {
        if l.contains(&format!(" {op} ")) { return op; }
    }
    ""
}

pub fn report(root: &Path, extra_off: &[String]) -> Value {
    let mods = load_mods(root);
    let st = resolve(&mods, extra_off);
    let rk = ranks(&mods);
    let on: Vec<&ModIni> = mods.iter().filter(|m| st[&m.id].is_none()).collect();
    let mut ranked: Vec<&&ModIni> = on.iter().collect();
    ranked.sort_by_key(|m| rk[&m.id]);
    let winner = |ids: &[String]| -> String { ids.iter().min_by_key(|i| rk[*i]).cloned().unwrap_or_default() };

    // files: path (lowercase) -> mods holding a whole copy
    let mut whole: BTreeMap<String, Vec<(String, PathBuf)>> = BTreeMap::new();
    // patch lines: archive path -> key -> (mod, line)
    let mut lines: BTreeMap<String, BTreeMap<String, Vec<(String, String)>>> = BTreeMap::new();
    for m in &on {
        let mut f = vec![];
        walk(&m.dir.join("files"), &m.dir.join("files"), &mut f);
        for p in f { whole.entry(p.to_lowercase()).or_default().push((m.id.clone(), m.dir.join("files").join(&p))); }
        let mut f = vec![];
        walk(&m.dir.join("patch"), &m.dir.join("patch"), &mut f);
        for p in f {
            let Some(arch) = p.strip_suffix(".txt") else { continue };
            let Ok(t) = std::fs::read_to_string(m.dir.join("patch").join(&p)) else { continue };
            for l in t.lines() {
                let l = l.trim();
                if l.is_empty() || l.starts_with('#') { continue; }
                lines.entry(arch.to_lowercase()).or_default().entry(crate::modfs::line_key(l)).or_default().push((m.id.clone(), l.to_string()));
            }
        }
    }

    let mut overlaps: Vec<Value> = vec![];
    let mut files: Vec<Value> = vec![];
    for (p, holders) in &whole {
        let ids: Vec<String> = holders.iter().map(|h| h.0.clone()).collect();
        let w = winner(&ids);
        files.push(json!({"path": p, "winner": w, "mods": ids}));
        let patched: Vec<String> = lines.get(p).map(|k| k.values().flatten().map(|(m, _)| m.clone()).collect::<BTreeSet<_>>().into_iter().collect()).unwrap_or_default();
        if holders.len() > 1 {
            let first = std::fs::read(&holders[0].1).ok();
            let same = holders.iter().all(|h| std::fs::read(&h.1).ok() == first);
            overlaps.push(json!({"path": p, "key": null, "kind": if same { "identical" } else { "priority" }, "mods": ids, "winner": w,
                "detail": if same { "same bytes in each copy" } else { "whole-file copies differ; the higher-ranked copy is used" }}));
        }
        for pm in patched {
            if !ids.contains(&pm) {
                let mut mm = ids.clone();
                mm.push(pm);
                overlaps.push(json!({"path": p, "key": null, "kind": "needs-patch", "mods": mm, "winner": winner(&mm), "detail": "one mod replaces the whole file while another patches lines in it"}));
            }
        }
    }
    for (p, keys) in &lines {
        for (k, v) in keys {
            let ids: BTreeSet<String> = v.iter().map(|x| x.0.clone()).collect();
            if ids.len() < 2 { continue; }
            let ids: Vec<String> = ids.into_iter().collect();
            let same = v.iter().all(|x| x.1 == v[0].1);
            let ops: BTreeSet<&str> = v.iter().map(|x| op_of(&x.1)).collect();
            let kind = if same { "identical" } else if ops.iter().any(|o| matches!(*o, "=?" | "+=" | "-=" | "*=" | "|=" | "&~=")) { "operation" } else if ops.contains("") { "needs-patch" } else { "priority" };
            let detail = v.iter().map(|x| format!("{}: {}", x.0, x.1)).collect::<Vec<_>>().join(" | ");
            overlaps.push(json!({"path": p, "key": k, "kind": kind, "mods": ids, "winner": winner(&ids), "detail": detail}));
        }
    }

    // per pair
    let mut pairs: BTreeMap<(String, String), Vec<&Value>> = BTreeMap::new();
    for o in &overlaps {
        let ids: Vec<String> = o["mods"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        for i in 0..ids.len() { for j in i + 1..ids.len() { pairs.entry((ids[i].clone(), ids[j].clone())).or_default().push(o); } }
    }
    let pairs_json: Vec<Value> = pairs.iter().map(|((a, b), os)| {
        let kinds: BTreeSet<&str> = os.iter().map(|o| o["kind"].as_str().unwrap()).collect();
        let (hi, lo) = if rk[a] < rk[b] { (a, b) } else { (b, a) };
        let patch_exists = mods.iter().any(|m| m.patches.contains(a) && m.patches.contains(b));
        let fix = if kinds.len() == 1 && kinds.contains("identical") { "nothing to do: both mods make the same change".to_string() }
            else if patch_exists { "a compatibility patch for this pair exists; keep it enabled".to_string() }
            else if kinds.contains("needs-patch") || kinds.contains("operation") { format!("write a compatibility patch mod: mods_patch_new a={a} b={b} (sets patches = {a}, {b}), then put the merged lines in it") }
            else { format!("{hi} already wins; to let {lo} win instead, raise its priority above {} (currently {})", mods.iter().find(|m| &m.id == hi).map_or(0, |m| m.priority), mods.iter().find(|m| &m.id == lo).map_or(0, |m| m.priority)) };
        json!({"a": a, "b": b, "count": os.len(), "kinds": kinds, "higher_ranked": hi, "suggestion": fix})
    }).collect();

    json!({
        "mods": mods.iter().map(|m| json!({"id": m.id, "version": m.version, "priority": m.priority, "on": st[&m.id].is_none(), "reason": st[&m.id], "rank": rk[&m.id]})).collect::<Vec<_>>(),
        "order": ranked.iter().map(|m| m.id.clone()).collect::<Vec<_>>(),
        "files": files, "overlaps": overlaps, "pairs": pairs_json,
        "conflict_free": overlaps.iter().all(|o| o["kind"] == "identical"),
        "note": "built from mod folders only: text strings in whole-file copies are not diffed against the archive, so a whole copy overlap shows as priority/needs-patch at file level"
    })
}

fn patch_new(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (x, y) = (a["a"].as_str().ok_or("a: first mod id")?, a["b"].as_str().ok_or("b: second mod id")?);
    if x == y { return Err("pick two different mods".into()); }
    let mods = ctx.mods()?;
    let all = load_mods(&mods.root);
    let get = |id: &str| all.iter().find(|m| m.id == id).ok_or_else(|| format!("no mod '{id}' in {}", mods.root.display()));
    let (ma, mb) = (get(x)?, get(y)?);
    let id = a["id"].as_str().map(str::to_string).unwrap_or_else(|| format!("{x}-{y}-patch"));
    if mods.dir(&id)?.join("mod.ini").exists() { return Err(format!("mod '{id}' already exists")); }
    let d = mods.ensure(&id, Some(&format!("{} + {} compatibility", ma.name_or_id(), mb.name_or_id())), None, Some(&format!("Makes {x} and {y} work together")))?;
    let prio = ma.priority.max(mb.priority) + 1;
    let ini = std::fs::read_to_string(d.join("mod.ini")).map_err(|e| e.to_string())?.replace("priority = 0", &format!("priority = {prio}"));
    std::fs::write(d.join("mod.ini"), format!("{ini}patches = {x}, {y}\nrequires = {x}, {y}\n")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(d.join("patch")).map_err(|e| e.to_string())?;
    Ok(json!({"id": id, "dir": d.display().to_string(), "patches": [x, y], "priority": prio, "next": "add the merged patch lines under <mod>/patch/<archive path>.txt"}))
}

impl ModIni { fn name_or_id(&self) -> &str { if self.name.is_empty() { &self.id } else { &self.name } } }

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ffxii-mod-cf-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    pub fn mkmod(root: &Path, id: &str, ini: &str, patches: &[(&str, &str)], files: &[(&str, &[u8])]) {
        let d = root.join(id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("mod.ini"), format!("id = {id}\nname = {id}\nversion = 1.0\n{ini}")).unwrap();
        for (p, t) in patches { let f = d.join("patch").join(format!("{p}.txt")); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, t).unwrap(); }
        for (p, b) in files { let f = d.join("files").join(p); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, b).unwrap(); }
    }
    fn ctx(root: &Path) -> Ctx { Ctx::new(Some("Z:/none/none.vbf"), Some(root.to_str().unwrap())) }
    const P: &str = "ps2data/image/ff12/test_battle/us/binaryfile/battle_pack.bin";

    #[test]
    fn mods_conflicts_classifies_overlaps_and_pairs() {
        let r = tmp("conf");
        mkmod(&r, "alpha", "priority = 5\n", &[(P, "s 1 = Hello\ns 2 = Same\np 13 r 1 0x1A u8 *= 2\np 13 r 2 0x1A u8 = 9\n")], &[("a/b.bin", b"one")]);
        mkmod(&r, "beta", "priority = 1\n", &[(P, "s 1 = Hi\ns 2 = Same\np 13 r 1 0x1A u8 += 3\np 13 r 2 0x1A u8 = 4\n")], &[("A/B.bin", b"two")]);
        mkmod(&r, "gamma", "requires = missing\n", &[], &[]);
        let o = call(&mut ctx(&r), "mods_conflicts", &json!({})).unwrap().unwrap();
        let ov = o["overlaps"].as_array().unwrap();
        let kind = |k: &str| ov.iter().find(|x| x["key"] == k).unwrap()["kind"].as_str().unwrap().to_string();
        assert_eq!(kind("s 1"), "priority");
        assert_eq!(kind("s 2"), "identical");
        assert_eq!(kind("p 13 r 1 0x1A u8"), "operation");
        assert_eq!(kind("p 13 r 2 0x1A u8"), "priority");
        assert_eq!(ov.iter().find(|x| x["key"] == "s 1").unwrap()["winner"], "alpha");
        assert!(ov.iter().any(|x| x["path"] == "a/b.bin" && x["kind"] == "priority"), "case-insensitive file overlap");
        let g = o["mods"].as_array().unwrap().iter().find(|m| m["id"] == "gamma").unwrap();
        assert_eq!(g["on"], false);
        assert!(g["reason"].as_str().unwrap().contains("missing"));
        let pair = &o["pairs"][0];
        assert!(pair["suggestion"].as_str().unwrap().contains("mods_patch_new"), "operation overlap needs a patch mod: {pair}");
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn mods_conflicts_requires_cascade_conflicts_and_patch_rank() {
        let r = tmp("rules");
        mkmod(&r, "base", "version = 1.0\n", &[], &[]);
        mkmod(&r, "needs-new", "requires = base>=2.0\n", &[], &[]);
        mkmod(&r, "foe1", "priority = 3\nconflicts = foe2\n", &[], &[]);
        mkmod(&r, "foe2", "priority = 1\n", &[], &[]);
        mkmod(&r, "fix", "patches = foe1, base\npriority = 0\n", &[], &[]);
        let o = report(&r, &[]);
        let m = |id: &str| o["mods"].as_array().unwrap().iter().find(|m| m["id"] == id).unwrap().clone();
        assert_eq!(m("needs-new")["on"], false);
        assert_eq!(m("foe2")["on"], false, "lower-ranked side of a conflict goes off");
        assert_eq!(m("foe1")["on"], true);
        assert!(m("fix")["rank"].as_u64().unwrap() < m("foe1")["rank"].as_u64().unwrap(), "patch mod ranks above its targets");
        let o = report(&r, &["base".to_string()]);
        assert_eq!(o["mods"].as_array().unwrap().iter().find(|m| m["id"] == "fix").unwrap()["on"], false, "patch mod follows its targets");
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn mods_patch_new_makes_a_patch_mod_that_clears_the_pair() {
        let r = tmp("pnew");
        mkmod(&r, "alpha", "priority = 5\n", &[], &[]);
        mkmod(&r, "beta", "priority = 7\n", &[], &[]);
        let mut c = ctx(&r);
        let o = call(&mut c, "mods_patch_new", &json!({"a":"alpha","b":"beta"})).unwrap().unwrap();
        assert_eq!(o["id"], "alpha-beta-patch");
        let t = std::fs::read_to_string(r.join("alpha-beta-patch/mod.ini")).unwrap();
        assert!(t.contains("patches = alpha, beta") && t.contains("priority = 8"), "{t}");
        assert!(call(&mut c, "mods_patch_new", &json!({"a":"alpha","b":"beta"})).unwrap().is_err(), "does not overwrite");
        assert!(call(&mut c, "mods_patch_new", &json!({"a":"alpha","b":"nope"})).unwrap().is_err());
        let rep = report(&r, &[]);
        assert_eq!(rep["mods"].as_array().unwrap().iter().find(|m| m["id"] == "alpha-beta-patch").unwrap()["rank"], 0);
        let _ = std::fs::remove_dir_all(r);
    }
}
