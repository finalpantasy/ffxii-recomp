// Live editor: read and write item, party and foe fields in the running game through the dev port
// (FFXII_DEVPORT). Item fields use the same names as `item_set` (items::FIELDS); the loaded battle_pack sits
// at guest global 0x208E680 and its section table holds absolute addresses, so a record's live address is
// section + st2e start + record * size. `keep: true` also writes the edit to a mod as patch lines.
use super::devport::{self, Client};
use crate::items;
use crate::ops::Ctx;
use serde_json::{json, Value};

pub const PACK_PTR: u64 = 0x208E680;
pub const PARTY: u64 = 0x21B290C;
pub const PARTY_STRIDE: u64 = 0x1C8;
const FOE_HOOK_VA: u64 = 0x385F60;

/// Named guest globals for live_read / live_write: name, VA, type, help.
pub const GLOBALS: &[(&str, u64, &str, &str)] = &[
    ("gil", 0x2164288, "u32", "party gil"),
    ("ticks", 0x208F570, "u32", "1/60 s tick counter"),
    ("pack_ptr", PACK_PTR, "u64", "loaded battle_pack.bin"),
    ("party", PARTY, "u32", "party record 0 (stride 0x1C8; see live_party)"),
    ("inventory", 0x21B7054, "u16", "item counts, u16 array by item index (use index)"),
    ("actors", 0x208E688, "u64", "field actor array (stride 0xF50)"),
    ("actor_count", 0x208E6A0, "u32", "field actor count"),
];

/// Party record fields (offsets from 0x21B290C + slot*0x1C8).
pub const PARTY_FIELDS: &[(&str, u64, &str)] = &[
    ("mist", 0x28, "u8"),
    ("max_hp", 0x2C, "u32"),
    ("max_mp", 0x30, "u16"),
    ("attack", 0x36, "u8"),
    ("defense", 0x37, "u8"),
    ("magick_resist", 0x38, "u8"),
    ("evade", 0x3D, "u8"),
    ("hp", 0x50, "u32"),
    ("mp", 0x54, "u16"),
    ("exp", 0x194, "u32"),
    ("lp", 0x198, "u32"),
    ("level", 0x1CA, "u8"),
];
const PARTY_NAMES: [&str; 6] = ["Vaan", "Ashe", "Fran", "Balthier", "Basch", "Penelo"];

