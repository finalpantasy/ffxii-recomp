// Mod smoke test: for each enabled mod (or one named mod) launch the game hidden and muted through
// ffxii-dev with only that mod on, quick-start into the field (FFXII_QUICK), collect FATAL lines, mod load
// errors (log and mods-report.txt) and Luau errors, take one screenshot, stop the game by its port's pid.
// One game at a time; default 3 minutes per mod, hard maximum 10.
use super::devport::Client;
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const DEFAULT_SECS: u64 = 180;
pub const MAX_SECS: u64 = 600;

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let str_ = |d: &str| json!({"type": "string", "description": d});
    let int = |d: &str| json!({"type": "integer", "description": d});
    vec![(
        "mods_test",
        "Smoke-test mods in the real game: per mod, launch hidden and muted with only that mod on, wait for the field, collect FATAL/mod/Luau errors, take a screenshot, stop. Returns pass/fail per mod.",
        s(json!({
            "mod": str_("test only this mod id (default: every mod in the mods folder)"),
            "secs": int("time cap per mod in seconds (default 180, max 600)"),
            "port": int("dev port for the test game (default 7861)"),
            "data": str_("game data dir with a save (default env FFXII_TEST_DATA)"),
            "run_dir": str_("folder for logs and screenshots (default <temp>/ffxii-mods-test)"),
        }), &[]),
    )]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    match op {
        "mods_test" => Some(mods_test(ctx, a)),
        _ => None,
    }
}

pub fn cap_secs(v: Option<u64>) -> u64 {
    v.unwrap_or(DEFAULT_SECS).clamp(10, MAX_SECS)
}

#[derive(Debug, Default, PartialEq)]
pub struct LogScan {
    pub field_secs: Option<f64>,
    pub fatal: Vec<String>,
    pub errors: Vec<String>,
}

/// Scans a game log: the quick-start field line, FATAL lines, and mod/Luau/WASM/native load errors.
pub fn parse_log(log: &str) -> LogScan {
    let mut r = LogScan::default();
    for l in log.lines() {
        let t = l.trim();
        if t.starts_with("[quick] in the field") {
            if let Some(p) = t.rfind(" at ") {
                r.field_secs = t[p + 4..].trim_end_matches(" s").trim().parse().ok();
            }
        }
        if t.contains("FATAL") {
            r.fatal.push(t.to_string());
        }
        let low = t.to_ascii_lowercase();
        let modline = t.starts_with("[luau]") || t.starts_with("[wasm]") || t.starts_with("[native]") || t.starts_with("[mods]");
        if modline
            && (low.contains("error") || low.contains("cannot") || low.contains("not loaded") || low.contains("failed") || low.contains("trap"))
        {
            r.errors.push(t.to_string());
        }
    }
    r
}

/// Report lines that name this mod as broken (ini errors, turned off by requires/conflicts, missing modules).
pub fn report_errors(report: &str, id: &str) -> Vec<String> {
    report
        .lines()
        .map(str::trim)
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            l.contains(id) && (low.contains("error") || low.contains("turned off") || low.contains("missing") || low.contains("cannot"))
        })
        .map(String::from)
        .collect()
}

fn dev_bin() -> String {
    std::env::var("FFXII_DEV_BIN").unwrap_or_else(|_| "ffxii-dev".into())
}

