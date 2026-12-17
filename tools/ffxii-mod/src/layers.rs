//! Mods as layers: the data tables Mod Studio shows as grids, merged from the vanilla archive and the
//! battle_pack patch lines of every visible mod, with per-field blame. The merge follows the recomp's
//! rules (src/text_merge.cpp): sets go to the highest-ranked mod, `=?` only applies while the field is
//! still original, then relative operations apply lowest rank first. Formulas, CSV/JSON import and
//! inspector edits all become ordinary patch lines in one mod, so nothing here is destructive.
use crate::game::{self, Game};
use crate::modfs::Mods;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct Col {
    pub name: &'static str,
    pub off: usize,
    pub ty: &'static str,
    pub help: &'static str,
}

const PRICE13: Col = Col { name: "price", off: 0x12, ty: "u16", help: "Shop price in gil" };
const ATTACK: Col = Col { name: "attack", off: 0x1A, ty: "u8", help: "Weapon attack power" };
const EVADE: Col = Col { name: "evade", off: 0x1D, ty: "u8", help: "Weapon evade" };
const DEFENSE: Col = Col { name: "defense", off: 0x18, ty: "u8", help: "Defense (shield evade for shields)" };
const MRES: Col = Col { name: "magick_resist", off: 0x19, ty: "u8", help: "Magick resist" };

const MP: Col = Col { name: "mp", off: 0xA, ty: "u8", help: "MP cost before licenses" };
const POWER: Col = Col { name: "power", off: 0x10, ty: "u8", help: "Strength of damage or healing" };
const CHANCE: Col = Col { name: "chance", off: 0x12, ty: "u8", help: "Percent chance of its status or effect (0: none or not used)" };
const RADIUS: Col = Col { name: "radius", off: 0x6, ty: "u8", help: "Area of effect around the target (0: one target)" };
const ELEMENT: Col = Col { name: "element", off: 0x13, ty: "u8", help: "Element bits: 1 fire, 2 lightning, 4 ice, 8 earth, 16 water, 32 wind, 64 holy, 128 dark" };

/// Section 14 (abilities, 60-byte records by action id): the record ranges of the two ability tables.
pub const MAGICKS: i32 = 100;
pub const TECHNICKS: i32 = 101;

/// (key, label, section, gear slot, ability range or -1, columns)
pub const TABLES: &[(&str, &str, usize, i32, &[Col])] = &[
    ("consumables", "Consumables", 18, -1, &[Col { name: "price", off: 0x0A, ty: "u16", help: "Shop price in gil" }]),
    ("weapons", "Weapons", 13, 0, &[PRICE13, ATTACK, EVADE]),
    ("offhand", "Shields & ammo", 13, 1, &[PRICE13, DEFENSE, MRES]),
    ("head", "Head", 13, 2, &[PRICE13, DEFENSE, MRES]),
    ("body", "Body", 13, 3, &[PRICE13, DEFENSE, MRES]),
    ("accessories", "Accessories", 13, 4, &[PRICE13]),
    ("magicks", "Magicks", 14, MAGICKS, &[MP, POWER, CHANCE, RADIUS, ELEMENT]),
    ("technicks", "Technicks", 14, TECHNICKS, &[POWER, CHANCE, RADIUS]),
    ("licenses", "Licenses", 12, -1, &[Col { name: "cost", off: 0x4, ty: "u8", help: "LP cost" }]),
];

pub fn table(key: &str) -> Result<&'static (&'static str, &'static str, usize, i32, &'static [Col]), String> {
    TABLES.iter().find(|t| t.0 == key).ok_or_else(|| format!("no table '{key}'; tables: {}", TABLES.iter().map(|t| t.0).collect::<Vec<_>>().join(", ")))
}

#[derive(Clone)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub priority: i64,
    pub enabled: bool,
    pub dir: std::path::PathBuf,
}

