//! `gtx parity`: retail-vs-recomp (and recomp-vs-recomp) parity oracle.
//!
//!   gtx parity regions        [--game A.json]
//!   gtx parity capture        --port P --out DIR --game A.json (--ticks 10,20 | --from F --to T --every N) [options]
//!   gtx parity compare        A/capture.json B/capture.json [--out report.json] [options]
//!   gtx parity run            --game A.json --out DIR --a-env K=V... --b-env K=V... (two recomp runs, then compare)
//!   gtx parity import-retail  PEEKLOG --game A.json --base-tick N --out capture.json
//!   gtx parity retail-script  --game A.json [--t0 S --period S --count N]
//!
//! Retail is never started by this tool. `import-retail` reads the log of a retail run somebody else
//! made (`tools/retail/run_retail.sh`, only when the owner allows retail runs).
pub mod capture;
pub mod compare;
pub mod devport;
pub mod regions;

use capture::Capture;
use gtx_core::{flag, opt, usage, Game, FINDINGS, PASS, USAGE};
use regions::Region;
use serde_json::json;
use std::path::{Path, PathBuf};

const HELP: &str = "regions | capture | compare | run | import-retail | retail-script (see crates/parity/README.md)";

fn die(m: String) -> i32 {
    eprintln!("gtx parity: {m}");
    USAGE
}

fn load_regions(args: &[String]) -> Result<(Game, Vec<Region>), String> {
    let game = Game::load(args)?;
    let mut r = regions::from_adapter(&game.raw, game.root.as_deref())?;
    if let Some(only) = opt(args, "--only") {
        let names: Vec<&str> = only.split(',').collect();
        r.retain(|x| names.contains(&x.name.as_str()));
    }
    if r.is_empty() {
        return Err("no regions: give --game with a `parity` section (header and/or regions), and check --only".into());
    }
    Ok((game, r))
}

fn tick_list(args: &[String]) -> Result<Vec<u64>, String> {
    if let Some(t) = opt(args, "--ticks") {
        let mut v: Vec<u64> = t.split(',').map(|x| x.trim().parse::<u64>().map_err(|_| format!("bad tick {x:?}"))).collect::<Result<_, _>>()?;
        v.sort();
        v.dedup();
        return Ok(v);
    }
    let n = |k: &str, d: u64| opt(args, k).map(|s| s.parse::<u64>().map_err(|_| format!("bad {k}"))).unwrap_or(Ok(d));
    let (from, to, every) = (n("--from", 0)?, n("--to", 0)?, n("--every", 1)?);
    if to == 0 || every == 0 || to < from {
        return Err("give --ticks A,B,C or --from F --to T --every N (relative ticks, from the moment the field is ready)".into());
    }
    Ok((from..=to).step_by(every as usize).collect())
}

fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim();
    s.strip_prefix("0x").map(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| s.parse().ok())
}

fn cap_opts(args: &[String], regions: Vec<Region>, out: PathBuf, side: String, label: String, fps: Option<u32>) -> Result<devport::CaptureOpts, String> {
    let input = match opt(args, "--input") {
        Some(p) => devport::parse_input(&std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?)?,
        None => vec![],
    };
    let num = |k: &str, d: u64| opt(args, k).and_then(|s| s.parse().ok()).unwrap_or(d);
    Ok(devport::CaptureOpts {
        port: opt(args, "--port").and_then(|s| s.parse().ok()).unwrap_or(7791),
        regions,
        ticks: tick_list(args)?,
        frame_every: num("--frame-every", 0) as usize,
        wait_flags: opt(args, "--wait-flags").and_then(|s| parse_hex(&s)).unwrap_or(0x41),
        ready_log: opt(args, "--ready-log").map(PathBuf::from),
        ready_timeout: num("--ready-timeout", 240),
        settle_frames: num("--settle", 30),
        input,
        out,
        side,
        label,
        fps,
    })
}

fn compare_opts(args: &[String]) -> compare::Opts {
    let mut o = compare::Opts::default();
    o.images = !flag(args, "--no-images");
    o.missing_is_divergence = flag(args, "--missing-fails");
    if let Some(v) = opt(args, "--image-mean").and_then(|s| s.parse().ok()) {
        o.image_mean = v;
    }
    if let Some(v) = opt(args, "--image-changed").and_then(|s| s.parse().ok()) {
        o.image_changed = v;
    }
    if let Some(only) = opt(args, "--only") {
        o.only = only.split(',').map(String::from).collect();
    }
    o
}

