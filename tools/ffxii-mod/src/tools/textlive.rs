// Text editor with live preview. text_find searches the strings of one archive text file; text_set writes a
// `<key> = <text>` patch line into <mod>/patch/<archive path>.txt (the recomp merges it string by string);
// text_preview swaps the string in the running game's memory through the dev port when the new bytes fit in
// the old ones. Resident tables (menu_command.bin, help_menu.bin) are loaded once into a buffer of the
// original size, so their edits must not grow the file.
use super::devport::{self, Client};
use super::live::{hex, unhex};
use crate::ops::Ctx;
use crate::textfmt::{self, Kind};
use serde_json::{json, Value};

pub const RESIDENT: &[&str] = &["menu_command.bin", "help_menu.bin"];

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let str_ = |d: &str| json!({"type": "string", "description": d});
    let file = str_("archive path of the text file, e.g. ps2data/image/ff12/test_battle/us/binaryfile/menu_command.bin");
    vec![
        ("text_find", "Find strings in one archive text file (EBP script, st2e table, word table or battle_pack). Returns patch keys and text.", s(json!({"file": file.clone(), "find": str_("text to look for (case-insensitive); empty lists all"), "limit": json!({"type": "integer"})}), &["file"])),
        ("text_set", "Set one string in a mod: writes '<key> = <text>' to <mod>/patch/<file>.txt. Text uses {XX} bytes and \\n. Resident tables may not grow.", s(json!({"mod": str_("mod id (created if missing)"), "file": file.clone(), "key": str_("unit key from text_find, e.g. 's 12' or 'p 61 w 0 5'"), "text": str_("new text (patch escapes)")}), &["mod", "file", "key", "text"])),
        ("text_preview", "Show a string change in the running game now: finds the old bytes in guest memory and overwrites them when the new text fits; otherwise says what reloads it.", s(json!({"file": file, "key": str_("unit key"), "text": str_("new text (patch escapes)"), "port": json!({"type": "integer"})}), &["file", "key", "text"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    let r = match op {
        "text_find" => find(ctx, a),
        "text_set" => set(ctx, a),
        "text_preview" => preview(ctx, a),
        _ => return None,
    };
    Some(r)
}

pub fn is_resident(file: &str) -> bool {
    let f = file.rsplit('/').next().unwrap_or(file).to_ascii_lowercase();
    RESIDENT.contains(&f.as_str())
}

/// Container kind of one unit from its key and the file kind. Records ("r i") are data, not text.
pub fn unit_kind(file_kind: Kind, key: &str) -> Option<Kind> {
    let p: Vec<&str> = key.split_whitespace().collect();
    match p.iter().rev().nth(1).copied() {
        Some("r") => None,
        _ if p.len() >= 3 && p[p.len() - 3] == "w" => Some(Kind::Words),
        Some("s") if file_kind == Kind::Ebp => Some(Kind::Ebp),
        Some("s") => Some(Kind::St2e),
        _ => None,
    }
}

pub fn display(kind: Kind, raw: &[u8]) -> String {
    textfmt::text_for(kind, raw, raw).unwrap_or_else(|| textfmt::decode_text(raw))
}

fn load(ctx: &mut Ctx, file: &str) -> Result<(Kind, textfmt::RawUnits), String> {
    let d = ctx.game()?.read(file)?;
    let k = textfmt::detect(&d);
    Ok((k, textfmt::units(&d)?))
}

fn arg<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    a.get(k).and_then(Value::as_str).ok_or(format!("{k} missing"))
}

/// (unit kind, old raw bytes, new encoded bytes) for a key and patch text.
fn encode_for(kind: Kind, units: &textfmt::RawUnits, key: &str, text: &str) -> Result<(Kind, Vec<u8>, Vec<u8>), String> {
    let old = units.get(key).ok_or(format!("no unit '{key}' in this file; see text_find"))?;
    let uk = unit_kind(kind, key).ok_or(format!("'{key}' is not a text unit"))?;
    let new = textfmt::encode_unit(uk, &textfmt::unescape(text)?, old)?;
    Ok((uk, old.clone(), new))
}

fn find(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let file = arg(a, "file")?;
    let needle = a.get("find").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let limit = a.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
    let (kind, units) = load(ctx, file)?;
    let mut hits = vec![];
    let mut total = 0;
    for (k, raw) in &units {
        let Some(uk) = unit_kind(kind, k) else { continue };
        let t = display(uk, raw);
        if needle.is_empty() || t.to_lowercase().contains(&needle) {
            total += 1;
            if hits.len() < limit {
                hits.push(json!({"key": k, "text": t, "bytes": raw.len()}));
            }
        }
    }
    Ok(json!({"file": file, "kind": format!("{kind:?}"), "resident": is_resident(file), "matches": total, "hits": hits}))
}

fn set(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (m, file, key, text) = (arg(a, "mod")?, arg(a, "file")?, arg(a, "key")?, arg(a, "text")?);
    let (kind, units) = load(ctx, file)?;
    let (_, old, new) = encode_for(kind, &units, key, text)?;
    if is_resident(file) && new.len() > old.len() {
        return Err(format!("{file} is resident: the new text is {} bytes, the old {}; it may not grow (shorten it)", new.len(), old.len()));
    }
    let mods = ctx.mods()?;
    mods.ensure(m, None, None, None)?;
    let before = mods.read_patch_lines(m, file);
    let line = format!("{key} = {text}");
    let path = mods.set_patch_lines(m, file, &[line.clone()])?;
    let after = mods.read_patch_lines(m, file);
    if !after.iter().any(|l| l.trim() == line.trim()) {
        return Err(format!("patch line not found after writing {}", path.display()));
    }
    let prev = before.iter().find(|l| crate::modfs::line_key(l) == key).cloned();
    Ok(json!({"mod": m, "file": file, "patch": path.display().to_string(), "line": line, "previous_line": prev,
        "old_bytes": old.len(), "new_bytes": new.len(),
        "reload": if is_resident(file) { "resident table: use text_preview for a live swap, or restart the game" } else { "the game reads it when it opens the file again (area, battle or cutscene load); run with --mods-watch or toggle the mod in the Mods menu (F5) to rebuild the index" }}))
}

/// Overwrite plan for an in-memory swap: the new bytes zero-padded to the old length, or None if too long.
pub fn swap_bytes(old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    (new.len() <= old.len()).then(|| {
        let mut v = new.to_vec();
        v.resize(old.len(), 0);
        v
    })
}

fn preview(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (file, key, text) = (arg(a, "file")?, arg(a, "key")?, arg(a, "text")?);
    let (kind, units) = load(ctx, file)?;
    let (_, old, new) = encode_for(kind, &units, key, text)?;
    let port = a.get("port").and_then(Value::as_u64).map(|p| p as u16).unwrap_or_else(devport::port);
    let mut c = Client::connect(port)?;
    let Some(bytes) = swap_bytes(&old, &new) else {
        return Ok(json!({"swapped": 0, "reason": format!("new text is {} bytes, old {}; it cannot be swapped in place", new.len(), old.len()),
            "reload": "write it with text_set; non-resident files apply when the game opens them again"}));
    };
    if old.len() < 3 {
        return Err("old string is too short to find safely".into());
    }
    let r = c.req(&format!("find 120000 100000000 {}", hex(&old)), None)?;
    let hits: Vec<u64> = r.lines().filter_map(|l| u64::from_str_radix(l.trim().trim_start_matches("0x"), 16).ok()).collect();
    if hits.is_empty() {
        return Ok(json!({"swapped": 0, "reason": "the string is not in guest memory now (file not loaded)", "reload": "it shows when the game opens the file (text_set first)"}));
    }
    if hits.len() > 8 {
        return Err(format!("{} copies in memory; refusing to overwrite them all (string too common)", hits.len()));
    }
    let mut done = vec![];
    for va in &hits {
        c.req(&format!("write {va:x} {}", hex(&bytes)), None)?;
        let back = unhex(c.req(&format!("read {va:x} {}", bytes.len()), None)?.trim())?;
        if back != bytes {
            return Err(format!("swap at {va:#x} did not stick"));
        }
        done.push(format!("{va:#x}"));
    }
    Ok(json!({"swapped": done.len(), "at": done, "note": "guest memory only; screens already drawn update when redrawn. Use text_set to keep it."}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_find_unit_kinds() {
        assert_eq!(unit_kind(Kind::St2e, "s 12"), Some(Kind::St2e));
        assert_eq!(unit_kind(Kind::Ebp, "s 3"), Some(Kind::Ebp));
        assert_eq!(unit_kind(Kind::Pack, "p 61 w 0 5"), Some(Kind::Words));
        assert_eq!(unit_kind(Kind::Pack, "p 13 s 4"), Some(Kind::St2e));
        assert_eq!(unit_kind(Kind::Pack, "p 13 r 4"), None);
        assert!(is_resident("ps2data/image/ff12/test_battle/us/binaryfile/menu_command.bin"));
        assert!(!is_resident("x/battle_pack.bin"));
    }

    #[test]
    fn text_set_encodes_like_the_recomp() {
        let old = textfmt::encode_unit(Kind::St2e, "Attack", &[]).unwrap();
        assert_eq!(old.last(), Some(&0));
        assert_eq!(display(Kind::St2e, &old), "Attack");
        let mut u = textfmt::RawUnits::new();
        u.insert("s 0".into(), old.clone());
        let (_, o, n) = encode_for(Kind::St2e, &u, "s 0", "Hit").unwrap();
        assert!(n.len() < o.len());
        assert!(encode_for(Kind::St2e, &u, "s 9", "x").is_err());
    }

    #[test]
    fn text_preview_swap_fits() {
        assert_eq!(swap_bytes(b"Attack\0", b"Hit\0").unwrap(), b"Hit\0\0\0\0".to_vec());
        assert!(swap_bytes(b"Hit\0", b"Attack\0").is_none());
        let names: Vec<_> = catalog().iter().map(|c| c.0).collect();
        assert_eq!(names, ["text_find", "text_set", "text_preview"]);
    }
}
