//! gtx oracle-fuzz: a seeded runner around the C2 harness (`ffxii_c2_test`), which runs a lifted
//! function and the retail machine code on the same random inputs and compares registers and memory.
//! This tool picks functions, runs N trials with seed S, keeps every failing (function, seed, trial)
//! in a JSON corpus, replays stored ones, and exits 1 on any failure the known-differences file
//! does not explain. The harness itself is unchanged; see README.md.
pub mod corpus;
pub mod exec;
pub mod known;
pub mod parse;
pub mod select;

use gtx_core::{flag, opt, positional, usage, Game, Report};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HARD_BUDGET_SECS: u64 = 600;

const USAGE: &str = "run|replay|corpus ...\n\
  run    [--game F.json] [--harness EXE] [--exe FFXII_TZA.exe] (--vas 3D8E50,2FEF30 | --kind entry | --all) [--catalog TSV]\n\
         [--sample N] [--trials 200] [--seed 1] [--seed-count 1] [--chunk 20] [--budget-secs 600]\n\
         [--corpus DIR] [--max-store 5] [--known FILE] [--exact-sse-flags] [--extra \"--abi --int-return\"]\n\
  replay [same harness options] (--corpus DIR [--id ID | --va VA] | --va VA --seed S --trial K) [--no-update]\n\
  corpus --corpus DIR                    list stored failures";

