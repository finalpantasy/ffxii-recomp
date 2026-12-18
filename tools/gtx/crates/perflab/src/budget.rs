//! Budget files and their evaluation against measured runs.
//!
//! ```json
//! {"game":"ffxii","budgets":[
//!   {"id":"p95-60","metric":"frame_ms_p95","max":16.7,"when":{"fps":60}},
//!   {"id":"shadow-cost","metric":"frame_ms_p50","cost_of":{"shadow_scale":2},"max":2.0},
//!   {"id":"exe","metric":"exe_mb","max":500},
//!   {"metric":"mem_mb","max":6000,"optional":true}],
//!  "classes":[{"name":"low","target_fps":30,"slowdown":3.0,"headroom":0.85,"pins":{"fps":30}}]}
//! ```
//! `when` selects the runs a budget applies to (all of its settings must equal the run's); `cost_of` is the
//! change of the metric against the baseline run when only those settings differ from the baseline.
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct Run {
    pub id: String,
    pub settings: Value,
    pub metrics: Value,
    pub noisy: bool,
    /// Metrics of each clean repeat (empty when the run was not repeated or predates repeats).
    pub reps: Vec<Value>,
}

pub fn same(a: &Value, b: &Value) -> bool {
    let num = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()));
    match (num(a), num(b)) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-9,
        _ => a.as_str().map(|s| s.to_ascii_lowercase()) == b.as_str().map(|s| s.to_ascii_lowercase()) && a.is_string() && b.is_string(),
    }
}

fn matches(settings: &Value, when: &Value) -> bool {
    when.as_object().map_or(true, |m| m.iter().all(|(k, v)| settings.get(k).map_or(false, |s| same(s, v))))
}

/// The run whose settings are the baseline's with `over` applied, preferring the lowest id order.
pub fn find_variant<'a>(runs: &'a [Run], baseline: &Value, over: &Value) -> Option<&'a Run> {
    let mut want = baseline.clone();
    if let (Some(w), Some(o)) = (want.as_object_mut(), over.as_object()) {
        for (k, v) in o {
            w.insert(k.clone(), v.clone());
        }
    }
    runs.iter().find(|r| want.as_object().unwrap().iter().all(|(k, v)| r.settings.get(k).map_or(false, |s| same(s, v))))
}

#[derive(Debug)]
pub struct Verdict {
    pub id: String,
    pub run: String,
    pub metric: String,
    pub value: Option<f64>,
    pub limit: String,
    pub pass: bool,
    pub note: String,
}

impl Verdict {
    pub fn to_json(&self) -> Value {
        json!({"budget": self.id, "run": self.run, "metric": self.metric, "value": self.value, "limit": self.limit, "pass": self.pass, "note": self.note})
    }
}

