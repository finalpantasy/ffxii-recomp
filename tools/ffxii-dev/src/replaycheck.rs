// `ffxii-dev replay-check`: run one input recording on two builds (or one build
// twice) with --state-log and report the first tick where the state differs.
// Every run starts hidden (ghost_launch), muted and BelowNormal from its own
// copy of the data folder, so autosaves of one run do not reach the next.
// The effects generator (rngfx) is cosmetic and its draw count varies right
// after the sync point, so it is compared only with --strict.

use std::fs;
use std::io::{BufRead, BufReader, Lines};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};


/// First differing tick of two state logs: (tick lines compared, differences).
/// None when they are identical.
pub fn compare(a: &Path, b: &Path, strict: bool) -> Result<(u64, Option<String>), String> {
    let open = |p: &Path| -> Result<Lines<BufReader<fs::File>>, String> {
        Ok(BufReader::new(fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?).lines())
    };
    let (mut la, mut lb) = (open(a)?, open(b)?);
    let mut n = 0u64;
    loop {
        let x = la.next().transpose().map_err(|e| e.to_string())?;
        let y = lb.next().transpose().map_err(|e| e.to_string())?;
        match (x, y) {
            (None, None) => return Ok((n, None)),
            (Some(x), Some(y)) => {
                let keep = |s: &str| s.split(' ').filter(|p| strict || !p.starts_with("rngfx=")).collect::<Vec<_>>().join(" ");
                let (x, y) = (keep(&x), keep(&y));
                if x != y {
                    return Ok((n, Some(format!("first difference at tick {n}:\n{}", line_diff(&x, &y)))));
                }
            }
            (x, _) => {
                let which = if x.is_some() { "second" } else { "first" };
                return Ok((n, Some(format!("the {which} log ends at tick {n}, the other goes on"))));
            }
        }
        n += 1;
    }
}

/// The name=value pairs that differ, at most 20.
fn line_diff(a: &str, b: &str) -> String {
    let pairs = |s: &str| -> Vec<(String, String)> {
        s.split_whitespace()
            .map(|p| p.split_once('=').unwrap_or((p, "")))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let (pa, pb) = (pairs(a), pairs(b));
    let find = |v: &[(String, String)], k: &str| v.iter().find(|p| p.0 == k).map(|p| p.1.clone());
    let mut keys: Vec<&String> = pa.iter().map(|p| &p.0).collect();
    keys.extend(pb.iter().map(|p| &p.0).filter(|k| find(&pa, k).is_none()));
    let mut out = Vec::new();
    for k in keys {
        let (x, y) = (find(&pa, k), find(&pb, k));
        if x != y {
            let show = |v: Option<String>| v.unwrap_or_else(|| "(absent)".into());
            out.push(format!("  {k}: {} | {}", show(x), show(y)));
        }
    }
    let total = out.len();
    out.truncate(20);
    if total > 20 {
        out.push(format!("  ... {} more", total - 20));
    }
    out.join("\n")
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let t = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &t)?;
        } else {
            fs::copy(e.path(), &t)?;
        }
    }
    Ok(())
}

struct Opts {
    replay: PathBuf,
    exe_a: PathBuf,
    exe_b: PathBuf,
    data: PathBuf,
    game: PathBuf,
    out: PathBuf,
    secs: u64,
    map: Option<String>,
    env: Vec<(String, String)>,
    strict: bool,
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut m = std::collections::HashMap::new();
    let mut env = Vec::new();
    let mut strict = false;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--strict" {
            strict = true;
            i += 1;
            continue;
        }
        let k = args[i].strip_prefix("--").ok_or_else(|| format!("unknown argument {}", args[i]))?;
        let v = args.get(i + 1).ok_or_else(|| format!("--{k} needs a value"))?;
        if k == "env" {
            let (a, b) = v.split_once('=').ok_or("--env K=V")?;
            env.push((a.to_string(), b.to_string()));
        } else if ["replay", "exe-a", "exe-b", "data", "game", "out", "secs", "map"].contains(&k) {
            m.insert(k.to_string(), v.clone());
        } else {
            return Err(format!("unknown option --{k}"));
        }
        i += 2;
    }
    let path = |k: &str| -> Result<PathBuf, String> {
        let v = m.get(k).ok_or_else(|| format!("--{k} is required"))?;
        std::path::absolute(v).map_err(|e| e.to_string())
    };
    let exe_a = path("exe-a")?;
    Ok(Opts {
        replay: path("replay")?,
        exe_b: if m.contains_key("exe-b") { path("exe-b")? } else { exe_a.clone() },
        exe_a,
        data: path("data")?,
        game: path("game")?,
        out: path("out")?,
        secs: m.get("secs").map_or(Ok(600), |s| s.parse().map_err(|_| "bad --secs".to_string()))?.min(600),
        map: m.get("map").cloned(),
        env,
        strict,
    })
}