pub struct Opts {
    harness: String,
    exe: String,
    trials: u64,
    seed: u64,
    seed_count: u64,
    chunk: usize,
    budget: Duration,
    corpus: Option<PathBuf>,
    rules: Vec<known::Rule>,
    extra: Vec<String>,
    exact: bool,
    max_store: usize,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn num(args: &[String], name: &str, default: u64) -> Result<u64, String> {
    match opt(args, name) {
        None => Ok(default),
        Some(s) => s.parse().map_err(|_| format!("{name}: not a number: {s}")),
    }
}

fn game_path(game: &Game, key: &str) -> Option<String> {
    let v = game.get(key)?;
    let p = Path::new(v);
    if p.is_absolute() {
        return Some(v.to_string());
    }
    Some(game.root.as_ref().map(|r| r.join(p).to_string_lossy().into_owned()).unwrap_or_else(|| v.to_string()))
}

fn build_opts(args: &[String], game: &Game) -> Result<Opts, String> {
    let harness = opt(args, "--harness").or_else(|| game_path(game, "oracle.harness")).ok_or("no --harness (or oracle.harness in the game adapter)")?;
    let exe = opt(args, "--exe").or_else(|| game_path(game, "oracle.exe")).ok_or("no --exe (or oracle.exe in the game adapter)")?;
    let rules = match opt(args, "--known") {
        Some(p) => known::parse(&std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?)?,
        None => known::parse(known::BUILTIN)?,
    };
    let budget = num(args, "--budget-secs", HARD_BUDGET_SECS)?.min(HARD_BUDGET_SECS);
    Ok(Opts {
        harness,
        exe,
        trials: num(args, "--trials", 200)?,
        seed: num(args, "--seed", 1)?,
        seed_count: num(args, "--seed-count", 1)?.max(1),
        chunk: num(args, "--chunk", 20)?.max(1) as usize,
        budget: Duration::from_secs(budget),
        corpus: opt(args, "--corpus").map(PathBuf::from),
        rules,
        extra: opt(args, "--extra").map(|s| s.split_whitespace().map(String::from).collect()).unwrap_or_default(),
        exact: flag(args, "--exact-sse-flags"),
        max_store: num(args, "--max-store", 5)? as usize,
    })
}

fn harness_args(o: &Opts, trials: u64, seed: u64, only: Option<u64>, vas: &[u64]) -> Vec<String> {
    let mut a = vec!["--exe".to_string(), o.exe.clone(), "--trials".into(), trials.to_string(), "--seed".into(), seed.to_string()];
    if let Some(k) = only {
        a.push("--trial".into());
        a.push(k.to_string());
    }
    if o.exact {
        a.push("--exact-sse-flags".into());
    }
    a.extend(o.extra.iter().cloned());
    a.extend(vas.iter().map(|v| format!("{v:X}")));
    a
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Ran(parse::Counts),
    NotLifted,
    /// No summary line for this function.
    Missing,
}

/// What the harness said about each requested function.
pub fn classify(vas: &[u64], p: &parse::Parsed) -> Vec<(u64, Status)> {
    vas.iter()
        .map(|&va| {
            let s = if let Some(c) = p.counts.iter().find(|c| c.va == va) {
                Status::Ran(c.clone())
            } else if p.not_lifted.contains(&va) {
                Status::NotLifted
            } else {
                Status::Missing
            };
            (va, s)
        })
        .collect()
}

#[derive(Default)]
struct Agg {
    status: &'static str,
    compared: u64,
    mismatches: u64,
    skipped_fault: u64,
    skipped_teb: u64,
    flag_diffs: u64,
}

fn rank(s: &str) -> u8 {
    match s {
        "mismatch" => 6,
        "crash" => 5,
        "not-run" => 4,
        "uncompared" => 3,
        "pass" => 2,
        "not-lifted" => 1,
        _ => 0,
    }
}

fn bump(m: &mut BTreeMap<u64, Agg>, va: u64, status: &'static str, c: Option<&parse::Counts>) {
    let a = m.entry(va).or_default();
    if rank(status) > rank(a.status) {
        a.status = status;
    }
    if let Some(c) = c {
        a.compared += c.compared;
        a.mismatches += c.mismatches;
        a.skipped_fault += c.skipped_fault;
        a.skipped_teb += c.skipped_teb;
        a.flag_diffs += c.flag_diffs;
    }
}

pub fn execute_run(o: &Opts, vas: &[u64]) -> Result<Report, String> {
    let deadline = Instant::now() + o.budget;
    let mut per: BTreeMap<u64, Agg> = BTreeMap::new();
    let mut rep = Report::new("oracle-fuzz");
    let (mut new_fail, mut known_fail, mut stored_new, mut budget_hit) = (0u64, 0u64, 0u64, false);
    let mut crashes: Vec<u64> = Vec::new();
    let mut stored_per: BTreeMap<u64, usize> = BTreeMap::new();
    let mut harness_runs = 0u64;

    'seeds: for si in 0..o.seed_count {
        let seed = o.seed + si;
        let mut queue: std::collections::VecDeque<Vec<u64>> = vas.chunks(o.chunk).map(|c| c.to_vec()).collect();
        while let Some(chunk) = queue.pop_front() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                budget_hit = true;
                for &va in chunk.iter().chain(queue.iter().flatten()) {
                    bump(&mut per, va, "not-run", None);
                }
                break 'seeds;
            }
            let out = exec::run_harness(&o.harness, &harness_args(o, o.trials, seed, None, &chunk), left)?;
            harness_runs += 1;
            let p = parse::parse(&out.stdout);
            for m in &p.mismatches {
                let rule = known::find(&o.rules, m.va, &m.why);
                if rule.is_some() {
                    known_fail += 1;
                } else {
                    new_fail += 1;
                    rep.finding(
                        "new-mismatch",
                        format!("{:X} seed {} trial {}: {}", m.va, m.seed, m.trial, m.why),
                        json!({"va": format!("{:X}", m.va), "seed": m.seed, "trial": m.trial, "input_rcx": m.input_rcx,
                               "replay": format!("gtx oracle-fuzz replay --va {:X} --seed {} --trial {}", m.va, m.seed, m.trial)}),
                    );
                }
                let kept = stored_per.entry(m.va).or_insert(0);
                *kept += 1;
                if let (Some(dir), true) = (&o.corpus, *kept <= o.max_store) {
                    let e = corpus::Entry {
                        va: m.va, seed: m.seed, trial: m.trial, why: m.why.clone(), input_rcx: m.input_rcx.clone(),
                        known: rule.is_some(), harness: o.harness.clone(), found_at: now(), last_replay: String::new(),
                    };
                    if corpus::store(dir, &e)? {
                        stored_new += 1;
                    }
                }
            }
            let mut missing = Vec::new();
            for (va, st) in classify(&chunk, &p) {
                match st {
                    Status::Ran(c) => {
                        let s = if c.mismatches > 0 { "mismatch" } else if c.compared == 0 { "uncompared" } else { "pass" };
                        bump(&mut per, va, s, Some(&c));
                    }
                    Status::NotLifted => bump(&mut per, va, "not-lifted", None),
                    Status::Missing => missing.push(va),
                }
            }
            if missing.is_empty() {
                continue;
            }
            if out.timed_out {
                budget_hit = true;
                for va in missing.into_iter().chain(queue.iter().flatten().copied()) {
                    bump(&mut per, va, "not-run", None);
                }
                break 'seeds;
            }
            if missing.len() > 1 || chunk.len() > 1 {
                // The process died on one of them: rerun each alone to find which.
                for va in missing.into_iter().rev() {
                    queue.push_front(vec![va]);
                }
            } else {
                let va = missing[0];
                bump(&mut per, va, "crash", None);
                crashes.push(va);
                match known::find(&o.rules, va, "crash") {
                    Some(_) => known_fail += 1,
                    None => {
                        new_fail += 1;
                        rep.finding("crash", format!("{va:X}: harness exited {:?} without a result", out.code), json!({"va": format!("{va:X}")}));
                    }
                }
            }
        }
    }

    let count = |s: &str| per.values().filter(|a| a.status == s).count();
    let functions: Vec<Value> = per
        .iter()
        .map(|(va, a)| {
            json!({"va": format!("{va:X}"), "status": a.status, "compared": a.compared, "mismatches": a.mismatches,
                   "skipped_fault": a.skipped_fault, "skipped_teb": a.skipped_teb, "flag_diffs": a.flag_diffs})
        })
        .collect();
    rep.summary = json!({
        "functions": per.len(), "pass": count("pass"), "mismatch": count("mismatch"), "uncompared": count("uncompared"),
        "not_lifted": count("not-lifted"), "crash": count("crash"), "not_run": count("not-run"),
        "compared_trials": per.values().map(|a| a.compared).sum::<u64>(),
        "mismatching_trials": per.values().map(|a| a.mismatches).sum::<u64>(),
        "new_failures": new_fail, "known_failures": known_fail, "stored_in_corpus": stored_new,
        "seed": o.seed, "seed_count": o.seed_count, "trials": o.trials, "harness_runs": harness_runs,
        "budget_exhausted": budget_hit, "per_function": functions,
    });
    Ok(rep)
}

