// Gambit editing on a save: what each character can use (owned gambits, learned magicks and technicks,
// items in the bag), validated edits, and auto-setup presets built from that.
use crate::gamedata::Data;
use crate::save::{self, GambitSet, SaveFile, Slot};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// License records (section 12) whose category byte (+2) is 0x84 (magicks) or 0x85 (technicks) list the
/// action ids they teach.
fn licensed_actions(d: &Data, s: &SaveFile, c: usize) -> BTreeSet<u16> {
    let mut out = BTreeSet::new();
    for l in &d.licenses {
        if (l.raw[2] == 0x84 || l.raw[2] == 0x85) && s.has_license(c, l.index) {
            out.extend(l.contents.iter().copied().filter(|&a| a < 0x200));
        }
    }
    out
}

pub struct Kit {
    pub gambits: Vec<u16>,          // owned gambit ids (0x60xx)
    pub actions: BTreeSet<u16>,     // usable action ids
    pub items: BTreeSet<u16>,       // usable item actions (0x52 + item id) with stock
}

/// Everything character `c` can put in a gambit slot right now.
pub fn kit(d: &Data, s: &SaveFile, c: usize) -> Kit {
    let mut gambits: Vec<u16> = s.id_list(save::OWNED_GAMBITS, 256).into_iter().filter(|&g| g & 0xFF00 == 0x6000).collect();
    gambits.sort();
    gambits.dedup();
    let lic = licensed_actions(d, s, c);
    let mut actions = BTreeSet::new();
    for m in s.id_list(save::OWNED_MAGICKS, 0x60) {
        if m & 0xF000 == 0x3000 && lic.contains(&(m - 0x3000)) {
            actions.insert(m - 0x3000);
        }
    }
    for t in s.id_list(save::OWNED_TECHNICKS, 0x30) {
        if t & 0xF000 == 0x4000 {
            let a = 0x9E + (t - 0x4000);
            if lic.contains(&a) {
                actions.insert(a);
            }
        }
    }
    actions.insert(0x96); // Attack
    let mut items = BTreeSet::new();
    for i in 0..0x40u16 {
        if s.owned(i) > 0 {
            items.insert(0x52 + i);
        }
    }
    Kit { gambits, actions, items }
}

impl Kit {
    fn can(&self, a: u16) -> bool {
        self.actions.contains(&a) || self.items.contains(&a)
    }
}

/// A rule: condition (by target type and condition code, so it does not depend on text), candidate actions
/// best first, and a priority used to choose rules when slots are short.
struct Rule {
    target: u8,
    code: u16,
    actions: &'static [&'static str],
    magick_only: bool,
    priority: u8,
}

const fn r(target: u8, code: u16, actions: &'static [&'static str], priority: u8) -> Rule {
    Rule { target, code, actions, magick_only: false, priority }
}
const fn rm(target: u8, code: u16, actions: &'static [&'static str], priority: u8) -> Rule {
    Rule { target, code, actions, magick_only: true, priority }
}

const FOE: u8 = 1;
const ALLY: u8 = 2;
const SELF: u8 = 4;
const HEAL_BIG: &[&str] = &["Curaja", "Curaga", "Cura", "Cure", "X-Potion", "Hi-Potion", "Potion"];
const HEAL_MAGICK: &[&str] = &["Curaja", "Curaga", "Cura", "Cure"];
const ATTACK: &[&str] = &["Attack"];

pub const PRESETS: &[(&str, &str)] = &[
    ("balanced", "Best performance: revive, heal, then focus the leader's target"),
    ("cover", "Cover every angle: also cure every status and keep buffs up"),
    ("healer", "Healer first: heals early, cures statuses, attacks last"),
    ("damage", "Damage: exploit elemental weaknesses, then attack"),
    ("items", "Items only: no MP spent, uses potions and remedies"),
];

