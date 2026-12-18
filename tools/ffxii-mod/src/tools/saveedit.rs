// Save editor: named fields of a save, with a snapshot before every change and a read-back check after it.
// Only fields confirmed in analysis/formats/save.md are exposed; anything else is refused by name.
use crate::layers;
use crate::ops::Ctx;
use crate::save::{self, SaveFile};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let obj = |p: Value, req: &[&str]| json!({"type": "object", "properties": p, "required": req});
    vec![
        ("save_get", "Read named fields of a save: gil, steps, play_time, party, and per character level, hp, mp, exp, lp, cached stats, licenses, equipment; inventory counts of owned items.",
            obj(json!({"save": {"type": "string", "description": "save file path"}, "character": {"description": "0-39 or a party name; omit for the party summary"}, "inventory": {"type": "boolean", "description": "also list owned item counts"}}), &["save"])),
        ("save_set", "Change named save fields: [{field, character?, value}]. Fields: gil, steps, play_time, level, max_hp, max_mp, hp, mp, exp, lp, license:N (0-367, true/false), item:<hex id> (count 0-99). Snapshots the save first, writes, re-reads and verifies. Unconfirmed fields (jobs) are refused. dry_run shows the change list only.",
            obj(json!({"save": {"type": "string"}, "changes": {"type": "array", "items": {"type": "object"}}, "dry_run": {"type": "boolean"}}), &["save", "changes"])),
        ("save_undo", "Restore the newest snapshot of this save (made by save_set) and drop that snapshot, so repeated undo walks back.", obj(json!({"save": {"type": "string"}}), &["save"])),
        ("save_history", "List the snapshots kept for a save, newest first, with the gil and level stored in each.", obj(json!({"save": {"type": "string"}}), &["save"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "save_get" => get(a),
        "save_set" => set(ctx, a),
        "save_undo" => undo(ctx, a),
        "save_history" => history(ctx, a),
        _ => return None,
    })
}

fn need<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    a.get(k).and_then(Value::as_str).ok_or_else(|| format!("'{k}' is required"))
}

fn hist_dir(ctx: &Ctx) -> Result<PathBuf, String> {
    let root = ctx.mods()?.root;
    let base = std::path::absolute(&root).unwrap_or(root);
    Ok(base.parent().map(|p| p.join("ffxii-mod-studio")).unwrap_or_else(|| PathBuf::from("ffxii-mod-studio")).join("history").join("saves"))
}

fn character(v: Option<&Value>) -> Result<usize, String> {
    let c = match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(999) as usize,
        Some(Value::String(s)) => match s.trim().parse::<usize>() {
            Ok(n) => n,
            Err(_) => save::PARTY_NAMES.iter().position(|n| n.eq_ignore_ascii_case(s.trim())).ok_or_else(|| format!("no character '{s}'"))?,
        },
        _ => return Err("'character' is required for this field (0-39 or a party name)".into()),
    };
    if c >= save::NCHAR {
        return Err(format!("character is 0-{}", save::NCHAR - 1));
    }
    Ok(c)
}

/// A record field: offset inside the record, byte width, upper bound.
fn rec_field(f: &str) -> Option<(usize, usize, u32)> {
    Some(match f {
        "max_hp" => (0x2C, 4, 99_999),
        "max_mp" => (0x30, 2, 999),
        "hp" => (0x50, 4, 99_999),
        "mp" => (0x54, 2, 999),
        "exp" => (0x194, 4, 99_999_999),
        "lp" => (0x198, 4, 999),
        "level" => (0x1CA, 1, 99),
        _ => return None,
    })
}
const HEADER: [(&str, usize, u32); 3] = [("gil", 0x08, 99_999_999), ("steps", 0x0C, u32::MAX), ("play_time", 0x10, u32::MAX)];

fn inv_index(id: u16) -> Result<usize, String> {
    match id >> 12 {
        0 if id < 0x40 => Ok(id as usize),
        1 if id < 0x11A4 => Ok((id - 0x1000) as usize + 0x40),
        2 if id < 0x2200 => Ok((id - 0x2000) as usize + 0x1E4),
        _ => Err(format!("item {id:04X}: not an inventory id (items 0000-003F, gear 1000-11A3, loot 2000-21FF)")),
    }
}