/// Replay verdict from harness output for one stored trial.
pub fn replay_verdict(e: &corpus::Entry, p: &parse::Parsed) -> &'static str {
    if p.mismatches.iter().any(|m| m.va == e.va && m.seed == e.seed && m.trial == e.trial) {
        return "still-fails";
    }
    match p.counts.iter().find(|c| c.va == e.va) {
        Some(c) if c.compared > 0 && c.mismatches == 0 => "fixed",
        _ => "not-run",
    }
}

fn replay_one(o: &Opts, va: u64, seed: u64, trial: u64) -> Result<(parse::Parsed, bool), String> {
    let out = exec::run_harness(&o.harness, &harness_args(o, trial + 1, seed, Some(trial), &[va]), o.budget)?;
    Ok((parse::parse(&out.stdout), out.timed_out))
}

fn cmd_run(args: &[String]) -> Result<i32, String> {
    let game = Game::load(args)?;
    let o = build_opts(args, &game)?;
    let mut vas = Vec::new();
    if let Some(s) = opt(args, "--vas") {
        vas = select::parse_vas(&s)?;
    }
    let kinds: Vec<String> = match (opt(args, "--kind"), flag(args, "--all")) {
        (Some(k), _) => k.split(',').map(String::from).collect(),
        (None, true) => vec!["entry".into()],
        _ => vec![],
    };
    if !kinds.is_empty() {
        let cat = opt(args, "--catalog").or_else(|| game_path(&game, "hookpoints")).ok_or("no --catalog (or hookpoints in the game adapter)")?;
        let t = std::fs::read_to_string(&cat).map_err(|e| format!("{cat}: {e}"))?;
        vas.extend(select::catalog(&t, &kinds));
    }
    vas.sort_unstable();
    vas.dedup();
    if let Some(n) = opt(args, "--sample") {
        vas = select::sample(&vas, n.parse().map_err(|_| "--sample: not a number")?, o.seed);
    }
    if vas.is_empty() {
        return Err("no functions chosen: give --vas, --kind or --all".into());
    }
    eprintln!("oracle-fuzz: {} functions, {} trials, seed {}..+{}, chunk {}", vas.len(), o.trials, o.seed, o.seed_count, o.chunk);
    Ok(execute_run(&o, &vas)?.finish())
}

