// Named fields of the item tables in battle_pack.bin. Edits become patch lines (`p <sec> r <rec> <off> <type> <op> <v>`)
// in every language's battle_pack.bin, which the recomp merges field by field with other mods.
// `confirmed` says how far a field's meaning has been checked; see analysis/re-2026-12-10/game-data-tables.md.
use crate::game::{self, Game};
use serde_json::{json, Value};

pub struct Field {
    pub name: &'static str,
    pub section: usize,
    pub off: usize,
    pub ty: &'static str,
    pub applies: &'static str,
    pub confirmed: &'static str,
    pub help: &'static str,
}

pub const FIELDS: &[Field] = &[
    Field { name: "price", section: 13, off: 0x12, ty: "u16", applies: "gear", confirmed: "data (sword series 390, 800, 1250 ...)", help: "Shop price in gil (gear)" },
    Field { name: "attack", section: 13, off: 0x1A, ty: "u8", applies: "weapon", confirmed: "in game (menus at once; battles after a new game or luau-recompute-stats)", help: "Weapon attack power" },
    Field { name: "defense", section: 13, off: 0x18, ty: "u8", applies: "armor", confirmed: "formula in save.md (cached Defense +0x37)", help: "Armor defense; shield evade for shields" },
    Field { name: "magick_resist", section: 13, off: 0x19, ty: "u8", applies: "armor", confirmed: "formula in save.md (cached Magick Resist +0x38)", help: "Armor magick resist" },
    Field { name: "evade", section: 13, off: 0x1D, ty: "u8", applies: "weapon", confirmed: "formula in save.md (cached evade bytes)", help: "Weapon evade" },
    Field { name: "price", section: 18, off: 0x0A, ty: "u16", applies: "item", confirmed: "data (item-names.md: +A u16 price)", help: "Shop price in gil (consumables)" },
];

/// (section, record) of an item id: gear 0x1000+n is section 13 record n; consumables 0x00-0x3F section 18.
pub fn record_of(id: u16) -> Result<(usize, usize), String> {
    match id {
        0x0000..=0x003F => Ok((18, id as usize)),
        0x1000..=0x122B => Ok((13, (id - 0x1000) as usize)),
        _ => Err(format!("{id:04X} is a {}; only consumables (0000-003F) and gear (1000-122B) have stat records", game::kind_name(id))),
    }
}

pub fn field(name: &str, section: usize) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.name == name && f.section == section)
}

fn read(rec: &[u8], off: usize, ty: &str) -> i64 {
    match ty {
        "u8" => rec[off] as i64,
        "i8" => rec[off] as i8 as i64,
        "u16" => u16::from_le_bytes([rec[off], rec[off + 1]]) as i64,
        "i16" => i16::from_le_bytes([rec[off], rec[off + 1]]) as i64,
        "u32" => u32::from_le_bytes(rec[off..off + 4].try_into().unwrap()) as i64,
        _ => i32::from_le_bytes(rec[off..off + 4].try_into().unwrap()) as i64,
    }
}

fn type_size(ty: &str) -> Option<usize> {
    match ty {
        "u8" | "i8" => Some(1),
        "u16" | "i16" => Some(2),
        "u32" | "i32" | "f32" => Some(4),
        _ => None,
    }
}

pub fn record(g: &mut Game, id: u16) -> Result<(usize, usize, Vec<u8>), String> {
    let (sec, rec) = record_of(id)?;
    let secs = g.pack()?;
    let s = &secs[sec];
    let (start, count, size) = game::st2e(s).ok_or("section is not an st2e table")?;
    if rec >= count {
        return Err(format!("{id:04X}: record {rec} past the table's {count} records"));
    }
    Ok((sec, rec, s[start + rec * size..start + (rec + 1) * size].to_vec()))
}