/// Foe record fields seen through the action executor (same layout as the party record + 8).
pub const FOE_FIELDS: &[(&str, u64, &str)] = &[("max_hp", 0x24, "u32"), ("hp", 0x48, "u32"), ("max_mp", 0x28, "u16"), ("mp", 0x4C, "u16")];

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let str_ = |d: &str| json!({"type": "string", "description": d});
    let int = |d: &str| json!({"type": "integer", "description": d});
    let arr = |d: &str| json!({"type": "array", "items": {"type": "string"}, "description": d});
    let port = int("dev port (default FFXII_DEVPORT or 7750)");
    vec![
        ("live_status", "Running game on the dev port: frames, battle_pack address, gil, tick counter.", s(json!({"port": port}), &[])),
        ("live_item_get", "Read an item's named fields from the running game's battle_pack (same names as item_set).", s(json!({"item": str_("hex id or name"), "port": port}), &["item"])),
        ("live_item_set", "Change an item's fields in the running game now ('attack=40', 'price*=2', '0x1C:u8=5'); verified by read-back. keep=true also writes the edits to a mod as patch lines.", s(json!({"item": str_("hex id or name"), "edits": arr("field=value edits"), "keep": json!({"type": "boolean"}), "mod": str_("mod id for keep (created if missing)"), "port": port}), &["item", "edits"])),
        ("live_party", "Party HP/MP/stats from the running game. With slot and edits, writes fields such as 'hp=999' (guest memory only, not the save).", s(json!({"slot": int("0-5 (Vaan..Penelo) or 13 guest; omit for all"), "edits": arr("field=value edits"), "port": port}), &[])),
        ("live_foes", "Foes the game has acted on since watching began (hook on the action executor 0x385F60): address, HP, MP. Optional foe+edits writes one.", s(json!({"foe": str_("hex record address from a previous live_foes"), "edits": arr("hp=1 etc."), "port": port}), &[])),
        ("live_read", "Read a named guest global (gil, ticks, inventory ...) or a hex VA.", s(json!({"at": str_("global name or hex VA"), "type": str_("u8,u16,u32,u64,i8,i16,i32,f32 or bytes"), "len": int("byte count for type=bytes"), "index": int("array index (inventory)"), "port": port}), &["at"])),
        ("live_write", "Write a named guest global or a hex VA (value, or hex bytes with type=bytes); verified by read-back.", s(json!({"at": str_("global name or hex VA"), "type": str_("u8..f32 or bytes"), "value": str_("number or hex bytes"), "index": int("array index"), "port": port}), &["at", "value"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    let r = match op {
        "live_status" => status(a),
        "live_item_get" => item_get(ctx, a),
        "live_item_set" => item_set(ctx, a),
        "live_party" => party(a),
        "live_foes" => foes(a),
        "live_read" => raw_read(a),
        "live_write" => raw_write(a),
        _ => return None,
    };
    Some(r)
}

// ---- helpers (pure parts are unit-tested) ----

pub fn type_size(ty: &str) -> Option<usize> {
    Some(match ty {
        "u8" | "i8" => 1,
        "u16" | "i16" => 2,
        "u32" | "i32" | "f32" => 4,
        "u64" => 8,
        _ => return None,
    })
}

pub fn decode(ty: &str, b: &[u8]) -> Option<Value> {
    let n = type_size(ty)?;
    if b.len() < n {
        return None;
    }
    let mut w = [0u8; 8];
    w[..n].copy_from_slice(&b[..n]);
    let u = u64::from_le_bytes(w);
    Some(match ty {
        "i8" => json!(u as u8 as i8),
        "i16" => json!(u as u16 as i16),
        "i32" => json!(u as u32 as i32),
        "f32" => json!(f32::from_bits(u as u32)),
        _ => json!(u),
    })
}

pub fn encode(ty: &str, v: f64) -> Result<Vec<u8>, String> {
    let n = type_size(ty).ok_or(format!("unknown type '{ty}'"))?;
    if ty == "f32" {
        return Ok((v as f32).to_bits().to_le_bytes().to_vec());
    }
    let (lo, hi) = match ty {
        "u8" => (0.0, 255.0),
        "u16" => (0.0, 65535.0),
        "u32" => (0.0, 4294967295.0),
        "u64" => (0.0, 1.8e19),
        "i8" => (-128.0, 127.0),
        "i16" => (-32768.0, 32767.0),
        _ => (-2147483648.0, 2147483647.0),
    };
    if v.fract() != 0.0 || v < lo || v > hi {
        return Err(format!("{v} does not fit {ty}"));
    }
    Ok((v as i64 as u64).to_le_bytes()[..n].to_vec())
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let t = t.trim_start_matches("0x");
    if t.len() % 2 != 0 {
        return Err("odd hex length".into());
    }
    (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).map_err(|e| e.to_string())).collect()
}

pub fn parse_va(s: &str) -> Result<u64, String> {
    let t = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    let v = u64::from_str_radix(t, 16).map_err(|_| format!("'{s}' is neither a global name nor a hex VA"))?;
    if !(0x120000..0x1_0000_0000).contains(&v) {
        return Err(format!("VA {v:#x} is outside the guest image/heap range"));
    }
    Ok(v)
}

/// "hp=999", "price*=2", "attack+=5" -> (field, op, value).
pub fn split_edit(e: &str) -> Result<(String, &'static str, f64), String> {
    for op in ["+=", "-=", "*=", "="] {
        if let Some((f, v)) = e.split_once(op) {
            let v = v.trim();
            let n = items::parse_int(v).map(|x| x as f64).or_else(|| v.parse::<f64>().ok()).ok_or(format!("bad value in '{e}'"))?;
            return Ok((f.trim().to_string(), op, n));
        }
    }
    Err(format!("edit '{e}' needs =, +=, -= or *="))
}

pub fn apply_op(old: f64, op: &str, v: f64) -> f64 {
    match op {
        "+=" => old + v,
        "-=" => old - v,
        "*=" => (old * v).round(),
        _ => v,
    }
}

/// Item field by name or raw "0xOFF:TYPE" for a section.
pub fn item_field(name: &str, sec: usize) -> Result<(u64, String), String> {
    if let Some(f) = items::field(name, sec) {
        return Ok((f.off as u64, f.ty.to_string()));
    }
    if let Some((o, t)) = name.split_once(':') {
        let off = items::parse_int(o).ok_or(format!("bad offset '{o}'"))? as u64;
        type_size(t).ok_or(format!("bad type '{t}'"))?;
        return Ok((off, t.to_string()));
    }
    Err(format!("no field '{name}' in section {sec}; see `fields`"))
}

pub fn party_field(name: &str) -> Option<(u64, &'static str)> {
    PARTY_FIELDS.iter().find(|f| f.0 == name).map(|f| (f.1, f.2))
}

pub fn global(name: &str) -> Option<(u64, &'static str)> {
    GLOBALS.iter().find(|g| g.0 == name).map(|g| (g.1, g.2))
}

fn client(a: &Value) -> Result<Client, String> {
    let p = a.get("port").and_then(Value::as_u64).map(|p| p as u16).unwrap_or_else(devport::port);
    Client::connect(p)
}

pub fn read_mem(c: &mut Client, va: u64, len: usize) -> Result<Vec<u8>, String> {
    let r = c.req(&format!("read {va:x} {len}"), None)?;
    let b = unhex(r.trim())?;
    if b.len() != len {
        return Err(format!("read {va:#x}: got {} of {len} bytes", b.len()));
    }
    Ok(b)
}

pub fn write_mem(c: &mut Client, va: u64, b: &[u8]) -> Result<(), String> {
    c.req(&format!("write {va:x} {}", hex(b)), None).map(|_| ())
}

fn read_typed(c: &mut Client, va: u64, ty: &str) -> Result<Value, String> {
    let b = read_mem(c, va, type_size(ty).ok_or("bad type")?)?;
    decode(ty, &b).ok_or_else(|| "decode".into())
}

/// Write a typed value, then read it back; returns (old, new).
fn set_typed(c: &mut Client, va: u64, ty: &str, op: &str, v: f64) -> Result<(Value, Value), String> {
    let old = read_typed(c, va, ty)?;
    let nv = apply_op(old.as_f64().unwrap_or(0.0), op, v);
    let bytes = encode(ty, nv)?;
    write_mem(c, va, &bytes)?;
    let back = read_mem(c, va, bytes.len())?;
    if back != bytes {
        return Err(format!("write at {va:#x} did not stick (read back {})", hex(&back)));
    }
    Ok((old, decode(ty, &back).unwrap()))
}

fn u32le(b: &[u8]) -> u64 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64
}

/// Live address of a battle_pack record: (record VA, record size).
pub fn record_va(c: &mut Client, sec: usize, rec: usize) -> Result<(u64, u64), String> {
    let pack = u64::from_le_bytes(read_mem(c, PACK_PTR, 8)?.try_into().unwrap());
    if pack == 0 {
        return Err("battle_pack is not loaded yet (pack pointer 0)".into());
    }
    let sva = u32le(&read_mem(c, pack + 4 + 4 * sec as u64, 4)?);
    let h = read_mem(c, sva, 0x10)?;
    if &h[..4] != b"st2e" {
        return Err(format!("section {sec} at {sva:#x} is not st2e (memory not as expected)"));
    }
    let (count, size, start) = (u32le(&h[4..]), u32le(&h[8..]), u32le(&h[0xC..]));
    if rec as u64 >= count {
        return Err(format!("record {rec} out of range ({count})"));
    }
    Ok((sva + start + rec as u64 * size, size))
}

fn resolve_item(ctx: &mut Ctx, s: &str) -> Result<(u16, String), String> {
    match ctx.game() {
        Ok(g) => {
            let id = g.resolve(s)?;
            Ok((id, g.name(id)))
        }
        // No archive: accept a hex id only.
        Err(e) => u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).map(|id| (id, String::new())).map_err(|_| format!("{e} (give a hex item id to work without the archive)")),
    }
}
fn strs(a: &Value, k: &str) -> Vec<String> {
    a.get(k).and_then(Value::as_array).map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

// ---- ops ----

fn status(a: &Value) -> Result<Value, String> {
    let mut c = client(a)?;
    let ping = c.req("ping", None)?;
    let pack = u64::from_le_bytes(read_mem(&mut c, PACK_PTR, 8)?.try_into().unwrap());
    let gil = read_typed(&mut c, 0x2164288, "u32")?;
    let ticks = read_typed(&mut c, 0x208F570, "u32")?;
    Ok(json!({"ping": ping.trim(), "battle_pack": format!("{pack:#x}"), "gil": gil, "ticks": ticks}))
}

fn item_get(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (id, name) = resolve_item(ctx, a.get("item").and_then(Value::as_str).ok_or("item missing")?)?;
    let (sec, rec) = items::record_of(id)?;
    let mut c = client(a)?;
    let (va, size) = record_va(&mut c, sec, rec)?;
    let raw = read_mem(&mut c, va, size as usize)?;
    let mut fields = serde_json::Map::new();
    for f in items::FIELDS.iter().filter(|f| f.section == sec) {
        fields.insert(f.name.into(), decode(f.ty, &raw[f.off..]).unwrap_or(Value::Null));
    }
    Ok(json!({"item": format!("{id:#06x}"), "name": name, "section": sec, "record": rec, "va": format!("{va:#x}"), "fields": fields, "raw": hex(&raw)}))
}

fn item_set(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (id, name) = resolve_item(ctx, a.get("item").and_then(Value::as_str).ok_or("item missing")?)?;
    let edits = strs(a, "edits");
    if edits.is_empty() {
        return Err("live_item_set: give at least one edit such as attack=40".into());
    }
    let (sec, rec) = items::record_of(id)?;
    // Validate everything (including the patch lines for keep) before touching memory.
    let plan = edits.iter().map(|e| {
        let (f, op, v) = split_edit(e)?;
        let (off, ty) = item_field(&f, sec)?;
        Ok((e.clone(), f, op, v, off, ty))
    }).collect::<Result<Vec<_>, String>>()?;
    let keep = a.get("keep").and_then(Value::as_bool).unwrap_or(false);
    let lines = if keep { edits.iter().map(|e| items::edit_line(id, e)).collect::<Result<Vec<_>, _>>()? } else { vec![] };
    let mut c = client(a)?;
    let (va, size) = record_va(&mut c, sec, rec)?;
    let mut out = vec![];
    for (e, f, op, v, off, ty) in plan {
        if off + type_size(&ty).unwrap() as u64 > size {
            return Err(format!("{e}: offset past the {size}-byte record"));
        }
        let (old, new) = set_typed(&mut c, va + off, &ty, op, v)?;
        out.push(json!({"edit": e, "field": f, "old": old, "new": new}));
    }
    let mut kept = Value::Null;
    if keep {
        let m = a.get("mod").and_then(Value::as_str).ok_or("keep=true needs mod")?.to_string();
        let targets = items::pack_targets(ctx.game()?);
        let mods = ctx.mods()?;
        mods.ensure(&m, None, Some("gameplay"), None)?;
        let mut files = vec![];
        for t in &targets {
            files.push(mods.set_patch_lines(&m, t, &lines)?.display().to_string());
        }
        kept = json!({"mod": m, "lines": lines, "files": files});
    }
    Ok(json!({"item": format!("{id:#06x}"), "name": name, "va": format!("{va:#x}"), "changes": out, "kept": kept,
        "note": "Live change is in guest memory only; menus show it at once, battle stats cached in party records update after an equip change or reload."}))
}

fn party(a: &Value) -> Result<Value, String> {
    let mut c = client(a)?;
    let edits = strs(a, "edits");
    let slot = a.get("slot").and_then(Value::as_u64);
    if !edits.is_empty() {
        let s = slot.ok_or("edits need a slot")?;
        if !(s < 6 || s == 13) {
            return Err("slot is 0-5 or 13".into());
        }
        let base = PARTY + s * PARTY_STRIDE;
        let mut out = vec![];
        for e in &edits {
            let (f, op, v) = split_edit(e)?;
            let (off, ty) = party_field(&f).ok_or(format!("no party field '{f}'"))?;
            let (old, new) = set_typed(&mut c, base + off, ty, op, v)?;
            out.push(json!({"edit": e, "old": old, "new": new}));
        }
        return Ok(json!({"slot": s, "changes": out}));
    }
    let slots: Vec<u64> = match slot {
        Some(s) => vec![s],
        None => (0..6).collect(),
    };
    let mut v = vec![];
    for s in slots {
        let base = PARTY + s * PARTY_STRIDE;
        let raw = read_mem(&mut c, base, PARTY_STRIDE as usize + 8)?; // level (+0x1CA) sits past the stride
        let mut m = serde_json::Map::new();
        m.insert("slot".into(), json!(s));
        m.insert("name".into(), json!(PARTY_NAMES.get(s as usize).copied().unwrap_or("guest")));
        for (n, off, ty) in PARTY_FIELDS {
            m.insert((*n).into(), decode(ty, &raw[*off as usize..]).unwrap());
        }
        v.push(Value::Object(m));
    }
    Ok(json!({"party": v}))
}

pub fn foe_hook_lua() -> String {
    format!(
        "if not LIVE_FOE_HOOK then LIVE_FOES = LIVE_FOES or {{}}\n\
         LIVE_FOE_HOOK = ffxii.hook({FOE_HOOK_VA:#x}, function(cpu, original)\n\
           for _, v in ipairs({{cpu.rdx, cpu.r8}}) do\n\
             if v > 0x10000 and v < 0x100000000 then\n\
               local ok, f = pcall(ffxii.read_u8, v + 5)\n\
               if ok and f == 1 then LIVE_FOES[v] = true end\n\
             end\n\
           end\n\
           return original(cpu)\n\
         end) print('installed') end\n\
         for k in pairs(LIVE_FOES) do print(string.format('%x', k)) end"
    )
}

fn foes(a: &Value) -> Result<Value, String> {
    let mut c = client(a)?;
    let edits = strs(a, "edits");
    if let Some(f) = a.get("foe").and_then(Value::as_str) {
        let base = parse_va(f)?;
        let mut out = vec![];
        for e in &edits {
            let (n, op, v) = split_edit(e)?;
            let (_, off, ty) = FOE_FIELDS.iter().find(|x| x.0 == n).ok_or(format!("no foe field '{n}' (max_hp, hp, max_mp, mp)"))?;
            let (old, new) = set_typed(&mut c, base + off, ty, op, v)?;
            out.push(json!({"edit": e, "old": old, "new": new}));
        }
        return Ok(json!({"foe": f, "changes": out}));
    }
    let r = c.lua(&foe_hook_lua())?;
    let installed = r.lines().any(|l| l.trim() == "installed");
    let mut list = vec![];
    for l in r.lines().filter(|l| l.trim() != "installed" && !l.trim().is_empty()) {
        let Ok(va) = u64::from_str_radix(l.trim(), 16) else { continue };
        let mut m = serde_json::Map::new();
        m.insert("va".into(), json!(format!("{va:#x}")));
        for (n, off, ty) in FOE_FIELDS {
            m.insert((*n).into(), read_typed(&mut c, va + off, ty).unwrap_or(Value::Null));
        }
        list.push(Value::Object(m));
    }
    Ok(json!({"watching": true, "just_installed": installed, "foes": list,
        "note": "Foe records have no fixed address; they are collected when the game runs an action by or on them. Fight a little, then call again."}))
}

fn target(a: &Value) -> Result<(u64, String), String> {
    let at = a.get("at").and_then(Value::as_str).ok_or("at missing")?;
    let (mut va, gty) = match global(at) {
        Some((v, t)) => (v, t.to_string()),
        None => (parse_va(at)?, "u32".to_string()),
    };
    let ty = a.get("type").and_then(Value::as_str).map(str::to_string).unwrap_or(gty);
    if let Some(i) = a.get("index").and_then(Value::as_u64) {
        va += i * type_size(&ty).unwrap_or(1) as u64;
    }
    Ok((va, ty))
}

fn raw_read(a: &Value) -> Result<Value, String> {
    let (va, ty) = target(a)?;
    let mut c = client(a)?;
    if ty == "bytes" {
        let n = a.get("len").and_then(Value::as_u64).unwrap_or(16).min(4096) as usize;
        return Ok(json!({"va": format!("{va:#x}"), "bytes": hex(&read_mem(&mut c, va, n)?)}));
    }
    Ok(json!({"va": format!("{va:#x}"), "type": ty, "value": read_typed(&mut c, va, &ty)?}))
}

fn raw_write(a: &Value) -> Result<Value, String> {
    let (va, ty) = target(a)?;
    let val = match a.get("value") {
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
        None => return Err("value missing".into()),
    };
    let mut c = client(a)?;
    if ty == "bytes" {
        let b = unhex(&val)?;
        let old = read_mem(&mut c, va, b.len())?;
        write_mem(&mut c, va, &b)?;
        if read_mem(&mut c, va, b.len())? != b {
            return Err("write did not stick".into());
        }
        return Ok(json!({"va": format!("{va:#x}"), "old": hex(&old), "new": hex(&b)}));
    }
    let (_, op, v) = split_edit(&format!("x={val}"))?;
    let (old, new) = set_typed(&mut c, va, &ty, op, v)?;
    Ok(json!({"va": format!("{va:#x}"), "type": ty, "old": old, "new": new}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_codec_roundtrip() {
        assert_eq!(encode("u16", 1250.0).unwrap(), vec![0xE2, 0x04]);
        assert_eq!(decode("u16", &[0xE2, 0x04]).unwrap(), json!(1250));
        assert_eq!(decode("i8", &[0xFF]).unwrap(), json!(-1));
        assert!(encode("u8", 256.0).is_err());
        assert!(encode("u8", -1.0).is_err());
        assert_eq!(unhex("0a ff").unwrap(), vec![10, 255]);
        assert_eq!(hex(&[1, 0xab]), "01ab");
    }

    #[test]
    fn live_edits_and_fields() {
        assert_eq!(split_edit("price*=2").unwrap(), ("price".into(), "*=", 2.0));
        assert_eq!(split_edit("hp=0x10").unwrap(), ("hp".into(), "=", 16.0));
        assert!(split_edit("hp").is_err());
        assert_eq!(apply_op(390.0, "*=", 2.0), 780.0);
        assert_eq!(apply_op(5.0, "-=", 2.0), 3.0);
        assert_eq!(item_field("attack", 13).unwrap(), (0x1A, "u8".into()));
        assert_eq!(item_field("price", 18).unwrap(), (0x0A, "u16".into()));
        assert_eq!(item_field("0x1C:u8", 13).unwrap(), (0x1C, "u8".into()));
        assert!(item_field("attack", 18).is_err());
        assert_eq!(party_field("hp"), Some((0x50, "u32")));
    }

    #[test]
    fn live_globals_and_va() {
        assert_eq!(global("gil"), Some((0x2164288, "u32")));
        let (va, ty) = target(&json!({"at": "inventory", "index": 3})).unwrap();
        assert_eq!((va, ty.as_str()), (0x21B7054 + 6, "u16"));
        assert!(parse_va("10").is_err());
        assert_eq!(parse_va("0x21B290C").unwrap(), 0x21B290C);
        assert!(foe_hook_lua().contains("0x385f60"));
    }

    #[test]
    fn live_ops_in_catalog() {
        let names: Vec<_> = catalog().iter().map(|c| c.0).collect();
        for n in ["live_status", "live_item_get", "live_item_set", "live_party", "live_foes", "live_read", "live_write"] {
            assert!(names.contains(&n), "{n}");
        }
    }

    #[test]
    fn live_no_game_is_a_clear_error() {
        let e = raw_read(&json!({"at": "gil", "port": 7869})).unwrap_err();
        assert!(e.contains("dev port"), "{e}");
    }
}
