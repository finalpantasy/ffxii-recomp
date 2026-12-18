// Drop simulator. Chests only: the chest rules are decoded (analysis/re-2026-12-10/chests.md). Enemy drop, steal
// and poach tables are NOT decoded anywhere in the project, so an enemy request is refused.
use crate::chests::Chest;
use crate::ops::Ctx;
use crate::rando::Rng;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![(
        "drop_sim",
        "Chest drop odds and a seeded simulation (spawn chance, gil, item pair, Diamond Armlet 95/5). Enemy drops/steal/poach are not decoded.",
        json!({"type":"object","properties":{
            "map":{"type":"string","description":"map name, e.g. sav_d01"},
            "chest":{"type":"string","description":"chest offset (0x hex) or slot number; default every chest on the map"},
            "attempts":{"type":"integer","description":"opens to simulate (default 1000, max 5000000)"},
            "seed":{"type":"string"},
            "armlet":{"type":"boolean","description":"Diamond Armlet worn by the leader"},
            "assume_spawned":{"type":"boolean","description":"skip the spawn roll"},
            "enemy":{"type":"string","description":"refused: enemy tables are not decoded"}},
            "required":[]}),
    )]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    (op == "drop_sim").then(|| run(ctx, a))
}

/// Exact odds of one chest open. `items` holds (id, probability of the whole open).
pub struct Odds {
    pub gil: f64,
    pub gil_amount: u16,
    pub gil_random: bool,
    pub items: Vec<(u16, f64)>,
    pub empty: f64,
}

pub fn odds(c: &Chest, armlet: bool, assume_spawned: bool) -> Odds {
    let spawn = if assume_spawned { 1.0 } else { c.spawn.min(100) as f64 / 100.0 };
    let amount = c.gil[armlet as usize];
    let gp = c.gil_chance.min(100) as f64 / 100.0;
    let gil = if amount == 0 { 0.0 } else { gp };
    let (pair, split) = if armlet { (c.armlet, 0.95) } else { (c.items, 0.5) };
    let mut items: Vec<(u16, f64)> = vec![];
    let mut empty = 1.0 - spawn + spawn * (gp - gil);
    for (id, p) in [(pair[0], split), (pair[1], 1.0 - split)] {
        let pr = spawn * (1.0 - gp) * p;
        if id == 0xFFFF {
            empty += pr;
        } else if let Some(e) = items.iter_mut().find(|e| e.0 == id) {
            e.1 += pr;
        } else {
            items.push((id, pr));
        }
    }
    Odds { gil: spawn * gil, gil_amount: amount, gil_random: c.flags & 0x40 != 0, items, empty }
}

pub struct Sim {
    pub gil_drops: u64,
    pub gil_total: u64,
    pub empty: u64,
    pub items: BTreeMap<u16, u64>,
}

/// Run `n` opens with the game's rolls (rand%100 for spawn, then gil, then the item split).
pub fn simulate(c: &Chest, armlet: bool, assume_spawned: bool, n: u64, rng: &mut Rng) -> Sim {
    let mut s = Sim { gil_drops: 0, gil_total: 0, empty: 0, items: BTreeMap::new() };
    for _ in 0..n {
        if !assume_spawned && (rng.below(100) as u8) >= c.spawn {
            s.empty += 1;
            continue;
        }
        let amount = c.gil[armlet as usize];
        if (rng.below(100) as u8) < c.gil_chance {
            if amount == 0 {
                s.empty += 1;
            } else {
                s.gil_drops += 1;
                s.gil_total += if c.flags & 0x40 != 0 { rng.below(amount as usize) as u64 + 1 } else { amount as u64 };
            }
            continue;
        }
        let r = rng.below(100);
        let id = if armlet {
            if r < 95 { c.armlet[0] } else { c.armlet[1] }
        } else if r < 50 {
            c.items[0]
        } else {
            c.items[1]
        };
        if id == 0xFFFF {
            s.empty += 1;
        } else {
            *s.items.entry(id).or_insert(0) += 1;
        }
    }
    s
}