/// Mods in rank order, lowest first (priority, then the larger id loses ties like the recomp).
pub fn layers(mods: &Mods) -> Vec<Layer> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(&mods.root) {
        for e in rd.flatten() {
            let Ok(s) = std::fs::read_to_string(e.path().join("mod.ini")) else { continue };
            let get = |k: &str| s.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k).map(|(_, b)| b.trim().to_string()));
            v.push(Layer {
                id: get("id").unwrap_or_else(|| e.file_name().to_string_lossy().into()),
                name: get("name").unwrap_or_default(),
                priority: get("priority").and_then(|p| p.parse().ok()).unwrap_or(0),
                enabled: get("enabled").map(|e| !matches!(e.to_lowercase().as_str(), "0" | "false" | "no" | "off")).unwrap_or(true),
                dir: e.path(),
            });
        }
    }
    v.sort_by(|a, b| a.priority.cmp(&b.priority).then(b.id.cmp(&a.id)));
    v
}

/// One parsed `p` line for a section/record/offset.
#[derive(Clone, Debug)]
pub struct Op {
    pub sec: usize,
    pub rec: usize,
    pub off: usize,
    pub op: String,
    pub val: f64,
}

pub fn parse_line(l: &str) -> Option<Op> {
    let w: Vec<&str> = l.split_whitespace().collect();
    if w.len() != 8 || w[0] != "p" || w[2] != "r" {
        return None;
    }
    let num = |s: &str| crate::items::parse_int(s);
    Some(Op { sec: w[1].parse().ok()?, rec: w[3].parse().ok()?, off: num(w[4])? as usize, op: w[6].to_string(), val: w[7].parse().ok()? })
}

fn layer_ops(l: &Layer, target: &str) -> Vec<Op> {
    std::fs::read_to_string(l.dir.join("patch").join(format!("{target}.txt"))).map(|s| s.lines().filter_map(parse_line).collect()).unwrap_or_default()
}

fn read_int(rec: &[u8], off: usize, ty: &str) -> i64 {
    match ty {
        "u8" => rec[off] as i64,
        "u16" => u16::from_le_bytes([rec[off], rec[off + 1]]) as i64,
        _ => u32::from_le_bytes(rec[off..off + 4].try_into().unwrap()) as i64,
    }
}

fn clamp(ty: &str, v: f64) -> i64 {
    let hi = match ty {
        "u8" => 255.0,
        "u16" => 65535.0,
        _ => 4294967295.0,
    };
    v.round().clamp(0.0, hi) as i64
}

pub struct Cell {
    pub vanilla: i64,
    pub value: i64,
    pub by: Vec<(String, String)>, // (mod, "= 5" / "*= 1.5")
    pub over: Vec<(String, String)>, // sets of other layers that a higher layer replaced with another value
}

pub struct Row {
    pub id: u16,
    pub rec: usize,
    pub name: String,
    pub cells: Vec<Cell>,
}