fn preset_rules(p: &str) -> Result<Vec<Rule>, String> {
    let revive = r(ALLY, 0x0600, &["Arise", "Raise", "Phoenix Down"], 100);
    let petrify = r(ALLY, 0x0602, &["Stona", "Gold Needle"], 70);
    let charge = r(SELF, 0x3F01, &["Charge"], 60);
    let leader = r(FOE, 0x3801, ATTACK, 90);
    let nearest = r(FOE, 0x3800, ATTACK, 95);
    let statuses = || {
        vec![
            r(ALLY, 0x0609, &["Vox", "Echo Herbs"], 55),
            r(ALLY, 0x0607, &["Blindna", "Eye Drops"], 50),
            r(ALLY, 0x0608, &["Poisona", "Antidote"], 50),
            r(ALLY, 0x0606, &["Esuna", "Remedy"], 45),
            r(ALLY, 0x0605, &["Esuna", "Remedy"], 45),
            r(ALLY, 0x0603, &["Esuna", "Chronos Tear"], 45),
            r(ALLY, 0x060F, &["Esuna", "Remedy"], 40),
            r(ALLY, 0x060A, &["Esuna", "Remedy"], 40),
            r(ALLY, 0x060B, &["Esuna", "Handkerchief"], 40),
            r(ALLY, 0x0610, &["Cleanse", "Remedy"], 40),
            r(ALLY, 0x0604, &["Esuna", "Alarm Clock"], 40),
        ]
    };
    let buffs = || {
        vec![
            rm(ALLY, 0x0000, &["Hastega", "Haste"], 35),
            rm(ALLY, 0x0000, &["Protectga", "Protect"], 30),
            rm(ALLY, 0x0000, &["Shellga", "Shell"], 30),
        ]
    };
    let mut v = match p {
        "balanced" => vec![revive, r(ALLY, 0x0F06, HEAL_BIG, 98), petrify, rm(ALLY, 0x0F03, HEAL_MAGICK, 75), charge, leader, nearest],
        "cover" => {
            let mut v = vec![revive, r(ALLY, 0x0F06, HEAL_BIG, 98), petrify, rm(ALLY, 0x0F03, HEAL_MAGICK, 75), charge];
            v.extend(statuses());
            v.extend(buffs());
            v.extend([leader, nearest]);
            v
        }
        "healer" => {
            let mut v = vec![revive, r(ALLY, 0x0F05, HEAL_BIG, 99), rm(ALLY, 0x0F02, HEAL_MAGICK, 85), petrify, charge];
            v.extend(statuses());
            v.extend([leader, nearest]);
            v
        }
        "damage" => {
            let el: [(u16, &'static [&'static str]); 8] = [
                (0x1400, &["Firaja", "Firaga", "Fira", "Fire"]),
                (0x1401, &["Thundaja", "Thundaga", "Thundara", "Thunder"]),
                (0x1402, &["Blizzaja", "Blizzaga", "Blizzara", "Blizzard"]),
                (0x1403, &["Quake", "Stone", "Stonera"]),
                (0x1404, &["Waterja", "Waterga", "Watera", "Water"]),
                (0x1405, &["Aeroja", "Aeroga", "Aerora", "Aero"]),
                (0x1406, &["Holy"]),
                (0x1407, &["Dark", "Darkra", "Darkga"]),
            ];
            let mut v = vec![revive, r(ALLY, 0x0F06, HEAL_BIG, 92), charge];
            for (code, acts) in el {
                v.push(rm(FOE, code, acts, 70));
            }
            v.extend([leader, nearest]);
            v
        }
        "items" => vec![
            r(ALLY, 0x0600, &["Phoenix Down"], 100),
            r(ALLY, 0x0F06, &["Elixir", "X-Potion", "Hi-Potion", "Potion"], 98),
            r(ALLY, 0x0602, &["Gold Needle"], 70),
            r(ALLY, 0x0609, &["Echo Herbs"], 55),
            r(ALLY, 0x0607, &["Eye Drops"], 50),
            r(ALLY, 0x0608, &["Antidote"], 50),
            r(ALLY, 0x0F03, &["Hi-Potion", "Potion"], 60),
            leader,
            nearest,
        ],
        _ => return Err(format!("unknown preset '{p}' (balanced, cover, healer, damage, items)")),
    };
    // The catch-all attack stays last in the list order.
    v.sort_by_key(|x| x.code == 0x3800 && x.target == FOE);
    Ok(v)
}