fn dir_of(p: &str) -> PathBuf {
    Path::new(p).parent().map(|d| d.to_path_buf()).unwrap_or_else(|| ".".into())
}

/// Compares two capture files, prints the report, writes it to `out` when given.
fn do_compare(a: &str, b: &str, out: Option<String>, args: &[String], extra: serde_json::Value) -> i32 {
    let (ca, cb) = match (Capture::load(a), Capture::load(b)) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(e), _) | (_, Err(e)) => return die(e),
    };
    let o = compare::compare(&ca, &cb, &dir_of(a), &dir_of(b), &compare_opts(args));
    let mut j = o.json.clone();
    if !flag(args, "--all-ticks") {
        if let Some(t) = j["ticks"].as_array_mut() {
            t.retain(|x| x["status"] != "same");
        }
    }
    let report = json!({"tool": "parity", "ok": !o.diverged, "captures": {"a": a, "b": b}, "options": extra, "summary": {
        "ticks_compared": j["ticks_compared"], "ticks_diverged": j["ticks_diverged"], "ticks_unmatched": j["ticks_unmatched"],
        "first_divergence": j["first_divergence"]}, "per_region": j["per_region"], "a": j["a"], "b": j["b"], "ticks": j["ticks"]});
    let text = serde_json::to_string_pretty(&report).unwrap();
    if let Some(p) = out {
        if let Err(e) = std::fs::write(&p, &text) {
            return die(format!("{p}: {e}"));
        }
    }
    println!("{text}");
    if o.diverged { FINDINGS } else { PASS }
}

pub fn run(args: &[String]) -> i32 {
    let rest = if args.is_empty() { args } else { &args[1..] };
    match args.first().map(|s| s.as_str()) {
        Some("regions") => match load_regions(rest) {
            Ok((_, r)) => {
                println!("{}", serde_json::to_string_pretty(&json!({"tool": "parity", "ok": true, "regions": r.iter().map(|x| x.to_json()).collect::<Vec<_>>()})).unwrap());
                PASS
            }
            Err(e) => die(e),
        },
        Some("capture") => {
            let (_, regs) = match load_regions(rest) {
                Ok(x) => x,
                Err(e) => return die(e),
            };
            let Some(out) = opt(rest, "--out") else { return die("--out DIR is required".into()) };
            let side = opt(rest, "--side").unwrap_or_else(|| "recomp".into());
            let label = opt(rest, "--label").unwrap_or_else(|| side.clone());
            let fps = opt(rest, "--fps").and_then(|s| s.parse().ok());
            let co = match cap_opts(rest, regs, out.clone().into(), side, label, fps) {
                Ok(c) => c,
                Err(e) => return die(e),
            };
            match devport::capture(&co) {
                Ok(c) => {
                    let p = Path::new(&out).join("capture.json");
                    if let Err(e) = c.save(&p) {
                        return die(e);
                    }
                    println!("{}", json!({"tool": "parity", "ok": true, "capture": p.display().to_string(), "snapshots": c.snaps.len()}));
                    PASS
                }
                Err(e) => die(e),
            }
        }
        Some("compare") => {
            let pos = gtx_core::positional(rest, &["--out", "--only", "--image-mean", "--image-changed"]);
            if pos.len() < 2 {
                return die("compare A.json B.json".into());
            }
            do_compare(&pos[0], &pos[1], opt(rest, "--out"), rest, json!({}))
        }
        Some("run") => run_pair(rest),
        Some("import-retail") => {
            let pos = gtx_core::positional(rest, &["--game", "--out", "--base-tick", "--only", "--label", "--tick-va"]);
            let Some(log) = pos.first() else { return die("import-retail PEEKLOG --game A.json --base-tick N --out FILE".into()) };
            let (_, regs) = match load_regions(rest) {
                Ok(x) => x,
                Err(e) => return die(e),
            };
            let text = match std::fs::read(log) {
                Ok(b) => String::from_utf8_lossy(&b).into_owned(),
                Err(e) => return die(format!("{log}: {e}")),
            };
            let tick_va = opt(rest, "--tick-va").and_then(|s| parse_hex(&s)).map(|x| x as u64).unwrap_or(devport::TICK_VA);
            let base: u64 = opt(rest, "--base-tick").and_then(|s| s.parse().ok()).unwrap_or(0);
            let mut im = capture::import_peeks(&text, tick_va, &regs, "retail", &opt(rest, "--label").unwrap_or_else(|| "retail".into()));
            for s in &mut im.capture.snaps {
                s.abs = Some(s.tick);
                s.tick = s.tick.saturating_sub(base);
            }
            let Some(out) = opt(rest, "--out") else { return die("--out FILE is required".into()) };
            if let Err(e) = im.capture.save(Path::new(&out)) {
                return die(e);
            }
            println!("{}", json!({"tool": "parity", "ok": true, "capture": out, "snapshots": im.capture.snaps.len(), "torn": im.torn, "incomplete": im.incomplete}));
            PASS
        }
        Some("retail-script") => {
            let (_, regs) = match load_regions(rest) {
                Ok(x) => x,
                Err(e) => return die(e),
            };
            let f = |k: &str, d: f64| opt(rest, k).and_then(|s| s.parse().ok()).unwrap_or(d);
            print!("{}", capture::peek_script(&regs, devport::TICK_VA, f("--t0", 20.0), f("--period", 1.0), f("--count", 60.0) as usize));
            PASS
        }
        _ => usage("parity", HELP),
    }
}

