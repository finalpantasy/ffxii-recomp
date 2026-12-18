// Spreadsheet round trip: every known table to a folder of CSV files plus index.csv, and back.
// Import diffs each CSV against the merged (vanilla + mods) table and writes patch lines for changed cells only.
use crate::layers;
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::path::PathBuf;

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "sheet_export",
            "Write every known table to a folder of CSV files plus index.csv",
            json!({"type":"object","properties":{"dir":{"type":"string","description":"output folder (default: <studio>/sheets)"},"tables":{"type":"array","items":{"type":"string"},"description":"table keys (default all)"},"mods":{"type":"array","items":{"type":"string"},"description":"mod ids to include in the merged values"}}}),
        ),
        (
            "sheet_import",
            "Read a sheet folder back, diff against vanilla+mods and write patch lines for changed cells (dry_run lists them)",
            json!({"type":"object","properties":{"dir":{"type":"string"},"mod":{"type":"string","description":"target mod id (default sheets)"},"tables":{"type":"array","items":{"type":"string"}},"dry_run":{"type":"boolean"}}}),
        ),
    ]
}

fn studio(ctx: &Ctx) -> Result<PathBuf, String> {
    let root = ctx.mods()?.root;
    let base = std::path::absolute(&root).unwrap_or(root);
    Ok(base.parent().map(|p| p.join("ffxii-mod-studio")).unwrap_or_else(|| PathBuf::from("ffxii-mod-studio")))
}

fn keys(a: &Value) -> Result<Vec<String>, String> {
    match a.get("tables").and_then(Value::as_array) {
        Some(v) => v
            .iter()
            .filter_map(Value::as_str)
            .map(|k| layers::table(k).map(|t| t.0.to_string()))
            .collect(),
        None => Ok(layers::TABLES.iter().map(|t| t.0.to_string()).collect()),
    }
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    match op {
        "sheet_export" => Some(export(ctx, a)),
        "sheet_import" => Some(import(ctx, a)),
        _ => None,
    }
}

fn visible(a: &Value) -> Option<Vec<String>> {
    a.get("mods").and_then(Value::as_array).map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
}

fn dir_arg(ctx: &Ctx, a: &Value) -> Result<PathBuf, String> {
    Ok(match a.get("dir").and_then(Value::as_str) {
        Some(d) => PathBuf::from(d),
        None => studio(ctx)?.join("sheets"),
    })
}

fn export(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let dir = dir_arg(ctx, a)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let vis = visible(a);
    let mods = ctx.mods()?;
    let mut index = String::from("table,label,section,rows,columns,file\n");
    let mut out = vec![];
    for key in keys(a)? {
        let rows = {
            let (g, data) = ctx.game_data()?;
            layers::merged(g, data, &mods, &key, vis.as_deref())?
        };
        let t = layers::table(&key)?;
        let file = format!("{key}.csv");
        std::fs::write(dir.join(&file), layers::csv(&key, &rows)).map_err(|e| format!("{file}: {e}"))?;
        index += &format!("{key},\"{}\",{},{},{},{file}\n", t.1, t.2, rows.len(), t.4.iter().map(|c| c.name).collect::<Vec<_>>().join(" "));
        out.push(json!({"table": key, "rows": rows.len(), "file": file}));
    }
    std::fs::write(dir.join("index.csv"), index).map_err(|e| format!("index.csv: {e}"))?;
    Ok(json!({"dir": dir.display().to_string(), "tables": out}))
}