fn rd(s: &SaveFile, o: usize, w: usize) -> u32 {
    match w {
        1 => s.u8(o) as u32,
        2 => s.u16(o) as u32,
        _ => s.u32(o),
    }
}
fn wr(s: &mut SaveFile, o: usize, w: usize, v: u32) {
    match w {
        1 => s.image[o] = v as u8,
        2 => s.put16(o, v as u16),
        _ => s.put32(o, v),
    }
}

enum Target {
    Header(usize, u32),
    Rec(usize, usize, usize, u32),
    License(usize, usize),
    Item(usize),
}

fn resolve(field: &str, c: &Value) -> Result<Target, String> {
    if let Some(&(_, o, max)) = HEADER.iter().find(|h| h.0 == field) {
        return Ok(Target::Header(o, max));
    }
    if let Some((o, w, max)) = rec_field(field) {
        return Ok(Target::Rec(character(c.get("character"))?, o, w, max));
    }
    if let Some(n) = field.strip_prefix("license:") {
        let n: usize = n.trim().parse().map_err(|_| format!("'{field}': license number 0-367"))?;
        if n >= 368 {
            return Err(format!("'{field}': license number 0-367"));
        }
        return Ok(Target::License(character(c.get("character"))?, n));
    }
    if let Some(h) = field.strip_prefix("item:") {
        let id = u16::from_str_radix(h.trim().trim_start_matches("0x"), 16).map_err(|_| format!("'{field}': item id in hex"))?;
        return Ok(Target::Item(inv_index(id)?));
    }
    if field.starts_with("job") {
        return Err(format!("'{field}': jobs are not documented in save.md, so they are not editable here"));
    }
    Err(format!("unknown field '{field}'. Known: gil, steps, play_time, level, max_hp, max_mp, hp, mp, exp, lp, license:N, item:<hex id>"))
}

fn value_of(c: &Value) -> Result<i64, String> {
    match c.get("value") {
        Some(Value::Bool(b)) => Ok(*b as i64),
        Some(v) => v.as_i64().ok_or_else(|| "value must be a whole number or true/false".to_string()),
        None => Err("'value' is required".into()),
    }
}

/// Current value of a target (live table / live inventory copy).
fn read_target(s: &SaveFile, t: &Target) -> u32 {
    match *t {
        Target::Header(o, _) => s.u32(o),
        Target::Rec(c, o, w, _) => rd(s, s.rec(c) + o, w),
        Target::License(c, n) => s.has_license(c, n) as u32,
        Target::Item(i) => (s.u16(save::INVENTORY_LIVE + 2 * i) & 0x3FF) as u32,
    }
}

fn write_target(s: &mut SaveFile, t: &Target, v: u32) {
    match *t {
        Target::Header(o, _) => s.put32(o, v),
        Target::Rec(c, o, w, _) => {
            for base in save::TABLES {
                wr(s, base + c * save::REC + o, w, v);
            }
        }
        Target::License(c, n) => {
            for base in save::TABLES {
                let at = base + c * save::REC + 0x19C + n / 8;
                let m = 1u8 << (n % 8);
                s.image[at] = if v != 0 { s.image[at] | m } else { s.image[at] & !m };
            }
        }
        Target::Item(i) => {
            for base in [save::INVENTORY, save::INVENTORY_LIVE] {
                let o = base + 2 * i;
                let w = s.u16(o);
                s.put16(o, (w & !0x3FF) | v as u16);
            }
        }
    }
}

fn char_json(s: &SaveFile, c: usize) -> Value {
    let r = s.rec(c);
    let lic: Vec<usize> = (0..368).filter(|&n| s.has_license(c, n)).collect();
    json!({
        "character": c, "name": crate::gambits::char_name(c), "level": s.level(c),
        "max_hp": s.u32(r + 0x2C), "max_mp": s.u16(r + 0x30), "hp": s.u32(r + 0x50), "mp": s.u16(r + 0x54),
        "exp": s.u32(r + 0x194), "lp": s.u32(r + 0x198),
        "cached_stats": {"attack": s.u8(r + 0x36), "defense": s.u8(r + 0x37), "magick_resist": s.u8(r + 0x38), "evade": [s.u8(r + 0x3A), s.u8(r + 0x3B), s.u8(r + 0x3D)]},
        "equipment": (0..5).map(|i| format!("{:04X}", s.u16(r + 0x58 + 2 * i))).collect::<Vec<_>>(),
        "slots": s.slot_count(c), "licenses": lic.len(), "license_ids": lic,
    })
}

