// Gambit builder: plain rules ("Ally: HP < 50% -> Cure") to a validated, written gambit set.
// Writing goes through the same save calls as gambit_set, with a snapshot of the save first.
use crate::gamedata::Data;
use crate::ops::Ctx;
use crate::save::{self, SaveFile};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "gambit_conditions",
            "All gambit conditions grouped by category (Foe, Ally, Self) with plain descriptions; with save+character it marks which are unlocked",
            json!({"type":"object","properties":{
                "category":{"type":"string","description":"only this category (Foe, Ally, Self)"},
                "save":{"type":"string"},"character":{"type":"string","description":"0-39 or a party name"}}}),
        ),
        (
            "gambit_build",
            "Compose a whole gambit set from plain rules like 'Ally: HP < 50% -> Cure' (or {condition, action, on}); validates pairs and unlocks, snapshots the save, writes, reads back",
            json!({"type":"object","properties":{
                "save":{"type":"string"},"character":{"type":"string","description":"0-39 or a party name"},
                "set":{"type":"integer","description":"1-3 (default: the active set)"},
                "rules":{"type":"array","items":{},"description":"up to 12 rules, strings 'condition -> action' or objects"},
                "dry_run":{"type":"boolean","description":"validate and show the result without writing"},
                "strict":{"type":"boolean","description":"treat a locked condition or action as an error"}},
                "required":["save","character","rules"]}),
        ),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    match op {
        "gambit_conditions" => Some(conditions(ctx, a)),
        "gambit_build" => Some(build(ctx, a)),
        _ => None,
    }
}

/// Plain-words description of a condition id (high byte test, low byte argument), from the encoding notes.
pub fn describe(c: u16) -> String {
    let (t, n) = (c >> 8 & 0xFF, c & 0xFF);
    match t {
        0x0F => format!("HP is below {n}%"),
        0x0E => format!("HP is {n}% or more"),
        0x3F => format!("MP is below {n}%"),
        0x06 => format!("has status effect #{n}"),
        0x14 => format!("weak to element #{n}"),
        0x17 => format!("vulnerable to element #{n}"),
        0x2A => format!("HP is above {n} (fixed amount)"),
        0x2B => format!("HP is below {n} (fixed amount)"),
        0x3A if n == 1 => "number of foes".to_string(),
        0x38 if n == 0 => "the nearest visible foe".to_string(),
        _ => "see the in-game description".to_string(),
    }
}

fn category(d: &crate::gamedata::Gambit) -> &'static str {
    match d.targets[0] {
        1 => "Foe",
        2 => "Ally",
        4 => "Self",
        _ => "Other",
    }
}

fn conditions(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let want = a.get("category").and_then(Value::as_str).map(str::to_lowercase);
    let owned: Option<Vec<u16>> = match (a.get("save").and_then(Value::as_str), a.get("character")) {
        (Some(p), Some(c)) => {
            let s = SaveFile::open(Path::new(p))?;
            let c = character(Some(c))?;
            Some(crate::gambits::kit(ctx.data()?, &s, c).gambits)
        }
        _ => None,
    };
    let d = ctx.data()?;
    let mut groups: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for g in &d.gambits {
        let cat = category(g);
        if want.as_deref().is_some_and(|w| w != cat.to_lowercase()) {
            continue;
        }
        let mut j = json!({"id": format!("{:04X}", g.id), "name": g.name, "means": describe(g.conds[0]), "cost": g.cost});
        if let Some(o) = &owned {
            j["unlocked"] = json!(o.contains(&g.id));
        }
        groups.entry(cat).or_default().push(j);
    }
    let total: usize = groups.values().map(Vec::len).sum();
    Ok(json!({"categories": groups, "count": total}))
}

fn character(v: Option<&Value>) -> Result<usize, String> {
    let c = match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(999) as usize,
        Some(Value::String(s)) => match s.trim().parse::<usize>() {
            Ok(n) => n,
            Err(_) => save::PARTY_NAMES.iter().position(|n| n.eq_ignore_ascii_case(s.trim())).ok_or_else(|| format!("no character '{s}'"))?,
        },
        _ => return Err("'character' is required (0-39 or a party name)".into()),
    };
    if c >= save::NCHAR {
        return Err(format!("character is 0-{}", save::NCHAR - 1));
    }
    Ok(c)
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase().replace(" %", "%").replace(": ", ":")
}