fn mods_test(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let secs = cap_secs(a["secs"].as_u64());
    let port = a["port"].as_u64().unwrap_or(7861) as u16;
    let data = a["data"].as_str().map(String::from).or_else(|| std::env::var("FFXII_TEST_DATA").ok())
        .ok_or("mods_test needs data (a game data dir with a save) or env FFXII_TEST_DATA")?;
    let run_dir = a["run_dir"].as_str().map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("ffxii-mods-test"));
    let list = serde_json::to_value(ctx.mods().map_err(|e| e.to_string())?.list()).map_err(|e| e.to_string())?;
    let mods: Vec<(String, PathBuf)> = list.as_array().cloned().unwrap_or_default().iter()
        .filter_map(|m| Some((m["id"].as_str()?.to_string(), PathBuf::from(m["dir"].as_str()?))))
        .collect();
    let root = mods.first().and_then(|(_, d)| d.parent().map(Path::to_path_buf)).ok_or("no mods in the mods folder")?;
    let want: Vec<String> = match a["mod"].as_str() {
        Some(id) if mods.iter().any(|(m, _)| m == id) => vec![id.to_string()],
        Some(id) => return Err(format!("no mod {id} in {}", root.display())),
        None => mods.iter().map(|(m, _)| m.clone()).collect(),
    };
    let mut out = vec![];
    for id in &want {
        let others: Vec<&str> = mods.iter().map(|(m, _)| m.as_str()).filter(|m| m != id).collect();
        out.push(run_one(id, &others, &root, &data, &run_dir.join(id), port, secs)?);
    }
    let passed = out.iter().filter(|r| r["pass"] == true).count();
    Ok(json!({"passed": passed, "failed": out.len() - passed, "mods": out}))
}

fn run_one(id: &str, others: &[&str], root: &Path, data: &str, dir: &Path, port: u16, secs: u64) -> Result<Value, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let log = dir.join(format!("dev-{port}.log"));
    let _ = std::fs::remove_file(&log);
    let start = Instant::now();
    let st = Command::new(dev_bin())
        .args(["--port", &port.to_string(), "launch", "--data", data, "--run-dir"]).arg(dir)
        .args(["--secs", &(secs + 30).to_string(), "--settings", "low", "--env", "FFXII_QUICK=1"])
        .arg("--env").arg(format!("FFXII_MODS_DIR={}", root.display()))
        .arg("--env").arg(format!("FFXII_MODS_DISABLE={}", others.join(",")))
        .status().map_err(|e| format!("cannot run {} (set FFXII_DEV_BIN): {e}", dev_bin()))?;
    if !st.success() {
        return Err(format!("ffxii-dev launch failed for {id}: {st}"));
    }
    let deadline = start + Duration::from_secs(secs);
    let mut scan = LogScan::default();
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(2));
        scan = parse_log(&std::fs::read_to_string(&log).unwrap_or_default());
        if scan.field_secs.is_some() || !scan.fatal.is_empty() {
            break;
        }
    }
    let mut shot = Value::Null;
    if scan.field_secs.is_some() {
        std::thread::sleep(Duration::from_secs(3));
        let p = dir.join(format!("test-{id}.ppm"));
        if let Ok(mut c) = Client::connect(port) {
            if c.req(&format!("shot {}", p.display()), None).is_ok() {
                shot = json!(p.display().to_string());
            }
        }
    }
    let _ = Command::new(dev_bin()).args(["--port", &port.to_string(), "stop"]).status();
    scan = parse_log(&std::fs::read_to_string(&log).unwrap_or_default());
    let report = report_errors(&std::fs::read_to_string(root.join("mods-report.txt")).unwrap_or_default(), id);
    let pass = scan.field_secs.is_some() && scan.fatal.is_empty() && scan.errors.is_empty() && report.is_empty();
    Ok(json!({"mod": id, "pass": pass, "seconds_to_field": scan.field_secs, "fatal": scan.fatal,
        "errors": scan.errors, "report_errors": report, "screenshot": shot, "log": log.display().to_string()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_test_caps_and_log_scan() {
        assert_eq!(cap_secs(None), 180);
        assert_eq!(cap_secs(Some(9999)), 600);
        let log = "[quick] on\n[luau] gp: error: attempt to index nil\n[quick] in the field (map 1BF) at 18.4 s\nFATAL: bad\n";
        let r = parse_log(log);
        assert_eq!(r.field_secs, Some(18.4));
        assert_eq!(r.fatal.len(), 1);
        assert_eq!(r.errors.len(), 1);
        let rep = "mods:\n  gp: turned off, requires base>=2\n  other: error in line 3\n";
        assert_eq!(report_errors(rep, "gp").len(), 1);
        assert!(catalog().iter().any(|(n, _, _)| *n == "mods_test"));
    }
}
