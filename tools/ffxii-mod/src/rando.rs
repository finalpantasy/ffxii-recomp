// Seeded treasure randomizer with a reachability solver.
//
// Locations are chest item slots (normal pair, Diamond Armlet pair). Each location has a sphere: the story value at
// which its map's area is first entered in the main story (tools/storyrun/mapstages.tsv, built into the binary);
// areas the story never enters are optional and count as reachable only after the last gate. A location is
// guaranteed when the chest always spawns (spawn 100), never rolls gil, and both slots of its pair hold the item.
//
// Progression items (key items 0x8000-0x81FF, plus `progression` lines of the logic file) may only go to guaranteed
// locations whose sphere comes before every gate that needs them, placed by assumed fill. Everything else is
// shuffled freely within its pool. `verify` replays the result from story 0 and fails on any gate it cannot pass
// or any progression item that is missing or not guaranteed: the lock-out check. It runs on every generated mod
// and again from the written patch lines (`ffxii-mod check`).
use crate::chests::Chest;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const MAPSTAGES: &str = include_str!("../../storyrun/mapstages.tsv");
pub const DEFAULT_LOGIC: &str = include_str!("../logic/ffxii.logic");

// --- RNG: splitmix64 seeded from FNV-1a of the seed and settings, so a seed + settings string reproduces a run. ---
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: &str, settings: &str) -> Rng {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in seed.bytes().chain([0u8]).chain(settings.bytes()) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        Rng(h)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

// --- settings ---------------------------------------------------------------------------------------------------
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// global: any chest; area: within the map's area (e.g. all sav_ maps); map: within one map.
    pub pool: String,
    /// Shuffle the Diamond Armlet pairs too.
    pub armlet: bool,
    /// Keep gear in gear slots and consumables in consumable slots (closer to the original balance).
    pub by_kind: bool,
    /// Make every chest always appear (spawn 100%).
    pub always_spawn: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { pool: "global".into(), armlet: true, by_kind: true, always_spawn: false }
    }
}

impl Settings {
    /// Settings string: `pool=global,armlet=1,kind=1,spawn=0` (any order; missing keys keep their defaults).
    pub fn parse(s: &str) -> Result<Settings, String> {
        let mut st = Settings::default();
        for part in s.split([',', ' ', ';']).filter(|p| !p.is_empty()) {
            let (k, v) = part.split_once('=').ok_or_else(|| format!("settings: '{part}' is not key=value"))?;
            let b = || match v {
                "1" | "on" | "yes" | "true" => Ok(true),
                "0" | "off" | "no" | "false" => Ok(false),
                _ => Err(format!("settings: {k} takes 1 or 0, not '{v}'")),
            };
            match k {
                "pool" if ["global", "area", "map"].contains(&v) => st.pool = v.into(),
                "pool" => return Err("settings: pool is global, area or map".into()),
                "armlet" => st.armlet = b()?,
                "kind" => st.by_kind = b()?,
                "spawn" => st.always_spawn = b()?,
                _ => return Err(format!("settings: unknown key '{k}' (pool, armlet, kind, spawn)")),
            }
        }
        Ok(st)
    }
    pub fn to_string(&self) -> String {
        format!("pool={},armlet={},kind={},spawn={}", self.pool, self.armlet as u8, self.by_kind as u8, self.always_spawn as u8)
    }
}

// --- logic ------------------------------------------------------------------------------------------------------
#[derive(Clone, Debug, Default)]
pub struct Logic {
    /// story value of the gate -> items the player must hold to pass it
    pub gates: BTreeMap<u32, Vec<u16>>,
    pub progression: BTreeSet<u16>,
    /// area or map name -> story value at which it is first entered
    pub sphere: HashMap<String, u32>,
}

