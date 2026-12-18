//! `gtx perflab`: what each setting costs, against a budget, and which defaults suit a machine class.
//!
//! ```text
//! gtx perflab run SWEEP.json --game ADAPTER.json [--out DIR] [--max-load 40] [--wait-load SECS=900]
//!                  [--only id,id] [--repeat N] [--resume] [--dry-run]
//! gtx perflab report RESULTS.json [--budget BUDGET.json] [--cost-metric frame_ms_p50] [--md FILE]
//! gtx perflab check  RESULTS.json --budget BUDGET.json
//! gtx perflab stats  BENCH.tsv...
//! ```
//! Exit 0 = every budget holds, 1 = a budget is missed or a run failed, 2 = bad usage. JSON on stdout.
mod budget;
mod report;
mod runner;
mod stats;
mod sweep;

use budget::Run;
use gtx_core::{flag, opt, positional, usage, Game, FINDINGS, PASS, USAGE};
use serde_json::{json, Value};
use std::path::PathBuf;

const HELP: &str = "run SWEEP.json --game ADAPTER.json [--out DIR] [--max-load 40] [--wait-load SECS] [--only ids] [--repeat N] [--dry-run] | report RESULTS.json [--budget B.json] [--cost-metric M] [--md FILE] | check RESULTS.json --budget B.json | stats BENCH.tsv...";

fn read_json(p: &str) -> Result<Value, String> {
    let t = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
    serde_json::from_str(&t).map_err(|e| format!("{p}: {e}"))
}

