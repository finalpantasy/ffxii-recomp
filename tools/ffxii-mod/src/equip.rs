//! Equipment: the gear table (battle_pack section 13), each item's bonus record, the game's
//! damage formulas per weapon family, and an optimizer that equips characters from a save.
//!
//! Gear record (0x34 bytes, id 0x1000 + index): +4 category, +7 slot (high 3 bits: 0 weapon,
//! 1 off-hand, 2 head, 3 body, 4 accessory), +0x18 defense / shield evade, +0x19 magick resist /
//! shield magick evade, +0x1A weapon attack, +0x1C critical %, +0x1D weapon evade, +0x25 stance
//! (1 and 3 hold a shield), +0x28 u16 byte offset of the bonus record (0 = none).
//! Bonus record (0x18 bytes after the 557 gear records): +0 u16 HP, +2 u16 MP, +4..+7 the four
//! stats, +8 u32 statuses granted, +0xC u32 status immunities (gambit status numbering),
//! +0x10..+0x14 element masks Absorb, Immune, Half, Weak, Potency.
//! Formulas: analysis/re-2026-12-10/damage-formula.md; cached record bytes: analysis/formats/save.md.

use crate::save::SaveFile;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

pub const SLOTS: [&str; 5] = ["weapon", "offhand", "head", "body", "accessory"];
pub const STATUS: [&str; 32] = [
    "KO", "Stone", "Petrify", "Stop", "Sleep", "Confuse", "Doom", "Blind", "Poison", "Silence", "Sap", "Oil", "Reverse", "Disable",
    "Immobilize", "Slow", "Disease", "Lure", "Protect", "Shell", "Haste", "Bravery", "Faith", "Reflect", "Vanish", "Regen", "Float",
    "Berserk", "Bubble", "HP Critical", "Libra", "status 31",
];
pub const ELEMENTS: [&str; 8] = ["fire", "lightning", "ice", "earth", "water", "wind", "holy", "dark"];
/// Bad statuses an immunity requirement can name.
pub const AILMENTS: [usize; 15] = [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15, 16, 12];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bonus {
    pub hp: i32,
    pub mp: i32,
    pub stats: [i32; 4], // record +0x32.. order: strength, magick, vitality, speed
    pub grants: u32,
    pub immune: u32,
    pub el: [u8; 5], // absorb, immune, half, weak, potency
}

#[derive(Clone, Debug)]
pub struct Gear {
    pub id: u16,
    pub name: String,
    pub cat: u8,
    pub slot: usize,
    pub b18: u8,
    pub b19: u8,
    pub atk: u8,
    pub crit: u8,
    pub evade: u8,
    pub stance: u8,
    pub bonus: Bonus,
}

impl Gear {
    pub fn is_weapon(&self) -> bool {
        self.slot == 0 && (1..=0x11).contains(&self.cat)
    }
    pub fn is_shield(&self) -> bool {
        self.slot == 1 && self.cat == 0x12
    }
    /// Ammunition kind 0x21 arrows, 0x22 bolts, 0x23 shot, 0x24 bombs.
    pub fn ammo_kind(&self) -> Option<u8> {
        (self.slot == 1 && (0x21..=0x24).contains(&self.cat)).then_some(self.cat)
    }
    /// The ammunition a weapon fires, if any.
    pub fn needs_ammo(&self) -> Option<u8> {
        match self.cat {
            0x07 => Some(0x21),
            0x08 => Some(0x22),
            0x09 => Some(0x23),
            0x11 => Some(0x24),
            _ => None,
        }
    }
    pub fn holds_shield(&self) -> bool {
        self.stance == 1 || self.stance == 3
    }
    pub fn family(&self) -> &'static str {
        match self.cat {
            0x01 => "sword",
            0x02 => "greatsword",
            0x03 => "katana",
            0x04 => "ninja sword",
            0x05 => "spear",
            0x06 => "pole",
            0x07 => "bow",
            0x08 => "crossbow",
            0x09 => "gun",
            0x0A => "axe",
            0x0B => "hammer",
            0x0C => "dagger",
            0x0D => "rod",
            0x0E => "staff",
            0x0F => "mace",
            0x10 => "measure",
            0x11 => "hand-bomb",
            0x12 => "shield",
            0x13 => "light hat",
            0x14 => "mystic hat",
            0x15 => "helm",
            0x16 => "light armor",
            0x17 => "mystic armor",
            0x18 => "heavy armor",
            0x19..=0x20 => "accessory",
            0x21 => "arrows",
            0x22 => "bolts",
            0x23 => "shot",
            0x24 => "bombs",
            _ => "gear",
        }
    }
}

