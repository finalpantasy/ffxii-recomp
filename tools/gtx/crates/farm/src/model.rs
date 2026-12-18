//! Data shapes: suite, per-stage result, run record, and the metrics pulled from a scenario result.
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    pub id: String,
    /// Scenario file, resolved against the suite file's folder.
    pub scenario: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Suite {
    pub name: String,
    /// Game adapter file (relative to the suite), may be overridden with `--game`.
    pub game: Option<String>,
    pub stages: Vec<Stage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Light {
    Green,
    Yellow,
    Red,
}
impl Light {
    pub fn name(&self) -> &'static str {
        match self {
            Light::Green => "green",
            Light::Yellow => "yellow",
            Light::Red => "red",
        }
    }
    pub fn parse(s: &str) -> Light {
        match s {
            "green" => Light::Green,
            "yellow" => Light::Yellow,
            _ => Light::Red,
        }
    }
}

/// What one stage run produced. `status`: pass, fail (a check failed), error (could not launch or
/// bad scenario), skipped (budget or load cap; not a verdict).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StageResult {
    pub id: String,
    pub status: String,
    pub secs: f64,
    pub fps_mean: Option<f64>,
    pub fps_min: Option<f64>,
    pub fatals: u32,
    pub field_at: Option<f64>,
    pub frames: Option<u64>,
    pub hash: Option<String>,
    pub failed: Vec<String>,
    pub note: String,
    pub evidence: String,
    /// Game-thread CPU ms per presented frame (busiest thread, last 25 s of the run).
    pub cpu_ms: Option<f64>,
    /// Other work held the machine above the load limit during or after the run: never decides a light.
    pub noisy: bool,
    pub load_before: Option<f64>,
    pub load_after: Option<f64>,
    /// Mean load from other work while the game ran.
    pub ext_load: Option<f64>,
    /// The repeats this result summarizes; empty for a single run.
    pub reps: Vec<StageResult>,
}

impl StageResult {
    pub fn metrics(&self) -> gtx_perfdiff::Metrics {
        let mut m = BTreeMap::new();
        if let Some(v) = self.fps_mean {
            m.insert("fps_mean".to_string(), v);
        }
        if let Some(v) = self.fps_min {
            m.insert("fps_min".to_string(), v);
        }
        if let Some(v) = self.field_at {
            m.insert("field_at_secs".to_string(), v);
        }
        m
    }
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "status": self.status, "secs": self.secs, "fps_mean": self.fps_mean, "fps_min": self.fps_min,
               "fatals": self.fatals, "field_at": self.field_at, "frames": self.frames, "hash": self.hash,
               "failed": self.failed, "note": self.note, "evidence": self.evidence,
               "cpu_ms": self.cpu_ms, "noisy": self.noisy, "load_before": self.load_before, "load_after": self.load_after, "ext_load": self.ext_load,
               "reps": self.reps.iter().map(|r| r.to_json()).collect::<Vec<_>>()})
    }
    pub fn from_json(v: &Value) -> StageResult {
        StageResult {
            id: v["id"].as_str().unwrap_or("").into(),
            status: v["status"].as_str().unwrap_or("error").into(),
            secs: v["secs"].as_f64().unwrap_or(0.0),
            fps_mean: v["fps_mean"].as_f64(),
            fps_min: v["fps_min"].as_f64(),
            fatals: v["fatals"].as_u64().unwrap_or(0) as u32,
            field_at: v["field_at"].as_f64(),
            frames: v["frames"].as_u64(),
            hash: v["hash"].as_str().map(String::from),
            failed: v["failed"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            note: v["note"].as_str().unwrap_or("").into(),
            evidence: v["evidence"].as_str().unwrap_or("").into(),
            cpu_ms: v["cpu_ms"].as_f64(),
            noisy: v["noisy"].as_bool().unwrap_or(false),
            load_before: v["load_before"].as_f64(),
            load_after: v["load_after"].as_f64(),
            ext_load: v["ext_load"].as_f64(),
            reps: v["reps"].as_array().map(|a| a.iter().map(StageResult::from_json).collect()).unwrap_or_default(),
        }
    }
}

/// Pull the farm's metrics out of a `gtx scenario run` result document.
pub fn from_scenario(id: &str, doc: &Value, max_load: f64) -> StageResult {
    let mut r = StageResult { id: id.into(), secs: doc["secs_run"].as_f64().unwrap_or(0.0), ..Default::default() };
    r.evidence = doc["evidence"].as_str().unwrap_or("").into();
    r.status = if doc["ok"].as_bool() == Some(true) { "pass" } else { "fail" }.into();
    r.cpu_ms = doc["perf"]["main_ms_per_frame"].as_f64();
    let ext: Vec<f64> = doc["perf"]["ext_load"].as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
    if !ext.is_empty() {
        r.ext_load = Some(ext.iter().sum::<f64>() / ext.len() as f64);
        r.noisy = gtx_core::load::noisy(&ext, max_load);
    }
    for c in doc["checks"].as_array().into_iter().flatten() {
        let (d, pass) = (&c["detail"], c["pass"].as_bool() == Some(true));
        let cid = c["id"].as_str().unwrap_or("?");
        if !pass {
            r.failed.push(format!("{} ({})", cid, c["message"].as_str().unwrap_or("")));
        }
        match c["type"].as_str().unwrap_or("") {
            "no_fatal" => r.fatals += d["lines"].as_array().map(|a| a.len() as u32).unwrap_or(0),
            "fps_floor" => {
                r.fps_mean = d["mean_fps"].as_f64();
                r.fps_min = d["min_fps"].as_f64();
            }
            "field_reached" => r.field_at = d["at_secs"].as_f64(),
            "frame_hash" => r.hash = d["hash"].as_str().map(String::from),
            "frames_min" => {
                r.frames = c["message"].as_str().and_then(|m| m.split_whitespace().next()).and_then(|n| n.parse().ok());
            }
            _ => {}
        }
    }
    r
}

