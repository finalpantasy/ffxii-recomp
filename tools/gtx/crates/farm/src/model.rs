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
               "failed": self.failed, "note": self.note, "evidence": self.evidence})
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
        }
    }
}

/// Pull the farm's metrics out of a `gtx scenario run` result document.
pub fn from_scenario(id: &str, doc: &Value) -> StageResult {
    let mut r = StageResult { id: id.into(), secs: doc["secs_run"].as_f64().unwrap_or(0.0), ..Default::default() };
    r.evidence = doc["evidence"].as_str().unwrap_or("").into();
    r.status = if doc["ok"].as_bool() == Some(true) { "pass" } else { "fail" }.into();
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