/// "hp < 50%" -> ("hp < #%", 50): the text with its last number replaced by '#', and that number.
fn template(s: &str) -> (String, Option<i64>) {
    let b = s.as_bytes();
    let mut end = b.len();
    while end > 0 && !b[end - 1].is_ascii_digit() {
        end -= 1;
    }
    if end == 0 {
        return (s.to_string(), None);
    }
    let mut start = end;
    while start > 0 && b[start - 1].is_ascii_digit() {
        start -= 1;
    }
    (format!("{}#{}", &s[..start], &s[end..]), s[start..end].parse().ok())
}

/// Find a condition by name. An exact match wins; otherwise the same wording with the closest number.
pub fn resolve_condition(names: &[(u16, String)], text: &str) -> Result<(u16, Option<String>), String> {
    let t = norm(text);
    if let Some((id, _)) = names.iter().find(|(_, n)| norm(n) == t) {
        return Ok((*id, None));
    }
    let (tt, want) = template(&t);
    if let Some(w) = want {
        let best = names
            .iter()
            .filter_map(|(id, n)| {
                let (nt, v) = template(&norm(n));
                (nt == tt).then(|| (*id, n.clone(), (v.unwrap_or(0) - w).abs()))
            })
            .min_by_key(|x| x.2);
        if let Some((id, n, _)) = best {
            return Ok((id, Some(format!("'{text}' does not exist; using the closest, '{n}'"))));
        }
    }
    Err(format!("no gambit condition matches '{text}' (see gambit_conditions)"))
}

fn rule_ids(d: &Data, names: &[(u16, String)], r: &Value, i: usize) -> Result<(u16, u16, bool, Option<String>), String> {
    let (ctext, atext, on): (Value, Value, bool) = match r {
        Value::String(s) => {
            let (c, a) = s.split_once("->").ok_or_else(|| format!("rule {}: write 'condition -> action'", i + 1))?;
            (json!(c.trim()), json!(a.trim()), true)
        }
        Value::Object(_) => (r["condition"].clone(), r["action"].clone(), r.get("on").and_then(Value::as_bool).unwrap_or(true)),
        _ => return Err(format!("rule {}: a string or an object", i + 1)),
    };
    let mut note = None;
    let cond = match &ctext {
        Value::String(t) if !(t.len() == 4 && t.chars().all(|c| c.is_ascii_hexdigit())) && !t.is_empty() && t != "-" => {
            let (id, n) = resolve_condition(names, t).map_err(|e| format!("rule {}: {e}", i + 1))?;
            note = n;
            id
        }
        v => crate::gambits::parse_id(v, d, true).map_err(|e| format!("rule {}: {e}", i + 1))?,
    };
    let action = crate::gambits::parse_id(&atext, d, false).map_err(|e| format!("rule {}: {e}", i + 1))?;
    Ok((cond, action, on, note))
}

fn hist_dir(ctx: &Ctx) -> Result<PathBuf, String> {
    let root = ctx.mods()?.root;
    let base = std::path::absolute(&root).unwrap_or(root);
    Ok(base.parent().map(|p| p.join("ffxii-mod-studio")).unwrap_or_else(|| PathBuf::from("ffxii-mod-studio")).join("history").join("gambits"))
}