fn import(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let dir = dir_arg(ctx, a)?;
    let dry = a.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
    let m = a.get("mod").and_then(Value::as_str).unwrap_or("sheets").to_string();
    let mods = ctx.mods()?;
    let mut changes = vec![];
    let mut per_table: Vec<(String, Vec<layers::Row>, Vec<String>)> = vec![];
    for key in keys(a)? {
        let path = dir.join(format!("{key}.csv"));
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let rows = {
            let (g, data) = ctx.game_data()?;
            layers::merged(g, data, &mods, &key, None)?
        };
        let lines = layers::import_lines(&key, &rows, &text).map_err(|e| format!("{key}: {e}"))?;
        for l in &lines {
            changes.push(json!({"table": key, "line": l}));
        }
        per_table.push((key, rows, lines));
    }
    if dry || changes.is_empty() {
        return Ok(json!({"dry_run": dry, "changes": changes, "count": changes.len()}));
    }
    mods.ensure(&m, Some("Sheet import"), Some("gameplay"), None)?;
    let targets = crate::items::pack_targets(ctx.game()?);
    let first = targets.first().cloned().unwrap_or_default();
    let mut written = 0;
    for (key, rows, lines) in &per_table {
        if lines.is_empty() {
            continue;
        }
        let t = layers::table(key)?;
        let folded: Vec<String> = lines
            .iter()
            .filter_map(|l| {
                let o = layers::parse_line(l)?;
                let k = t.4.iter().position(|c| c.off == o.off)?;
                let merged = rows.iter().find(|r| r.rec == o.rec).map(|r| r.cells[k].value).unwrap_or(0);
                Some(layers::fold(layers::own_op(&mods, &m, &first, &crate::modfs::line_key(l)).as_ref(), l, merged, t.4[k].ty))
            })
            .collect();
        for tg in &targets {
            mods.set_patch_lines(&m, tg, &folded)?;
        }
        written += folded.len();
    }
    Ok(json!({"mod": m, "written": written, "changes": changes}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ffxii-sheets-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn archive() -> bool {
        std::path::Path::new(&crate::game::vbf_path(None)).exists()
    }
    #[test]
    fn catalog_has_ops() {
        let c = catalog();
        assert!(c.iter().any(|x| x.0 == "sheet_export") && c.iter().any(|x| x.0 == "sheet_import"));
        assert!(keys(&json!({"tables": ["nope"]})).is_err());
        assert_eq!(keys(&json!({})).unwrap().len(), layers::TABLES.len());
    }
    #[test]
    fn export_import_round_trip() {
        if !archive() {
            return;
        }
        let d = tmp("rt");
        let mut ctx = Ctx::new(None, Some(d.join("mods").to_str().unwrap()));
        let sheets = d.join("s");
        let r = call(&mut ctx, "sheet_export", &json!({"dir": sheets.to_str().unwrap(), "tables": ["consumables"]})).unwrap().unwrap();
        assert!(r["tables"][0]["rows"].as_u64().unwrap() > 0);
        assert!(sheets.join("index.csv").exists());
        // unchanged import: no changes
        let r = call(&mut ctx, "sheet_import", &json!({"dir": sheets.to_str().unwrap(), "tables": ["consumables"], "dry_run": true})).unwrap().unwrap();
        assert_eq!(r["count"], 0);
        // change one price
        let p = sheets.join("consumables.csv");
        let t = std::fs::read_to_string(&p).unwrap();
        let mut lines: Vec<String> = t.lines().map(str::to_string).collect();
        let mut f: Vec<String> = lines[1].rsplitn(2, ',').map(str::to_string).collect();
        let old: i64 = f[0].parse().unwrap();
        f[0] = (old + 7).to_string();
        lines[1] = format!("{},{}", f[1], f[0]);
        std::fs::write(&p, lines.join("\n") + "\n").unwrap();
        let r = call(&mut ctx, "sheet_import", &json!({"dir": sheets.to_str().unwrap(), "tables": ["consumables"], "dry_run": true})).unwrap().unwrap();
        assert_eq!(r["count"], 1);
        let r = call(&mut ctx, "sheet_import", &json!({"dir": sheets.to_str().unwrap(), "tables": ["consumables"]})).unwrap().unwrap();
        assert!(r["written"].as_u64().unwrap() >= 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