fn cmd_replay(args: &[String]) -> Result<i32, String> {
    let game = Game::load(args)?;
    let o = build_opts(args, &game)?;
    let mut rep = Report::new("oracle-fuzz");
    let mut results = Vec::new();
    let mut entries: Vec<corpus::Entry> = Vec::new();
    if let (Some(va), Some(seed), Some(trial)) = (opt(args, "--va"), opt(args, "--seed"), opt(args, "--trial")) {
        let va = *select::parse_vas(&va)?.first().ok_or("--va: empty")?;
        entries.push(corpus::Entry {
            va, seed: seed.parse().map_err(|_| "--seed")?, trial: trial.parse().map_err(|_| "--trial")?,
            why: String::new(), input_rcx: String::new(), known: false, harness: o.harness.clone(), found_at: 0, last_replay: String::new(),
        });
    } else {
        let dir = o.corpus.clone().ok_or("replay needs --corpus DIR or --va/--seed/--trial")?;
        entries = corpus::load(&dir)?;
        if let Some(id) = opt(args, "--id") {
            entries.retain(|e| e.id() == id);
        }
        if let Some(v) = opt(args, "--va") {
            let want = select::parse_vas(&v)?;
            entries.retain(|e| want.contains(&e.va));
        }
        if entries.is_empty() {
            return Err("no stored failures match".into());
        }
    }
    for mut e in entries {
        let (p, timed_out) = replay_one(&o, e.va, e.seed, e.trial)?;
        let verdict = if timed_out { "not-run" } else { replay_verdict(&e, &p) };
        let known = known::find(&o.rules, e.va, &e.why).is_some();
        if verdict == "still-fails" && !known {
            rep.finding("still-fails", format!("{} still differs", e.id()), json!({"id": e.id()}));
        }
        if let (Some(dir), false) = (&o.corpus, flag(args, "--no-update")) {
            if !e.why.is_empty() && dir.join(format!("{}.json", e.id())).exists() {
                e.last_replay = verdict.to_string();
                corpus::update(dir, &e)?;
            }
        }
        results.push(json!({"id": e.id(), "verdict": verdict, "known": known}));
    }
    let n = |v: &str| results.iter().filter(|r| r["verdict"] == v).count();
    rep.summary = json!({"replayed": results.len(), "still_fails": n("still-fails"), "fixed": n("fixed"), "not_run": n("not-run"), "results": results});
    Ok(rep.finish())
}

fn cmd_corpus(args: &[String]) -> Result<i32, String> {
    let dir = opt(args, "--corpus").ok_or("corpus needs --corpus DIR")?;
    let all = corpus::load(Path::new(&dir))?;
    let mut rep = Report::new("oracle-fuzz");
    let rows: Vec<Value> = all.iter().map(|e| e.to_json()).collect();
    for e in all.iter().filter(|e| !e.known) {
        rep.finding("unexplained", format!("{} {}", e.id(), e.why), json!({"id": e.id()}));
    }
    rep.summary = json!({"entries": all.len(), "known": all.iter().filter(|e| e.known).count(), "failures": rows});
    Ok(rep.finish())
}

