// Treasure chests in map scripts (ps2data/plan_master/<lang>/plan_map/<area>/<map>/global/<map>.ebp).
// Record layout (analysis/re-2026-12-10/chests.md, roller 0x2FAFD0): 0x18 bytes in EBP2 section 0,
//   +0 u8 slot (0, 1, 2, ... within the table), +1..+3 0, +4 s16 x, +6 s16 z, +8 flags (0x40 = random gil 1..N),
//   +9 opened-flag index (0xFF none), +0xA spawn %, +0xB gil %, +0xC/+0xE normal items (50/50),
//   +0x10/+0x12 Diamond Armlet items (95/5), +0x14/+0x16 gil normal/armlet. 0xFFFF = empty.
// Tables are found by scanning section 0 for runs of records with slots 0, 1, 2, ... that pass the field checks;
// `scan` is strict so that a false run is unlikely (see analysis/player-modkit-plan.md "Chest scan").
use serde_json::{json, Value};

pub const REC: usize = 0x18;
pub const MAX_TABLE_OFFSET: usize = 0x1000;

#[derive(Clone, Debug, PartialEq)]
pub struct Chest {
    /// Byte offset of the record inside EBP2 section 0 (the patch line's offset).
    pub off: usize,
    pub slot: u8,
    pub x: i16,
    pub z: i16,
    pub flags: u8,
    pub opened: u8,
    pub spawn: u8,
    pub gil_chance: u8,
    pub items: [u16; 2],
    pub armlet: [u16; 2],
    pub gil: [u16; 2],
}

fn u16at(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}

pub fn valid_item(id: u16) -> bool {
    id == 0xFFFF || id < 0x40 || (0x1000..0x11A4).contains(&id) || (0x2000..0x2200).contains(&id) || (0x8000..0x8200).contains(&id)
}

/// EBP2 section k as (start, end) in the file.
pub fn section(d: &[u8], k: usize) -> Option<(usize, usize)> {
    if d.len() < 0x80 || &d[..4] != b"EBP2" {
        return None;
    }
    let off = |i: usize| u32::from_le_bytes(d[0x10 + 4 * i..0x14 + 4 * i].try_into().unwrap()) as usize;
    let s = off(k);
    if s == 0 || s >= d.len() {
        return None;
    }
    let e = (0..28).map(off).filter(|&o| o > s).min().unwrap_or(d.len()).min(d.len());
    Some((s, e))
}

fn decode(sec: &[u8], o: usize) -> Chest {
    Chest {
        off: o,
        slot: sec[o],
        x: u16at(sec, o + 4) as i16,
        z: u16at(sec, o + 6) as i16,
        flags: sec[o + 8],
        opened: sec[o + 9],
        spawn: sec[o + 0xA],
        gil_chance: sec[o + 0xB],
        items: [u16at(sec, o + 0xC), u16at(sec, o + 0xE)],
        armlet: [u16at(sec, o + 0x10), u16at(sec, o + 0x12)],
        gil: [u16at(sec, o + 0x14), u16at(sec, o + 0x16)],
    }
}

fn plausible(c: &Chest, slot: u8, sec: &[u8]) -> bool {
    let o = c.off;
    c.slot == slot
        && sec[o + 1..o + 4] == [0, 0, 0]
        && c.flags & !0x7F == 0
        && (1..=100).contains(&c.spawn)
        // every real record fills the armlet slots or the armlet gil (0x3F/0x19 by default, or the fixed item)
        && !(c.armlet == [0, 0] && c.gil[1] == 0)
        && (c.x, c.z) != (0, 0)
        && c.gil_chance <= 100
        && c.items.iter().chain(c.armlet.iter()).all(|&i| valid_item(i))
        // something to give: an item, or gil with a gil chance
        && (c.items.iter().chain(c.armlet.iter()).any(|&i| i != 0xFFFF) || (c.gil_chance > 0 && c.gil[0] > 0))
        // not a run of zero-filled words: items 0000 everywhere with no gil would be a padding block
        && !(c.items == [0, 0] && c.armlet == [0, 0] && c.gil == [0, 0])
}

/// Every chest record in an EBP2 file (offsets relative to section 0).
pub fn scan(d: &[u8]) -> Vec<Chest> {
    let Some((s, e)) = section(d, 0) else { return vec![] };
    let sec = &d[s..e];
    let mut out = vec![];
    let mut o = 0;
    while o + REC <= sec.len() {
        let mut run = vec![];
        let mut p = o;
        while p + REC <= sec.len() && run.len() < 32 {
            let c = decode(sec, p);
            if !plausible(&c, run.len() as u8, sec) {
                break;
            }
            run.push(c);
            p += REC;
        }
        // A one-record run needs more evidence: a real spawn chance and a real item or gil amount.
        let strong = run.len() >= 2 || run.first().is_some_and(|c| c.spawn > 0 && c.opened != 0 && (c.items[0] != 0 || c.gil[0] != 0));
        if !run.is_empty() && strong {
            // The real table is the first one, near the start of the script data (0x100-0x600 in every checked map);
            // later matches are code or other data that happens to fit.
            if o < MAX_TABLE_OFFSET {
                out.extend(run);
            }
            break;
        } else {
            o += 4;
        }
    }
    out
}

pub fn encode(c: &Chest) -> [u8; REC] {
    let mut b = [0u8; REC];
    b[0] = c.slot;
    b[4..6].copy_from_slice(&(c.x as u16).to_le_bytes());
    b[6..8].copy_from_slice(&(c.z as u16).to_le_bytes());
    b[8] = c.flags;
    b[9] = c.opened;
    b[0xA] = c.spawn;
    b[0xB] = c.gil_chance;
    for (i, v) in c.items.iter().chain(c.armlet.iter()).chain(c.gil.iter()).enumerate() {
        b[0xC + 2 * i..0xE + 2 * i].copy_from_slice(&v.to_le_bytes());
    }
    b
}

pub fn to_json(c: &Chest, name: &dyn Fn(u16) -> String) -> Value {
    let it = |v: &[u16; 2]| v.iter().map(|&i| json!({"id": format!("{i:04X}"), "name": name(i)})).collect::<Vec<_>>();
    json!({
        "offset": format!("{:#x}", c.off), "slot": c.slot, "x": c.x, "z": c.z,
        "spawn": c.spawn, "gil_chance": c.gil_chance, "opened_flag": c.opened,
        "random_gil": c.flags & 0x40 != 0,
        "items": it(&c.items), "armlet_items": it(&c.armlet), "gil": c.gil,
    })
}
