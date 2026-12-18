//! `gtx scenario`: run a recorded scenario against a game and write pass/fail JSON per check
//! plus an evidence folder. See README.md for the scenario format.
//!
//!   gtx scenario run FILE.json [--game ADAPTER.json] [--out DIR]
//!   gtx scenario check FILE.json [--game ADAPTER.json]     (parse and validate only)
pub mod checks;
pub mod driver;
pub mod image;
pub mod spec;

use checks::{evaluate, CheckResult, Evidence, Sample};
use gtx_core::{opt, positional, usage, Game, FINDINGS, PASS, USAGE};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HELP: &str = "run FILE.json [--game ADAPTER.json] [--out DIR] | check FILE.json [--game ADAPTER.json]";

fn load(args: &[String]) -> Result<(PathBuf, spec::Scenario, Game), String> {
    let pos = positional(args, &["--game", "--out"]);
    let file = pos.get(1).ok_or("scenario file missing")?;
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let game = Game::load(args)?;
    let defaults = |k: &str| game.get(&format!("scenario.{k}")).map(String::from);
    let sc = spec::parse(&text, &defaults)?;
    Ok((PathBuf::from(file), sc, game))
}

pub fn run(args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        Some("check") => match load(args) {
            Ok((_, sc, _)) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({"tool": "scenario", "ok": true, "scenario": sc.name, "driver": sc.driver, "secs": sc.secs,
                        "checks": sc.checks.iter().map(|(i, c)| json!({"id": i, "type": c.kind()})).collect::<Vec<_>>()}))
                    .unwrap()
                );
                PASS
            }
            Err(e) => usage("scenario", &e),
        },
        Some("run") => match load(args) {
            Ok((file, sc, _)) => {
                let out = opt(args, "--out").map(PathBuf::from).unwrap_or_else(|| {
                    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                    PathBuf::from(format!("scenario-out/{}-{t}", sc.name))
                });
                execute(&file, &sc, &out)
            }
            Err(e) => usage("scenario", &e),
        },
        _ => usage("scenario", HELP),
    }
}

fn ev_path(dir: &Path, n: &str) -> PathBuf {
    dir.join(n)
}

fn execute(file: &Path, sc: &spec::Scenario, out: &Path) -> i32 {
    if out.exists() {
        return usage("scenario", &format!("{} exists; evidence goes to a new folder", out.display()));
    }
    if let Err(e) = std::fs::create_dir_all(out) {
        return usage("scenario", &format!("{}: {e}", out.display()));
    }
    let base = file.parent().unwrap_or(Path::new("."));
    let mut drv = match driver::make(sc) {
        Ok(d) => d,
        Err(e) => return usage("scenario", &e),
    };
    std::fs::copy(file, ev_path(out, "scenario.json")).ok();
    let mut notes: Vec<String> = Vec::new();

    let started = drv.start(out);
    let mut ev = Evidence::default();
    let mut launch_error = None;
    let mut ran = 0.0;
    let mut perf = serde_json::Value::Null;
    match started {
        Err(e) => launch_error = Some(e),
        Ok(note) => {
            notes.push(note);
            let t0 = Instant::now();
            let limit = Duration::from_secs(sc.secs);
            let mut monitor: Option<gtx_core::load::Monitor> = None;
            loop {
                let p = drv.poll();
                let t = t0.elapsed().as_secs_f64();
                if let Some(f) = p.frames {
                    ev.samples.push(Sample { t, frames: f });
                }
                if monitor.is_none() {
                    monitor = drv.pid().map(gtx_core::load::Monitor::new);
                }
                if let Some(m) = monitor.as_mut() {
                    m.tick(p.frames);
                }
                if p.exit_code.is_some() {
                    ev.exit_code = p.exit_code;
                }
                if !p.alive {
                    notes.push(format!("game gone at {t:.1} s"));
                    break;
                }
                if t0.elapsed() >= limit {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1000));
            }
            ran = t0.elapsed().as_secs_f64();
            // CPU per frame comes from the last 25 s, past the boot and load.
            if let Some(m) = &monitor {
                perf = m.summary(25.0);
            }
            // End-of-run collection while the game still answers.
            for (id, c) in &sc.checks {
                if let spec::Check::Probe { lua, cmd, .. } = c {
                    ev.probes.insert(id.clone(), drv.probe(lua.as_deref(), cmd.as_deref()));
                }
                if let spec::Check::ImageDiff { reference, .. } = c {
                    let p = if Path::new(reference).is_absolute() { PathBuf::from(reference) } else { base.join(reference) };
                    if let Ok(b) = std::fs::read(&p) {
                        ev.refs.insert(id.clone(), b);
                    }
                }
            }
            if sc.checks.iter().any(|(_, c)| c.needs_shot()) {
                let p = ev_path(out, "shot.ppm");
                match drv.shot(&p) {
                    Ok(()) => ev.shot = std::fs::read(&p).ok(),
                    Err(e) => notes.push(format!("screenshot failed: {e}")),
                }
            }
        }
    }
    ev.log = drv.log();
    drv.stop();

    let mut results: Vec<CheckResult> = Vec::new();
    if let Some(e) = &launch_error {
        results.push(CheckResult { id: "launch".into(), kind: "launch", pass: false, message: e.clone(), detail: json!({}) });
    } else {
        for (id, c) in &sc.checks {
            results.push(evaluate(id, c, &ev));
        }
    }
    // Evidence files.
    let tail: String = if ev.log.len() > 200_000 { ev.log[ev.log.len() - 200_000..].to_string() } else { ev.log.clone() };
    std::fs::write(ev_path(out, "log-tail.txt"), tail.as_bytes()).ok();
    let tsv: String = ev.samples.iter().map(|s| format!("{:.2}\t{}\n", s.t, s.frames)).collect();
    std::fs::write(ev_path(out, "samples.tsv"), tsv).ok();
    let ok = results.iter().all(|r| r.pass);
    let report = json!({
        "tool": "scenario", "ok": ok, "scenario": sc.name, "driver": sc.driver,
        "secs_requested": sc.secs, "secs_run": (ran * 10.0).round() / 10.0,
        "evidence": out.display().to_string(), "notes": notes, "perf": perf,
        "checks": results.iter().map(|r| r.to_json()).collect::<Vec<_>>(),
        "passed": results.iter().filter(|r| r.pass).count(), "failed": results.iter().filter(|r| !r.pass).count(),
    });
    let text = serde_json::to_string_pretty(&report).unwrap_or_default();
    std::fs::write(ev_path(out, "result.json"), &text).ok();
    println!("{text}");
    if launch_error.is_some() {
        USAGE
    } else if ok {
        PASS
    } else {
        FINDINGS
    }
}
