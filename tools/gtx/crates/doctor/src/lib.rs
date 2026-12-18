//! `gtx doctor`: run the suite's static checks for one game adapter and report them together.
//!
//! The adapter's `doctor` section says which checks apply and where their inputs are. Each check
//! is a subprocess of this same `gtx` executable (or `cargo test`), so doctor never depends on a
//! tool's internals: only on its JSON and its exit code.

mod exec;
mod plan;
mod report;

#[cfg(test)]
mod tests;

use gtx_core::{flag, opt, positional, usage, Game};
use std::path::{Path, PathBuf};

pub use exec::{Outcome, Step};
pub use plan::{Action, Options, Planned, CHECKS};
pub use report::{CheckResult, Status};

const USAGE: &str = "--game FILE.json [--only a,b] [--skip a,b] [--with-tests] [--root DIR] [--out DIR] [--lift-old DIR --lift-new DIR] [--max-findings N=5] [--timeout S=600]\n  checks: hooks-audit, modlint, importwatch, lifter-diff, evscript, symbols, tests (with --with-tests)";

const VALUED: &[&str] = &["--game", "--only", "--skip", "--root", "--out", "--lift-old", "--lift-new", "--max-findings", "--timeout"];

fn list(args: &[String], name: &str) -> Result<Vec<String>, String> {
    let Some(v) = opt(args, name) else {
        if flag(args, name) {
            return Err(format!("{name} needs a value"));
        }
        return Ok(Vec::new());
    };
    let names: Vec<String> = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    if let Some(bad) = names.iter().find(|n| !CHECKS.contains(&n.as_str())) {
        return Err(format!("{name}: unknown check '{bad}' (one of {})", CHECKS.join(", ")));
    }
    if names.is_empty() {
        return Err(format!("{name} needs a value"));
    }
    Ok(names)
}

/// Base folder for the adapter's relative paths: `--root`, else `doctor.root` (relative to the
/// adapter file), else the adapter's `root`, else the current folder.
fn find_root(args: &[String], game: &Game, adapter: &Path) -> PathBuf {
    if let Some(r) = opt(args, "--root") {
        return PathBuf::from(r);
    }
    if let Some(r) = game.get("doctor.root") {
        let dir = adapter.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let p = dir.join(r);
        return std::fs::canonicalize(&p).map(exec::plain).unwrap_or(p);
    }
    game.root.clone().unwrap_or_else(|| PathBuf::from("."))
}

pub fn run(args: &[String]) -> i32 {
    if flag(args, "--help") {
        return usage("doctor", USAGE);
    }
    let known = |a: &String| !a.starts_with("--") || a == "--with-tests" || VALUED.contains(&a.as_str());
    if let Some(bad) = args.iter().find(|a| !known(a)) {
        return usage("doctor", &format!("unknown option {bad}\n{USAGE}"));
    }
    if let Some(bad) = positional(args, VALUED).first() {
        return usage("doctor", &format!("unexpected argument {bad}\n{USAGE}"));
    }
    let Some(adapter) = opt(args, "--game").map(PathBuf::from) else { return usage("doctor", USAGE) };
    let game = match Game::load(args) {
        Ok(g) => g,
        Err(e) => return usage("doctor", &e),
    };
    if !game.raw["doctor"]["checks"].is_object() {
        return usage("doctor", &format!("{}: no doctor.checks section (see games/doctor.example.json)", adapter.display()));
    }
    let (only, skip) = match (list(args, "--only"), list(args, "--skip")) {
        (Ok(o), Ok(s)) => (o, s),
        (Err(e), _) | (_, Err(e)) => return usage("doctor", &e),
    };
    let timeout = opt(args, "--timeout").and_then(|s| s.parse().ok()).unwrap_or(600);
    let max = opt(args, "--max-findings").and_then(|s| s.parse().ok()).unwrap_or(5);
    let out = opt(args, "--out").map(PathBuf::from);
    if let Some(o) = &out {
        if let Err(e) = std::fs::create_dir_all(o) {
            return usage("doctor", &format!("{}: {e}", o.display()));
        }
    }
    let scratch = std::env::temp_dir().join(format!("gtx-doctor-{}", std::process::id()));
    if let Err(e) = std::fs::create_dir_all(&scratch) {
        return usage("doctor", &format!("{}: {e}", scratch.display()));
    }
    let gtx = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return usage("doctor", &format!("cannot find own executable: {e}")),
    };
    let root = find_root(args, &game, &adapter);
    let options = Options {
        only,
        skip,
        with_tests: flag(args, "--with-tests"),
        lift_old: opt(args, "--lift-old"),
        lift_new: opt(args, "--lift-new"),
        adapter: adapter.clone(),
        scratch: scratch.clone(),
    };
    let planned = plan::plan(&game, &root, &options);
    let mut runner = |s: &Step| exec::run_step(&gtx, s, &scratch, timeout);
    let results = report::execute(planned, &mut runner, out.as_deref(), max);
    let _ = std::fs::remove_dir_all(&scratch);

    let code = report::exit_code(&results);
    let v = report::to_json(&game.name, &root, &results, code);
    let text = serde_json::to_string_pretty(&v).unwrap_or_default();
    let md = v["markdown"].as_str().unwrap_or("");
    println!("{text}");
    eprintln!("{md}");
    if let Some(o) = &out {
        for (name, body) in [("doctor.json", text.as_str()), ("doctor.md", md)] {
            if let Err(e) = std::fs::write(o.join(name), body) {
                return usage("doctor", &format!("{name}: {e}"));
            }
        }
    }
    code
}