/// One replay run; returns the state log's path.
fn run_one(o: &Opts, exe: &Path, tag: &str) -> Result<PathBuf, String> {
    let dir = o.out.join(tag);
    let data = dir.join("data");
    if data.exists() {
        fs::remove_dir_all(&data).map_err(|e| e.to_string())?;
    }
    copy_dir(&o.data, &data).map_err(|e| format!("copy data: {e}"))?;
    let state = dir.join("state.log");
    let _ = fs::remove_file(&state);
    let log = fs::File::create(dir.join("run.log")).map_err(|e| e.to_string())?;
    let ghost = std::env::var("FFXII_DEV_GHOST").map(PathBuf::from).unwrap_or_else(|_| {
        Path::new(&std::env::var("USERPROFILE").unwrap_or_default()).join(".claude/skills/ghost-godot/ghost_launch.py")
    });
    if !ghost.is_file() {
        return Err(format!("{} not found; refusing to start a visible window", ghost.display()));
    }
    let pidfile = dir.join("ghost.pid");
    let _ = fs::remove_file(&pidfile);
    let mut cmd = Command::new("python");
    cmd.arg("-I").arg(&ghost).arg(exe).arg("--game-dir").arg(&o.game);
    cmd.arg("--replay").arg(&o.replay).arg("--state-log").arg(&state).arg("--quick");
    if let Some(m) = &o.map {
        cmd.arg("--map").arg(m);
    }
    cmd.current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log)
        .env("XDG_DATA_HOME", &data)
        .env("SDL_AUDIO_DRIVER", "dummy")
        .env("GHOST_PIDFILE", &pidfile)
        .env("GHOST_MEM_GB", "24");
    for (k, v) in &o.env {
        cmd.env(k, v);
    }
    cmd.env("FFXII_BACKGROUND", "1");
    let mut child = cmd.spawn().map_err(|e| format!("python: {e}"))?;
    let t0 = Instant::now();
    let mut lowered = false;
    loop {
        if !lowered {
            if let Some(pid) = fs::read_to_string(&pidfile).ok().and_then(|s| s.trim().parse().ok()) {
                crate::below_normal(pid);
                lowered = true;
            }
        }
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if t0.elapsed() > Duration::from_secs(o.secs) {
            // ghost_launch holds the game in a job object: killing it ends both.
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{tag}: no replay end after {} s; see {}", o.secs, dir.join("run.log").display()));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let ran = fs::read_to_string(dir.join("run.log")).unwrap_or_default();
    if !ran.contains("[replay] replay done") && !ran.contains("[replay] tick limit") {
        return Err(format!("{tag}: the game exited before the replay ended; see {}", dir.join("run.log").display()));
    }
    Ok(state)
}

pub fn run(args: &[String]) -> Result<String, String> {
    let o = parse(args)?;
    let a = run_one(&o, &o.exe_a, "a")?;
    let b = run_one(&o, &o.exe_b, "b")?;
    report(&a, &b, o.strict)
}

pub fn report(a: &Path, b: &Path, strict: bool) -> Result<String, String> {
    match compare(a, b, strict)? {
        (n, None) => Ok(format!("identical: {n} ticks{}", if strict { "" } else { " (effects RNG not compared)" })),
        (_, Some(d)) => Err(d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_first_differing_tick_and_field() {
        let dir = std::env::temp_dir().join(format!("replaycheck-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a"), dir.join("b"));
        fs::write(&a, "t=0 a0.hp=5/5\nt=1 a0.hp=5/5\n").unwrap();
        fs::write(&b, "t=0 a0.hp=5/5\nt=1 a0.hp=4/5\n").unwrap();
        let (n, d) = compare(&a, &b, false).unwrap();
        assert_eq!(n, 1);
        assert!(d.unwrap().contains("a0.hp: 5/5 | 4/5"));
        fs::write(&b, "t=0 a0.hp=5/5\n").unwrap();
        assert!(compare(&a, &b, false).unwrap().1.unwrap().contains("ends at tick 1"));
        assert!(compare(&a, &a, false).unwrap().1.is_none());
        fs::write(&b, "t=0 a0.hp=5/5 rngfx=1\nt=1 a0.hp=5/5\n").unwrap();
        fs::write(&a, "t=0 a0.hp=5/5 rngfx=2\nt=1 a0.hp=5/5\n").unwrap();
        assert!(compare(&a, &b, false).unwrap().1.is_none());
        assert!(compare(&a, &b, true).unwrap().1.is_some());
        fs::remove_dir_all(&dir).unwrap();
    }
}