fn build(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let path = a.get("save").and_then(Value::as_str).ok_or("save is required")?;
    let mut s = SaveFile::open(Path::new(path))?;
    let c = character(a.get("character"))?;
    let set = match a.get("set").and_then(Value::as_u64) {
        Some(n @ 1..=3) => n as usize - 1,
        Some(_) => return Err("set is 1, 2 or 3".into()),
        None => s.active_set(c),
    };
    let rules = a.get("rules").and_then(Value::as_array).ok_or("rules is an array")?;
    if rules.len() > 12 {
        return Err("at most 12 rules".into());
    }
    let strict = a.get("strict").and_then(Value::as_bool).unwrap_or(false);
    let hist = hist_dir(ctx)?;
    let d = ctx.data()?;
    let names: Vec<(u16, String)> = d.gambits.iter().map(|g| (g.id, g.name.clone())).collect();
    let k = crate::gambits::kit(d, &s, c);
    let mut g = s.gambit_set(c, set);
    let mut warnings = vec![];
    for i in 0..12 {
        match rules.get(i) {
            None => g.slots[i] = save::Slot { cond: 0xFFFF, action: 0xFFFF, on: false },
            Some(r) => {
                let (cond, action, on, note) = rule_ids(d, &names, r, i)?;
                if (cond == 0xFFFF) != (action == 0xFFFF) {
                    return Err(format!("rule {}: give both a condition and an action, or neither", i + 1));
                }
                d.pair_ok(cond, action).map_err(|e| format!("rule {}: {e}", i + 1))?;
                if let Some(n) = note {
                    warnings.push(format!("rule {}: {n}", i + 1));
                }
                if cond != 0xFFFF && !k.gambits.contains(&cond) {
                    warnings.push(format!("rule {}: condition '{}' is not unlocked for this character", i + 1, d.gambit_name(cond)));
                }
                if action != 0xFFFF && !k.actions.contains(&action) && !k.items.contains(&action) {
                    warnings.push(format!("rule {}: action '{}' is not usable by this character yet (license or stock missing)", i + 1, d.action_name(action)));
                }
                g.slots[i] = save::Slot { cond, action, on: cond != 0xFFFF && on };
            }
        }
    }
    if strict && !warnings.is_empty() {
        return Err(format!("strict: {}", warnings.join("; ")));
    }
    let slots = crate::gambits::set_json(d, &g);
    let base = json!({"character": crate::gambits::char_name(c), "set": set + 1, "slots": slots, "warnings": warnings});
    if a.get("dry_run").and_then(Value::as_bool).unwrap_or(false) {
        let mut b = base;
        b["dry_run"] = json!(true);
        return Ok(b);
    }
    let snap = crate::layers::snapshot(&hist, Path::new(path))?;
    s.set_gambit_set(c, set, &g);
    let backup = s.write()?;
    let back = SaveFile::open(Path::new(path))?.gambit_set(c, set);
    let verified = (0..12).all(|i| back.slots[i].cond == g.slots[i].cond && back.slots[i].action == g.slots[i].action && back.slots[i].on == g.slots[i].on);
    if !verified {
        return Err(format!("the save did not read back as written (snapshot {snap} in {})", hist.display()));
    }
    let mut b = base;
    b["snapshot"] = json!(snap);
    b["backup"] = json!(backup.display().to_string());
    b["verified"] = json!(true);
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn names() -> Vec<(u16, String)> {
        vec![(0x6001, "Ally: HP < 30%".into()), (0x6002, "Ally: HP < 70%".into()), (0x6003, "Foe: Any".into())]
    }
    #[test]
    fn resolves_exact_and_closest() {
        let n = names();
        assert_eq!(resolve_condition(&n, "ally:  hp < 70 %").unwrap().0, 0x6002);
        let (id, note) = resolve_condition(&n, "Ally: HP < 60%").unwrap();
        assert_eq!(id, 0x6002);
        assert!(note.unwrap().contains("closest"));
        assert!(resolve_condition(&n, "Ally: MP < 50%").is_err());
    }
    #[test]
    fn describes_encoding() {
        assert_eq!(describe(0x0F32), "HP is below 50%");
        assert_eq!(describe(0x3A01), "number of foes");
    }
    #[test]
    fn catalog_and_dispatch() {
        assert_eq!(catalog().len(), 2);
        let mut ctx = Ctx::new(None, None);
        assert!(call(&mut ctx, "nope", &json!({})).is_none());
        assert!(call(&mut ctx, "gambit_build", &json!({"save": "x", "character": 0, "rules": []})).unwrap().is_err());
    }
    #[test]
    fn real_data_when_archive_exists() {
        if !Path::new(&crate::game::vbf_path(None)).exists() {
            return;
        }
        let mut ctx = Ctx::new(None, None);
        let r = call(&mut ctx, "gambit_conditions", &json!({})).unwrap().unwrap();
        assert!(r["count"].as_u64().unwrap() > 10);
        assert!(r["categories"].as_object().unwrap().contains_key("Ally"));
    }
}