pub fn parse(sec13: &[u8], names: &[String]) -> Vec<Gear> {
    let Some((start, count, size)) = crate::game::st2e(sec13) else { return vec![] };
    let attrs = start + count * size;
    let mut out = vec![];
    for i in 0..count {
        let r = &sec13[start + i * size..start + i * size + size];
        let name = names.get(i).cloned().unwrap_or_default();
        if name.is_empty() || name.contains("Reserve") || name.contains("NOT USED") || r[4] == 0 {
            continue;
        }
        let off = u16::from_le_bytes([r[0x28], r[0x29]]) as usize;
        let mut bonus = Bonus::default();
        if off != 0 && attrs + off + 0x18 <= sec13.len() {
            let a = &sec13[attrs + off..attrs + off + 0x18];
            bonus = Bonus {
                hp: u16::from_le_bytes([a[0], a[1]]) as i32,
                mp: u16::from_le_bytes([a[2], a[3]]) as i32,
                stats: [a[4] as i32, a[5] as i32, a[6] as i32, a[7] as i32],
                grants: u32::from_le_bytes(a[8..12].try_into().unwrap()),
                immune: u32::from_le_bytes(a[12..16].try_into().unwrap()),
                el: [a[0x10], a[0x11], a[0x12], a[0x13], a[0x14]],
            };
        }
        let slot = (r[7] >> 5) as usize;
        if slot > 4 {
            continue;
        }
        let weaponish = slot == 0 || (0x21..=0x24).contains(&r[4]);
        out.push(Gear {
            id: 0x1000 + i as u16,
            name,
            cat: r[4],
            slot,
            b18: r[0x18],
            b19: r[0x19],
            atk: if weaponish { r[0x1A] } else { 0 },
            crit: if slot == 0 { r[0x1C] } else { 0 },
            evade: if slot == 0 { r[0x1D] } else { 0 },
            stance: r[0x25],
            bonus,
        });
    }
    out
}

fn mask_names(m: u32, names: &[&str]) -> Vec<String> {
    (0..32).filter(|b| m & (1 << b) != 0).map(|b| names.get(b).map(|s| s.to_string()).unwrap_or(format!("bit {b}"))).collect()
}

pub fn gear_json(g: &Gear) -> Value {
    let b = &g.bonus;
    let mut v = json!({"id": format!("{:04X}", g.id), "name": g.name, "slot": SLOTS[g.slot], "type": g.family()});
    if g.is_weapon() || g.ammo_kind().is_some() {
        v["attack"] = json!(g.atk);
    }
    if g.is_weapon() {
        v["evade"] = json!(g.evade);
        v["critical"] = json!(g.crit);
        v["shield"] = json!(g.holds_shield());
    }
    if g.is_shield() {
        v["evade"] = json!(g.b18);
        v["magick_evade"] = json!(g.b19);
    }
    if g.slot >= 2 {
        v["defense"] = json!(g.b18);
        v["magick_resist"] = json!(g.b19);
    }
    let mut fx = vec![];
    for (k, n) in [(b.hp, "HP"), (b.mp, "MP")] {
        if k != 0 {
            fx.push(format!("{n} +{k}"));
        }
    }
    for (i, n) in ["Strength", "Magick", "Vitality", "Speed"].iter().enumerate() {
        if b.stats[i] != 0 {
            fx.push(format!("{n} +{}", b.stats[i]));
        }
    }
    for s in mask_names(b.grants, &STATUS) {
        fx.push(format!("auto-{s}"));
    }
    for s in mask_names(b.immune, &STATUS) {
        fx.push(format!("immune {s}"));
    }
    for (k, n) in ["absorbs", "immune", "halves", "weak to", "boosts"].iter().enumerate() {
        for e in mask_names(b.el[k] as u32, &ELEMENTS) {
            fx.push(format!("{n} {e}"));
        }
    }
    v["effects"] = json!(fx);
    v
}