impl Logic {
    /// The built-in logic: map spheres from the story stage list and gates/progression from logic/ffxii.logic,
    /// then an optional user logic file on top (`gate <story> <item> ...`, `progression <item> ...`,
    /// `sphere <map or area> <story>`).
    pub fn load(extra: Option<&str>) -> Result<Logic, String> {
        let mut l = Logic::default();
        for line in MAPSTAGES.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 4 || f[3] == "-" {
                continue;
            }
            let Ok(story) = f[0].trim().parse::<u32>() else { continue };
            let map = f[3].trim().to_lowercase();
            let area = map.get(..3).unwrap_or(&map).to_string();
            for k in [map, area] {
                let e = l.sphere.entry(k).or_insert(story);
                *e = (*e).min(story);
            }
        }
        l.parse(DEFAULT_LOGIC, "built-in logic")?;
        if let Some(t) = extra {
            l.parse(t, "logic file")?;
        }
        Ok(l)
    }

    fn parse(&mut self, text: &str, what: &str) -> Result<(), String> {
        for (n, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let w: Vec<&str> = line.split_whitespace().collect();
            let item = |s: &str| u16::from_str_radix(s.trim_start_matches("0x"), 16).map_err(|_| format!("{what} line {}: bad item id '{s}'", n + 1));
            match w[0] {
                "gate" if w.len() >= 3 => {
                    let story: u32 = w[1].parse().map_err(|_| format!("{what} line {}: bad story value", n + 1))?;
                    let items = w[2..].iter().map(|s| item(s)).collect::<Result<Vec<_>, _>>()?;
                    self.progression.extend(items.iter().copied());
                    self.gates.entry(story).or_default().extend(items);
                }
                "progression" => {
                    for s in &w[1..] {
                        self.progression.insert(item(s)?);
                    }
                }
                "sphere" if w.len() == 3 => {
                    self.sphere.insert(w[1].to_lowercase(), w[2].parse().map_err(|_| format!("{what} line {}: bad story value", n + 1))?);
                }
                _ => return Err(format!("{what} line {}: '{line}' (gate <story> <items>, progression <items>, sphere <map> <story>)", n + 1)),
            }
        }
        Ok(())
    }

    pub fn is_progression(&self, id: u16) -> bool {
        (0x8000..0x8200).contains(&id) || self.progression.contains(&id)
    }

    /// Story value at which a map's chests become reachable; None = optional (after the last gate).
    pub fn map_sphere(&self, map: &str) -> Option<u32> {
        let m = map.to_lowercase();
        self.sphere.get(&m).or_else(|| self.sphere.get(m.get(..3).unwrap_or(&m))).copied()
    }
}

