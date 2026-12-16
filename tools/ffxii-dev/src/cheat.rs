//! Dev powers: gil, LP, levels and EXP, licenses, items and gear, name
//! lookup. The game-side code is cheat.luau; anything that calls game
//! functions runs as a job on the game thread (dev.job) and is collected here.

use crate::Client;
use std::time::{Duration, Instant};

pub const CHEAT: &str = include_str!("cheat.luau");

pub const HELP: &str = "\
Dev powers (slot: 0-5 Vaan Ashe Fran Balthier Basch Penelo, a list 0,3, or all):
  chars [slot]                 level, EXP, LP, licenses, HP, MP
  heal [slot]                  HP, MP and Mist bars to max (KO stays: revive)
  lead [slot]                  show or set the party leader (the game's setter 0x327850)
  act <id> [user] [target]     run battle action id (hex, word table 0) through the executor
                               0x385F60; user/target: slot 0-5, foe, none, or a record address
                               (default: the leader on a live foe the executor has seen)
  lineup [slots]               show or set the battle party: up to 3 slots in order (0,2,5); the
                               rest go to reserve, the first leads (game routine 0x3261D0)
  talkables [maxdist]          every object the talk search walks (crystals, clerks, NPCs):
                               talk id as `npcs` shows it, position, distance, flags;
                               counters also print their talk point (customer side),
                               objects the map has not placed say `unplaced`
  foes [all]                   field foes (all: every placed actor), nearest first: actor slot,
                               record, word +0, x y z, distance
  touches [all]                walk-in (touch) regions, armed and placed, nearest first (all: every one)
  tptouch [k]                  teleport onto the k-th armed touch region; fires its walk-in event
  tpfoe [k] [gap]              teleport to gap units (default 3) short of the k-th nearest foe;
                               tpfoe slot <s> [gap] picks actor slot s from `foes all`
  status [slot] [name|bit] [off] [raw]  show the status masks, or inflict (off: cure) one
                               through the game (0x30E360); raw writes rec8 +0x64 directly
                               (ko petrify stone stop blind poison silence oil slow disease
                               protect berserk, or bit 0-31)
  gil [n|+n|-n]                show or set gil (0..99,999,999)
  lp <slot> <n|+n>             set or add LP (0..99,999)
  level <slot> <L>             level up to L through the game's own level-up
                               (stat growth); EXP rises to L's threshold
  exp <slot> <n>               set EXP and level up to the level it reaches
  licenses <slot> all|none|<92 hex>   all learns through the board routine
                               (Quickenings, Espers, Mist charge as in play);
                               none or hex set raw bits; then stat recompute
  maxout [slot]                level 99 and every license
  give <id|lo-hi|name> [n] [set]   give n (1) through the game's handlers;
                               ids hex: 00xx items, 10xx-11xx weapons/armor/
                               accessories/ammo, 20xx loot, 30xx magicks,
                               40xx technicks, 60xx gambits, 80xx key items;
                               a name (several words ok) is looked up with items; set =
                               set the count instead of adding (cap 99)
  items [filter]               givable ids and names: items, gear, loot, magicks
  inventory [filter]           owned items, gear and loot with counts (read-only)
  gear [filter]                weapon/armor/accessory ids and names
  names <sub> [filter]         a word-table sub-table (0 magicks, 1 gear,
                               3 abilities, 11 key items, 12 loot and places)
  names find <text>            every word-table entry containing text
  gambit [slot]                the active gambit set, by name
  gambit list [filter]         gambit conditions (index, name)
  gambit <slot> <pos> <condition> then <action>   set slot pos (0-11) and
                               turn it on (or a quoted '->'); names as in names 6 (conditions) and
                               names 0 (actions: magicks, items, technicks);
                               the game's gambit check (0x327A10) refuses pairs the
                               menu would (wrong target, unavailable); end with force to skip it
  gambit <slot> <pos> on|off   toggle one slot; gambit <slot> clear
";

fn q(s: &str) -> String {
    format!("{s:?}")
}

fn load(c: &mut Client) -> Result<(), String> {
    c.lua(crate::PRELUDE)?;
    c.lua(CHEAT).map(|_| ())
}

/// Runs a Luau expression on the game thread with `cpu` in scope (next
/// frame of the task walker) and returns its value.
pub fn job(c: &mut Client, expr: &str) -> Result<String, String> {
    let id = c.lua(&format!("return dev.job(function(cpu) return {expr} end)"))?;
    let id = id.trim().to_string();
    if id.parse::<u64>().is_err() {
        return Err(format!("could not queue the job: {id}"));
    }
    let t0 = Instant::now();
    let mut stepped = false;
    loop {
        let r = c.lua(&format!("return dev.take({id})"))?;
        let r = r.trim_end();
        if r != "<pending>" {
            return match r.strip_prefix("error: ") {
                Some(e) => Err(e.to_string()),
                None => Ok(r.to_string() + "\n"),
            };
        }
        let waited = t0.elapsed();
        if !stepped && waited > Duration::from_secs(1) {
            // A paused game thread never reaches the hook: run two frames.
            if c.req("ping", None).map(|p| p.contains("paused")).unwrap_or(false) {
                c.req("step 2", None)?;
            }
            stepped = true;
        }
        if waited > Duration::from_secs(20) {
            return Err(format!("job {id} still queued after 20 s: the game is not running frames"));
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn hex(s: &str) -> Result<u32, String> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).map_err(|_| format!("not a hex id: {s}"))
}

fn int(s: &str) -> Result<i64, String> {
    let t = s.replace([',', '_'], "");
    match t.strip_prefix("0x") {
        Some(h) => i64::from_str_radix(h, 16).map_err(|e| e.to_string()),
        None => t.parse().map_err(|_| format!("not a number: {s}")),
    }
}

/// Id for an item, gear, loot or magick name: an exact (case-insensitive)
/// match, else the only entry containing it.
fn item_id(c: &mut Client, name: &str) -> Result<u32, String> {
    let first = |s: &str| s.lines().next().and_then(|l| hex(l.split(' ').next()?).ok());
    let exact = c.lua(&format!("return dev.items({}, true)", q(name)))?;
    if let Some(id) = first(&exact) {
        return Ok(id);
    }
    let list = c.lua(&format!("return dev.items({})", q(name)))?;
    match list.lines().count() {
        1 => first(&list).ok_or_else(|| format!("bad row {list:?}")),
        0 => Err(format!("nothing named {name:?} (ffxii-dev items <part>)")),
        n => Err(format!("{name:?} matches {n} entries:\n{}", list.lines().take(20).collect::<Vec<_>>().join("\n"))),
    }
}

/// A cheat command, or None when `cmd` is not one.
pub fn run(c: &mut Client, cmd: &str, args: &[String]) -> Option<Result<String, String>> {
    let a = |i: usize| args.get(i).map(String::as_str);
    let need = |i: usize, what: &str| a(i).ok_or_else(|| format!("{cmd}: missing {what}"));
    let known = ["chars", "heal", "gil", "lp", "level", "exp", "licenses", "maxout", "give", "items", "inventory", "gear", "names", "gambit", "status", "lead", "lineup", "act", "talkables", "foes", "tpfoe", "touches", "tptouch"];
    if !known.contains(&cmd) {
        return None;
    }
    Some((|| -> Result<String, String> {
        load(c)?;
        match cmd {
            "chars" => c.lua(&format!("return dev.chars({})", q(a(0).unwrap_or("all")))),
            "heal" => c.lua(&format!("return dev.heal({})", q(a(0).unwrap_or("all")))),
            "lead" => match a(0) {
                None => c.lua("return dev.lead(nil)"),
                Some(s) => job(c, &format!("dev.lead(cpu, {})", q(s))),
            },
            "act" => {
                let id = need(0, "action id (hex)")?;
                let id = u32::from_str_radix(id.trim_start_matches("0x"), 16).map_err(|e| format!("act: {id}: {e}"))?;
                job(c, &format!("dev.act(cpu, {id}, {}, {})", q(a(1).unwrap_or("")), q(a(2).unwrap_or(""))))
            }
            "talkables" => {
                // Player x z from `pos` ("x y z @addr"); 0 0 outside the field.
                let p = c.req("pos", None).unwrap_or_default();
                let v: Vec<f64> = p.split_whitespace().take(3).filter_map(|s| s.parse().ok()).collect();
                let (x, z) = if v.len() == 3 { (v[0], v[2]) } else { (0.0, 0.0) };
                let maxd = a(0).and_then(|s| s.parse::<f64>().ok()).map_or("nil".to_string(), |d| d.to_string());
                c.lua(&format!("return dev.talkables({x}, {z}, {maxd})"))
            }
            "foes" => {
                let p = crate::walk::pos(c).unwrap_or([0.0; 3]);
                c.lua(&format!("return dev.fieldfoes({}, {}, {})", p[0], p[2], args.iter().any(|s| s == "all")))
            }
            "touches" => {
                let p = crate::walk::pos(c).unwrap_or([0.0; 3]);
                c.lua(&format!("return dev.touches({}, {}, {})", p[0], p[2], args.iter().any(|s| s == "all")))
            }
            "tptouch" => {
                // tptouch [k]: teleport onto the k-th armed, placed touch region (1 = nearest),
                // which fires its walk-in event as walking there would.
                let p = crate::walk::pos(c)?;
                let k = a(0).map_or(Ok(1), int)?.max(1);
                let r = c.lua(&format!("return dev.touchat({}, {}, {k})", p[0], p[2]))?;
                let v: Vec<f64> = r.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                if v.len() < 3 { return Err(format!("tptouch: {}", r.trim())); }
                let out = crate::walk::tp(c, v[0], v[2], Some(v[1]))?;
                Ok(format!("region at {:.2} {:.2} {:.2}; {out}", v[0], v[1], v[2]))
            }
            "tpfoe" => {
                // tpfoe [k] [gap] or tpfoe slot <s> [gap]: teleport to `gap` units (default 3)
                // short of the k-th nearest foe (or field actor slot s), on the line from the player.
                let p = crate::walk::pos(c)?;
                let (sel, rest) = if a(0) == Some("slot") { (format!("1, {}", int(need(1, "slot")?)?), 2) } else {
                    (format!("{}, nil", a(0).map_or(Ok(1), int)?.max(1)), 1)
                };
                let gap: f64 = a(rest).map_or(Ok(3.0), |s| s.parse().map_err(|_| format!("tpfoe: gap {s:?}")))?;
                let r = c.lua(&format!("return dev.foeat({}, {}, {sel})", p[0], p[2]))?;
                let v: Vec<f64> = r.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                if v.len() < 3 { return Err(format!("tpfoe: {}", r.trim())); }
                let (fx, fz, d) = (v[0], v[1], v[2]);
                let t = if d > gap { (d - gap) / d } else { 0.0 };
                let (x, z) = (p[0] + (fx - p[0]) * t, p[2] + (fz - p[2]) * t);
                let out = crate::walk::tp(c, x, z, None)?;
                Ok(format!("foe at {fx:.2} {fz:.2} (was {d:.1} away); {out}"))
            }
            "lineup" => match a(0) {
                None => c.lua("return dev.lineup(nil)"),
                Some(s) => job(c, &format!("dev.lineup(cpu, {})", q(s))),
            },
            "status" => {
                let raw = args.iter().any(|s| s == "raw");
                let on = !args.iter().any(|s| matches!(s.as_str(), "off" | "clear" | "cure"));
                let sel = q(a(0).unwrap_or("all"));
                match a(1).filter(|s| !matches!(*s, "off" | "clear" | "cure" | "raw")) {
                    None => c.lua(&format!("return dev.status(nil, {sel})")),
                    Some(w) => job(c, &format!("dev.status(cpu, {sel}, {}, {on}, {raw})", q(w))),
                }
            }
            "gil" => match a(0) {
                None => c.lua("return dev.gil()"),
                Some(v) if v.starts_with('+') || v.starts_with('-') => {
                    let cur: i64 = c.lua("return ffxii.read_u32(dev.GIL)")?.trim().parse().map_err(|_| "gil read failed")?;
                    c.lua(&format!("return dev.gil({})", cur + int(v.trim_start_matches('+'))?))
                }
                Some(v) => c.lua(&format!("return dev.gil({})", int(v)?)),
            },
            "lp" => {
                let v = need(1, "value")?;
                let rel = v.starts_with('+') || v.starts_with('-');
                c.lua(&format!("return dev.lp({}, {}, {rel})", q(need(0, "slot")?), int(v.trim_start_matches('+'))?))
            }
            "level" => job(c, &format!("dev.level(cpu, {}, {})", q(need(0, "slot")?), int(need(1, "level")?)?)),
            "exp" => job(c, &format!("dev.exp(cpu, {}, {})", q(need(0, "slot")?), int(need(1, "exp")?)?)),
            "licenses" => job(c, &format!("dev.licenses(cpu, {}, {})", q(need(0, "slot")?), q(a(1).unwrap_or("all")))),
            "maxout" => {
                let s = q(a(0).unwrap_or("all"));
                job(c, &format!("(function() dev.licenses(cpu, {s}, \"all\") return dev.level(cpu, {s}, 99) end)()"))
            }
            "give" => {
                // A name may be several words; n and "set" follow it.
                let w0 = need(0, "id")?;
                let k = if hex(w0).is_ok() || w0.split_once('-').is_some_and(|(l, h)| hex(l).is_ok() && hex(h).is_ok()) { 1 } else {
                    args.iter().position(|s| int(s).is_ok() || s == "set").unwrap_or(args.len()).max(1)
                };
                let what = &args[..k].join(" ");
                let a = |i: usize| args.get(i + k - 1).map(String::as_str);
                let (lo, hi) = match what.split_once('-') {
                    Some((l, h)) if hex(l).is_ok() && hex(h).is_ok() => (hex(l)?, hex(h)?),
                    _ => match hex(what) {
                        Ok(id) => (id, id),
                        Err(_) => { let id = item_id(c, what)?; (id, id) }
                    },
                };
                if hi < lo || hi - lo > 0x400 {
                    return Err("give: range must be low-high, at most 0x400 ids".into());
                }
                let n = a(1).map(int).transpose()?.unwrap_or(1).clamp(0, 99);
                job(c, &format!("dev.give(cpu, 0x{lo:X}, 0x{hi:X}, {n}, {})", a(2) == Some("set")))
            }
            "gambit" => match (a(0), a(1)) {
                (Some("list"), _) => c.lua(&format!("return dev.glist({})", if args.len() > 1 { q(&args[1..].join(" ")) } else { "nil".into() })),
                (None, _) | (Some(_), None) => c.lua(&format!("return dev.gambits({})", q(a(0).unwrap_or("all")))),
                (Some(s), Some("clear")) => job(c, &format!("dev.gambit(cpu, {}, 0, \"clear\")", q(s))),
                (Some(s), Some(p)) => {
                    let pos = int(p)?;
                    if !(0..12).contains(&pos) {
                        return Err("gambit: position is 0-11".into());
                    }
                    let rest = args[2..].join(" ");
                    match rest.as_str() {
                        "on" | "off" => job(c, &format!("dev.gambit(cpu, {}, {pos}, {})", q(s), q(&rest))),
                        _ => {
                            let (rest, force) = match rest.strip_suffix(" force") { Some(r) => (r, true), None => (rest.as_str(), false) };
                            let (cond, act) = rest.split_once("->").or_else(|| rest.split_once(" then ")).ok_or("gambit: <slot> <pos> <condition> then <action>, on, off or clear")?;
                            job(c, &format!("dev.gambit(cpu, {}, {pos}, \"set\", {}, {}, {force})", q(s), q(cond.trim()), q(act.trim())))
                        }
                    }
                }
            },
            "items" => c.lua(&format!("return dev.items({})", if args.is_empty() { "nil".into() } else { q(&args.join(" ")) })),
            "inventory" => job(c, &format!("dev.inventory(cpu, {})", if args.is_empty() { "nil".into() } else { q(&args.join(" ")) })),
            "gear" => c.lua(&format!("return dev.wordlist(1, {}, 0x1000)", a(0).map(q).unwrap_or("nil".into()))),
            "names" => match need(0, "sub-table")? {
                "find" => c.lua(&format!("return dev.findname({})", q(&args[1..].join(" ")))),
                sub => c.lua(&format!("return dev.wordlist({}, {}, 0)", int(sub)?, a(1).map(q).unwrap_or("nil".into()))),
            },
            _ => unreachable!(),
        }
    })())
}