fn runs_of(results: &Value) -> Vec<Run> {
    results["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["error"].is_null())
        .map(|r| Run { id: r["id"].as_str().unwrap_or("").into(), settings: r["settings"].clone(), metrics: r["metrics"].clone(), noisy: r["noisy"].as_bool().unwrap_or(false) })
        .collect()
}

pub fn run(args: &[String]) -> i32 {
    let Some(cmd) = args.first().map(|s| s.as_str()) else { return usage("perflab", HELP) };
    let rest = &args[1..];
    let r = match cmd {
        "run" => cmd_run(rest),
        "report" => cmd_report(rest, false),
        "check" => cmd_report(rest, true),
        "stats" => cmd_stats(rest),
        _ => Err(HELP.to_string()),
    };
    match r {
        Ok(code) => code,
        Err(e) => usage("perflab", &e),
    }
}

fn cmd_stats(rest: &[String]) -> Result<i32, String> {
    if rest.is_empty() {
        return Err(HELP.into());
    }
    let mut out = vec![];
    for p in rest {
        let t = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
        out.push(json!({"file": p, "metrics": stats::metrics(&stats::parse_tsv(&t))}));
    }
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    Ok(PASS)
}

fn cmd_run(rest: &[String]) -> Result<i32, String> {
    let pos = positional(rest, &["--game", "--out", "--max-load", "--wait-load", "--only", "--repeat"]);
    let spec = read_json(pos.first().ok_or(HELP)?)?;
    let game = Game::load(rest)?;
    let pf = &game.raw["perflab"];
    let driver = spec["driver"].as_str().or(pf["driver"].as_str()).unwrap_or("ffxii-dev").to_string();
    let (baseline, mut planned) = sweep::plan(&spec)?;
    if let Some(only) = opt(rest, "--only") {
        let ids: Vec<&str> = only.split(',').collect();
        planned.retain(|(id, _)| id == "base" || ids.contains(&id.as_str()));
    }
    let out = PathBuf::from(opt(rest, "--out").unwrap_or_else(|| format!("perflab-{}", spec["name"].as_str().unwrap_or("sweep"))));
    let max_load: f64 = opt(rest, "--max-load").map_or(Ok(40.0), |s| s.parse()).map_err(|_| "bad --max-load")?;
    let wait: u64 = opt(rest, "--wait-load").map_or(Ok(900), |s| s.parse()).map_err(|_| "bad --wait-load")?;
    let repeat: usize = opt(rest, "--repeat").map_or(Ok(spec["repeat"].as_u64().unwrap_or(1) as usize), |s| s.parse()).map_err(|_| "bad --repeat")?;
    let map = &pf["settings"];
    let sc = spec["scenario"].clone();
    // Fail early on settings the adapter cannot apply.
    let mut applied = vec![];
    for (id, s) in &planned {
        applied.push(sweep::apply(s, map).map_err(|e| format!("run {id}: {e}"))?);
    }
    let get = |k: &str| pf[k].as_str().map(String::from).ok_or(format!("adapter perflab.{k} is not set"));
    let cfg = if driver == "ffxii-dev" {
        Some(runner::FfxiiCfg { dev_tool: get("dev_tool")?, exe: get("exe")?, base: get("base")?, game_dir: get("game_dir")?, root: PathBuf::new(), port: pf["port"].as_str().unwrap_or("7750").into() })
    } else {
        None
    };
    let command: Vec<String> = pf["command"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    if flag(rest, "--dry-run") {
        let plan: Vec<Value> = planned
            .iter()
            .zip(&applied)
            .map(|((id, s), a)| {
                let cmdline = match &cfg {
                    Some(c) => format!("{} {}", c.dev_tool, runner::ffxii_args(&format!("perflab-{id}"), &sc, c, a, &out.join("scenarios")).join(" ")),
                    None => format!("{} {}", command.join(" "), a.args.join(" ")),
                };
                json!({"id": id, "settings": s, "command": cmdline, "env": a.env})
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&json!({"tool": "perflab", "driver": driver, "plan": plan})).unwrap());
        return Ok(PASS);
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let (mut results, mut loads) = (vec![], vec![]);
    let mut failed = 0;
    // --resume: keep the runs of an earlier results.json that have metrics, run only the rest.
    let prior: Vec<Value> = if flag(rest, "--resume") { read_json(&out.join("results.json").display().to_string()).ok().and_then(|d| d["runs"].as_array().cloned()).unwrap_or_default() } else { vec![] };
    for ((id, settings), ap) in planned.iter().zip(&applied) {
        if let Some(p) = prior.iter().find(|p| p["id"] == id.as_str() && p["error"].is_null() && p["metrics"].is_object()) {
            results.push(p.clone());
            loads.push(p["load_pct_before"].as_f64().unwrap_or(-1.0));
            loads.push(p["load_pct_after"].as_f64().unwrap_or(-1.0));
            continue;
        }
        let load0 = match runner::wait_for_load(max_load, wait) {
            Ok(l) => l,
            Err(l) => {
                results.push(json!({"id": id, "settings": settings, "error": format!("machine load {l:.0}% stayed over {max_load:.0}% for {wait} s; not run")}));
                failed += 1;
                continue;
            }
        };
        eprintln!("perflab: {id} (load {load0:.0}%)");
        let mut reps = vec![];
        let mut err = None;
        let mut load1 = -1.0;
        for k in 0..repeat {
            // A run is repeated (up to 3 tries) when other work kept the machine busy afterwards: the game
            // has stopped by then, so that load is not its own and the frame times are suspect.
            for attempt in 0..3 {
                let r = match (&cfg, driver.as_str()) {
                    (Some(c), _) => runner::run_ffxii(&if repeat > 1 { format!("{id}#{}", k + 1) } else { id.clone() }, settings, &sc, c, ap, &out),
                    (None, "command") => runner::run_command(&command, ap, &out, id),
                    (None, d) => Err(format!("unknown driver {d}")),
                };
                load1 = runner::cpu_load().unwrap_or(-1.0);
                let noisy = load1 > max_load || r.as_ref().ok().and_then(|m| m["ext_load_pct"].as_f64()).map_or(false, |e| e > max_load);
                match r {
                    Ok(m) if !noisy || attempt == 2 => {
                        reps.push(m);
                        break;
                    }
                    Ok(_) => eprintln!("perflab: {id}: machine load {load1:.0}% after the run; repeating"),
                    Err(e) => {
                        // a slow boot on a busy machine ends in a timeout: try again before giving up
                        eprintln!("perflab: {id}: {e}");
                        err = Some(e);
                        if attempt == 2 {
                            break;
                        }
                    }
                }
                let _ = runner::wait_for_load(max_load, wait);
            }
        }
        let noisy = load1 > max_load || reps.last().and_then(|m| m["ext_load_pct"].as_f64()).map_or(false, |e| e > max_load);
        loads.push(load0);
        loads.push(load1);
        if reps.is_empty() {
            failed += 1;
            results.push(json!({"id": id, "settings": settings, "error": err.unwrap_or_default(), "load_pct_before": load0, "load_pct_after": load1}));
        } else {
            results.push(json!({"id": id, "settings": settings, "metrics": runner::median_metrics(&reps), "repeats": reps.len(), "load_pct_before": load0, "load_pct_after": load1, "noisy": noisy, "evidence": out.join(id.replace('=', "_")).display().to_string()}));
        }
        // keep partial results on disk
        std::fs::write(out.join("results.json"), serde_json::to_string_pretty(&json!({"runs": results})).unwrap()).ok();
    }
    let known: Vec<f64> = loads.iter().copied().filter(|l| *l >= 0.0).collect();
    let doc = json!({
        "tool": "perflab", "game": game.name, "driver": driver, "spec": spec, "baseline": baseline,
        "machine": {"max_load_gate_pct": max_load, "load_pct_min": known.iter().cloned().fold(f64::INFINITY, f64::min), "load_pct_max": known.iter().cloned().fold(0.0, f64::max)},
        "runs": results,
    });
    std::fs::write(out.join("results.json"), serde_json::to_string_pretty(&doc).unwrap()).map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&json!({"tool": "perflab", "ok": failed == 0, "results": out.join("results.json").display().to_string(), "runs": planned.len(), "failed": failed})).unwrap());
    Ok(if failed == 0 { PASS } else { FINDINGS })
}

fn md(doc: &Value, costs: &[Value], recs: &[Value], verdicts: &[budget::Verdict], metric: &str) -> String {
    let f = |v: &Value, d: usize| v.as_f64().map_or("-".to_string(), |x| format!("{x:.d$}"));
    let mut s = format!("# perflab report: {}\n\n", doc["spec"]["name"].as_str().unwrap_or(""));
    s += &format!(
        "Machine load during the sweep: {:.0}% to {:.0}% (gate {:.0}%). Cost is the change in `{metric}` against the baseline; a run at the frame cap hides cost, so it is marked.\n\n",
        doc["machine"]["load_pct_min"].as_f64().unwrap_or(-1.0),
        doc["machine"]["load_pct_max"].as_f64().unwrap_or(-1.0),
        doc["machine"]["max_load_gate_pct"].as_f64().unwrap_or(0.0)
    );
    s += "| setting | value | cost ms | frame ms p50 | p95 | fps | busiest thread % | mem MB | note |\n|---|---|---|---|---|---|---|---|---|\n";
    for c in costs {
        let note = if c["status"].is_string() { "not measured".to_string() } else if c["noisy"] == true { "noisy: other load after the run".into() } else if c["at_cap"] == true { "at cap: cost is a lower bound".into() } else if c["baseline"] == true { "baseline".into() } else { String::new() };
        s += &format!("| {} | {} | {} | {} | {} | {} | {} | {} | {} |\n", c["axis"].as_str().unwrap_or(""), sweep::show(&c["value"]), f(&c["cost_ms"], 2), f(&c["frame_ms_p50"], 2), f(&c["frame_ms_p95"], 2), f(&c["fps_mean"], 1), f(&c["cpu_t1_pct"], 0), f(&c["mem_mb"], 0), note);
    }
    if !recs.is_empty() {
        s += "\n## Suggested defaults per machine class\n\nModel: predicted frame ms = slowdown x (baseline + sum of costs); slowdown is an assumption, not measured.\n\n";
        for r in recs.iter().filter(|r| r["error"].is_null()) {
            s += &format!("- **{}** ({} fps, slowdown {}x, budget {} ms): {} predicted {} ms{}\n", r["class"].as_str().unwrap_or(""), sweep::show(&r["target_fps"]), sweep::show(&r["slowdown"]), f(&r["frame_budget_ms"], 1), r["settings"], f(&r["predicted_frame_ms"], 1), if r["fits"] == false { " (does not fit)" } else { "" });
        }
    }
    if !verdicts.is_empty() {
        s += "\n## Budgets\n\n";
        for v in verdicts {
            s += &format!("- {} {} `{}` run {} = {} (limit {}) {}\n", if v.pass { "PASS" } else { "FAIL" }, v.id, v.metric, v.run, v.value.map_or("-".into(), |x| format!("{x:.2}")), v.limit, v.note);
        }
    }
    s
}

fn cmd_report(rest: &[String], check_only: bool) -> Result<i32, String> {
    let pos = positional(rest, &["--budget", "--cost-metric", "--md"]);
    let doc = read_json(pos.first().ok_or(HELP)?)?;
    let runs = runs_of(&doc);
    let metric = opt(rest, "--cost-metric").unwrap_or_else(|| "frame_ms_p50".into());
    let bud = match opt(rest, "--budget") {
        Some(p) => Some(read_json(&p)?),
        None if check_only => return Err("check needs --budget".into()),
        None => None,
    };
    let verdicts = bud.as_ref().map(|b| budget::evaluate(b, &runs, &doc["baseline"])).unwrap_or_default();
    let costs = report::costs(&doc["spec"], &runs, &metric);
    let recs: Vec<Value> = if check_only { vec![] } else { bud.as_ref().and_then(|b| b["classes"].as_array()).into_iter().flatten().map(|c| report::recommend(&doc["spec"], &runs, c, &metric)).collect() };
    let mut rep = gtx_core::Report::new("perflab");
    let failed_runs: Vec<&Value> = doc["runs"].as_array().into_iter().flatten().filter(|r| !r["error"].is_null()).collect();
    for r in &failed_runs {
        rep.finding("run-failed", format!("{}: {}", r["id"].as_str().unwrap_or(""), r["error"].as_str().unwrap_or("")), json!({}));
    }
    for v in verdicts.iter().filter(|v| !v.pass) {
        rep.finding("budget", format!("{} ({}) on run {}: {} {} {}", v.id, v.metric, v.run, v.value.map_or("missing".into(), |x| format!("{x:.2}")), v.limit, v.note), v.to_json());
    }
    rep.summary = json!({
        "runs_ok": runs.len(), "runs_failed": failed_runs.len(), "budgets_checked": verdicts.len(), "budgets_failed": verdicts.iter().filter(|v| !v.pass).count(),
        "cost_metric": metric, "machine": doc["machine"],
        "costs": costs, "classes": recs, "verdicts": verdicts.iter().map(|v| v.to_json()).collect::<Vec<_>>(),
    });
    let text = md(&doc, &costs, &recs, &verdicts, &metric);
    if let Some(p) = opt(rest, "--md") {
        std::fs::write(&p, &text).map_err(|e| format!("{p}: {e}"))?;
    }
    Ok(rep.finish())
}

#[allow(dead_code)]
fn _unused() -> i32 {
    USAGE
}
