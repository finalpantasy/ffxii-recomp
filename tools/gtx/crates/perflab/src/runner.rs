//! Runs one scenario per settings preset through a driver and collects metrics.
//!
//! * `ffxii-dev`: `ffxii-dev scenario` (hidden desktop, muted, BelowNormal, PID watchdog) with `--bench`;
//!   frame times come from its `bench.tsv`; process CPU per thread and memory are sampled from outside.
//! * `command`: any program (Spira `ST bench`, GAW); the numeric leaves of its JSON stdout are the metrics.
use crate::{stats, sweep::Applied};
use gtx_core::load::Monitor;
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// GPU use and memory of the whole machine from nvidia-smi (other programs included), when present.
fn gpu_sample() -> Option<(f64, f64)> {
    let mut c = Command::new("nvidia-smi");
    c.args(["--query-gpu=utilization.gpu,memory.used", "--format=csv,noheader,nounits"]).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let o = c.output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).into_owned();
    let mut f = s.lines().next()?.split(',').map(|x| x.trim().parse::<f64>().ok());
    Some((f.next()??, f.next()??))
}

/// Numeric leaves of a JSON value as `a.b.c` -> number; arrays of objects are keyed by name/id/case/label.
pub fn flatten(v: &Value, prefix: &str, out: &mut Map<String, Value>) {
    match v {
        Value::Number(_) => {
            out.insert(prefix.to_string(), v.clone());
        }
        Value::Object(m) => {
            for (k, x) in m {
                flatten(x, &if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") }, out);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                let key = ["name", "id", "case", "label"].iter().find_map(|k| x[k].as_str()).map(String::from).unwrap_or(i.to_string());
                flatten(x, &if prefix.is_empty() { key } else { format!("{prefix}.{key}") }, out);
            }
        }
        _ => {}
    }
}

pub fn parse_ready(line: &str) -> Option<f64> {
    line.trim().strip_prefix("ready after ")?.strip_suffix(" s")?.trim().parse().ok()
}

pub struct FfxiiCfg {
    pub dev_tool: String,
    pub exe: String,
    pub base: String,
    pub root: PathBuf,
    pub game_dir: String,
    pub port: String,
}

fn setting_f(settings: &Value, k: &str) -> Option<f64> {
    settings.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}

/// Builds the `ffxii-dev scenario` argument list for one run.
pub fn ffxii_args(name: &str, sc: &Value, cfg: &FfxiiCfg, ap: &Applied, root: &Path) -> Vec<String> {
    let secs = sc["secs"].as_f64().unwrap_or(20.0);
    let settle = sc["settle"].as_u64().unwrap_or(15);
    let mut a: Vec<String> = vec!["scenario".into(), name.into(), "--root".into(), root.display().to_string(), "--base".into(), cfg.base.clone(), "--shots".into(), "0".into()];
    if let Some(p) = sc["preset"].as_str() {
        a.extend(["--preset".into(), p.into()]);
    }
    a.extend(["--bench".into(), secs.to_string(), "--bench-settle".into(), settle.to_string(), "--secs".into(), (secs as u64 + settle + 150).to_string()]);
    a.extend(ap.args.iter().cloned());
    for (k, v) in &ap.env {
        a.extend(["--env".into(), format!("{k}={v}")]);
    }
    for (k, v) in &ap.ini {
        a.extend(["--ini".into(), format!("{k}={v}")]);
    }
    a
}

pub fn run_ffxii(id: &str, settings: &Value, sc: &Value, cfg: &FfxiiCfg, ap: &Applied, out: &Path) -> Result<Value, String> {
    let name = format!("perflab-{}", id.replace(['=', '.'], "_"));
    let scen_root = out.join("scenarios");
    let args = ffxii_args(&name, sc, cfg, ap, &scen_root);
    let (secs, settle) = (sc["secs"].as_f64().unwrap_or(20.0), sc["settle"].as_u64().unwrap_or(15) as f64);
    let mut c = Command::new(&cfg.dev_tool);
    c.args(&args).env("FFXII_DEV_EXE", &cfg.exe).env("FFXII_GAME_DIR", &cfg.game_dir).env("FFXII_DEVPORT", &cfg.port).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    let mut child = c.spawn().map_err(|e| format!("{}: {e}", cfg.dev_tool))?;
    let (log, ready): (Arc<Mutex<String>>, Arc<Mutex<Option<(f64, Instant)>>>) = (Arc::default(), Arc::default());
    let mut readers = vec![];
    let err = child.stderr.take().unwrap();
    let (l2, r2) = (log.clone(), ready.clone());
    readers.push(std::thread::spawn(move || {
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            if let Some(s) = parse_ready(&line) {
                *r2.lock().unwrap() = Some((s, Instant::now()));
            }
            l2.lock().unwrap().push_str(&format!("{line}\n"));
        }
    }));
    let mut so = child.stdout.take().unwrap();
    let l3 = log.clone();
    readers.push(std::thread::spawn(move || {
        let mut s = String::new();
        so.read_to_string(&mut s).ok();
        l3.lock().unwrap().push_str(&s);
    }));
    let t0 = Instant::now();
    let limit = Duration::from_secs_f64(secs + settle + 240.0);
    let pidfile = scen_root.join(&name).join(format!("dev-{}.ghostpid", cfg.port));
    let mut monitor: Option<Monitor> = None;
    let mut gpu: Vec<(f64, f64)> = vec![];
    let mut failed = None;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                if !st.success() {
                    failed = Some(format!("ffxii-dev scenario exited with {st}"));
                }
                break;
            }
            Ok(None) => {}
            Err(e) => {
                failed = Some(e.to_string());
                break;
            }
        }
        if t0.elapsed() > limit {
            child.kill().ok();
            failed = Some("timed out".into());
            break;
        }
        let r = *ready.lock().unwrap();
        if let Some((_, at)) = r {
            let since = at.elapsed().as_secs_f64();
            // the sampling window: after the settle time, until the bench window would end
            if since >= settle + 6.0 && since <= settle + secs + 2.0 {
                if monitor.is_none() {
                    monitor = std::fs::read_to_string(&pidfile).ok().and_then(|s| s.split_whitespace().next().and_then(|x| x.parse().ok())).map(Monitor::new);
                }
                if let Some(m) = monitor.as_mut() {
                    m.tick(None);
                    gpu.extend(gpu_sample());
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    child.wait().ok();
    for r in readers {
        r.join().ok();
    }
    let text = log.lock().unwrap().clone();
    std::fs::create_dir_all(out.join(id.replace('=', "_"))).ok();
    std::fs::write(out.join(id.replace('=', "_")).join("scenario.log"), &text).ok();
    if let Some(e) = failed {
        return Err(format!("{e}; see {}", out.join(id.replace('=', "_")).join("scenario.log").display()));
    }
    let tsv = scen_root.join(&name).join("bench.tsv");
    let raw = std::fs::read_to_string(&tsv).map_err(|e| format!("no bench.tsv ({e}); the warp or launch failed, see the log"))?;
    std::fs::copy(&tsv, out.join(id.replace('=', "_")).join("bench.tsv")).ok();
    let mut m = stats::metrics(&stats::parse_tsv(&raw)).ok_or("fewer than 30 frames sampled")?;
    if let Some(l) = text.lines().find_map(parse_ready) {
        m["load_s"] = json!(l);
    }
    if let Ok(md) = std::fs::metadata(&cfg.exe) {
        m["exe_mb"] = json!(md.len() as f64 / 1048576.0);
    }
    if let Some(mon) = &monitor {
        if let Some(c) = mon.cpu(0.0) {
            m["cpu_cores"] = json!(c.process_ms / 1000.0 / c.secs);
            for (i, k) in ["cpu_t1_pct", "cpu_t2_pct", "cpu_t3_pct"].iter().enumerate() {
                if let Some(t) = c.threads_ms.get(i) {
                    m[*k] = json!(t / c.secs / 10.0);
                }
            }
            // busiest thread's CPU time per presented frame: ms of CPU per second over frames per second
            if let (Some(t), Some(fps)) = (c.threads_ms.first(), m["fps_mean"].as_f64()) {
                m["main_ms_per_frame"] = json!(t / c.secs / fps);
            }
            m["sample_window_s"] = json!(c.secs);
        }
        let ext = mon.ext_load();
        if !ext.is_empty() {
            m["ext_load_pct"] = json!(ext.iter().sum::<f64>() / ext.len() as f64);
            m["ext_load"] = json!(ext);
        }
        if let Some(mb) = mon.peak_mb() {
            m["mem_mb"] = json!(mb);
        }
    }
    if !gpu.is_empty() {
        m["gpu_util_pct"] = json!(gtx_core::load::stat(&gpu.iter().map(|g| g.0).collect::<Vec<_>>()).map(|s| s.median));
        m["gpu_mem_mb"] = json!(gpu.iter().map(|g| g.1).fold(0.0, f64::max));
    }
    let _ = settings;
    Ok(m)
}

pub fn run_command(cmd: &[String], ap: &Applied, out: &Path, id: &str) -> Result<Value, String> {
    let (prog, rest) = cmd.split_first().ok_or("perflab.command is empty")?;
    let mut c = Command::new(prog);
    c.args(rest).args(&ap.args).stdin(Stdio::null());
    for (k, v) in &ap.env {
        c.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    let o = c.output().map_err(|e| format!("{prog}: {e}"))?;
    let dir = out.join(id.replace('=', "_"));
    std::fs::create_dir_all(&dir).ok();
    std::fs::write(dir.join("stdout.json"), &o.stdout).ok();
    std::fs::write(dir.join("stderr.txt"), &o.stderr).ok();
    if !o.status.success() {
        return Err(format!("{prog} exited with {}", o.status));
    }
    let v: Value = serde_json::from_slice(&o.stdout).map_err(|e| format!("stdout is not JSON: {e}"))?;
    let mut m = Map::new();
    flatten(&v, "", &mut m);
    if m.is_empty() {
        return Err("no numeric metrics in the command's JSON".into());
    }
    Ok(Value::Object(m))
}

/// Median of each numeric metric across repeats.
pub fn median_metrics(reps: &[Value]) -> Value {
    let mut keys: Vec<String> = reps.iter().flat_map(|r| r.as_object().into_iter().flat_map(|m| m.keys().cloned())).collect();
    keys.sort();
    keys.dedup();
    let mut out = Map::new();
    for k in keys {
        let mut v: Vec<f64> = reps.iter().filter_map(|r| r[&k].as_f64()).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        if !v.is_empty() {
            out.insert(k, json!(v[v.len() / 2]));
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flatten_numeric_leaves_and_names() {
        let v: Value = serde_json::from_str(r#"{"cases":[{"name":"draw","ms":1.5,"n":3},{"name":"cull","ms":0.2}],"total":4,"s":"x"}"#).unwrap();
        let mut m = Map::new();
        flatten(&v, "", &mut m);
        assert_eq!(m["cases.draw.ms"], 1.5);
        assert_eq!(m["cases.cull.ms"], 0.2);
        assert_eq!(m["total"], 4);
        assert!(!m.contains_key("s"));
    }
    #[test]
    fn ready_line() {
        assert_eq!(parse_ready("ready after 31 s"), Some(31.0));
        assert_eq!(parse_ready("lua: ready after 3 s"), None);
    }
    #[test]
    fn median_across_repeats() {
        let m = median_metrics(&[json!({"fps": 100.0}), json!({"fps": 90.0}), json!({"fps": 120.0, "x": 1})]);
        assert_eq!(m["fps"], 100.0);
        assert_eq!(m["x"], 1.0);
    }
    #[test]
    fn scenario_args_carry_settings() {
        let cfg = FfxiiCfg { dev_tool: "d".into(), exe: "e".into(), base: "B".into(), root: "r".into(), game_dir: "G".into(), port: "7".into() };
        let ap = Applied { args: vec!["--fps".into(), "120".into()], env: vec![("FFXII_FPS".into(), "120".into())], ini: vec![("Shadow".into(), "High".into())] };
        let a = ffxii_args("n", &json!({"preset": "party", "secs": 10, "settle": 5}), &cfg, &ap, Path::new("R"));
        let j = a.join(" ");
        assert!(j.contains("--preset party") && j.contains("--bench 10") && j.contains("--bench-settle 5") && j.contains("--fps 120"));
        assert!(j.contains("--env FFXII_FPS=120") && j.contains("--ini Shadow=High") && j.contains("--base B"));
    }
}
