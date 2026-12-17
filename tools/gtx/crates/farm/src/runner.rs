//! Runs the stages one at a time under a time budget and a machine-load cap.
//! The real executor shells out to `gtx scenario run`, which launches the game hidden, muted and at
//! BelowNormal and kills only the PID it started; the farm never touches a process by name.
use crate::compare::{judge, Thresholds};
use crate::history;
use crate::model::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub trait Exec {
    /// Run one scenario, return the scenario result document (stdout JSON).
    fn run(&mut self, scenario: &Path, game: Option<&Path>, out: &Path, timeout_secs: u64) -> Result<Value, String>;
}
pub trait Env {
    /// Machine CPU load in percent over a short window, if known.
    fn load(&mut self) -> Option<f64>;
    fn elapsed(&mut self) -> f64;
    fn sleep(&mut self, secs: f64);
}

pub struct Opts {
    pub budget_secs: u64,
    pub max_load: f64,
    /// How long to wait for the load to drop before skipping a stage.
    pub load_wait_secs: f64,
    pub build: String,
    pub game: Option<PathBuf>,
    pub only: Vec<String>,
    pub limit: Option<usize>,
    pub thresholds: Thresholds,
}

/// Seconds a scenario asks for (`secs`), 0 when unreadable.
pub fn scenario_secs(path: &Path) -> Result<u64, String> {
    let t = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&t).map_err(|e| format!("{}: {e}", path.display()))?;
    v["secs"].as_u64().ok_or(format!("{}: no \"secs\"", path.display()))
}

pub fn run_suite(suite: &Suite, suite_dir: &Path, store: &Path, run_id: &str, started: u64, o: &Opts, ex: &mut dyn Exec, env: &mut dyn Env) -> Run {
    let prior = history::load_all(store);
    let pinned = history::pinned(store);
    let mut run = Run { id: run_id.into(), suite: suite.name.clone(), build: o.build.clone(), started, budget_secs: o.budget_secs, ..Default::default() };
    let mut picked = 0usize;
    for st in &suite.stages {
        if !o.only.is_empty() && !o.only.contains(&st.id) {
            continue;
        }
        if o.limit.map_or(false, |n| picked >= n) {
            break;
        }
        picked += 1;
        let sc = suite_dir.join(&st.scenario);
        let skip = |note: &str| StageResult { id: st.id.clone(), status: "skipped".into(), note: note.into(), ..Default::default() };
        let secs = match scenario_secs(&sc) {
            Ok(s) => s,
            Err(e) => {
                run.stages.push(StageResult { id: st.id.clone(), status: "error".into(), note: e, ..Default::default() });
                continue;
            }
        };
        // Launch, boot and shutdown overhead on top of the scenario's own seconds.
        let need = secs as f64 + 60.0;
        if env.elapsed() + need > o.budget_secs as f64 {
            run.stages.push(skip("time budget used up"));
            continue;
        }
        let mut waited = 0.0;
        let mut loaded = false;
        while let Some(l) = env.load() {
            if l <= o.max_load {
                break;
            }
            if waited >= o.load_wait_secs {
                loaded = true;
                break;
            }
            env.sleep(10.0);
            waited += 10.0;
        }
        if loaded {
            run.stages.push(skip(&format!("machine busy (load stayed above {:.0}%)", o.max_load)));
            continue;
        }
        let out = store.join("evidence").join(run_id).join(&st.id);
        let r = match ex.run(&sc, o.game.as_deref(), &out, secs + 240) {
            Ok(doc) => from_scenario(&st.id, &doc),
            Err(e) => StageResult { id: st.id.clone(), status: "error".into(), note: e, evidence: out.display().to_string(), ..Default::default() },
        };
        run.stages.push(r);
    }
    judge_run(&mut run, &prior, pinned.as_deref(), &o.thresholds);
    run
}

pub fn judge_run(run: &mut Run, prior: &[Run], pinned: Option<&str>, t: &Thresholds) {
    for s in &run.stages {
        let b = history::baseline_for(prior, pinned, &s.id);
        run.verdicts.insert(s.id.clone(), judge(s, b, t));
    }
}

// ---- real implementations ----