/// Two recomp runs one after the other (same save, same input), each captured at the same relative
/// ticks, then compared. `--a-env`/`--b-env K=V` (repeatable), `--a-exe`/`--b-exe`, `--a-label`/`--b-label`.
fn run_pair(args: &[String]) -> i32 {
    let (game, regs) = match load_regions(args) {
        Ok(x) => x,
        Err(e) => return die(e),
    };
    let Some(out) = opt(args, "--out") else { return die("--out DIR is required".into()) };
    let pick = |k: &str| opt(args, &format!("--{k}")).or_else(|| game.get(&format!("parity.{k}")).map(String::from)).or_else(|| game.get(&format!("scenario.{k}")).map(String::from));
    let (Some(game_dir), Some(data), Some(tool)) = (pick("game_dir"), pick("data"), pick("dev_tool")) else {
        return die("need game_dir, data and dev_tool (flags --game_dir/--data/--dev_tool or adapter parity./scenario. fields)".into());
    };
    let port: u16 = opt(args, "--port").and_then(|s| s.parse().ok()).unwrap_or(7791);
    let secs: u64 = opt(args, "--secs").and_then(|s| s.parse().ok()).unwrap_or(420);
    let envs = |side: &str| -> Vec<(String, String)> {
        let key = format!("--{side}-env");
        let mut v: Vec<(String, String)> = vec![];
        for (i, a) in args.iter().enumerate() {
            if *a == key {
                if let Some((k, val)) = args.get(i + 1).and_then(|s| s.split_once('=')) {
                    v.push((k.into(), val.into()));
                }
            }
        }
        v
    };
    let mut files = vec![];
    for side in ["a", "b"] {
        let Some(exe) = opt(args, &format!("--{side}-exe")).or_else(|| pick("exe")) else { return die("no exe: --a-exe/--b-exe or adapter".into()) };
        let label = opt(args, &format!("--{side}-label")).unwrap_or_else(|| side.to_string());
        let mut env = envs(side);
        if flag(args, "--quick") {
            env.push(("FFXII_QUICK".into(), "1".into()));
        }
        if let Some(m) = opt(args, "--map") {
            env.push(("FFXII_QUICK_MAP".into(), m));
        }
        let fps = env.iter().find(|(k, _)| k == "FFXII_FPS").and_then(|(_, v)| v.parse().ok());
        let dir = Path::new(&out).join(side);
        let l = devport::Launch { tool: tool.clone(), exe, game_dir: game_dir.clone(), data: data.clone(), port, secs: secs + 60, env, run_dir: dir.join("run") };
        eprintln!("parity: launching {label}");
        match devport::launch(&l) {
            Ok(n) => eprintln!("parity: {n}"),
            Err(e) => return die(e),
        }
        let r = cap_opts(args, regs.clone(), dir.clone(), "recomp".into(), label, fps).and_then(|mut co| {
            co.ready_log = Some(dir.join("run").join(format!("dev-{port}.log")));
            co.port = port;
            devport::capture(&co)
        });
        devport::stop(&l);
        match r {
            Ok(c) => {
                let p = dir.join("capture.json");
                if let Err(e) = c.save(&p) {
                    return die(e);
                }
                files.push(p.display().to_string());
            }
            Err(e) => return die(format!("{side}: {e}")),
        }
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    let report = Path::new(&out).join("report.json").display().to_string();
    do_compare(&files[0], &files[1], Some(report), args, json!({"mode": "recomp-vs-recomp"}))
}