fn run(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    if a.get("enemy").is_some() {
        return Err("enemy drop, steal and poach tables are not decoded in this project, so only chests can be simulated (pass 'map')".into());
    }
    let map = a.get("map").and_then(Value::as_str).ok_or("map is required (chest odds only; enemy tables are not decoded)")?;
    let n = a.get("attempts").and_then(Value::as_u64).unwrap_or(1000).clamp(1, 5_000_000);
    let armlet = a.get("armlet").and_then(Value::as_bool).unwrap_or(false);
    let assume = a.get("assume_spawned").and_then(Value::as_bool).unwrap_or(false);
    let seed = a.get("seed").and_then(Value::as_str).unwrap_or("0").to_string();
    let all = crate::ops::load_chests(ctx)?;
    let mc = all.iter().find(|m| m.map.eq_ignore_ascii_case(map)).ok_or_else(|| format!("no chests in map '{map}'"))?;
    let pick = a.get("chest").and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_u64().map(|n| n.to_string())));
    let chosen: Vec<&Chest> = mc
        .chests
        .iter()
        .filter(|c| match &pick {
            None => true,
            Some(p) => {
                let p = p.trim();
                match p.strip_prefix("0x").map(|h| usize::from_str_radix(h, 16)) {
                    Some(Ok(off)) => c.off == off,
                    _ => p.parse::<u8>().map(|s| c.slot == s).unwrap_or(false),
                }
            }
        })
        .collect();
    if chosen.is_empty() {
        return Err("no chest matches".into());
    }
    let nm = ctx.game()?.namer();
    let mut out = vec![];
    for c in chosen {
        let o = odds(c, armlet, assume);
        let mut rng = Rng::new(&seed, &format!("{}:{}", mc.map, c.off));
        let s = simulate(c, armlet, assume, n, &mut rng);
        let avg = if o.gil_random { (o.gil_amount as f64 + 1.0) / 2.0 } else { o.gil_amount as f64 };
        out.push(json!({
            "offset": format!("{:#x}", c.off), "slot": c.slot,
            "spawn_percent": c.spawn, "gil_percent": c.gil_chance,
            "gil_amount": o.gil_amount, "gil_random_1_to_amount": o.gil_random,
            "odds": {"gil": o.gil, "empty": o.empty,
                     "items": o.items.iter().map(|(i, p)| json!({"id": format!("{i:04X}"), "name": nm(*i), "p": p})).collect::<Vec<_>>()},
            "expected": {"attempts": n, "gil_total": o.gil * avg * n as f64,
                         "items": o.items.iter().map(|(i, p)| json!({"name": nm(*i), "count": p * n as f64})).collect::<Vec<_>>()},
            "simulated": {"attempts": n, "gil_drops": s.gil_drops, "gil_total": s.gil_total, "empty": s.empty,
                          "items": s.items.iter().map(|(i, k)| json!({"id": format!("{i:04X}"), "name": nm(*i), "count": k})).collect::<Vec<_>>()},
        }));
    }
    Ok(json!({"map": mc.map, "armlet": armlet, "seed": seed, "chests": out,
              "not_covered": "enemy drop, steal and poach tables are not decoded; the Thief's Cuffs steal modifier and Poach rules are not modeled"}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn chest() -> Chest {
        Chest { off: 0x100, slot: 3, x: 0, z: 0, flags: 0, opened: 0, spawn: 50, gil_chance: 30, items: [0x1000, 0xFFFF], armlet: [0x2000, 0x2001], gil: [200, 400] }
    }
    #[test]
    fn odds_add_up() {
        let c = chest();
        for armlet in [false, true] {
            let o = odds(&c, armlet, false);
            let total = o.gil + o.empty + o.items.iter().map(|i| i.1).sum::<f64>();
            assert!((total - 1.0).abs() < 1e-9, "{total}");
        }
        let o = odds(&c, true, true);
        assert!((o.items.iter().find(|i| i.0 == 0x2000).unwrap().1 - 0.7 * 0.95).abs() < 1e-9);
    }
    #[test]
    fn simulation_tracks_odds_and_is_seeded() {
        let c = chest();
        let run = |s: &str| simulate(&c, true, true, 100_000, &mut Rng::new(s, "x"));
        let r = run("a");
        assert!((r.gil_drops as f64 / 100_000.0 - 0.3).abs() < 0.01);
        assert!((r.items[&0x2000] as f64 / 100_000.0 - 0.665).abs() < 0.01);
        assert_eq!(run("a").items, r.items);
    }
    #[test]
    fn enemy_is_refused_and_other_ops_pass() {
        let mut ctx = Ctx::new(None, None);
        let e = call(&mut ctx, "drop_sim", &json!({"enemy": "Wolf"})).unwrap().unwrap_err();
        assert!(e.contains("not decoded"));
        assert!(call(&mut ctx, "other", &json!({})).is_none());
    }
    #[test]
    fn real_map_when_archive_exists() {
        if !std::path::Path::new(&crate::game::vbf_path(None)).exists() {
            return;
        }
        let mut ctx = Ctx::new(None, None);
        let maps = crate::ops::load_chests(&mut ctx).unwrap();
        let m = maps[0].map.clone();
        let r = call(&mut ctx, "drop_sim", &json!({"map": m, "attempts": 100, "seed": "t"})).unwrap().unwrap();
        assert!(!r["chests"].as_array().unwrap().is_empty());
    }
}
