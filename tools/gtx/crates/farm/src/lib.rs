//! `gtx farm`: whole-game regression farm. Runs a suite of `gtx scenario` files in sequence under a
//! time budget and a load cap, keeps a history store, judges every stage against its baseline and
//! writes one morning page. See README.md.
//!
//!   gtx farm run SUITE.json [--game A.json] [--store DIR] [--build TAG] [--budget SECS] [--max-load PCT]
//!                           [--only a,b] [--limit N] [--repeat N] [--yellow-pct P] [--red-pct P] [--report-dir DIR]
//!   gtx farm gen-story MAPSTAGES.tsv --template SCENARIO.json --out DIR [--secs N] [--game A.json] [--only 100,105]
//!   gtx farm check SUITE.json          validate the suite and every scenario file
//!   gtx farm report SUITE.json|--store DIR [--run ID] [--report-dir DIR]
//!   gtx farm baseline --store DIR RUN_ID
//!   gtx farm runs --store DIR
pub mod compare;
pub mod history;
pub mod model;
pub mod report;
pub mod runner;
pub mod suite;

use gtx_core::{flag, opt, positional, usage, Game, FINDINGS, PASS};
use model::{Light, Run};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const HELP: &str = "run SUITE | gen-story TSV --template F --out DIR | check SUITE | report SUITE|--store DIR | baseline --store DIR RUN | runs --store DIR   (see README)";
const VALUED: &[&str] = &["--game", "--store", "--build", "--budget", "--max-load", "--only", "--limit", "--yellow-pct", "--red-pct", "--report-dir", "--template", "--out", "--secs", "--run", "--load-wait", "--repeat"];

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

struct Loaded {
    suite: model::Suite,
    dir: PathBuf,
    store: PathBuf,
    game: Option<PathBuf>,
}

fn load_suite(args: &[String]) -> Result<Loaded, String> {
    let pos = positional(args, VALUED);
    let p = PathBuf::from(pos.get(1).ok_or("suite file missing")?);
    let suite = suite::load(&p)?;
    let dir = p.parent().map(|d| if d.as_os_str().is_empty() { Path::new(".") } else { d }).unwrap_or(Path::new(".")).to_path_buf();
    let store = opt(args, "--store").map(PathBuf::from).unwrap_or_else(|| history::default_store(&suite.name));
    let game = opt(args, "--game").map(PathBuf::from).or_else(|| suite.game.as_ref().map(|g| dir.join(g)));
    Ok(Loaded { suite, dir, store, game })
}

/// Stable short tag for an exe: size and modified time (cheap, changes with every rebuild).
pub fn exe_tag(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(m) => {
            let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            format!("{:x}-{:x}", m.len(), t)
        }
        Err(_) => "unknown".into(),
    }
}

pub fn run(args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        Some("run") => cmd_run(args),
        Some("check") => cmd_check(args),
        Some("gen-story") => cmd_gen(args),
        Some("report") => cmd_report(args),
        Some("baseline") => {
            let (Some(store), Some(id)) = (opt(args, "--store"), positional(args, VALUED).get(1).cloned()) else { return usage("farm", "baseline --store DIR RUN_ID") };
            match history::pin(Path::new(&store), &id) {
                Ok(()) => {
                    println!("{}", json!({"tool": "farm", "ok": true, "baseline": id}));
                    PASS
                }
                Err(e) => usage("farm", &e),
            }
        }
        Some("runs") => {
            let Some(store) = opt(args, "--store") else { return usage("farm", "runs --store DIR") };
            let all = history::load_all(Path::new(&store));
            let pinned = history::pinned(Path::new(&store));
            let rows: Vec<Value> = all.iter().map(|r| json!({"id": r.id, "build": r.build, "started": report::utc(r.started),
                "red": r.verdicts.values().filter(|v| v.light == Light::Red).count(), "yellow": r.verdicts.values().filter(|v| v.light == Light::Yellow).count(),
                "stages": r.stages.len()})).collect();
            println!("{}", serde_json::to_string_pretty(&json!({"tool": "farm", "ok": true, "baseline": pinned, "runs": rows})).unwrap());
            PASS
        }
        _ => usage("farm", HELP),
    }
}

fn cmd_check(args: &[String]) -> i32 {
    let l = match load_suite(args) {
        Ok(l) => l,
        Err(e) => return usage("farm", &e),
    };
    let mut bad = Vec::new();
    let mut total = 0u64;
    for s in &l.suite.stages {
        match runner::scenario_secs(&l.dir.join(&s.scenario)) {
            Ok(n) => total += n + 60,
            Err(e) => bad.push(json!({"stage": s.id, "error": e})),
        }
    }
    println!("{}", serde_json::to_string_pretty(&json!({"tool": "farm", "ok": bad.is_empty(), "suite": l.suite.name, "stages": l.suite.stages.len(), "estimated_secs": total, "problems": bad})).unwrap());
    if bad.is_empty() { PASS } else { FINDINGS }
}

fn cmd_gen(args: &[String]) -> i32 {
    let pos = positional(args, VALUED);
    let (Some(tsv), Some(tpl), Some(out)) = (pos.get(1), opt(args, "--template"), opt(args, "--out")) else { return usage("farm", "gen-story MAPSTAGES.tsv --template SCENARIO.json --out DIR") };
    let rows_text = match std::fs::read_to_string(tsv) { Ok(t) => t, Err(e) => return usage("farm", &format!("{tsv}: {e}")) };
    let tpl_v: Value = match std::fs::read_to_string(&tpl).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
        Ok(v) => v,
        Err(e) => return usage("farm", &format!("{tpl}: {e}")),
    };
    let mut rows = suite::parse_mapstages(&rows_text);
    if let Some(o) = opt(args, "--only") {
        let want: Vec<&str> = o.split(',').collect();
        rows.retain(|r| want.contains(&r.0.as_str()));
    }
    let secs: u64 = opt(args, "--secs").and_then(|s| s.parse().ok()).unwrap_or(90);
    if secs == 0 || secs > 600 {
        return usage("farm", "--secs must be 1..600 (10 minutes per game at most)");
    }
    if rows.is_empty() {
        return usage("farm", "no stage rows");
    }
    match suite::gen_story(&rows, &tpl_v, secs, opt(args, "--game").as_deref(), Path::new(&out)) {
        Ok(p) => {
            println!("{}", json!({"tool": "farm", "ok": true, "suite": p.display().to_string(), "stages": rows.len()}));
            PASS
        }
        Err(e) => usage("farm", &e),
    }
}