fn get(a: &Value) -> Result<Value, String> {
    let s = SaveFile::open(Path::new(need(a, "save")?))?;
    let mut out = json!({"save": s.path.display().to_string(), "gil": s.gil(), "steps": s.u32(0x0C), "play_time_frames": s.u32(0x10),
                         "party": s.party().iter().map(|&c| crate::gambits::char_name(c)).collect::<Vec<_>>(), "party_ids": s.party()});
    if a.get("character").is_some() {
        out["character"] = char_json(&s, character(a.get("character"))?);
    } else {
        out["characters"] = Value::Array(s.party().into_iter().filter(|&c| c < save::NCHAR).map(|c| char_json(&s, c)).collect());
    }
    if a.get("inventory").and_then(Value::as_bool).unwrap_or(false) {
        let mut inv = vec![];
        let ids = (0u16..0x40).chain(0x1000..0x11A4).chain(0x2000..0x2200);
        for id in ids {
            let n = s.owned(id);
            if n > 0 {
                inv.push(json!({"id": format!("{id:04X}"), "count": n, "equipped": s.equipped(id)}));
            }
        }
        out["inventory"] = Value::Array(inv);
    }
    out["not_exposed"] = json!(["jobs (not documented in save.md)"]);
    Ok(out)
}

fn set(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let path = PathBuf::from(need(a, "save")?);
    let changes = a.get("changes").and_then(Value::as_array).ok_or("'changes' is an array of {field, character?, value}")?;
    if changes.is_empty() {
        return Err("no changes given".into());
    }
    let mut s = SaveFile::open(&path)?;
    let mut plan: Vec<(String, Target, u32, u32)> = vec![];
    for c in changes {
        let field = c.get("field").and_then(Value::as_str).ok_or("each change needs a 'field'")?;
        let t = resolve(field, c)?;
        let v = value_of(c)?;
        let (lo, hi) = match &t {
            Target::Header(_, m) | Target::Rec(_, _, _, m) => (0, *m as i64),
            Target::License(..) => (0, 1),
            Target::Item(_) => (0, 99),
        };
        if v < lo || v > hi {
            return Err(format!("{field}: {v} is outside {lo}..{hi}"));
        }
        let old = read_target(&s, &t);
        let label = match c.get("character") { Some(ch) if !matches!(t, Target::Header(..) | Target::Item(_)) => format!("{field}[{ch}]"), _ => field.to_string() };
        plan.push((label, t, old, v as u32));
    }
    let list: Vec<Value> = plan.iter().map(|(l, _, o, n)| json!({"field": l, "old": o, "new": n})).collect();
    if a.get("dry_run").and_then(Value::as_bool).unwrap_or(false) {
        return Ok(json!({"dry_run": true, "changes": list}));
    }
    let hist = hist_dir(ctx)?;
    let snap = layers::snapshot(&hist, &path)?;
    for (_, t, _, v) in &plan {
        write_target(&mut s, t, *v);
    }
    let backup = s.write()?;
    let back = SaveFile::open(&path)?;
    let bad: Vec<String> = plan.iter().filter(|(_, t, _, v)| read_target(&back, t) != *v).map(|(l, ..)| l.clone()).collect();
    if !bad.is_empty() {
        return Err(format!("verify failed for {}; the snapshot {snap} restores the old file (save_undo)", bad.join(", ")));
    }
    Ok(json!({"save": path.display().to_string(), "snapshot": snap, "backup": backup.display().to_string(), "verified": true, "changes": list}))
}

/// Snapshot ids of this save, oldest first.
fn snapshots(hist: &Path, path: &Path) -> Vec<String> {
    let abs = std::path::absolute(path).unwrap_or(path.to_path_buf());
    let mut v: Vec<(u128, u32, String)> = vec![];
    if let Ok(rd) = std::fs::read_dir(hist) {
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            let Ok(meta) = std::fs::read_to_string(e.path().join("target.txt")) else { continue };
            let mut it = meta.lines();
            if it.next() != Some("file") || Path::new(it.next().unwrap_or("")) != abs {
                continue;
            }
            let mut p = id.split('-');
            let ms = p.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            let n = p.nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
            v.push((ms, n, id));
        }
    }
    v.sort();
    v.into_iter().map(|x| x.2).collect()
}