/// The best set this character can run for a preset, within its unlocked slot count.
pub fn auto_set(d: &Data, s: &SaveFile, c: usize, preset: &str) -> Result<(GambitSet, Vec<String>), String> {
    let k = kit(d, s, c);
    let slots = s.slot_count(c).max(2);
    let mut picked: Vec<(usize, u8, u16, u16)> = vec![]; // (order, priority, gambit, action)
    let mut notes = vec![];
    for (order, rule) in preset_rules(preset)?.iter().enumerate() {
        let Some(g) = d.gambits.iter().find(|g| g.targets[0] == rule.target && g.conds[0] == rule.code && g.conds[1] == 0) else {
            continue;
        };
        if !k.gambits.contains(&g.id) {
            notes.push(format!("skipped '{}': gambit not owned", g.name));
            continue;
        }
        let act = rule.actions.iter().filter_map(|n| d.action_by_name(n)).find(|&a| (!rule.magick_only || a < 0x52) && k.can(a) && d.pair_ok(g.id, a).is_ok());
        let Some(a) = act else { continue };
        if picked.iter().any(|p| p.2 == g.id && p.3 == a) {
            continue;
        }
        picked.push((order, rule.priority, g.id, a));
    }
    if picked.len() > slots {
        let mut by_pri = picked.clone();
        by_pri.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let keep: Vec<usize> = by_pri.iter().take(slots).map(|p| p.0).collect();
        for p in &picked {
            if !keep.contains(&p.0) {
                notes.push(format!("no slot left for '{} -> {}'", d.gambit_name(p.2), d.action_name(p.3)));
            }
        }
        picked.retain(|p| keep.contains(&p.0));
    }
    let mut set = s.gambit_set(c, s.active_set(c));
    for (i, sl) in set.slots.iter_mut().enumerate() {
        *sl = match picked.get(i) {
            Some(p) => Slot { cond: p.2, action: p.3, on: true },
            None => Slot { cond: 0xFFFF, action: 0xFFFF, on: false },
        };
    }
    Ok((set, notes))
}

pub fn char_name(c: usize) -> String {
    save::PARTY_NAMES.get(c).map(|s| s.to_string()).unwrap_or_else(|| format!("Character {c}"))
}

pub fn set_json(d: &Data, g: &GambitSet) -> Value {
    Value::Array(
        g.slots
            .iter()
            .enumerate()
            .map(|(i, sl)| {
                json!({"slot": i + 1, "on": sl.on, "condition": format!("{:04X}", sl.cond), "condition_name": d.gambit_name(sl.cond),
                       "action": format!("{:04X}", sl.action), "action_name": d.action_name(sl.action)})
            })
            .collect(),
    )
}

/// The save's party (Vaan to Penelo) with level, slots, active set and all three sets.
pub fn show(d: &Data, s: &SaveFile) -> Value {
    let chars: Vec<Value> = (0..6)
        .map(|c| {
            json!({"character": c, "name": char_name(c), "level": s.level(c), "slots": s.slot_count(c), "active_set": s.active_set(c) + 1,
                   "sets": (0..3).map(|k| set_json(d, &s.gambit_set(c, k))).collect::<Vec<_>>()})
        })
        .collect();
    json!({"save": s.path.display().to_string(), "gil": s.gil(), "party": s.party(), "characters": chars})
}

/// What one character can choose from, with names (for pickers in the UI and for AI clients).
pub fn options(d: &Data, s: &SaveFile, c: usize) -> Value {
    let k = kit(d, s, c);
    let g: Vec<Value> = k.gambits.iter().map(|&id| json!({"id": format!("{id:04X}"), "name": d.gambit_name(id)})).collect();
    let a: Vec<Value> = k.actions.iter().chain(k.items.iter()).map(|&id| json!({"id": format!("{id:04X}"), "name": d.action_name(id), "item": id >= 0x52 && id < 0x92})).collect();
    json!({"character": c, "name": char_name(c), "gambits": g, "actions": a})
}

pub fn parse_id(v: &Value, d: &Data, gambit: bool) -> Result<u16, String> {
    let s = match v {
        Value::Null => return Ok(0xFFFF),
        Value::Number(n) => return Ok(n.as_u64().unwrap_or(0xFFFF) as u16),
        Value::String(s) => s.trim().to_string(),
        _ => return Err("ids are strings or numbers".into()),
    };
    if s.is_empty() || s == "-" {
        return Ok(0xFFFF);
    }
    let hex = s.trim_start_matches("0x");
    if hex.len() == 4 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return u16::from_str_radix(hex, 16).map_err(|e| e.to_string());
    }
    let found = if gambit { d.gambit_by_name(&s) } else { d.action_by_name(&s) };
    found.ok_or_else(|| format!("no {} named '{s}'", if gambit { "gambit" } else { "action" }))
}
