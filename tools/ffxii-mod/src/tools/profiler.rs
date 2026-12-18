// Hook profiler: reads the game's per-hook-owner counters (calls, total ns, self ns) through the dev port
// command `hookprof` and ranks owners by self time. Self time excludes the original game function the hook
// called through `original`. Native (C/C++) hooks are called directly and are not timed.
use super::devport::{self, Client};
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let str_ = |d: &str| json!({"type": "string", "description": d});
    let int = |d: &str| json!({"type": "integer", "description": d});
    vec![(
        "mods_profile",
        "Rank mod hooks by time spent in mod code (Luau and WASM) in the running game, from the dev port hookprof counters.",
        s(json!({
            "action": str_("read (default), on, off or reset"),
            "secs": int("reset, turn on, wait this long, then read"),
            "top": int("owners to list (default 20)"),
            "port": int("dev port (default FFXII_DEVPORT or 7750)"),
        }), &[]),
    )]
}

pub fn call(_ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    match op {
        "mods_profile" => Some(profile(a)),
        _ => None,
    }
}

pub const NO_COUNTERS: &str = "this game exe has no hook profiler (dev port has no `hookprof` command); build a game with the hookprof change in src/hook_registry.cpp";

fn ask(c: &mut Client, line: &str) -> Result<String, String> {
    match c.req(line, None) {
        Ok(r) if r.contains("unknown command") => Err(NO_COUNTERS.into()),
        Ok(r) => Ok(r),
        Err(e) if e.contains("unknown command") => Err(NO_COUNTERS.into()),
        Err(e) => Err(e),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub va: String,
    pub owner: String,
    pub via: String,
    pub calls: u64,
    pub total_ns: u64,
    pub self_ns: u64,
}

/// Parses `VA owner via calls total_ns self_ns` lines; other lines are skipped.
pub fn parse(reply: &str) -> Vec<Row> {
    reply.lines().filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() != 6 {
            return None;
        }
        Some(Row { va: f[0].into(), owner: f[1].into(), via: f[2].into(),
            calls: f[3].parse().ok()?, total_ns: f[4].parse().ok()?, self_ns: f[5].parse().ok()? })
    }).collect()
}

/// Sums rows per owner and ranks by self time, most first.
pub fn rank(rows: &[Row], top: usize) -> Vec<Value> {
    let mut by: BTreeMap<&str, (u64, u64, u64, Vec<Value>)> = BTreeMap::new();
    for r in rows {
        let e = by.entry(&r.owner).or_default();
        e.0 += r.calls;
        e.1 += r.total_ns;
        e.2 += r.self_ns;
        e.3.push(json!({"va": r.va, "via": r.via, "calls": r.calls, "self_ns": r.self_ns}));
    }
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by(|a, b| b.1 .2.cmp(&a.1 .2));
    v.into_iter().take(top).map(|(o, (calls, tot, own, hooks))| json!({
        "owner": o, "calls": calls, "total_ms": tot as f64 / 1e6, "self_ms": own as f64 / 1e6,
        "ns_per_call": if calls > 0 { own / calls } else { 0 }, "hooks": hooks,
    })).collect()
}

fn profile(a: &Value) -> Result<Value, String> {
    let port = a["port"].as_u64().map(|p| p as u16).unwrap_or_else(devport::port);
    let mut c = Client::connect(port)?;
    let top = a["top"].as_u64().unwrap_or(20) as usize;
    match a["action"].as_str().unwrap_or("read") {
        "read" => {}
        x @ ("on" | "off" | "reset") => return ask(&mut c, &format!("hookprof {x}")).map(|r| json!({"ok": r.trim()})),
        x => return Err(format!("unknown action {x} (read, on, off, reset)")),
    }
    if let Some(s) = a["secs"].as_u64() {
        ask(&mut c, "hookprof reset")?;
        ask(&mut c, "hookprof on")?;
        std::thread::sleep(std::time::Duration::from_secs(s.min(600)));
    }
    let rows = parse(&ask(&mut c, "hookprof")?);
    Ok(json!({"owners": rank(&rows, top), "rows": rows.len(),
        "note": "self time excludes the original game function; native C/C++ hooks are not timed"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_profile_parse_and_rank() {
        let r = parse("hookprof on\n385F60 gp luau 10 5000 4000\n22A580 gp luau 5 900 100\n1234 ui wasm 1 9000 9000\nbad line\n");
        assert_eq!(r.len(), 3);
        let k = rank(&r, 10);
        assert_eq!(k[0]["owner"], "ui");
        assert_eq!(k[1]["calls"], 15);
        assert_eq!(k[1]["ns_per_call"], 4100 / 15);
        assert!(catalog().iter().any(|(n, _, _)| *n == "mods_profile"));
    }
}
