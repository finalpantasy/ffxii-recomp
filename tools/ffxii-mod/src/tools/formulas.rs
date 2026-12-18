// Formula stages: a Luau script in a mod that rewrites a named result with an expression ("base * 1.2 + 5").
// Only stages tied to a real hook or data field are listed. Same hook pattern as balance.rs.
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

struct Stage {
    key: &'static str,
    what: &'static str,
    status: &'static str,
    cap: u32,
}

// EXP and LP use the hooks the Balancer already ships. Damage is the finalizer found by static analysis only.
const STAGES: &[Stage] = &[
    Stage { key: "exp", what: "EXP of one kill, before the reward routine (hook 0x2F8BB0, result in rax)", status: "hooked (same hook as the Balancer)", cap: 999_999 },
    Stage { key: "lp", what: "License Points of one kill (hook 0x2F90C0, result in rax)", status: "hooked (same hook as the Balancer)", cap: 999 },
    Stage { key: "damage", what: "Final damage of one hit (hook 0x390F20, int at global 0x2AEE014 after the original ran)", status: "static analysis only (analysis/re-2026-12-10/damage-formula.md), not verified in game", cap: 9999 },
];

const UNKNOWN: &[(&str, &str)] = &[
    ("steal_rate", "the Steal success roll is not located"),
    ("poach_rate", "the Poach roll and tables are not decoded"),
    ("gil_drop", "enemy gil drops are not decoded"),
    ("item_drop", "enemy item drops are not decoded"),
    ("hit_chance", "the hit roll is not located"),
    ("mp_cost", "MP cost has a data field but no stage hook yet"),
];

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("formula_stages", "List the formula stages that can be scaled, what each one changes, how sure we are, and the ones that are unknown", json!({"type":"object","properties":{"mod":{"type":"string","description":"also show the expressions set in this mod"}}})),
        (
            "formula_set",
            "Write a Luau script in a mod that applies an expression at a stage. Variable: base. Functions: min max floor ceil abs. Example: base * 1.2 + 5. Empty expression removes the stage",
            json!({"type":"object","properties":{
                "mod":{"type":"string","description":"mod id (default formulas)"},
                "stage":{"type":"string","description":"exp, lp or damage"},
                "expression":{"type":"string"}},
                "required":["stage","expression"]}),
        ),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    match op {
        "formula_stages" => Some(stages(ctx, a)),
        "formula_set" => Some(set(ctx, a)),
        _ => None,
    }
}

/// Accept only digits, arithmetic, parentheses, commas, `base` and a few math names. Returns the cleaned text.
pub fn validate_expr(e: &str) -> Result<String, String> {
    let e = e.trim();
    if e.is_empty() || e.len() > 200 {
        return Err("the expression is 1-200 characters".into());
    }
    if e.contains("..") {
        return Err("'..' is not allowed".into());
    }
    let mut word = String::new();
    let mut flush = |w: &mut String| -> Result<(), String> {
        if !w.is_empty() && !w.chars().next().unwrap().is_ascii_digit() && !["base", "min", "max", "floor", "ceil", "abs"].contains(&w.as_str()) {
            return Err(format!("unknown name '{w}': use base, min, max, floor, ceil, abs"));
        }
        w.clear();
        Ok(())
    };
    for ch in e.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            word.push(ch);
            continue;
        }
        flush(&mut word)?;
        if !(ch.is_ascii_whitespace() || "+-*/%^().,".contains(ch)) {
            return Err(format!("character '{ch}' is not allowed"));
        }
    }
    flush(&mut word)?;
    Ok(e.to_string())
}

/// The whole script for a stage-to-expression map.
pub fn build_script(map: &BTreeMap<String, String>) -> String {
    let mut s = String::from("-- Formulas (made with ffxii-mod). Edit through formula_set, not by hand.\nlocal min, max, floor, ceil, abs = math.min, math.max, math.floor, math.ceil, math.abs\nlocal function clamp(v, cap)\n  if type(v) ~= 'number' or v ~= v then return nil end\n  return math.max(0, math.min(cap, math.floor(v + 0.5)))\nend\n");
    for (k, e) in map {
        let Some(st) = STAGES.iter().find(|s| s.key == k) else { continue };
        match st.key {
            "exp" | "lp" => {
                let va = if st.key == "exp" { "0x2F8BB0" } else { "0x2F90C0" };
                s += &format!(
                    "ffxii.hook({va}, function(cpu, original)\n  original(cpu)\n  local base = bit32.band(cpu.rax, 0xFFFFFFFF)\n  local ok, v = pcall(function() return {e} end)\n  v = ok and clamp(v, {}) or nil\n  if v then cpu.rax = v end\nend)\n",
                    st.cap
                );
            }
            _ => {
                s += &format!(
                    "ffxii.hook(0x390F20, function(cpu, original)\n  original(cpu)\n  local base = ffxii.read_u32(0x2AEE014)\n  local ok, v = pcall(function() return {e} end)\n  v = ok and clamp(v, {}) or nil\n  if v then ffxii.write_u32(0x2AEE014, v) end\nend)\n",
                    st.cap
                );
            }
        }
    }
    s
}

fn stages(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let mut out = json!({
        "stages": STAGES.iter().map(|s| json!({"stage": s.key, "changes": s.what, "status": s.status, "cap": s.cap})).collect::<Vec<_>>(),
        "unknown": UNKNOWN.iter().map(|(k, w)| json!({"stage": k, "why": w})).collect::<Vec<_>>(),
    });
    if let Some(m) = a.get("mod").and_then(Value::as_str) {
        let dir = ctx.mods()?.dir(m)?;
        out["set"] = json!(read_map(&dir));
    }
    Ok(out)
}