pub fn evaluate(budget: &Value, runs: &[Run], baseline: &Value) -> Vec<Verdict> {
    let mut out = vec![];
    let Some(list) = budget["budgets"].as_array() else { return out };
    for (i, b) in list.iter().enumerate() {
        let id = b["id"].as_str().map(String::from).unwrap_or_else(|| format!("budget{}", i + 1));
        let metric = b["metric"].as_str().unwrap_or("").to_string();
        let (max, min) = (b["max"].as_f64(), b["min"].as_f64());
        let optional = b["optional"].as_bool().unwrap_or(false);
        let limit = match (min, max) {
            (Some(lo), Some(hi)) => format!("{lo}..{hi}"),
            (None, Some(hi)) => format!("<= {hi}"),
            (Some(lo), None) => format!(">= {lo}"),
            _ => "unbounded".into(),
        };
        // Which (run, value) pairs does this budget cover?
        let mut targets: Vec<(String, Option<f64>, String)> = vec![];
        if let Some(c) = b.get("cost_of").filter(|c| c.is_object()) {
            let base = find_variant(runs, baseline, &json!({}));
            let var = find_variant(runs, baseline, c);
            match (base, var) {
                (Some(bs), Some(v)) => {
                    let d = v.metrics[&metric].as_f64().zip(bs.metrics[&metric].as_f64()).map(|(a, b)| a - b);
                    targets.push((v.id.clone(), d, "cost against baseline".into()));
                }
                _ => targets.push((String::new(), None, "no run for that setting (or baseline)".into())),
            }
        } else {
            let when = b.get("when").cloned().unwrap_or(json!({}));
            let sel: Vec<&Run> = runs.iter().filter(|r| matches(&r.settings, &when)).collect();
            if sel.is_empty() {
                targets.push((String::new(), None, "no run matches 'when'".into()));
            }
            for r in sel {
                targets.push((r.id.clone(), r.metrics[&metric].as_f64(), String::new()));
            }
        }
        for (run, value, note) in targets {
            if runs.iter().any(|r| r.id == run && r.noisy) {
                out.push(Verdict { id: id.clone(), run, metric: metric.clone(), value, limit: limit.clone(), pass: true, note: "noisy run: not judged".into() });
                continue;
            }
            let (pass, note) = match value {
                None if optional => (true, "not measured (optional)".to_string()),
                None => (false, if note.is_empty() { "metric missing".into() } else { note }),
                Some(v) => {
                    let ok = max.map_or(true, |m| v <= m) && min.map_or(true, |m| v >= m);
                    (ok, note)
                }
            };
            out.push(Verdict { id: id.clone(), run, metric: metric.clone(), value, limit: limit.clone(), pass, note });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(id: &str, s: Value, m: Value) -> Run {
        Run { id: id.into(), settings: s, metrics: m, noisy: false, reps: vec![] }
    }
    fn runs() -> (Vec<Run>, Value) {
        let base = json!({"fps": 240, "shadow_scale": 1.0});
        (
            vec![
                run("base", base.clone(), json!({"frame_ms_p50": 4.0, "frame_ms_p95": 5.0, "exe_mb": 410.0})),
                run("shadow_scale=2", json!({"fps": 240, "shadow_scale": 2.0}), json!({"frame_ms_p50": 6.5, "frame_ms_p95": 8.0})),
                run("fps=60", json!({"fps": 60, "shadow_scale": 1.0}), json!({"frame_ms_p50": 16.6, "frame_ms_p95": 17.9})),
            ],
            base,
        )
    }
    #[test]
    fn limits_on_matching_runs() {
        let (r, base) = runs();
        let b = json!({"budgets": [{"id": "p95", "metric": "frame_ms_p95", "max": 16.7, "when": {"fps": 60}}]});
        let v = evaluate(&b, &r, &base);
        assert_eq!(v.len(), 1);
        assert!(!v[0].pass && v[0].run == "fps=60");
    }
    #[test]
    fn no_when_covers_every_run_and_missing_fails() {
        let (r, base) = runs();
        let b = json!({"budgets": [{"metric": "exe_mb", "max": 500}]});
        let v = evaluate(&b, &r, &base);
        assert_eq!(v.len(), 3);
        assert_eq!(v.iter().filter(|x| x.pass).count(), 1); // only base has exe_mb; the others miss it
        let b2 = json!({"budgets": [{"metric": "exe_mb", "max": 500, "optional": true}]});
        assert!(evaluate(&b2, &r, &base).iter().all(|x| x.pass));
    }
    #[test]
    fn cost_of_is_a_delta_against_baseline() {
        let (r, base) = runs();
        let ok = json!({"budgets": [{"metric": "frame_ms_p50", "cost_of": {"shadow_scale": 2}, "max": 3.0}]});
        let v = evaluate(&ok, &r, &base);
        assert!(v[0].pass && (v[0].value.unwrap() - 2.5).abs() < 1e-9);
        let bad = json!({"budgets": [{"metric": "frame_ms_p50", "cost_of": {"shadow_scale": 2}, "max": 2.0}]});
        assert!(!evaluate(&bad, &r, &base)[0].pass);
        let none = json!({"budgets": [{"metric": "frame_ms_p50", "cost_of": {"shadow_scale": 4}, "max": 2.0}]});
        let v = evaluate(&none, &r, &base);
        assert!(!v[0].pass && v[0].note.contains("no run"));
    }
    #[test]
    fn min_and_range() {
        let (r, base) = runs();
        let b = json!({"budgets": [{"metric": "frame_ms_p50", "min": 5.0, "max": 7.0, "when": {"shadow_scale": 2}}]});
        assert!(evaluate(&b, &r, &base)[0].pass);
    }
    #[test]
    fn values_compare_across_number_and_string() {
        assert!(same(&json!("2.0"), &json!(2)));
        assert!(same(&json!("Low"), &json!("low")));
        assert!(!same(&json!("1"), &json!(2)));
    }
}