fn write_pages(run: &Run, prev: Option<&Run>, dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let (h, m) = (dir.join("morning.html"), dir.join("morning.md"));
    std::fs::write(&h, report::html(run, prev)).map_err(|e| e.to_string())?;
    std::fs::write(&m, report::markdown(run, prev)).map_err(|e| e.to_string())?;
    Ok((h, m))
}

fn out_json(run: &Run, prev: Option<&Run>, pages: Option<(PathBuf, PathBuf)>) -> Value {
    let s = report::summarize(run, prev);
    json!({"tool": "farm", "ok": s.red == 0, "run": run.id, "suite": run.suite, "build": run.build,
        "red": s.red, "yellow": s.yellow, "green": s.green,
        "first_bad": s.first_bad.as_ref().map(|(i, l)| json!({"stage": i, "light": l.name(), "why": run.verdicts[i].reasons})),
        "changes": s.changes.iter().map(|(i, a, b)| json!({"stage": i, "from": a.name(), "to": b.name()})).collect::<Vec<_>>(),
        "page_html": pages.as_ref().map(|p| p.0.display().to_string()), "page_md": pages.as_ref().map(|p| p.1.display().to_string())})
}

fn cmd_report(args: &[String]) -> i32 {
    let store = if positional(args, VALUED).len() > 1 {
        match load_suite(args) { Ok(l) => l.store, Err(e) => return usage("farm", &e) }
    } else if let Some(s) = opt(args, "--store") { PathBuf::from(s) } else { return usage("farm", "report SUITE.json | --store DIR") };
    let all = history::load_all(&store);
    let idx = match opt(args, "--run") {
        Some(id) => all.iter().position(|r| r.id == id),
        None => all.len().checked_sub(1),
    };
    let Some(i) = idx else { return usage("farm", "no such run in the store") };
    let prev = i.checked_sub(1).map(|p| &all[p]);
    let dir = opt(args, "--report-dir").map(PathBuf::from).unwrap_or_else(|| store.join("reports").join(&all[i].id));
    match write_pages(&all[i], prev, &dir) {
        Ok(p) => {
            let v = out_json(&all[i], prev, Some(p));
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            if v["ok"] == true { PASS } else { FINDINGS }
        }
        Err(e) => usage("farm", &e),
    }
}

fn cmd_run(args: &[String]) -> i32 {
    let l = match load_suite(args) { Ok(l) => l, Err(e) => return usage("farm", &e) };
    // Validate the adapter file up front and take the exe tag from it when --build is absent.
    let game_args: Vec<String> = l.game.as_ref().map(|g| vec!["--game".to_string(), g.display().to_string()]).unwrap_or_default();
    let adapter = match Game::load(&game_args) { Ok(g) => g, Err(e) => return usage("farm", &e) };
    let build = opt(args, "--build").unwrap_or_else(|| adapter.get("scenario.exe").map(|e| exe_tag(Path::new(e))).unwrap_or_else(|| "unknown".into()));
    let num = |k: &str, d: f64| opt(args, k).and_then(|s| s.parse::<f64>().ok()).unwrap_or(d);
    let o = runner::Opts {
        budget_secs: num("--budget", 3600.0) as u64,
        max_load: num("--max-load", 60.0),
        load_wait_secs: num("--load-wait", 120.0),
        build,
        game: l.game.clone(),
        only: opt(args, "--only").map(|s| s.split(',').map(String::from).collect()).unwrap_or_default(),
        limit: opt(args, "--limit").and_then(|s| s.parse().ok()),
        repeat: opt(args, "--repeat").and_then(|s| s.parse().ok()).unwrap_or(1).max(1),
        thresholds: compare::Thresholds { yellow_pct: num("--yellow-pct", 10.0), red_pct: num("--red-pct", 30.0) },
    };
    let started = now();
    let run_id = format!("r{started}");
    eprintln!("farm: {} stages, budget {} s, load cap {:.0}%, store {}", l.suite.stages.len(), o.budget_secs, o.max_load, l.store.display());
    let gtx = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("gtx"));
    let mut ex = runner::RealExec { gtx };
    let mut env = runner::RealEnv::new();
    let run = runner::run_suite(&l.suite, &l.dir, &l.store, &run_id, started, &o, &mut ex, &mut env);
    if let Err(e) = history::save(&l.store, &run) { return usage("farm", &e); }
    let all = history::load_all(&l.store);
    let prev = all.iter().rev().find(|r| r.id != run.id && r.started <= run.started);
    let dir = opt(args, "--report-dir").map(PathBuf::from).unwrap_or_else(|| l.store.join("reports").join(&run.id));
    let pages = match write_pages(&run, prev, &dir) { Ok(p) => Some(p), Err(e) => { eprintln!("farm: {e}"); None } };
    let v = out_json(&run, prev, pages);
    println!("{}", serde_json::to_string_pretty(&v).unwrap());
    let _ = flag(args, "--quiet");
    if v["ok"] == true { PASS } else { FINDINGS }
}