/// Character stats with no gear bonuses, derived from the record's cached values.
#[derive(Clone, Debug)]
pub struct Base {
    pub level: i32,
    pub hp: i32,
    pub mp: i32,
    pub stats: [i32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Totals {
    pub hp: i32,
    pub mp: i32,
    pub stats: [i32; 4],
    pub attack: i32,
    pub defense: i32,
    pub magick_resist: i32,
    pub evade: i32,
    pub magick_evade: i32,
    pub grants: u32,
    pub immune: u32,
    pub el: [u8; 5],
    pub damage: f64,
}

/// Enemy the damage goal is measured against.
#[derive(Clone, Copy, Debug)]
pub struct Foe {
    pub defense: f64,
    pub magick_resist: f64,
}

pub type Loadout = [u16; 5];

pub struct Db {
    pub gear: Vec<Gear>,
    by_id: HashMap<u16, usize>,
    licensed_by: HashMap<u16, Vec<usize>>, // gear id -> license indexes that grant it
}

impl Db {
    pub fn new(gear: Vec<Gear>, licenses: &[crate::gamedata::License]) -> Db {
        let by_id = gear.iter().enumerate().map(|(i, g)| (g.id, i)).collect();
        let mut licensed_by: HashMap<u16, Vec<usize>> = HashMap::new();
        for l in licenses {
            for &c in &l.contents {
                if (0x1000..0x2000).contains(&c) {
                    licensed_by.entry(c).or_default().push(l.index);
                }
            }
        }
        Db { gear, by_id, licensed_by }
    }
    pub fn get(&self, id: u16) -> Option<&Gear> {
        self.by_id.get(&id).map(|&i| &self.gear[i])
    }
    pub fn name(&self, id: u16) -> String {
        if id == 0xFFFF {
            return "(none)".into();
        }
        self.get(id).map(|g| g.name.clone()).unwrap_or_else(|| format!("gear {id:04X}"))
    }
    /// The character may equip this item: a license they hold lists it, or no license does.
    pub fn licensed(&self, s: &SaveFile, c: usize, id: u16) -> bool {
        match self.licensed_by.get(&id) {
            Some(ls) => ls.iter().any(|&l| s.has_license(c, l)),
            None => true,
        }
    }
    pub fn loadout(&self, s: &SaveFile, c: usize) -> Loadout {
        let r = s.rec(c);
        std::array::from_fn(|k| s.u16(r + 0x58 + 2 * k))
    }
    fn bonus_sum(&self, l: &Loadout) -> Bonus {
        let mut b = Bonus::default();
        for &id in l {
            if let Some(g) = self.get(id) {
                b.hp += g.bonus.hp;
                b.mp += g.bonus.mp;
                for k in 0..4 {
                    b.stats[k] += g.bonus.stats[k];
                }
                b.grants |= g.bonus.grants;
                b.immune |= g.bonus.immune;
                for k in 0..5 {
                    b.el[k] |= g.bonus.el[k];
                }
            }
        }
        b
    }
    pub fn base(&self, s: &SaveFile, c: usize) -> Base {
        let r = s.rec(c);
        let b = self.bonus_sum(&self.loadout(s, c));
        Base {
            level: s.u8(r + 0x1CA) as i32,
            hp: s.u32(r + 0x2C) as i32 - b.hp,
            mp: s.u16(r + 0x30) as i32 - b.mp,
            stats: std::array::from_fn(|k| s.u8(r + 0x32 + k) as i32 - b.stats[k]),
        }
    }

    pub fn totals(&self, base: &Base, l: &Loadout, foe: Foe) -> Totals {
        let b = self.bonus_sum(l);
        let g = |k: usize| self.get(l[k]);
        let stats: [i32; 4] = std::array::from_fn(|k| (base.stats[k] + b.stats[k]).clamp(0, 99));
        let sum = |parts: &[(usize, fn(&Gear) -> u8)]| parts.iter().map(|&(k, f)| g(k).map(|x| f(x) as i32).unwrap_or(0)).sum::<i32>().min(255);
        let shield = g(1).filter(|x| x.is_shield());
        let mut t = Totals {
            hp: (base.hp + b.hp).min(9999),
            mp: (base.mp + b.mp).min(999),
            stats,
            attack: sum(&[(0, |x| x.atk), (1, |x| x.atk)]),
            defense: sum(&[(2, |x| x.b18), (3, |x| x.b18), (4, |x| x.b18)]),
            magick_resist: sum(&[(2, |x| x.b19), (3, |x| x.b19), (4, |x| x.b19)]),
            evade: g(0).map(|x| x.evade as i32).unwrap_or(0) + shield.map(|x| x.b18 as i32).unwrap_or(0),
            magick_evade: shield.map(|x| x.b19 as i32).unwrap_or(0),
            grants: b.grants,
            immune: b.immune,
            el: b.el,
            damage: 0.0,
        };
        t.damage = damage(g(0), &t, base.level, foe);
        t
    }
}

/// Expected damage of one hit (random term at its mean, 1.0625), by the game's formula for the
/// weapon family. Critical hits (bows, crossbows, guns) add their chance times the x2 multiplier.
pub fn damage(w: Option<&Gear>, t: &Totals, lv: i32, foe: Foe) -> f64 {
    let (st, mg, vt, sp) = (t.stats[0] as f64, t.stats[1] as f64, t.stats[2] as f64, t.stats[3] as f64);
    let (lv, atk) = (lv as f64, t.attack as f64);
    let r = atk * 1.0625;
    let Some(w) = w.filter(|w| w.is_weapon()) else {
        return 0.0;
    };
    let base = match w.cat {
        0x01 | 0x02 | 0x05 | 0x08 | 0x0D | 0x10 => (r - foe.defense).max(0.0) * (1.0 + st * (lv + st) / 256.0),
        0x04 | 0x07 | 0x0C => (r - foe.defense).max(0.0) * (1.0 + st * (lv + sp) / 218.0),
        0x03 | 0x0E => (r - foe.defense).max(0.0) * (1.0 + st * (lv + mg) / 256.0),
        // Axes and hammers roll ATK x U(0, 1.111): the mean of max(0, ATK x U - DEF).
        0x0A | 0x0B => {
            let top = atk * 1.111;
            let m = if top > foe.defense { (top - foe.defense).powi(2) / (2.0 * top) } else { 0.0 };
            m * (st * (lv + vt) / 128.0)
        }
        0x11 => (r - foe.defense).max(0.0) * (st * (lv + vt) / 128.0),
        0x06 => (r - foe.magick_resist).max(0.0) * (1.0 + st * (lv + st) / 256.0),
        0x09 => r * r,
        0x0F => (r - foe.defense).max(0.0) * (1.0 + mg * (lv + mg) / 256.0),
        _ => 0.0,
    };
    let crit = if matches!(w.cat, 0x07 | 0x08 | 0x09) { w.crit.min(100) as f64 / 100.0 } else { 0.0 };
    (base * (1.0 + crit)).min(9999.0)
}

pub const GOALS: &[(&str, &str)] = &[
    ("damage", "Most damage per hit by the game's formula for each weapon type"),
    ("balanced", "Damage, defenses and HP weighed together"),
    ("defense", "Highest Defense, then Magick Resist"),
    ("magick", "Magick Power and MP for casters"),
    ("evade", "Highest evasion"),
    ("hp", "Most HP"),
    ("speed", "Highest Speed"),
];

#[derive(Clone, Debug, Default)]
pub struct Needs {
    pub immune: u32,      // statuses that must be immune
    pub resist: u8,       // elements that must be absorbed, nulled or halved
    pub boost: u8,        // elements whose damage must be boosted
}

impl Needs {
    fn met(&self, t: &Totals) -> u32 {
        let resist = t.el[0] | t.el[1] | t.el[2];
        (self.immune & t.immune).count_ones() + (self.resist & resist).count_ones() + (self.boost & t.el[4]).count_ones()
    }
    pub fn total(&self) -> u32 {
        self.immune.count_ones() + self.resist.count_ones() + self.boost.count_ones()
    }
}

fn metric(goal: &str, t: &Totals, max: &Totals) -> f64 {
    let n = |a: f64, b: f64| if b > 0.0 { a / b } else { 0.0 };
    match goal {
        "damage" => t.damage + t.attack as f64 * 0.001,
        "defense" => t.defense as f64 * 1000.0 + t.magick_resist as f64 + t.hp as f64 * 0.0001,
        "magick" => t.stats[1] as f64 * 1000.0 + t.mp as f64 + t.magick_resist as f64 * 0.01,
        "evade" => t.evade as f64 * 1000.0 + t.magick_evade as f64 + t.defense as f64 * 0.01,
        "hp" => t.hp as f64 * 1000.0 + t.defense as f64,
        "speed" => t.stats[3] as f64 * 1000.0 + t.damage * 0.001,
        _ => {
            0.45 * n(t.damage, max.damage)
                + 0.2 * n(t.defense as f64, max.defense as f64)
                + 0.15 * n(t.magick_resist as f64, max.magick_resist as f64)
                + 0.1 * n(t.hp as f64, max.hp as f64)
                + 0.1 * n(t.evade as f64, max.evade as f64)
        }
    }
}

/// Stock each gear id has free for the characters being equipped: owned minus what everyone
/// else (characters not being optimized) has equipped.
pub fn free_stock(db: &Db, s: &SaveFile, chars: &[usize]) -> BTreeMap<u16, i32> {
    let mut stock = BTreeMap::new();
    for g in &db.gear {
        let n = s.owned(g.id) as i32 - s.equipped(g.id) as i32;
        stock.insert(g.id, n);
    }
    // The inventory word counts what is equipped; give back what these characters wear.
    for &c in chars {
        for id in db.loadout(s, c) {
            if let Some(v) = stock.get_mut(&id) {
                *v += 1;
            }
        }
    }
    stock.retain(|_, v| *v > 0);
    stock
}

pub struct Pick {
    pub loadout: Loadout,
    pub before: Totals,
    pub after: Totals,
    pub met: u32,
    pub notes: Vec<String>,
}

/// Best loadout for one character from the free stock (which it then takes from).
pub fn optimize(db: &Db, s: &SaveFile, c: usize, goal: &str, needs: &Needs, foe: Foe, stock: &mut BTreeMap<u16, i32>) -> Pick {
    let base = db.base(s, c);
    let current = db.loadout(s, c);
    let avail = |id: u16| stock.get(&id).copied().unwrap_or(0) > 0;
    let mut cand: [Vec<u16>; 5] = Default::default();
    for g in &db.gear {
        if avail(g.id) && db.licensed(s, c, g.id) {
            cand[g.slot].push(g.id);
        }
    }
    let mut notes = vec![];
    // Prune large slot lists to the items that are best on their own or that meet a need.
    for k in 2..5 {
        if cand[k].len() > 14 {
            let alone = |id: u16| {
                let mut l = [0xFFFF; 5];
                l[k] = id;
                let t = db.totals(&base, &l, foe);
                (needs.met(&t), metric(if goal == "damage" { "balanced" } else { goal }, &t, &Totals { damage: 1.0, defense: 99, magick_resist: 99, hp: 9999, evade: 99, ..Default::default() }))
            };
            let mut v: Vec<(u32, f64, u16)> = cand[k].iter().map(|&id| {
                let (m, x) = alone(id);
                (m, x, id)
            }).collect();
            v.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
            let keep: Vec<u16> = v.iter().enumerate().filter(|(i, x)| *i < 14 || x.0 > 0).map(|(_, x)| x.2).collect();
            cand[k] = keep;
        }
    }
    let mut combos: Vec<(Loadout, Totals)> = vec![];
    let mut weapons: Vec<u16> = cand[0].clone();
    weapons.push(0xFFFF);
    for &w in &weapons {
        let wg = db.get(w);
        let offs: Vec<u16> = match wg {
            Some(g) if g.needs_ammo().is_some() => {
                let kind = g.needs_ammo();
                cand[1].iter().copied().filter(|&o| db.get(o).and_then(|x| x.ammo_kind()) == kind).collect()
            }
            Some(g) if !g.holds_shield() => vec![0xFFFF],
            _ => cand[1].iter().copied().filter(|&o| db.get(o).is_some_and(|x| x.is_shield())).chain([0xFFFF]).collect(),
        };
        if offs.is_empty() {
            continue; // a ranged weapon with no ammunition of its kind
        }
        for &o in &offs {
            for &h in cand[2].iter().chain([&0xFFFF]) {
                for &b in cand[3].iter().chain([&0xFFFF]) {
                    for &a in cand[4].iter().chain([&0xFFFF]) {
                        let l = [w, o, h, b, a];
                        combos.push((l, db.totals(&base, &l, foe)));
                    }
                }
            }
        }
    }
    if !combos.iter().any(|x| x.0 == current) {
        combos.push((current, db.totals(&base, &current, foe)));
    }
    let mut max = Totals::default();
    for (_, t) in &combos {
        max.damage = max.damage.max(t.damage);
        max.defense = max.defense.max(t.defense);
        max.magick_resist = max.magick_resist.max(t.magick_resist);
        max.hp = max.hp.max(t.hp);
        max.evade = max.evade.max(t.evade);
    }
    let keep = |l: &Loadout| l.iter().zip(current.iter()).filter(|(a, b)| a == b).count();
    let best = combos
        .iter()
        .max_by(|(la, ta), (lb, tb)| {
            needs
                .met(ta)
                .cmp(&needs.met(tb))
                .then(metric(goal, ta, &max).total_cmp(&metric(goal, tb, &max)))
                .then(keep(la).cmp(&keep(lb)))
        })
        .map(|x| x.0)
        .unwrap_or(current);
    let after = db.totals(&base, &best, foe);
    let met = needs.met(&after);
    if met < needs.total() {
        notes.push(format!("{} of {} requirements met with the gear this save owns", met, needs.total()));
    }
    for id in best {
        if let Some(v) = stock.get_mut(&id) {
            *v -= 1;
        }
    }
    Pick { loadout: best, before: db.totals(&base, &current, foe), after, met, notes }
}

pub fn totals_json(t: &Totals) -> Value {
    let resist = t.el[0] | t.el[1] | t.el[2];
    json!({
        "hp": t.hp, "mp": t.mp, "strength": t.stats[0], "magick": t.stats[1], "vitality": t.stats[2], "speed": t.stats[3],
        "attack": t.attack, "defense": t.defense, "magick_resist": t.magick_resist, "evade": t.evade, "magick_evade": t.magick_evade,
        "damage": t.damage.round() as i64,
        "immune": mask_names(t.immune, &STATUS), "auto": mask_names(t.grants, &STATUS),
        "resists": mask_names(resist as u32, &ELEMENTS), "boosts": mask_names(t.el[4] as u32, &ELEMENTS),
    })
}

pub fn loadout_json(db: &Db, l: &Loadout) -> Value {
    Value::Object(SLOTS.iter().zip(l.iter()).map(|(k, &id)| (k.to_string(), json!({"id": format!("{id:04X}"), "name": db.name(id)}))).collect())
}

/// Write a loadout: both character tables, the inventory's equipped counts, and the cached
/// stat bytes the game builds battle actors from (save.md formulas; stat bytes move by the
/// change in gear bonuses).
pub fn apply(db: &Db, s: &mut SaveFile, c: usize, l: &Loadout) {
    let old = db.loadout(s, c);
    if &old == l {
        return;
    }
    let base = db.base(s, c);
    let foe = Foe { defense: 0.0, magick_resist: 0.0 };
    let t = db.totals(&base, l, foe);
    for id in old {
        s.add_equipped(id, -1);
    }
    for &id in l {
        s.add_equipped(id, 1);
    }
    for tbl in crate::save::TABLES {
        let r = tbl + c * crate::save::REC;
        for (k, &id) in l.iter().enumerate() {
            s.put16(r + 0x58 + 2 * k, id);
        }
        s.put32(r + 0x2C, t.hp as u32);
        s.put16(r + 0x30, t.mp as u16);
        for k in 0..4 {
            s.image[r + 0x32 + k] = t.stats[k] as u8;
        }
        s.image[r + 0x36] = t.attack as u8;
        s.image[r + 0x37] = t.defense as u8;
        s.image[r + 0x38] = t.magick_resist as u8;
        s.image[r + 0x3A] = db.get(l[0]).map(|g| g.evade).unwrap_or(0);
        s.image[r + 0x3B] = db.get(l[1]).filter(|g| g.is_shield()).map(|g| g.b18).unwrap_or(0);
        s.image[r + 0x3D] = t.evade.min(255) as u8;
        if s.u32(r + 0x50) > t.hp as u32 {
            s.put32(r + 0x50, t.hp as u32);
        }
        if s.u16(r + 0x54) > t.mp as u16 {
            s.put16(r + 0x54, t.mp as u16);
        }
    }
}

pub fn parse_needs(v: &Value) -> Result<Needs, String> {
    let mut n = Needs::default();
    let list = |k: &str| -> Vec<String> { v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_lowercase())).collect()).unwrap_or_default() };
    for s in list("immune") {
        let b = STATUS.iter().position(|x| x.to_lowercase() == s).ok_or(format!("unknown status '{s}'"))?;
        n.immune |= 1 << b;
    }
    for (key, field) in [("resist", 0), ("boost", 1)] {
        for s in list(key) {
            let b = ELEMENTS.iter().position(|x| *x == s).ok_or(format!("unknown element '{s}' (fire, lightning, ice, earth, water, wind, holy, dark)"))?;
            if field == 0 {
                n.resist |= 1 << b;
            } else {
                n.boost |= 1 << b;
            }
        }
    }
    Ok(n)
}
