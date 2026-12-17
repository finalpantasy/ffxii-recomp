//! Check evaluation: pure functions over the evidence a run collected.
use crate::image;
use crate::spec::Check;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub t: f64,
    pub frames: u64,
}

#[derive(Default)]
pub struct Evidence {
    pub log: String,
    pub samples: Vec<Sample>,
    pub exit_code: Option<i32>,
    /// Last shot, PPM bytes.
    pub shot: Option<Vec<u8>>,
    /// Probe outputs by check id (Err = the probe itself failed).
    pub probes: BTreeMap<String, Result<String, String>>,
    /// Reference images by check id.
    pub refs: BTreeMap<String, Vec<u8>>,
}

#[derive(Debug)]
pub struct CheckResult {
    pub id: String,
    pub kind: &'static str,
    pub pass: bool,
    pub message: String,
    pub detail: Value,
}

impl CheckResult {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "type": self.kind, "pass": self.pass, "message": self.message, "detail": self.detail})
    }
}

/// Seconds at which the log says the field was reached ("[quick] in the field (map X) at 18.0 s").
pub fn field_time(log: &str) -> Option<f64> {
    let line = log.lines().find(|l| l.contains("in the field"))?;
    let rest = line.rsplit(" at ").next()?;
    rest.trim().trim_end_matches('s').trim().parse().ok()
}

/// fps of each window of at least `window` seconds, from `after` seconds on.
pub fn fps_windows(samples: &[Sample], window: f64, after: f64) -> Vec<f64> {
    let s: Vec<&Sample> = samples.iter().filter(|x| x.t >= after).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        match (i + 1..s.len()).find(|&j| s[j].t - s[i].t >= window) {
            Some(j) => {
                out.push(s[j].frames.saturating_sub(s[i].frames) as f64 / (s[j].t - s[i].t));
                i = j;
            }
            None => break,
        }
    }
    out
}