fn undo(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let path = PathBuf::from(need(a, "save")?);
    let hist = hist_dir(ctx)?;
    let id = snapshots(&hist, &path).pop().ok_or("no snapshot of this save to restore")?;
    layers::restore(&hist, &id)?;
    let s = SaveFile::open(&path).map_err(|e| format!("restored, but the file does not decode: {e}"))?;
    let _ = std::fs::remove_dir_all(hist.join(&id));
    Ok(json!({"save": path.display().to_string(), "restored": id, "gil": s.gil(), "remaining": snapshots(&hist, &path).len()}))
}

fn history(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let path = PathBuf::from(need(a, "save")?);
    let hist = hist_dir(ctx)?;
    let mut out = vec![];
    for id in snapshots(&hist, &path).into_iter().rev() {
        let f = hist.join(&id).join("file");
        let info = SaveFile::open(&f).map(|s| json!({"gil": s.gil(), "level_first_party": s.party().first().map(|&c| s.level(c))})).unwrap_or(Value::Null);
        out.push(json!({"id": id, "bytes": std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0), "stored": info}));
    }
    Ok(json!({"save": path.display().to_string(), "snapshots": out}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic but decodable save in a fresh temp folder (never a real one).
    pub fn fake_save(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("ffxii-saveedit-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        let mut img = vec![0u8; save::IMAGE_LEN];
        img[0x08..0x0C].copy_from_slice(&1234u32.to_le_bytes());
        for i in 0..9 {
            img[save::TABLES[1] + 0x5A48 + 2 * i..][..2].copy_from_slice(&(if i < 2 { i as u16 } else { 0xFFFF }).to_le_bytes());
        }
        let blob = crate::codec::encode(&img, 0).expect("encode");
        let p = dir.join("FFXII_000");
        std::fs::write(&p, blob).unwrap();
        (dir, p)
    }

    fn ctx(dir: &Path) -> Ctx {
        Ctx::new(None, Some(dir.join("mods").to_str().unwrap()))
    }

    #[test]
    fn get_set_undo_history() {
        let (dir, p) = fake_save("a");
        let mut c = ctx(&dir);
        let ps = p.to_str().unwrap();
        let g = call(&mut c, "save_get", &json!({"save": ps, "inventory": true})).unwrap().unwrap();
        assert_eq!(g["gil"], 1234);
        assert_eq!(g["party"].as_array().unwrap().len(), 2);
        let r = call(&mut c, "save_set", &json!({"save": ps, "changes": [
            {"field": "gil", "value": 5000}, {"field": "lp", "character": "Vaan", "value": 77},
            {"field": "license:5", "character": 1, "value": true}, {"field": "item:0001", "value": 12}]})).unwrap().unwrap();
        assert_eq!(r["verified"], true);
        let s = SaveFile::open(&p).unwrap();
        assert_eq!(s.gil(), 5000);
        assert_eq!(s.u32(save::TABLES[0] + 0x198), 77);
        assert_eq!(s.u32(save::TABLES[1] + 0x198), 77);
        assert!(s.has_license(1, 5));
        assert_eq!(s.owned(1), 12);
        assert_eq!(s.u16(save::INVENTORY + 2) & 0x3FF, 12);
        let h = call(&mut c, "save_history", &json!({"save": ps})).unwrap().unwrap();
        assert_eq!(h["snapshots"].as_array().unwrap().len(), 1);
        assert_eq!(h["snapshots"][0]["stored"]["gil"], 1234);
        let u = call(&mut c, "save_undo", &json!({"save": ps})).unwrap().unwrap();
        assert_eq!(u["gil"], 1234);
        assert_eq!(SaveFile::open(&p).unwrap().gil(), 1234);
        assert!(call(&mut c, "save_undo", &json!({"save": ps})).unwrap().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_unconfirmed_and_out_of_range() {
        let (dir, p) = fake_save("b");
        let mut c = ctx(&dir);
        let ps = p.to_str().unwrap();
        for ch in [json!({"field": "job_vaan", "character": 0, "value": 1}), json!({"field": "gil", "value": 100_000_000}), json!({"field": "bogus", "value": 1}), json!({"field": "item:0001", "value": 100})] {
            assert!(call(&mut c, "save_set", &json!({"save": ps, "changes": [ch]})).unwrap().is_err());
        }
        let d = call(&mut c, "save_set", &json!({"save": ps, "dry_run": true, "changes": [{"field": "gil", "value": 9}]})).unwrap().unwrap();
        assert_eq!(d["changes"][0]["old"], 1234);
        assert_eq!(SaveFile::open(&p).unwrap().gil(), 1234);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