pub struct RealExec {
    pub gtx: PathBuf,
}
impl Exec for RealExec {
    fn run(&mut self, scenario: &Path, game: Option<&Path>, out: &Path, timeout_secs: u64) -> Result<Value, String> {
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut c = std::process::Command::new(&self.gtx);
        c.arg("scenario").arg("run").arg(scenario);
        if let Some(g) = game {
            c.arg("--game").arg(g);
        }
        c.arg("--out").arg(out).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("{}: {e}", self.gtx.display()))?;
        // Drain the pipes on threads so a chatty child cannot block; the PID is ours, so killing it on timeout is allowed.
        let mut so = child.stdout.take().unwrap();
        let mut se = child.stderr.take().unwrap();
        let h1 = std::thread::spawn(move || {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut so, &mut s).ok();
            s
        });
        let h2 = std::thread::spawn(move || {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut se, &mut s).ok();
            s
        });
        let t0 = std::time::Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break Some(s);
            }
            if t0.elapsed().as_secs() > timeout_secs {
                child.kill().ok();
                child.wait().ok();
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        };
        let (so, se) = (h1.join().unwrap_or_default(), h2.join().unwrap_or_default());
        if status.is_none() {
            return Err(format!("scenario runner timed out after {timeout_secs} s"));
        }
        serde_json::from_str::<Value>(&so).map_err(|_| {
            let tail: String = se.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
            format!("scenario gave no result: {}", tail.chars().take(300).collect::<String>())
        })
    }
}

pub struct RealEnv {
    t0: std::time::Instant,
    last: Option<(u64, u64)>,
}
impl RealEnv {
    pub fn new() -> RealEnv {
        RealEnv { t0: std::time::Instant::now(), last: None }
    }
}

#[cfg(windows)]
mod sys {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    pub struct FileTime {
        pub lo: u32,
        pub hi: u32,
    }
    extern "system" {
        pub fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    }
    fn q(f: FileTime) -> u64 {
        ((f.hi as u64) << 32) | f.lo as u64
    }
    /// (idle, busy) cumulative 100 ns ticks; kernel time includes idle.
    pub fn times() -> Option<(u64, u64)> {
        let (mut i, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default());
        if unsafe { GetSystemTimes(&mut i, &mut k, &mut u) } == 0 {
            return None;
        }
        Some((q(i), q(k) + q(u) - q(i)))
    }
}
#[cfg(not(windows))]
mod sys {
    pub fn times() -> Option<(u64, u64)> {
        None
    }
}