pub fn evaluate(id: &str, c: &Check, ev: &Evidence) -> CheckResult {
    let mut r = CheckResult { id: id.into(), kind: c.kind(), pass: false, message: String::new(), detail: json!({}) };
    match c {
        Check::NoFatal { patterns } => {
            let hits: Vec<String> = ev
                .log
                .lines()
                .filter(|l| patterns.iter().any(|p| l.contains(p.as_str())))
                .take(5)
                .map(|l| l.chars().take(200).collect())
                .collect();
            r.pass = hits.is_empty();
            r.message = if r.pass { "no fatal marker in the log".into() } else { format!("{} fatal line(s) in the log", hits.len()) };
            r.detail = json!({"lines": hits});
        }
        Check::FpsFloor { min, window, after } => {
            let w = fps_windows(&ev.samples, *window, *after);
            if w.is_empty() {
                r.message = format!("no {window} s window of samples after {after} s ({} samples)", ev.samples.len());
            } else {
                let lo = w.iter().cloned().fold(f64::MAX, f64::min);
                let mean = w.iter().sum::<f64>() / w.len() as f64;
                r.pass = lo >= *min;
                r.message = format!("lowest {lo:.1} fps over {} window(s), floor {min}", w.len());
                r.detail = json!({"min_fps": round1(lo), "mean_fps": round1(mean), "windows": w.iter().map(|x| round1(*x)).collect::<Vec<_>>()});
            }
        }
        Check::FieldReached { within } => match field_time(&ev.log) {
            Some(t) => {
                r.pass = within.map_or(true, |w| t <= w);
                r.message = format!("field reached at {t:.1} s");
                r.detail = json!({"at_secs": t, "within": within});
            }
            None => r.message = "the log never says the field was reached".into(),
        },
        Check::LogContains { text } => {
            r.pass = ev.log.contains(text.as_str());
            r.message = format!("log {} \"{text}\"", if r.pass { "contains" } else { "lacks" });
        }
        Check::LogAbsent { text } => {
            r.pass = !ev.log.contains(text.as_str());
            r.message = format!("log {} \"{text}\"", if r.pass { "lacks" } else { "contains" });
        }
        Check::ExitCode { expect } => match ev.exit_code {
            Some(c) => {
                r.pass = c == *expect;
                r.message = format!("exit code {c}, expected {expect}");
            }
            None => r.message = "the process had not exited when the run ended".into(),
        },
        Check::FramesMin { min } => {
            let n = match (ev.samples.first(), ev.samples.last()) {
                (Some(a), Some(b)) => b.frames.saturating_sub(a.frames),
                _ => 0,
            };
            r.pass = n >= *min;
            r.message = format!("{n} frames presented, need {min}");
        }
        Check::Probe { equals, contains, min, max, .. } => match ev.probes.get(id) {
            None => r.message = "probe did not run".into(),
            Some(Err(e)) => r.message = format!("probe failed: {e}"),
            Some(Ok(out)) => {
                let o = out.trim();
                let mut ok = true;
                if let Some(e) = equals {
                    ok &= o == e;
                }
                if let Some(c) = contains {
                    ok &= o.contains(c.as_str());
                }
                if min.is_some() || max.is_some() {
                    match o.parse::<f64>() {
                        Ok(n) => ok &= min.map_or(true, |m| n >= m) && max.map_or(true, |m| n <= m),
                        Err(_) => ok = false,
                    }
                }
                r.pass = ok;
                r.message = format!("probe returned \"{}\"", o.chars().take(120).collect::<String>());
                r.detail = json!({"output": o.chars().take(2000).collect::<String>()});
            }
        },
        Check::FrameHash { expect } => match ev.shot.as_deref().map(image::parse_ppm) {
            None => r.message = "no frame was captured".into(),
            Some(Err(e)) => r.message = format!("bad frame: {e}"),
            Some(Ok(img)) => {
                let h = format!("{:016x}", img.hash());
                r.detail = json!({"hash": h, "width": img.w, "height": img.h});
                match expect {
                    Some(x) => {
                        r.pass = *x == h;
                        r.message = format!("frame hash {h}, expected {x}");
                    }
                    None => {
                        r.pass = true;
                        r.message = format!("frame hash {h} recorded (no expected value set)");
                    }
                }
            }
        },
        Check::ImageDiff { max_mean_diff, .. } => match (ev.shot.as_deref(), ev.refs.get(id)) {
            (None, _) => r.message = "no frame was captured".into(),
            (_, None) => r.message = "reference image missing or unreadable".into(),
            (Some(a), Some(b)) => match (image::parse_ppm(a), image::parse_ppm(b)) {
                (Ok(a), Ok(b)) => match image::diff(&a, &b) {
                    Ok((mean, changed)) => {
                        r.pass = mean <= *max_mean_diff;
                        r.message = format!("mean difference {mean:.4}, limit {max_mean_diff}");
                        r.detail = json!({"mean_diff": mean, "pixels_changed": changed});
                    }
                    Err(e) => r.message = e,
                },
                (Err(e), _) | (_, Err(e)) => r.message = format!("bad image: {e}"),
            },
        },
    }
    r
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ev() -> Evidence {
        Evidence {
            log: "boot\n[quick] in the field (map 1BF) at 18.5 s\n".into(),
            samples: (0..=20).map(|i| Sample { t: i as f64, frames: i * 60 }).collect(),
            ..Default::default()
        }
    }
    #[test]
    fn fatal_check() {
        let c = Check::NoFatal { patterns: vec!["FATAL".into()] };
        assert!(evaluate("a", &c, &ev()).pass);
        let mut e = ev();
        e.log.push_str("FATAL: bad thing\n");
        let r = evaluate("a", &c, &e);
        assert!(!r.pass);
        assert_eq!(r.detail["lines"][0], "FATAL: bad thing");
    }
    #[test]
    fn fps_windows_and_floor() {
        let mut e = ev();
        let c = Check::FpsFloor { min: 55.0, window: 5.0, after: 0.0 };
        assert!(evaluate("f", &c, &e).pass);
        for s in e.samples.iter_mut().filter(|s| s.t >= 10.0) {
            s.frames = 600 + ((s.t - 10.0) * 2.0) as u64; // a stall: 2 fps from t=10
        }
        assert!(!evaluate("f", &c, &e).pass);
        let c2 = Check::FpsFloor { min: 55.0, window: 5.0, after: 100.0 };
        assert!(!evaluate("f", &c2, &e).pass, "no window is a fail, not a pass");
        let w = fps_windows(&ev().samples, 5.0, 0.0);
        assert_eq!(w.len(), 4);
        assert!(w.iter().all(|x| (x - 60.0).abs() < 1e-9));
    }
    #[test]
    fn field_checks() {
        assert_eq!(field_time(&ev().log), Some(18.5));
        assert!(evaluate("a", &Check::FieldReached { within: Some(20.0) }, &ev()).pass);
        assert!(!evaluate("a", &Check::FieldReached { within: Some(10.0) }, &ev()).pass);
        assert!(!evaluate("a", &Check::FieldReached { within: None }, &Evidence::default()).pass);
    }
    #[test]
    fn probes() {
        let c = Check::Probe { lua: Some("x".into()), cmd: None, equals: None, contains: None, min: Some(1.0), max: Some(5.0) };
        let mut e = ev();
        e.probes.insert("p".into(), Ok(" 3 \n".into()));
        assert!(evaluate("p", &c, &e).pass);
        e.probes.insert("p".into(), Ok("9".into()));
        assert!(!evaluate("p", &c, &e).pass);
        e.probes.insert("p".into(), Ok("abc".into()));
        assert!(!evaluate("p", &c, &e).pass);
        e.probes.insert("p".into(), Err("no port".into()));
        assert!(!evaluate("p", &c, &e).pass);
    }
    fn ppm(w: usize, h: usize, v: u8) -> Vec<u8> {
        let mut d = format!("P6\n{w} {h}\n255\n").into_bytes();
        d.extend(std::iter::repeat(v).take(w * h * 3));
        d
    }
    #[test]
    fn image_checks() {
        let mut e = ev();
        e.shot = Some(ppm(4, 4, 100));
        let h = image::parse_ppm(e.shot.as_ref().unwrap()).unwrap().hash();
        assert!(evaluate("h", &Check::FrameHash { expect: Some(format!("{h:016x}")) }, &e).pass);
        assert!(!evaluate("h", &Check::FrameHash { expect: Some("0".into()) }, &e).pass);
        assert!(evaluate("h", &Check::FrameHash { expect: None }, &e).pass);
        e.refs.insert("d".into(), ppm(4, 4, 110));
        let c = Check::ImageDiff { reference: "r".into(), max_mean_diff: 0.05 };
        let r = evaluate("d", &c, &e);
        assert!(r.pass, "{}", r.message); // 10/255 = 0.039
        let c = Check::ImageDiff { reference: "r".into(), max_mean_diff: 0.01 };
        assert!(!evaluate("d", &c, &e).pass);
        e.refs.insert("d".into(), ppm(2, 2, 110));
        assert!(!evaluate("d", &c, &e).pass, "size mismatch fails");
    }
    #[test]
    fn exit_and_frames() {
        let mut e = ev();
        assert!(!evaluate("x", &Check::ExitCode { expect: 0 }, &e).pass);
        e.exit_code = Some(0);
        assert!(evaluate("x", &Check::ExitCode { expect: 0 }, &e).pass);
        assert!(evaluate("x", &Check::FramesMin { min: 1000 }, &e).pass);
        assert!(!evaluate("x", &Check::FramesMin { min: 5000 }, &e).pass);
    }
}