/// The merged table. `visible`: mod ids to include (None: every enabled mod).
pub fn merged(g: &mut Game, data: &crate::gamedata::Data, mods: &Mods, key: &str, visible: Option<&[String]>) -> Result<Vec<Row>, String> {
    let t = table(key)?;
    let secs = g.pack()?;
    let s = &secs[t.2];
    let (start, count, size) = game::st2e(s).ok_or("section is not an st2e table")?;
    let ids: Vec<(u16, usize, String)> = match (t.2, t.3) {
        (18, _) => (0..0x40usize.min(count)).map(|r| (r as u16, r, String::new())).collect(),
        (12, _) => data.licenses.iter().map(|l| (l.index as u16, l.index, l.name.clone())).collect(),
        // Ids as saves and shops use them: magicks 0x3000 + n, technicks 0x4000 + n.
        (14, MAGICKS) => (0..=0x50usize).map(|r| (0x3000 + r as u16, r, data.action_name(r as u16))).collect(),
        (14, _) => (0x9E..=0xB5usize).map(|r| (0x4000 + (r - 0x9E) as u16, r, data.action_name(r as u16))).collect(),
        (_, slot) => data.gear.iter().filter(|x| x.slot as i32 == slot).map(|x| (x.id, (x.id - 0x1000) as usize, x.name.clone())).collect(),
    };
    let target = crate::items::pack_targets(g).into_iter().next().unwrap_or_default();
    let ls: Vec<(Layer, Vec<Op>)> = layers(mods)
        .into_iter()
        .filter(|l| match visible {
            Some(v) => v.iter().any(|x| x == &l.id),
            None => l.enabled,
        })
        .map(|l| {
            let o = layer_ops(&l, &target).into_iter().filter(|o| o.sec == t.2).collect();
            (l, o)
        })
        .collect();
    let mut rows = vec![];
    for (id, rec, name) in ids {
        if rec >= count {
            continue;
        }
        let bytes = &s[start + rec * size..start + (rec + 1) * size];
        let name = if name.is_empty() { g.name(id) } else { name };
        if name.is_empty() || name.starts_with('#') {
            continue;
        }
        let cells = t
            .4
            .iter()
            .map(|c| {
                let vanilla = read_int(bytes, c.off, c.ty);
                let mut value = vanilla as f64;
                let mut by: Vec<(String, String)> = vec![];
                let mut over = vec![];
                let mine = |o: &&Op| o.rec == rec && o.off == c.off;
                for (l, ops) in &ls {
                    for o in ops.iter().filter(mine).filter(|o| o.op == "=") {
                        value = o.val;
                        let set = format!("= {}", o.val);
                        for old in by.extract_if(.., |(_, op)| op.starts_with("= ")) {
                            if old.0 != l.id && old.1 != set {
                                over.push(old);
                            }
                        }
                        by.push((l.id.clone(), set));
                    }
                }
                for (l, ops) in &ls {
                    for o in ops.iter().filter(mine).filter(|o| o.op == "=?") {
                        if value == vanilla as f64 {
                            value = o.val;
                            by.push((l.id.clone(), format!("=? {}", o.val)));
                        }
                    }
                }
                for (l, ops) in &ls {
                    for o in ops.iter().filter(mine).filter(|o| !o.op.starts_with('=')) {
                        let v = value as i64;
                        value = match o.op.as_str() {
                            "+=" => value + o.val,
                            "-=" => value - o.val,
                            "*=" => value * o.val,
                            "|=" => (v | o.val as i64) as f64,
                            "&~=" => (v & !(o.val as i64)) as f64,
                            _ => value,
                        };
                        value = clamp(c.ty, value) as f64;
                        by.push((l.id.clone(), format!("{} {}", o.op, o.val)));
                    }
                }
                Cell { vanilla, value: clamp(c.ty, value), by, over }
            })
            .collect();
        rows.push(Row { id, rec, name, cells });
    }
    Ok(rows)
}