impl Env for RealEnv {
    fn load(&mut self) -> Option<f64> {
        let a = self.last.or_else(sys::times)?;
        std::thread::sleep(std::time::Duration::from_millis(1000));
        let b = sys::times()?;
        self.last = Some(b);
        let (di, db) = (b.0.saturating_sub(a.0) as f64, b.1.saturating_sub(a.1) as f64);
        if di + db <= 0.0 {
            return None;
        }
        Some(db / (di + db) * 100.0)
    }
    fn elapsed(&mut self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }
    fn sleep(&mut self, secs: f64) {
        std::thread::sleep(std::time::Duration::from_secs_f64(secs));
        self.last = None;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::model::Stage;
    use serde_json::json;

    pub struct Fake {
        pub calls: Vec<String>,
        pub docs: std::collections::HashMap<String, Result<Value, String>>,
    }
    impl Exec for Fake {
        fn run(&mut self, scenario: &Path, _g: Option<&Path>, _o: &Path, _t: u64) -> Result<Value, String> {
            let id = scenario.file_stem().unwrap().to_string_lossy().to_string();
            self.calls.push(id.clone());
            self.docs.get(&id).cloned().unwrap_or(Err("no fake".into()))
        }
    }
    pub struct FakeEnv {
        pub now: f64,
        pub loads: Vec<f64>,
        pub per_stage: f64,
    }
    impl Env for FakeEnv {
        fn load(&mut self) -> Option<f64> {
            if self.loads.is_empty() { Some(5.0) } else { Some(self.loads.remove(0)) }
        }
        fn elapsed(&mut self) -> f64 {
            self.now += self.per_stage;
            self.now
        }
        fn sleep(&mut self, s: f64) {
            self.now += s;
        }
    }
    fn opts() -> Opts {
        Opts { budget_secs: 400, max_load: 50.0, load_wait_secs: 20.0, build: "b1".into(), game: None, only: vec![], limit: None, thresholds: Thresholds::default() }
    }
    fn doc(ok: bool, fps: f64) -> Value {
        json!({"ok": ok, "secs_run": 30.0, "evidence": "e", "checks": [
            {"id":"no_fatal-0","type":"no_fatal","pass":true,"message":"m","detail":{"lines":[]}},
            {"id":"field_reached-1","type":"field_reached","pass":ok,"message":"field","detail":{"at_secs":18.4}},
            {"id":"fps_floor-2","type":"fps_floor","pass":true,"message":"m","detail":{"mean_fps":fps,"min_fps":fps}},
            {"id":"frames_min-3","type":"frames_min","pass":true,"message":"2434 frames presented, need 300","detail":{}},
            {"id":"frame_hash-4","type":"frame_hash","pass":true,"message":"m","detail":{"hash":"abc"}}]})
    }
    fn setup(n: usize, secs: u64) -> (Suite, PathBuf) {
        static C: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("gtx-farm-run-{}-{}", std::process::id(), C.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        std::fs::create_dir_all(&d).unwrap();
        let ids = ["a", "b", "c"];
        let mut stages = vec![];
        for id in &ids[..n] {
            std::fs::write(d.join(format!("{id}.json")), format!(r#"{{"name":"{id}","secs":{secs}}}"#)).unwrap();
            stages.push(Stage { id: id.to_string(), scenario: format!("{id}.json"), tags: vec![] });
        }
        (Suite { name: "t".into(), game: None, stages }, d)
    }

    #[test]
    fn runs_in_order_and_extracts_metrics() {
        let (s, d) = setup(2, 30);
        let mut f = Fake { calls: vec![], docs: Default::default() };
        f.docs.insert("a".into(), Ok(doc(true, 60.0)));
        f.docs.insert("b".into(), Ok(doc(false, 12.0)));
        let mut env = FakeEnv { now: 0.0, loads: vec![], per_stage: 1.0 };
        let r = run_suite(&s, &d, &d.join("store"), "r1", 1, &opts(), &mut f, &mut env);
        assert_eq!(f.calls, ["a", "b"]);
        let a = r.get("a").unwrap();
        assert_eq!((a.status.as_str(), a.fps_mean, a.field_at, a.frames, a.hash.as_deref()), ("pass", Some(60.0), Some(18.4), Some(2434), Some("abc")));
        assert_eq!(r.verdicts["a"].light, Light::Green);
        assert_eq!(r.verdicts["b"].light, Light::Red);
        std::fs::remove_dir_all(&d).ok();
    }
    #[test]
    fn budget_skips_rest_and_errors_are_red() {
        let (s, d) = setup(3, 30);
        let mut f = Fake { calls: vec![], docs: Default::default() };
        f.docs.insert("a".into(), Err("boom".into()));
        let mut env = FakeEnv { now: 0.0, loads: vec![], per_stage: 170.0 };
        let r = run_suite(&s, &d, &d.join("store"), "r1", 1, &opts(), &mut f, &mut env);
        // first stage: elapsed 170 + 90 <= 400 runs; second: 340 + 90 > 400 skipped
        assert_eq!(f.calls, ["a"]);
        assert_eq!(r.get("a").unwrap().status, "error");
        assert_eq!(r.get("b").unwrap().status, "skipped");
        assert_eq!(r.verdicts["a"].light, Light::Red);
        assert_eq!(r.verdicts["c"].light, Light::Yellow);
        std::fs::remove_dir_all(&d).ok();
    }
    #[test]
    fn load_cap_waits_then_skips() {
        let (s, d) = setup(1, 30);
        let mut f = Fake { calls: vec![], docs: Default::default() };
        f.docs.insert("a".into(), Ok(doc(true, 60.0)));
        let mut env = FakeEnv { now: 0.0, loads: vec![90.0, 80.0, 10.0], per_stage: 1.0 };
        let r = run_suite(&s, &d, &d.join("store"), "r1", 1, &opts(), &mut f, &mut env);
        assert_eq!(r.get("a").unwrap().status, "pass", "load dropped within the wait");
        let mut f2 = Fake { calls: vec![], docs: Default::default() };
        let mut env2 = FakeEnv { now: 0.0, loads: vec![90.0, 90.0, 90.0, 90.0], per_stage: 1.0 };
        let r2 = run_suite(&s, &d, &d.join("store"), "r2", 2, &opts(), &mut f2, &mut env2);
        assert!(f2.calls.is_empty());
        assert!(r2.get("a").unwrap().note.contains("busy"));
        std::fs::remove_dir_all(&d).ok();
    }
    #[test]
    fn only_and_limit() {
        let (s, d) = setup(3, 30);
        let mut f = Fake { calls: vec![], docs: Default::default() };
        for i in ["a", "b", "c"] {
            f.docs.insert(i.into(), Ok(doc(true, 60.0)));
        }
        let mut o = opts();
        o.only = vec!["b".into(), "c".into()];
        o.limit = Some(1);
        let mut env = FakeEnv { now: 0.0, loads: vec![], per_stage: 1.0 };
        run_suite(&s, &d, &d.join("store"), "r1", 1, &o, &mut f, &mut env);
        assert_eq!(f.calls, ["b"]);
        std::fs::remove_dir_all(&d).ok();
    }
}