pub fn show(g: &mut Game, id: u16) -> Result<Value, String> {
    let (sec, rec, bytes) = record(g, id)?;
    let fields: Vec<Value> = FIELDS
        .iter()
        .filter(|f| f.section == sec)
        .map(|f| json!({"field": f.name, "value": read(&bytes, f.off, f.ty), "offset": format!("{:#x}", f.off), "type": f.ty, "for": f.applies, "confirmed": f.confirmed}))
        .collect();
    Ok(json!({
        "id": format!("{id:04X}"), "name": g.name(id), "kind": game::kind_name(id),
        "section": sec, "record": rec,
        "fields": fields,
        "bytes": bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "),
    }))
}

/// Turn `field=value` (or `field+=v`, `field*=v`, `0x1C:u8=5`) into a patch line for this item.
pub fn edit_line(id: u16, spec: &str) -> Result<String, String> {
    let (sec, rec) = record_of(id)?;
    let (lhs, op, val) = ["+=", "-=", "*=", "|=", "="]
        .iter()
        .find_map(|op| spec.find(op).map(|i| (spec[..i].trim(), *op, spec[i + op.len()..].trim())))
        .ok_or_else(|| format!("'{spec}': expected field=value (or +=, -=, *=, |=)"))?;
    let (off, ty) = if let Some((o, t)) = lhs.split_once(':') {
        let o = parse_int(o).ok_or_else(|| format!("bad offset '{o}'"))? as usize;
        type_size(t).ok_or_else(|| format!("bad type '{t}' (u8 u16 u32 i8 i16 i32 f32)"))?;
        (o, t.to_string())
    } else {
        let f = field(lhs, sec).ok_or_else(|| {
            let names: Vec<&str> = FIELDS.iter().filter(|f| f.section == sec).map(|f| f.name).collect();
            format!("no field '{lhs}' for {id:04X}; fields: {} (or raw OFFSET:TYPE such as 0x1C:u8)", names.join(", "))
        })?;
        (f.off, f.ty.to_string())
    };
    let size = if sec == 13 { 0x34 } else { 0x0C };
    if off + type_size(&ty).unwrap() > size {
        return Err(format!("offset {off:#x} {ty} is past the {size}-byte record"));
    }
    if ty != "f32" {
        let v = parse_int(val).ok_or_else(|| format!("'{val}' is not a whole number"))?;
        let bits = 8 * type_size(&ty).unwrap() as u32;
        let (lo, hi) = if ty.starts_with('i') { (-(1i64 << (bits - 1)), (1i64 << (bits - 1)) - 1) } else { (0, (1i64 << bits) - 1) };
        if op == "=" && !(lo..=hi).contains(&v) {
            return Err(format!("{v} does not fit {ty} ({lo}..{hi})"));
        }
    }
    Ok(format!("p {sec} r {rec} {off:#04X} {ty} {op} {val}").replace("0X", "0x"))
}

pub fn parse_int(s: &str) -> Option<i64> {
    let s = s.trim();
    let (neg, t) = s.strip_prefix('-').map(|t| (true, t)).unwrap_or((false, s));
    let v = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) { i64::from_str_radix(h, 16).ok()? } else { t.parse().ok()? };
    Some(if neg { -v } else { v })
}

/// Archive paths of every battle_pack.bin the patch goes to.
pub fn pack_targets(g: &Game) -> Vec<String> {
    g.pack_langs().into_iter().map(Game::pack_path).collect()
}

pub fn list(g: &mut Game, find: Option<&str>, kind: Option<&str>) -> Result<Value, String> {
    let names = g.names()?.clone();
    let mut ids: Vec<u16> = names.keys().copied().collect();
    ids.sort();
    let f = find.map(|s| s.to_lowercase());
    Ok(Value::Array(
        ids.into_iter()
            .filter(|&id| kind.is_none_or(|k| game::kind_name(id).replace(' ', "_") == k || (k == "item" && id < 0x40)))
            .filter(|id| f.as_ref().is_none_or(|f| names[id].to_lowercase().contains(f.as_str())))
            .map(|id| json!({"id": format!("{id:04X}"), "name": names[&id], "kind": game::kind_name(id)}))
            .collect(),
    ))
}