pub fn rows_json(key: &str, rows: &[Row]) -> Value {
    let t = table(key).unwrap();
    json!({
        "table": key, "label": t.1, "section": t.2,
        "columns": t.4.iter().map(|c| json!({"name": c.name, "type": c.ty, "offset": format!("{:#x}", c.off), "help": c.help})).collect::<Vec<_>>(),
        "rows": rows.iter().map(|r| json!({
            "id": format!("{:04X}", r.id), "rec": r.rec, "name": r.name,
            "cells": r.cells.iter().map(|c| json!({"vanilla": c.vanilla, "value": c.value, "by": c.by.iter().map(|(m, o)| json!({"mod": m, "op": o})).collect::<Vec<_>>(), "over": c.over.iter().map(|(m, o)| json!({"mod": m, "op": o})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// `price *= 1.5 where attack > 40 and name ~ sword` -> (column, op, value, conditions).
pub struct Formula {
    pub col: String,
    pub op: String,
    pub val: f64,
    pub conds: Vec<(String, String, String)>,
}

pub fn parse_formula(s: &str) -> Result<Formula, String> {
    let (lhs, rest) = match s.to_lowercase().find(" where ") {
        Some(i) => (s[..i].trim().to_string(), Some(s[i + 7..].trim().to_string())),
        None => (s.trim().to_string(), None),
    };
    let (col, op, val) = ["*=", "+=", "-=", "=?", "="]
        .iter()
        .find_map(|op| lhs.find(op).map(|i| (lhs[..i].trim().to_string(), op.to_string(), lhs[i + op.len()..].trim().to_string())))
        .ok_or("a formula looks like: price *= 1.5 where attack > 40")?;
    let val: f64 = val.parse().map_err(|_| format!("'{val}' is not a number"))?;
    let mut conds = vec![];
    if let Some(r) = rest {
        for part in r.split(" and ") {
            let part = part.trim();
            let (a, op, b) = [">=", "<=", "!=", "=", ">", "<", "~"]
                .iter()
                .find_map(|op| part.find(op).map(|i| (part[..i].trim().to_lowercase(), op.to_string(), part[i + op.len()..].trim().to_lowercase())))
                .ok_or_else(|| format!("condition '{part}': use field > 40, name ~ text, kind = weapons"))?;
            conds.push((a, op, b));
        }
    }
    Ok(Formula { col, op, val, conds })
}

fn matches(f: &Formula, key: &str, cols: &[Col], r: &Row) -> bool {
    f.conds.iter().all(|(a, op, b)| {
        let text = match a.as_str() {
            "name" => Some(r.name.to_lowercase()),
            "kind" | "table" => Some(key.to_string()),
            "id" => Some(format!("{:04x}", r.id)),
            _ => None,
        };
        if let Some(t) = text {
            return match op.as_str() {
                "~" => t.contains(b.as_str()),
                "!=" => &t != b,
                _ => &t == b,
            };
        }
        let Some(k) = cols.iter().position(|c| c.name == a) else { return false };
        let (v, w) = (r.cells[k].value as f64, b.parse::<f64>().unwrap_or(f64::NAN));
        match op.as_str() {
            ">=" => v >= w,
            "<=" => v <= w,
            ">" => v > w,
            "<" => v < w,
            "!=" => v != w,
            "~" => v.to_string().contains(b.as_str()),
            _ => v == w,
        }
    })
}

/// Patch lines a formula makes for the matching rows (restricted to `only` record numbers if given).
pub fn formula_lines(key: &str, rows: &[Row], f: &Formula, only: Option<&[usize]>) -> Result<Vec<String>, String> {
    let t = table(key)?;
    let c = t.4.iter().find(|c| c.name == f.col).ok_or_else(|| format!("table {key} has no column '{}'; columns: {}", f.col, t.4.iter().map(|c| c.name).collect::<Vec<_>>().join(", ")))?;
    Ok(rows
        .iter()
        .filter(|r| only.is_none_or(|o| o.contains(&r.rec)))
        .filter(|r| matches(f, key, t.4, r))
        .map(|r| format!("p {} r {} {:#x} {} {} {}", t.2, r.rec, c.off, c.ty, f.op, f.val))
        .collect())
}

pub fn csv(key: &str, rows: &[Row]) -> String {
    let t = table(key).unwrap();
    let mut s = format!("id,name,{}\n", t.4.iter().map(|c| c.name).collect::<Vec<_>>().join(","));
    for r in rows {
        s += &format!("{:04X},\"{}\",{}\n", r.id, r.name.replace('"', "\"\""), r.cells.iter().map(|c| c.value.to_string()).collect::<Vec<_>>().join(","));
    }
    s
}

/// Set lines for every cell of `text` (CSV with an id column, or the JSON rows_json writes) that differs from the merged value.
pub fn import_lines(key: &str, rows: &[Row], text: &str) -> Result<Vec<String>, String> {
    let t = table(key)?;
    let mut want: Vec<(String, String, i64)> = vec![];
    if text.trim_start().starts_with('{') || text.trim_start().starts_with('[') {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("json: {e}"))?;
        let arr = v.get("rows").cloned().unwrap_or(v);
        for r in arr.as_array().ok_or("json: expected rows")? {
            let id = r["id"].as_str().unwrap_or("").to_uppercase();
            for (k, c) in t.4.iter().enumerate() {
                let x = r.get(c.name).and_then(Value::as_i64).or_else(|| r["cells"][k]["value"].as_i64());
                if let Some(x) = x {
                    want.push((id.clone(), c.name.to_string(), x));
                }
            }
        }
    } else {
        let mut lines = text.lines();
        let head: Vec<String> = lines.next().ok_or("csv: empty")?.split(',').map(|h| h.trim().to_lowercase()).collect();
        let idc = head.iter().position(|h| h == "id").ok_or("csv: needs an id column")?;
        for l in lines.filter(|l| !l.trim().is_empty()) {
            let f = split_csv(l);
            for (k, h) in head.iter().enumerate() {
                if let (Some(c), Some(x)) = (t.4.iter().find(|c| c.name == h), f.get(k).and_then(|x| x.trim().parse::<i64>().ok())) {
                    want.push((f[idc].trim().to_uppercase(), c.name.to_string(), x));
                }
            }
        }
    }
    let mut out = vec![];
    for (id, col, x) in want {
        let Some(r) = rows.iter().find(|r| format!("{:04X}", r.id) == id) else { continue };
        let k = t.4.iter().position(|c| c.name == col).unwrap();
        if r.cells[k].value != x {
            let c = &t.4[k];
            out.push(format!("p {} r {} {:#x} {} = {}", t.2, r.rec, c.off, c.ty, x));
        }
    }
    Ok(out)
}

fn split_csv(l: &str) -> Vec<String> {
    let (mut v, mut cur, mut q) = (vec![], String::new(), false);
    let mut it = l.chars().peekable();
    while let Some(ch) = it.next() {
        match ch {
            '"' if q && it.peek() == Some(&'"') => {
                cur.push('"');
                it.next();
            }
            '"' => q = !q,
            ',' if !q => v.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    v.push(cur);
    v
}

/// Every data field some visible layer touches, with each layer's operation; `conflict` when two layers set it differently.
pub fn diff(g: &mut Game, data: &crate::gamedata::Data, mods: &Mods, visible: Option<&[String]>) -> Result<Value, String> {
    let mut out = vec![];
    for t in TABLES {
        let rows = merged(g, data, mods, t.0, visible)?;
        for r in &rows {
            for (k, c) in r.cells.iter().enumerate() {
                if c.by.is_empty() {
                    continue;
                }
                out.push(json!({
                    "table": t.0, "id": format!("{:04X}", r.id), "name": r.name, "field": t.4[k].name,
                    "vanilla": c.vanilla, "value": c.value,
                    "layers": c.by.iter().map(|(m, o)| json!({"mod": m, "op": o})).collect::<Vec<_>>(),
                    "over": c.over.iter().map(|(m, o)| json!({"mod": m, "op": o})).collect::<Vec<_>>(),
                    "conflict": !c.over.is_empty(),
                }));
            }
        }
    }
    // Whole files that more than one layer ships (the higher one wins; the other's changes are lost).
    let mut files: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for l in layers(mods).into_iter().filter(|l| visible.map(|v| v.contains(&l.id)).unwrap_or(l.enabled)) {
        let base = l.dir.join("files");
        for p in walk(&base) {
            let rel = p.strip_prefix(&base).unwrap().to_string_lossy().replace('\\', "/").to_lowercase();
            files.entry(rel).or_default().push(l.id.clone());
        }
    }
    let file_conflicts: Vec<Value> = files.into_iter().filter(|(_, v)| v.len() > 1).map(|(p, v)| json!({"file": p, "mods": v, "winner": v.last()})).collect();
    let conflicts = out.iter().filter(|e| e["conflict"] == true).count();
    Ok(json!({"fields": out, "field_conflicts": conflicts, "file_conflicts": file_conflicts}))
}

pub fn walk(d: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                v.extend(walk(&p));
            } else {
                v.push(p);
            }
        }
    }
    v
}

/// Set `enabled` and/or `priority` in a mod.ini (other lines untouched).
pub fn set_ini(dir: &std::path::Path, key: &str, value: &str) -> Result<(), String> {
    let p = dir.join("mod.ini");
    let s = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let mut done = false;
    let mut lines: Vec<String> = s
        .lines()
        .map(|l| {
            if l.split_once('=').is_some_and(|(a, _)| a.trim() == key) && !done {
                done = true;
                format!("{key} = {value}")
            } else {
                l.to_string()
            }
        })
        .collect();
    if !done {
        lines.push(format!("{key} = {value}"));
    }
    std::fs::write(&p, lines.join("\n") + "\n").map_err(|e| e.to_string())
}

/// Fold a new operation into the mod's existing line for the same field, so repeated edits compound
/// (`*= 1.5` twice is `*= 2.25`) instead of replacing each other. `merged` is the field's current value.
pub fn fold(existing: Option<&Op>, line: &str, merged: i64, ty: &str) -> String {
    let Some(new) = parse_line(line) else { return line.to_string() };
    let key = crate::modfs::line_key(line);
    let Some(old) = existing else { return line.to_string() };
    let num = |v: f64| if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") };
    match (old.op.as_str(), new.op.as_str()) {
        (_, "=") | (_, "=?") => line.to_string(),
        ("=", op) => {
            let v = match op {
                "*=" => old.val * new.val,
                "+=" => old.val + new.val,
                "-=" => old.val - new.val,
                _ => old.val,
            };
            format!("{key} = {}", clamp(ty, v))
        }
        ("*=", "*=") => format!("{key} *= {}", num(old.val * new.val)),
        ("+=", "+=") => format!("{key} += {}", num(old.val + new.val)),
        ("-=", "-=") => format!("{key} -= {}", num(old.val + new.val)),
        ("+=", "-=") => format!("{key} += {}", num(old.val - new.val)),
        ("-=", "+=") => format!("{key} += {}", num(new.val - old.val)),
        (_, op) => {
            let v = match op {
                "*=" => merged as f64 * new.val,
                "+=" => merged as f64 + new.val,
                "-=" => merged as f64 - new.val,
                _ => merged as f64,
            };
            format!("{key} = {}", clamp(ty, v))
        }
    }
}

/// The mod's own current line for a field key, if any.
pub fn own_op(mods: &Mods, m: &str, target: &str, key: &str) -> Option<Op> {
    mods.read_patch_lines(m, target).iter().filter(|l| crate::modfs::line_key(l) == key).filter_map(|l| parse_line(l)).last()
}

// ---- History snapshots (undo/redo): a copy of a mod folder or a save file taken before a change.

pub fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let p = e.path();
        let q = to.join(e.file_name());
        if p.is_dir() {
            copy_tree(&p, &q)?;
        } else {
            std::fs::copy(&p, &q).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    Ok(())
}

/// Copy `target` (a folder or a file, or nothing yet) into a new snapshot under `hist`; returns its id.
pub fn snapshot(hist: &Path, target: &Path) -> Result<String, String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let id = format!("{ms}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
    let d = hist.join(&id);
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    let abs = std::path::absolute(target).unwrap_or(target.to_path_buf());
    let kind = if abs.is_dir() {
        copy_tree(&abs, &d.join("dir"))?;
        "dir"
    } else if abs.is_file() {
        std::fs::copy(&abs, d.join("file")).map_err(|e| format!("{}: {e}", abs.display()))?;
        "file"
    } else {
        "absent"
    };
    std::fs::write(d.join("target.txt"), format!("{kind}\n{}\n", abs.display())).map_err(|e| e.to_string())?;
    Ok(id)
}

/// Put a snapshot back where it came from; returns the target path.
pub fn restore(hist: &Path, id: &str) -> Result<String, String> {
    if id.is_empty() || id.contains(['/', '\\', '.']) {
        return Err(format!("bad snapshot id '{id}'"));
    }
    let d = hist.join(id);
    let meta = std::fs::read_to_string(d.join("target.txt")).map_err(|_| format!("no snapshot '{id}'"))?;
    let mut it = meta.lines();
    let (kind, target) = (it.next().unwrap_or(""), PathBuf::from(it.next().unwrap_or("")));
    if target.as_os_str().is_empty() {
        return Err("snapshot has no target".into());
    }
    let clear = |t: &Path| -> Result<(), String> {
        if t.is_dir() {
            std::fs::remove_dir_all(t).map_err(|e| format!("{}: {e}", t.display()))
        } else if t.is_file() {
            std::fs::remove_file(t).map_err(|e| format!("{}: {e}", t.display()))
        } else {
            Ok(())
        }
    };
    match kind {
        "dir" => {
            clear(&target)?;
            copy_tree(&d.join("dir"), &target)?;
        }
        "file" => {
            std::fs::copy(d.join("file"), &target).map_err(|e| format!("{}: {e}", target.display()))?;
        }
        _ => clear(&target)?,
    }
    Ok(target.display().to_string())
}
