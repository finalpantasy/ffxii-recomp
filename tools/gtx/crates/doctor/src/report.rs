//! Runs the plan, rolls up statuses and builds the JSON and markdown report.

use crate::exec::{Outcome, Step};
use crate::plan::{Action, Planned};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::Instant;

/// Ordered from best to worst, so a check takes the worst of its steps.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub enum Status {
    Skipped,
    Pass,
    Error,
    Findings,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Status::Skipped => "skipped",
            Status::Pass => "pass",
            Status::Error => "error",
            Status::Findings => "findings",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CheckResult {
    pub name: &'static str,
    pub status: Status,
    pub ms: u128,
    pub count: usize,
    pub kinds: Map<String, Value>,
    pub examples: Vec<Value>,
    pub summaries: Vec<Value>,
    pub notes: Vec<String>,
}

const SUMMARY_LIMIT: usize = 1500;

/// Keeps the doctor report short: large values of a tool's summary are replaced by their size.
fn trim(v: &Value) -> Value {
    let Some(o) = v.as_object() else { return v.clone() };
    o.iter()
        .map(|(k, v)| {
            let n = v.to_string().len();
            (k.clone(), if n > SUMMARY_LIMIT { json!(format!("({n} bytes; see --out)")) } else { v.clone() })
        })
        .collect::<Map<_, _>>()
        .into()
}

fn add(r: &mut CheckResult, kind: &str, msg: &str, max: usize) {
    r.count += 1;
    let n = r.kinds.get(kind).and_then(|v| v.as_u64()).unwrap_or(0);
    r.kinds.insert(kind.to_string(), json!(n + 1));
    if r.examples.len() < max {
        r.examples.push(json!({"kind": kind, "message": msg}));
    }
}

/// `cargo test` output: totals over every `test result:` line, and the failing test names.
pub fn parse_cargo(text: &str) -> (u64, u64, Vec<String>) {
    let (mut passed, mut failed, mut names) = (0, 0, Vec::new());
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("test result:") {
            for part in rest.split([';', '.']) {
                let mut w = part.split_whitespace().rev();
                let (what, n) = (w.next(), w.next().and_then(|n| n.parse::<u64>().ok()));
                match (what, n) {
                    (Some("passed"), Some(n)) => passed += n,
                    (Some("failed"), Some(n)) => failed += n,
                    _ => {}
                }
            }
        } else if let Some(t) = l.strip_prefix("test ").and_then(|l| l.strip_suffix(" ... FAILED")) {
            names.push(t.to_string());
        }
    }
    (passed, failed, names)
}

fn tail(s: &str) -> String {
    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(6)..].join(" | ")
}

fn absorb(r: &mut CheckResult, step: &Step, o: &Outcome, max: usize) {
    let status = match step {
        Step::CargoTest { .. } => {
            let (passed, failed, names) = parse_cargo(&o.stdout);
            r.summaries.push(json!({"passed": passed, "failed": failed}));
            if o.code == 0 {
                Status::Pass
            } else {
                for n in &names {
                    add(r, "test-failed", n, max);
                }
                if names.is_empty() {
                    add(r, "cargo-failed", &tail(&o.stderr), max);
                }
                Status::Findings
            }
        }
        Step::Tool(args) => {
            let v: Option<Value> = serde_json::from_str(&o.stdout).ok();
            match (o.code, v) {
                (0 | 1, Some(v)) => {
                    for f in v["findings"].as_array().into_iter().flatten() {
                        add(r, f["kind"].as_str().unwrap_or("?"), f["message"].as_str().unwrap_or(""), max);
                    }
                    // `symbols import` only feeds the conflicts step.
                    if !(args.first().is_some_and(|a| a == "symbols") && args.get(1).is_some_and(|a| a == "import")) {
                        r.summaries.push(trim(&v["summary"]));
                    }
                    if o.code == 0 {
                        Status::Pass
                    } else {
                        Status::Findings
                    }
                }
                (code, _) => {
                    r.notes.push(format!("gtx {} exited {code}: {}", args.first().map(String::as_str).unwrap_or(""), tail(&o.stderr)));
                    Status::Error
                }
            }
        }
    };
    if status > r.status {
        r.status = status;
    }
}