fn read_map(dir: &std::path::Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(dir.join("formulas.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn set(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let m = a.get("mod").and_then(Value::as_str).unwrap_or("formulas").to_string();
    let stage = a.get("stage").and_then(Value::as_str).ok_or("stage is required")?;
    if let Some((_, why)) = UNKNOWN.iter().find(|(k, _)| *k == stage) {
        return Err(format!("stage '{stage}' is unknown: {why}"));
    }
    if !STAGES.iter().any(|s| s.key == stage) {
        return Err(format!("no stage '{stage}' (see formula_stages)"));
    }
    let raw = a.get("expression").and_then(Value::as_str).ok_or("expression is required")?;
    let expr = if raw.trim().is_empty() { None } else { Some(validate_expr(raw)?) };
    let mods = ctx.mods()?;
    let dir = mods.ensure(&m, Some("Formulas"), Some("gameplay"), Some("Scripted formula changes"))?;
    let root = std::path::absolute(&mods.root).unwrap_or(mods.root.clone());
    let hist: PathBuf = root.parent().map(|p| p.join("ffxii-mod-studio")).unwrap_or_else(|| PathBuf::from("ffxii-mod-studio")).join("history").join("formulas");
    let snap = crate::layers::snapshot(&hist, &dir)?;
    let mut map = read_map(&dir);
    match &expr {
        Some(e) => {
            map.insert(stage.to_string(), e.clone());
        }
        None => {
            map.remove(stage);
        }
    }
    mods.write_text(&m, "formulas.json", &serde_json::to_string_pretty(&map).map_err(|e| e.to_string())?)?;
    mods.write_text(&m, "formulas.luau", &build_script(&map))?;
    // mod.ini: keep other scripts, add ours once.
    let ini = std::fs::read_to_string(dir.join("mod.ini")).unwrap_or_default();
    let mut lines: Vec<String> = vec![];
    let mut found = false;
    for l in ini.lines() {
        if let Some((k, v)) = l.split_once('=') {
            if k.trim() == "scripts" {
                found = true;
                let mut list: Vec<String> = v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                if !list.iter().any(|x| x == "formulas.luau") {
                    list.push("formulas.luau".into());
                }
                lines.push(format!("scripts = {}", list.join(", ")));
                continue;
            }
        }
        lines.push(l.to_string());
    }
    if !found {
        lines.push("scripts = formulas.luau".into());
    }
    mods.write_text(&m, "mod.ini", &(lines.join("\n") + "\n"))?;
    let back = read_map(&dir);
    let verified = back == map && std::fs::read_to_string(dir.join("formulas.luau")).map(|t| t == build_script(&map)).unwrap_or(false);
    if !verified {
        return Err(format!("read-back failed (snapshot {snap} in {})", hist.display()));
    }
    let note = STAGES.iter().find(|s| s.key == stage).map(|s| s.status).unwrap_or("");
    Ok(json!({"mod": m, "stage": stage, "expression": expr, "formulas": map, "snapshot": snap, "verified": true, "status": note}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_expressions() {
        assert!(validate_expr("base * 1.2 + 5").is_ok());
        assert!(validate_expr("min(base*2, 500)").is_ok());
        for bad in ["os.exit()", "base .. 'x'", "base; x", "load(base)", "base[1]", ""] {
            assert!(validate_expr(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn script_has_hooks() {
        let mut m = BTreeMap::new();
        m.insert("exp".to_string(), "base * 2".to_string());
        m.insert("damage".to_string(), "base + 5".to_string());
        let s = build_script(&m);
        assert!(s.contains("ffxii.hook(0x2F8BB0") && s.contains("ffxii.hook(0x390F20") && s.contains("999999"));
    }
    #[test]
    fn stages_and_set_round_trip() {
        let dir = std::env::temp_dir().join(format!("ffxii-formulas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mods")).unwrap();
        let mut ctx = Ctx::new(None, Some(dir.join("mods").to_str().unwrap()));
        let l = call(&mut ctx, "formula_stages", &json!({})).unwrap().unwrap();
        assert_eq!(l["stages"].as_array().unwrap().len(), 3);
        assert!(l["unknown"].as_array().unwrap().len() >= 3);
        let r = call(&mut ctx, "formula_set", &json!({"stage": "exp", "expression": "base * 1.5"})).unwrap().unwrap();
        assert_eq!(r["verified"], true);
        call(&mut ctx, "formula_set", &json!({"stage": "lp", "expression": "base + 1"})).unwrap().unwrap();
        let ini = std::fs::read_to_string(dir.join("mods/formulas/mod.ini")).unwrap();
        assert_eq!(ini.matches("formulas.luau").count(), 1);
        let l = call(&mut ctx, "formula_stages", &json!({"mod": "formulas"})).unwrap().unwrap();
        assert_eq!(l["set"]["lp"], "base + 1");
        assert!(call(&mut ctx, "formula_set", &json!({"stage": "steal_rate", "expression": "base"})).unwrap().is_err());
        assert!(call(&mut ctx, "formula_set", &json!({"stage": "exp", "expression": "os.exit()"})).unwrap().is_err());
        call(&mut ctx, "formula_set", &json!({"stage": "exp", "expression": ""})).unwrap().unwrap();
        assert!(!std::fs::read_to_string(dir.join("mods/formulas/formulas.luau")).unwrap().contains("0x2F8BB0"));
        assert!(call(&mut ctx, "other", &json!({})).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