#[derive(Debug, Clone, Default)]
pub struct Run {
    pub id: String,
    pub suite: String,
    pub build: String,
    pub started: u64,
    pub budget_secs: u64,
    pub stages: Vec<StageResult>,
    pub verdicts: BTreeMap<String, Verdict>,
}

impl Run {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "suite": self.suite, "build": self.build, "started": self.started,
               "budget_secs": self.budget_secs, "stages": self.stages.iter().map(|s| s.to_json()).collect::<Vec<_>>(),
               "verdicts": self.verdicts.iter().map(|(k, v)| (k.clone(), json!({"light": v.light.name(), "reasons": v.reasons}))).collect::<serde_json::Map<_, _>>()})
    }
    pub fn from_json(v: &Value) -> Run {
        Run {
            id: v["id"].as_str().unwrap_or("").into(),
            suite: v["suite"].as_str().unwrap_or("").into(),
            build: v["build"].as_str().unwrap_or("").into(),
            started: v["started"].as_u64().unwrap_or(0),
            budget_secs: v["budget_secs"].as_u64().unwrap_or(0),
            stages: v["stages"].as_array().map(|a| a.iter().map(StageResult::from_json).collect()).unwrap_or_default(),
            verdicts: v["verdicts"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), Verdict { light: Light::parse(x["light"].as_str().unwrap_or("red")), reasons: x["reasons"].as_array().map(|a| a.iter().filter_map(|r| r.as_str().map(String::from)).collect()).unwrap_or_default() })).collect()).unwrap_or_default(),
        }
    }
    pub fn get(&self, id: &str) -> Option<&StageResult> {
        self.stages.iter().find(|s| s.id == id)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub light: Light,
    pub reasons: Vec<String>,
}

impl StageResult {
    /// The single runs behind this result (itself when it was not repeated).
    pub fn samples(&self) -> Vec<&StageResult> {
        if self.reps.is_empty() {
            vec![self]
        } else {
            self.reps.iter().collect()
        }
    }
    /// Runs that may decide a light: ran, and not noisy.
    pub fn clean(&self) -> Vec<&StageResult> {
        self.samples().into_iter().filter(|r| !r.noisy && r.status != "skipped").collect()
    }
}

/// Folds the repeats of one stage into one record: medians over the clean runs (all runs when none is
/// clean), so the page and the history show one line per stage.
pub fn aggregate(id: &str, reps: Vec<StageResult>) -> StageResult {
    let ran: Vec<&StageResult> = reps.iter().filter(|r| r.status != "skipped").collect();
    if ran.is_empty() {
        let mut r = reps.into_iter().next().unwrap_or_default();
        r.id = id.into();
        r.status = "skipped".into();
        return r;
    }
    let clean: Vec<&StageResult> = ran.iter().copied().filter(|r| !r.noisy).collect();
    let used = if clean.is_empty() { &ran } else { &clean };
    let med = |f: fn(&StageResult) -> Option<f64>| gtx_core::load::stat(&used.iter().filter_map(|r| f(r)).collect::<Vec<_>>()).map(|s| s.median);
    let passed = used.iter().filter(|r| r.status == "pass").count();
    let status = if passed * 2 > used.len() { "pass" } else { used.iter().find(|r| r.status != "pass").map_or("pass", |r| r.status.as_str()) };
    let mut failed: Vec<String> = used.iter().flat_map(|r| r.failed.iter().cloned()).collect();
    failed.dedup();
    let last = *used.last().unwrap();
    let mut out = StageResult {
        id: id.into(),
        status: status.into(),
        secs: med(|r| Some(r.secs)).unwrap_or(0.0),
        fps_mean: med(|r| r.fps_mean),
        fps_min: med(|r| r.fps_min),
        fatals: used.iter().map(|r| r.fatals).sum(),
        field_at: med(|r| r.field_at),
        frames: last.frames,
        hash: last.hash.clone(),
        failed,
        note: last.note.clone(),
        evidence: last.evidence.clone(),
        cpu_ms: med(|r| r.cpu_ms),
        noisy: clean.is_empty(),
        load_before: ran.first().and_then(|r| r.load_before),
        load_after: ran.last().and_then(|r| r.load_after),
        ext_load: med(|r| r.ext_load),
        reps: vec![],
    };
    if reps.len() > 1 {
        out.reps = reps;
    }
    out
}