pub fn run(args: &[String]) -> i32 {
    let pos = positional(args, &[
        "--game", "--harness", "--exe", "--vas", "--kind", "--catalog", "--sample", "--trials", "--seed", "--seed-count",
        "--chunk", "--max-store", "--budget-secs", "--corpus", "--known", "--extra", "--id", "--va", "--trial",
    ]);
    let r = match pos.first().map(|s| s.as_str()) {
        Some("run") => cmd_run(args),
        Some("replay") => cmd_replay(args),
        Some("corpus") => cmd_corpus(args),
        _ => return usage("oracle-fuzz", USAGE),
    };
    match r {
        Ok(c) => c,
        Err(e) => {
            eprintln!("oracle-fuzz: {e}");
            gtx_core::USAGE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_and_verdicts() {
        let p = parse::parse("3D8E50: 5 compared, 0 mismatches, 0 skipped (native fault or timeout), 0 skipped (TEB access), 0 with other arithmetic flags at return\nDEAD00: not a lifted entry\n");
        let c = classify(&[0x3D8E50, 0xDEAD00, 0x1], &p);
        assert!(matches!(c[0].1, Status::Ran(_)));
        assert_eq!(c[1].1, Status::NotLifted);
        assert_eq!(c[2].1, Status::Missing);
        let e = corpus::Entry { va: 0x3D8E50, seed: 1, trial: 3, why: "x".into(), input_rcx: String::new(), known: false, harness: String::new(), found_at: 0, last_replay: String::new() };
        assert_eq!(replay_verdict(&e, &p), "fixed");
        let q = parse::parse("MISMATCH 3D8E50 trial 3 (--seed 1 --trial 3): rax lifted 1 native 2; input rcx 5\n3D8E50: 1 compared, 1 mismatches, 0 skipped (native fault or timeout), 0 skipped (TEB access), 0 with other arithmetic flags at return\nFAILED\n");
        assert_eq!(replay_verdict(&e, &q), "still-fails");
        let none = parse::parse("3D8E50: 0 compared, 0 mismatches, 1 skipped (native fault or timeout), 0 skipped (TEB access), 0 with other arithmetic flags at return\nFAILED\n");
        assert_eq!(replay_verdict(&e, &none), "not-run");
    }

    /// A fake harness (a .cmd that prints canned output) drives the whole run/known/corpus path.
    #[cfg(windows)]
    #[test]
    fn run_with_fake_harness_stores_and_judges() {
        let dir = std::env::temp_dir().join(format!("gtx-of-fake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let h = dir.join("fake.cmd");
        let body = "@echo off\r\n\
            echo 3D8E50: 5 compared, 0 mismatches, 0 skipped (native fault or timeout), 0 skipped (TEB access), 0 with other arithmetic flags at return\r\n\
            echo 2FEF30: 5 compared, 1 mismatches, 0 skipped (native fault or timeout), 0 skipped (TEB access), 0 with other arithmetic flags at return\r\n\
            echo MISMATCH 2FEF30 trial 2 (--seed 4 --trial 2): rax lifted 1 native 2; input rcx 31\r\n\
            echo FAILED\r\nexit /b 1\r\n";
        std::fs::write(&h, body).unwrap();
        let mut o = Opts {
            harness: h.to_string_lossy().into_owned(), exe: "x.exe".into(), trials: 5, seed: 4, seed_count: 1, chunk: 20,
            budget: Duration::from_secs(60), corpus: Some(dir.join("corpus")), rules: vec![], extra: vec![], exact: false, max_store: 5,
        };
        // unexplained mismatch: finding, stored, not known
        let r = execute_run(&o, &[0x3D8E50, 0x2FEF30]).unwrap();
        assert_eq!(r.findings.len(), 1);
        assert_eq!(r.summary["new_failures"], 1);
        assert_eq!(r.summary["pass"], 1);
        assert_eq!(r.summary["mismatch"], 1);
        let stored = corpus::load(&dir.join("corpus")).unwrap();
        assert_eq!(stored.len(), 1);
        assert!(!stored[0].known);
        // same run with a known-differences rule: no findings, entry already stored (not new)
        o.rules = known::parse("2FEF30 | rax # test\n").unwrap();
        let r = execute_run(&o, &[0x3D8E50, 0x2FEF30]).unwrap();
        assert!(r.findings.is_empty());
        assert_eq!(r.summary["known_failures"], 1);
        assert_eq!(r.summary["stored_in_corpus"], 0);
        // a function the fake never mentions is a crash once rerun alone
        let r = execute_run(&o, &[0x3D8E50, 0x1234]).unwrap();
        assert_eq!(r.summary["crash"], 1);
        assert_eq!(r.findings[0]["kind"], "crash");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