// --- locations and placement --------------------------------------------------------------------------------------
#[derive(Clone, Debug)]
pub struct MapChests {
    pub map: String,
    /// archive path of the in/ script (the original the offsets come from)
    pub path: String,
    pub chests: Vec<Chest>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loc {
    pub map: usize,
    pub chest: usize,
    /// 0 = normal pair (+0xC/+0xE), 1 = Diamond Armlet pair (+0x10/+0x12)
    pub pair: u8,
    /// slot within the pair
    pub slot: u8,
}

pub fn item_at(maps: &[MapChests], l: Loc) -> u16 {
    let c = &maps[l.map].chests[l.chest];
    if l.pair == 0 { c.items[l.slot as usize] } else { c.armlet[l.slot as usize] }
}

fn set_item(maps: &mut [MapChests], l: Loc, id: u16) {
    let c = &mut maps[l.map].chests[l.chest];
    if l.pair == 0 { c.items[l.slot as usize] = id } else { c.armlet[l.slot as usize] = id }
}

pub fn guaranteed(c: &Chest) -> bool {
    c.spawn >= 100 && c.gil_chance == 0
}

fn pool_key(st: &Settings, maps: &[MapChests], l: Loc, id: u16) -> String {
    let where_ = match st.pool.as_str() {
        "map" => maps[l.map].map.clone(),
        "area" => maps[l.map].map.get(..3).unwrap_or("").to_string(),
        _ => String::new(),
    };
    let kind = if st.by_kind { format!("{}", id >> 12) } else { String::new() };
    format!("{where_}/{kind}/{}", l.pair)
}

pub struct Outcome {
    pub maps: Vec<MapChests>,
    pub moved: usize,
    pub progression_placed: Vec<(u16, Loc)>,
}

pub fn randomize(orig: &[MapChests], st: &Settings, logic: &Logic, rng: &mut Rng) -> Result<Outcome, String> {
    let mut maps = orig.to_vec();
    if st.always_spawn {
        for m in &mut maps {
            for c in &mut m.chests {
                c.spawn = 100;
            }
        }
    }
    // Every filled item slot is a location; progression items are pulled out and placed first.
    let mut locs = vec![];
    let mut prog = vec![];
    for (mi, m) in maps.iter().enumerate() {
        for (ci, _) in m.chests.iter().enumerate() {
            for pair in 0..if st.armlet { 2 } else { 1 } {
                for slot in 0..2 {
                    let l = Loc { map: mi, chest: ci, pair, slot };
                    let id = item_at(&maps, l);
                    if id == 0xFFFF {
                        continue;
                    }
                    if logic.is_progression(id) {
                        // a progression item fills its whole chest (both pairs); count it once per chest
                        if pair == 0 && slot == 0 {
                            prog.push(id);
                        }
                        continue;
                    }
                    locs.push((l, id));
                }
            }
        }
    }
    // Progression chests: their slots are taken out of the free pool and refilled by the placement below.
    let prog_chests: BTreeSet<(usize, usize)> = locs_of_progression(&maps, logic);
    let mut progression_placed = vec![];
    if !prog.is_empty() {
        // Candidates: guaranteed chests with no progression item yet. Assumed fill, latest gate first.
        rng.shuffle(&mut prog);
        prog.sort_by_key(|&id| std::cmp::Reverse(first_gate_needing(logic, id).unwrap_or(u32::MAX)));
        let mut free: Vec<(usize, usize)> = (0..maps.len())
            .flat_map(|mi| (0..maps[mi].chests.len()).map(move |ci| (mi, ci)))
            .filter(|&(mi, ci)| guaranteed(&maps[mi].chests[ci]))
            .collect();
        rng.shuffle(&mut free);
        let mut placed: Vec<(u16, (usize, usize))> = vec![];
        for (k, &id) in prog.iter().enumerate() {
            let assumed: Vec<u16> = prog[k + 1..].to_vec();
            let limit = first_gate_needing(logic, id);
            let reach = reachable_story(logic, &assumed, &placed, &maps);
            let pick = free.iter().position(|&(mi, _)| {
                let s = logic.map_sphere(&maps[mi].map);
                match (s, limit) {
                    (Some(s), Some(g)) => s < g && s <= reach,
                    (Some(s), None) => s <= reach,
                    (None, None) => true,
                    (None, Some(_)) => false,
                }
            });
            let Some(i) = pick else {
                return Err(format!("no reachable always-there chest left for progression item {id:04X}"));
            };
            let at = free.remove(i);
            placed.push((id, at));
        }
        // Clear old progression chests to the displaced ordinary items, then write the progression chests.
        for &(mi, ci) in &prog_chests {
            let c = &mut maps[mi].chests[ci];
            c.items = [0xFFFF; 2];
            c.armlet = [0xFFFF; 2];
        }
        for &(id, (mi, ci)) in &placed {
            // displaced ordinary items rejoin the pool at the old progression chests
            for pair in 0..2u8 {
                for slot in 0..2u8 {
                    let l = Loc { map: mi, chest: ci, pair, slot };
                    let old = item_at(&maps, l);
                    if old != 0xFFFF && !logic.is_progression(old) {
                        locs.retain(|&(x, _)| x != l);
                        if let Some(&(pm, pc)) = prog_chests.iter().find(|&&(pm, pc)| {
                            let c = &maps[pm].chests[pc];
                            c.items[slot as usize] == 0xFFFF && pair == 0 || c.armlet[slot as usize] == 0xFFFF && pair == 1
                        }) {
                            let nl = Loc { map: pm, chest: pc, pair, slot };
                            set_item(&mut maps, nl, old);
                            locs.push((nl, old));
                        }
                    }
                }
            }
            let c = &mut maps[mi].chests[ci];
            c.items = [id; 2];
            c.armlet = [id; 2];
            progression_placed.push((id, Loc { map: mi, chest: ci, pair: 0, slot: 0 }));
        }
    }
    // Ordinary items: shuffle within each pool.
    let mut pools: BTreeMap<String, Vec<(Loc, u16)>> = BTreeMap::new();
    for &(l, id) in &locs {
        pools.entry(pool_key(st, &maps, l, id)).or_default().push((l, id));
    }
    let mut moved = 0;
    for (_, v) in pools {
        let mut ids: Vec<u16> = v.iter().map(|&(_, id)| id).collect();
        rng.shuffle(&mut ids);
        for ((l, old), id) in v.into_iter().zip(ids) {
            moved += (old != id) as usize;
            set_item(&mut maps, l, id);
        }
    }
    Ok(Outcome { maps, moved, progression_placed })
}

fn locs_of_progression(maps: &[MapChests], logic: &Logic) -> BTreeSet<(usize, usize)> {
    let mut s = BTreeSet::new();
    for (mi, m) in maps.iter().enumerate() {
        for (ci, c) in m.chests.iter().enumerate() {
            if c.items.iter().chain(c.armlet.iter()).any(|&i| i != 0xFFFF && logic.is_progression(i)) {
                s.insert((mi, ci));
            }
        }
    }
    s
}

fn first_gate_needing(logic: &Logic, id: u16) -> Option<u32> {
    logic.gates.iter().find(|(_, items)| items.contains(&id)).map(|(&s, _)| s)
}

/// How far the story can go holding `have` plus whatever the placed progression chests give once reachable.
fn reachable_story(logic: &Logic, have: &[u16], placed: &[(u16, (usize, usize))], maps: &[MapChests]) -> u32 {
    let mut held: BTreeSet<u16> = have.iter().copied().collect();
    let mut story = 0u32;
    loop {
        // collect everything reachable at this story value
        let mut grew = false;
        for &(id, (mi, _)) in placed {
            if !held.contains(&id) && logic.map_sphere(&maps[mi].map).is_some_and(|s| s <= story) {
                held.insert(id);
                grew = true;
            }
        }
        // advance through every gate whose items are held
        let next = logic.gates.iter().find(|(&s, _)| s > story);
        match next {
            Some((&s, need)) if need.iter().all(|i| held.contains(i)) => {
                // everything up to the next gate opens
                let upto = logic.gates.range(s + 1..).next().map(|(&n, _)| n - 1).unwrap_or(u32::MAX);
                story = upto;
            }
            Some((&s, _)) => {
                story = story.max(s - 1);
                if !grew {
                    return story;
                }
            }
            None => return u32::MAX,
        }
        if story == u32::MAX {
            return story;
        }
    }
}

/// The lock-out check. Returns problems (empty = the game can be finished and every progression item is
/// collectable); `orig` is the unmodified data, `now` the result.
pub fn verify(orig: &[MapChests], now: &[MapChests], logic: &Logic) -> Vec<String> {
    let mut problems = vec![];
    if orig.len() != now.len() {
        problems.push("map list differs from the original".into());
        return problems;
    }
    let mut need: BTreeMap<u16, usize> = BTreeMap::new();
    let mut have: BTreeMap<u16, usize> = BTreeMap::new();
    let mut placed = vec![];
    for (mi, (a, b)) in orig.iter().zip(now).enumerate() {
        if a.chests.len() != b.chests.len() {
            problems.push(format!("{}: chest count changed", a.map));
            continue;
        }
        for (ci, (x, y)) in a.chests.iter().zip(&b.chests).enumerate() {
            if (x.slot, x.x, x.z, x.opened, x.flags) != (y.slot, y.x, y.z, y.opened, y.flags) {
                problems.push(format!("{} chest {}: slot, place or opened flag changed", a.map, x.slot));
            }
            let empty = |c: &Chest| c.items.iter().chain(c.armlet.iter()).all(|&i| i == 0xFFFF) && (c.gil_chance == 0 || c.gil[0] == 0);
            if empty(y) && !empty(x) {
                problems.push(format!("{} chest {}: now gives nothing", a.map, x.slot));
            }
            for &i in x.items.iter().chain(x.armlet.iter()) {
                if i != 0xFFFF && logic.is_progression(i) {
                    *need.entry(i).or_default() += 1;
                }
            }
            let prog: Vec<u16> = y.items.iter().chain(y.armlet.iter()).copied().filter(|&i| i != 0xFFFF && logic.is_progression(i)).collect();
            if let Some(&id) = prog.first() {
                *have.entry(id).or_default() += prog.len();
                if !guaranteed(y) || prog.len() != 4 {
                    problems.push(format!("{} chest {}: progression item {id:04X} is not certain (spawn {}%, gil {}%, {} of 4 slots)", a.map, y.slot, y.spawn, y.gil_chance, prog.len()));
                }
                placed.push((id, (mi, ci)));
            }
        }
    }
    for (id, n) in &need {
        if have.get(id).copied().unwrap_or(0) == 0 {
            problems.push(format!("progression item {id:04X} ({n} slots in the original) is gone"));
        }
    }
    // Replay: every gate must be passable with what is reachable before it.
    let mut held: BTreeSet<u16> = BTreeSet::new();
    for (&story, items) in &logic.gates {
        for &(id, (mi, _)) in &placed {
            if logic.map_sphere(&now[mi].map).is_some_and(|s| s < story) {
                held.insert(id);
            }
        }
        let missing: Vec<String> = items.iter().filter(|i| !held.contains(i) && need.contains_key(i)).map(|i| format!("{i:04X}")).collect();
        if !missing.is_empty() {
            problems.push(format!("story gate {story} needs {} but it is not reachable before the gate", missing.join(", ")));
        }
    }
    problems
}