pub fn execute(planned: Vec<Planned>, runner: &mut dyn FnMut(&Step) -> Outcome, out: Option<&Path>, max: usize) -> Vec<CheckResult> {
    planned
        .into_iter()
        .map(|p| {
            let mut r = CheckResult { name: p.name, status: Status::Skipped, ms: 0, count: 0, kinds: Map::new(), examples: Vec::new(), summaries: Vec::new(), notes: Vec::new() };
            if !p.missing.is_empty() {
                r.notes.push(format!("missing inputs: {}", p.missing.join(", ")));
            }
            match p.action {
                Action::Skip(why) => r.notes.insert(0, why),
                Action::Run(steps) => {
                    eprintln!("gtx doctor: {}...", p.name);
                    let t0 = Instant::now();
                    for (i, step) in steps.iter().enumerate() {
                        let o = runner(step);
                        if let Some(dir) = out {
                            let n = if steps.len() > 1 { format!("{}-{}", p.name, i + 1) } else { p.name.to_string() };
                            let ext = if matches!(step, Step::Tool(_)) { "json" } else { "txt" };
                            let _ = std::fs::write(dir.join(format!("{n}.{ext}")), &o.stdout);
                        }
                        absorb(&mut r, step, &o, max);
                        // A failed import would make the later conflicts answer meaningless.
                        if r.status == Status::Error && p.name == "symbols" {
                            break;
                        }
                    }
                    r.ms = t0.elapsed().as_millis();
                }
            }
            r
        })
        .collect()
}

/// 1 if any check has findings; else 2 if a check could not run, or nothing ran at all; else 0.
pub fn exit_code(results: &[CheckResult]) -> i32 {
    let has = |s: Status| results.iter().any(|r| r.status == s);
    if has(Status::Findings) {
        gtx_core::FINDINGS
    } else if has(Status::Error) || !has(Status::Pass) {
        gtx_core::USAGE
    } else {
        gtx_core::PASS
    }
}

pub fn markdown(game: &str, results: &[CheckResult]) -> String {
    let n = |s: Status| results.iter().filter(|r| r.status == s).count();
    let mut m = format!(
        "## gtx doctor: {game}\n\n{} pass, {} with findings, {} error, {} skipped\n\n| check | result | findings | ms | note |\n|---|---|---|---|---|\n",
        n(Status::Pass),
        n(Status::Findings),
        n(Status::Error),
        n(Status::Skipped)
    );
    for r in results {
        let mut note = r.notes.join("; ");
        if !r.kinds.is_empty() {
            let kinds: Vec<String> = r.kinds.iter().map(|(k, v)| format!("{k} {v}")).collect();
            note = [kinds.join(", "), note].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; ");
        }
        m += &format!("| {} | {} | {} | {} | {} |\n", r.name, r.status.text(), r.count, r.ms, note.replace('|', "/"));
    }
    if !results.iter().any(|r| matches!(r.status, Status::Pass | Status::Findings)) {
        m += "\nNo check produced a result.\n";
    }
    m
}

pub fn to_json(game: &str, root: &Path, results: &[CheckResult], code: i32) -> Value {
    let checks: Vec<Value> = results
        .iter()
        .map(|r| {
            let mut v = json!({"check": r.name, "status": r.status.text(), "ms": r.ms as u64});
            if r.status != Status::Skipped {
                v["findings"] = json!(r.count);
                v["kinds"] = json!(r.kinds);
                v["examples"] = json!(r.examples);
                v["summaries"] = json!(r.summaries);
            }
            if !r.notes.is_empty() {
                v["notes"] = json!(r.notes);
            }
            v
        })
        .collect();
    json!({"tool": "doctor", "ok": code == gtx_core::PASS, "exit": code, "game": game,
        "root": root.to_string_lossy().replace('\\', "/"), "checks": checks, "markdown": markdown(game, results)})
}
