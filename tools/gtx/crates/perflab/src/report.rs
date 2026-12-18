//! Cost per setting and the machine-class recommendation.
//!
//! Cost of `axis=value` = metric(run) - metric(baseline run), in ms of `frame_ms_p50` by default. Costs are
//! only trustworthy when the run is not held at the frame cap (`at_cap`): a capped run hides the work it
//! saved or added, so its cost is a lower bound.
//!
//! Recommendation model (assumption, stated in the output): predicted frame ms of a class =
//! slowdown x (baseline ms + sum of axis costs), where `slowdown` is how many times slower the class runs the
//! game than the measuring machine. Each quality axis starts at its lowest value; the cheapest next step that
//! still keeps the prediction within `headroom` x (1000 / target_fps) is taken until none fits. Pinned axes take the
//! class's pin (or the baseline) and are not stepped.
use crate::budget::{same, Run};
use crate::sweep::show;
use gtx_core::load::compare;
use serde_json::{json, Value};

pub fn metric(r: &Run, m: &str) -> Option<f64> {
    r.metrics[m].as_f64()
}

/// Per quality axis: (name, [(value, cost_ms or None)]) in spec order (lowest quality first).
pub fn costs(spec: &Value, runs: &[Run], cost_metric: &str) -> Vec<Value> {
    let baseline = &spec["baseline"];
    let base = runs.iter().find(|r| r.id == "base");
    let mut out = vec![];
    for ax in spec["axes"].as_array().into_iter().flatten() {
        let name = ax["name"].as_str().unwrap_or("");
        for v in ax["values"].as_array().into_iter().flatten() {
            let is_base = baseline.get(name).map_or(false, |b| same(b, v));
            let run = if is_base { base } else { runs.iter().find(|r| r.id == format!("{name}={}", show(v))) };
            let (Some(run), Some(base)) = (run, base) else {
                out.push(json!({"axis": name, "value": v, "status": "not measured"}));
                continue;
            };
            let cost = metric(run, cost_metric).zip(metric(base, cost_metric)).map(|(a, b)| a - b);
            // With repeats on both sides the spread says whether the difference is real, and bounds it when not.
            let of = |r: &Run, m: &str| r.reps.iter().filter_map(|x| x[m].as_f64()).collect::<Vec<_>>();
            let ch = (!is_base).then(|| compare(&of(base, cost_metric), &of(run, cost_metric))).flatten().filter(|c| c.measured);
            let cpu = (!is_base).then(|| compare(&of(base, "main_ms_per_frame"), &of(run, "main_ms_per_frame"))).flatten().filter(|c| c.measured);
            let usable = !run.noisy && !base.noisy;
            let resolved = ch.filter(|_| usable).map(|c| c.beyond);
            let bound = ch.filter(|_| usable).map(|c| c.delta.abs() + c.noise());
            let cap = run.settings["fps"].as_f64();
            let at_cap = cap.zip(metric(run, "fps_mean")).map_or(false, |(c, f)| f >= c * 0.97);
            out.push(json!({
                "axis": name, "value": v, "baseline": is_base, "cost_ms": cost, "at_cap": at_cap,
                "resolved": resolved, "noise_ms": ch.map(|c| c.noise()), "bound_ms": bound,
                "cpu_cost_ms": cpu.map(|c| c.delta), "cpu_noise_ms": cpu.map(|c| c.noise()), "main_ms_per_frame": metric(run, "main_ms_per_frame"),
                "gpu_util_pct": metric(run, "gpu_util_pct"),
                "fps_mean": metric(run, "fps_mean"), "frame_ms_p50": metric(run, "frame_ms_p50"), "frame_ms_p95": metric(run, "frame_ms_p95"),
                "noisy": run.noisy, "cpu_t1_pct": metric(run, "cpu_t1_pct"), "cpu_t2_pct": metric(run, "cpu_t2_pct"), "mem_mb": metric(run, "mem_mb"),
                "pin": ax["pin"].as_bool().unwrap_or(false),
            }));
        }
    }
    out
}

