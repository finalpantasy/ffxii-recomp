// Op helper: turns a plain-language goal into an ordered list of op calls from the full catalog.
// Rule based, offline: fixed recipes for common goals first, then word matching over op names and descriptions.
use crate::ops::Ctx;
use serde_json::{json, Value};

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![("help", "Given a plain-language goal, return the ordered op calls (with JSON args to fill in) that reach it, with a short reason for each step. Rule based, no network.",
        json!({"type":"object","properties":{"goal":{"type":"string","description":"what you want to do, in plain words"},"max":{"type":"integer","description":"most steps to return (default 8)"}},"required":["goal"]}))]
}

pub fn call(_ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    if op != "help" { return None; }
    let goal = match a["goal"].as_str() { Some(g) if !g.trim().is_empty() => g, _ => return Some(Err("goal: say what you want to do".into())) };
    let max = a["max"].as_u64().unwrap_or(8).clamp(1, 30) as usize;
    Some(Ok(plan(goal, max, &crate::ops::catalog())))
}

type Step = (&'static str, Value, &'static str);

/// Recipes: (trigger word groups: every group needs one hit, steps).
fn recipes() -> Vec<(&'static [&'static [&'static str]], &'static str, Vec<Step>)> {
    vec![
        (&[&["translate", "translation", "localize", "localise", "language"]], "translate the game text", vec![
            ("tr_export", json!({"lang": "us", "out": "<file.tsv>"}), "write every string to a TSV with a blank translation column"),
            ("tr_status", json!({"in": "<file.tsv>"}), "check how much is filled in and which lines the game cannot show"),
            ("tr_import", json!({"mod": "<mod id>", "lang": "<target, like fr>", "in": "<file.tsv>"}), "turn the translations into text patch lines in a mod"),
            ("mod_package_check", json!({"mod": "<mod id>"}), "check the mod before sharing"),
        ]),
        (&[&["share", "publish", "upload", "release", "package", "zip", "distribute"]], "share a mod", vec![
            ("mods_conflicts", json!({}), "see what your mod overlaps with"),
            ("mod_package_check", json!({"mod": "<mod id>"}), "list problems before packing"),
            ("mod_package", json!({"mod": "<mod id>"}), "build the zip (patch-only mods pack without a warning)"),
        ]),
        (&[&["conflict", "conflicts", "overlap", "clash", "compatibility", "compatible", "together"]], "fix mod conflicts", vec![
            ("mods_conflicts", json!({}), "classify every overlap: merged, identical, operation, priority or needs-patch"),
            ("mods_patch_new", json!({"a": "<mod id>", "b": "<mod id>"}), "make a compatibility patch mod for a pair that needs one"),
            ("mods_conflicts", json!({}), "run it again: the pair should now be resolved"),
        ]),
        (&[&["update", "updated", "patch", "rebase", "version", "broke", "broken", "outdated", "new game version"], &["mod", "mods", "game", "version", "archive"]], "carry a mod to a new game version", vec![
            ("mod_base_record", json!({"mod": "<mod id>"}), "record base hashes while the mod still matches the game (do this first on a working mod)"),
            ("mod_rebase", json!({"mod": "<mod id>", "dry_run": true}), "see what is kept, rebased or needs attention, without writing"),
            ("mod_rebase", json!({"mod": "<mod id>"}), "write the new version folder"),
        ]),
        (&[&["board", "license", "licence", "grid", "lattice"]], "edit a license board", vec![
            ("board_export", json!({"mod": "<mod id>", "job": "<job>"}), "get the board as a text grid"),
            ("board_validate", json!({"mod": "<mod id>", "job": "<job>"}), "find islands, duplicates and other problems"),
            ("board_fill", json!({"mod": "<mod id>", "job": "<job>"}), "fill a rectangle or path with a license"),
            ("board_mirror", json!({"mod": "<mod id>", "job": "<job>"}), "mirror the board"),
            ("board_shift", json!({"mod": "<mod id>", "job": "<job>"}), "move the whole board"),
            ("board_import", json!({"mod": "<mod id>", "job": "<job>", "in": "<grid file>"}), "load an edited grid back"),
        ]),
    ]
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(|w| w.to_string()).collect()
}

fn plan(goal: &str, max: usize, cat: &[(&'static str, &'static str, Value)]) -> Value {
    let gw = words(goal);
    let has = |g: &&[&str]| g.iter().any(|k| gw.iter().any(|w| w == k || (w.len() > 4 && k.starts_with(w.as_str()))));
    let exists = |n: &str| cat.iter().any(|c| c.0 == n);
    let mut best: Option<(usize, &str, &Vec<Step>)> = None;
    let rs = recipes();
    for (groups, title, steps) in &rs {
        if groups.iter().all(has) {
            let score = groups.iter().map(|g| g.iter().filter(|k| gw.iter().any(|w| w == **k)).count()).sum::<usize>() + 1;
            if best.map_or(true, |b| score > b.0) { best = Some((score, title, steps)); }
        }
    }
    let mut out: Vec<Value> = vec![];
    let mut how = "word match";
    if let Some((_, title, steps)) = best {
        how = "recipe";
        for (i, (op, args, why)) in steps.iter().filter(|s| exists(s.0)).take(max).enumerate() {
            out.push(json!({"step": i + 1, "op": op, "args": args, "why": why}));
        }
        let _ = title;
    }
    if out.is_empty() {
        let mut scored: Vec<(usize, &str, &str, &Value)> = cat.iter().filter(|c| c.0 != "help").filter_map(|c| {
            let name: Vec<String> = c.0.split('_').map(|s| s.to_string()).collect();
            let dw = words(c.1);
            let mut s = 0;
            for w in &gw {
                if name.iter().any(|n| n == w) { s += 4; }
                else if name.iter().any(|n| n.len() > 3 && (n.starts_with(w.as_str()) || w.starts_with(n.as_str()))) { s += 2; }
                if dw.iter().any(|d| d == w) { s += 1; }
            }
            if s > 0 { Some((s, c.0, c.1, &c.2)) } else { None }
        }).collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        for (i, (_, name, desc, schema)) in scored.into_iter().take(max).enumerate() {
            let req: Vec<String> = schema["required"].as_array().map(|r| r.iter().filter_map(|x| x.as_str()).map(String::from).collect()).unwrap_or_default();
            let mut args = serde_json::Map::new();
            for r in req { args.insert(r.clone(), json!(format!("<{r}>"))); }
            out.push(json!({"step": i + 1, "op": name, "args": args, "why": desc}));
        }
    }
    let note = if out.is_empty() { "no op matched; try other words, or list the catalog" } else if how == "recipe" { "ordered recipe; replace <...> values" } else { "best word matches, not an ordered recipe; read each why and pick the order" };
    json!({"goal": goal, "steps": out, "basis": how, "note": note})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(g: &str) -> Value {
        let mut c = Ctx::new(None, None);
        call(&mut c, "help", &json!({"goal": g})).unwrap().unwrap()
    }
    fn ops(v: &Value) -> Vec<String> { v["steps"].as_array().unwrap().iter().map(|s| s["op"].as_str().unwrap().to_string()).collect() }

    #[test]
    fn help_orders_a_translation_recipe_from_the_catalog() {
        let r = ask("I want to translate the game into French");
        let o = ops(&r);
        let pos = |n: &str| o.iter().position(|x| x == n);
        assert!(pos("tr_export").unwrap() < pos("tr_import").unwrap());
        assert_eq!(r["basis"], "recipe");
        assert!(r["steps"][0]["why"].as_str().unwrap().len() > 5);
    }

    #[test]
    fn help_falls_back_to_word_matching_and_every_op_exists() {
        let r = ask("mirror the license board for a job");
        let cat = crate::ops::catalog();
        for s in r["steps"].as_array().unwrap() { assert!(cat.iter().any(|c| c.0 == s["op"].as_str().unwrap())); }
        let r = ask("zzzz qqqq");
        assert!(r["steps"].as_array().unwrap().is_empty());
        let mut c = Ctx::new(None, None);
        assert!(call(&mut c, "help", &json!({})).unwrap().is_err());
        assert!(call(&mut c, "other", &json!({"goal":"x"})).is_none());
    }

    #[test]
    fn help_recipes_only_name_catalog_ops() {
        let cat = crate::ops::catalog();
        for (_, _, steps) in recipes() { for s in steps { assert!(cat.iter().any(|c| c.0 == s.0), "recipe op {} missing from the catalog", s.0); } }
    }
}