pub fn recommend(spec: &Value, runs: &[Run], class: &Value, cost_metric: &str) -> Value {
    let name = class["name"].as_str().unwrap_or("class");
    let target = class["target_fps"].as_f64().unwrap_or(60.0);
    let slow = class["slowdown"].as_f64().unwrap_or(1.0);
    let head = class["headroom"].as_f64().unwrap_or(0.85);
    let budget_ms = head * 1000.0 / target;
    let Some(base_ms) = runs.iter().find(|r| r.id == "base").and_then(|r| metric(r, cost_metric)) else {
        return json!({"class": name, "error": "no baseline run with the cost metric"});
    };
    let table = costs(spec, runs, cost_metric);
    let pins = class["pins"].as_object().cloned().unwrap_or_default();
    // axis -> ordered list of (value, cost)
    let mut axes: Vec<(String, Vec<(Value, f64)>)> = vec![];
    let mut unmeasured = vec![];
    for ax in spec["axes"].as_array().into_iter().flatten() {
        let n = ax["name"].as_str().unwrap_or("").to_string();
        if ax["pin"].as_bool().unwrap_or(false) || pins.contains_key(&n) {
            continue;
        }
        let mut vals = vec![];
        for row in table.iter().filter(|r| r["axis"] == n.as_str()) {
            match row["cost_ms"].as_f64() {
                Some(c) => vals.push((row["value"].clone(), c)),
                None => unmeasured.push(format!("{n}={}", show(&row["value"]))),
            }
        }
        if !vals.is_empty() {
            axes.push((n, vals));
        }
    }
    let mut pos = vec![0usize; axes.len()];
    let total = |pos: &[usize]| slow * (base_ms + axes.iter().zip(pos).map(|((_, v), &p)| v[p].1).sum::<f64>());
    loop {
        let cur = total(&pos);
        let mut best: Option<(usize, f64)> = None;
        for (i, (_, v)) in axes.iter().enumerate() {
            if pos[i] + 1 < v.len() {
                let step = v[pos[i] + 1].1 - v[pos[i]].1;
                let mut p2 = pos.clone();
                p2[i] += 1;
                if total(&p2) <= budget_ms && best.map_or(true, |(_, s)| step < s) {
                    best = Some((i, step));
                }
            }
        }
        match best {
            Some((i, _)) => pos[i] += 1,
            None => {
                let mut chosen = json!({});
                for (i, (n, v)) in axes.iter().enumerate() {
                    chosen[n] = v[pos[i]].0.clone();
                }
                for (k, v) in &pins {
                    chosen[k] = v.clone();
                }
                return json!({
                    "class": name, "target_fps": target, "slowdown": slow, "frame_budget_ms": budget_ms,
                    "predicted_frame_ms": cur, "fits": cur <= budget_ms, "settings": chosen,
                    "unmeasured": unmeasured,
                    "note": if cur > budget_ms { "even the lowest settings miss the budget for this class" } else { "" },
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(id: &str, s: Value, p50: f64) -> Run {
        Run { id: id.into(), settings: s, metrics: json!({"frame_ms_p50": p50, "fps_mean": 1000.0 / p50}), noisy: false, reps: vec![] }
    }
    fn fixture() -> (Value, Vec<Run>) {
        let spec = json!({"baseline": {"fps": 240, "render_scale": 1.0, "shadow_scale": 1.0},
          "axes": [{"name": "render_scale", "values": [0.5, 1.0, 2.0]}, {"name": "shadow_scale", "values": [0.5, 1.0, 2.0]}, {"name": "fps", "values": [60, 240], "pin": true}]});
        let b = spec["baseline"].clone();
        let mut s = |k: &str, v: f64| {
            let mut x = b.clone();
            x[k] = json!(v);
            x
        };
        let runs = vec![
            r("base", b.clone(), 4.0),
            r("render_scale=0.5", s("render_scale", 0.5), 2.5),
            r("render_scale=2.0", s("render_scale", 2.0), 10.0),
            r("shadow_scale=0.5", s("shadow_scale", 0.5), 3.8),
            r("shadow_scale=2.0", s("shadow_scale", 2.0), 5.0),
        ];
        (spec, runs)
    }
    #[test]
    fn repeats_resolve_or_bound_a_cost() {
        let (spec, mut runs) = fixture();
        let reps = |v: [f64; 3]| v.iter().map(|x| json!({"frame_ms_p50": x})).collect::<Vec<_>>();
        for r in runs.iter_mut() {
            r.reps = match r.id.as_str() {
                "base" => reps([4.0, 4.4, 4.2]),
                "render_scale=2.0" => reps([10.0, 10.3, 10.1]),
                "shadow_scale=2.0" => reps([4.3, 4.9, 4.4]),
                _ => vec![],
            };
        }
        let c = costs(&spec, &runs, "frame_ms_p50");
        let get = |a: &str, v: f64| c.iter().find(|x| x["axis"] == a && same(&x["value"], &json!(v))).unwrap().clone();
        assert_eq!(get("render_scale", 2.0)["resolved"], true);
        let s = get("shadow_scale", 2.0);
        assert_eq!(s["resolved"], false);
        assert!(s["bound_ms"].as_f64().unwrap() > 0.6);
        // a noisy side decides nothing
        runs.iter_mut().find(|r| r.id == "render_scale=2.0").unwrap().noisy = true;
        let c = costs(&spec, &runs, "frame_ms_p50");
        assert!(c.iter().find(|x| x["axis"] == "render_scale" && same(&x["value"], &json!(2.0))).unwrap()["resolved"].is_null());
    }
    #[test]
    fn costs_are_deltas_and_baseline_is_zero() {
        let (spec, runs) = fixture();
        let c = costs(&spec, &runs, "frame_ms_p50");
        let get = |a: &str, v: f64| c.iter().find(|x| x["axis"] == a && same(&x["value"], &json!(v))).unwrap().clone();
        assert!((get("render_scale", 2.0)["cost_ms"].as_f64().unwrap() - 6.0).abs() < 1e-9);
        assert_eq!(get("render_scale", 1.0)["cost_ms"].as_f64().unwrap(), 0.0);
        assert!((get("render_scale", 0.5)["cost_ms"].as_f64().unwrap() + 1.5).abs() < 1e-9);
        assert_eq!(get("fps", 60.0)["status"], "not measured");
    }
    #[test]
    fn recommendation_respects_the_budget() {
        let (spec, runs) = fixture();
        // fast machine at 120 fps: budget 0.85 * 8.33 = 7.08 ms. Start 2.5+3.8-4... lowest = 4 -1.5 -0.2 = 2.3
        let rec = recommend(&spec, &runs, &json!({"name": "mid", "target_fps": 120, "slowdown": 1.0}), "frame_ms_p50");
        assert_eq!(rec["fits"], true);
        assert!(rec["predicted_frame_ms"].as_f64().unwrap() <= 7.09);
        // render_scale 2 (cost +6) cannot fit with anything at 120 fps: 4+6=10 > 7.08
        assert_ne!(rec["settings"]["render_scale"], json!(2.0));
        // shadow_scale 2 (+1.0) fits
        assert_eq!(rec["settings"]["shadow_scale"], json!(2.0));
    }
    #[test]
    fn slow_class_gets_lowest_and_says_when_even_that_misses() {
        let (spec, runs) = fixture();
        let rec = recommend(&spec, &runs, &json!({"name": "low", "target_fps": 60, "slowdown": 8.0, "pins": {"fps": 60}}), "frame_ms_p50");
        assert_eq!(rec["settings"]["render_scale"], json!(0.5));
        assert_eq!(rec["settings"]["fps"], 60);
        assert_eq!(rec["fits"], false);
    }
    #[test]
    fn missing_baseline_is_reported() {
        let (spec, mut runs) = fixture();
        runs.remove(0);
        assert!(recommend(&spec, &runs, &json!({}), "frame_ms_p50")["error"].is_string());
    }
}
