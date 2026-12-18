//! Judge one stage against its baseline: green / yellow / red with plain reasons.
//!
//! * Only runs that were not noisy decide a light. A stage with no clean run is yellow, "inconclusive".
//! * A performance number moves a light only when its median change exceeds the spread of the repeats
//!   (both sides need two or more) and the percent threshold.
//! * CPU ms per frame of the game thread is the primary cost number, because other work on the machine
//!   changes it far less than fps. Fps and field time can only turn a stage yellow when it is known.
//! * The last frame is compared only for stages whose baseline frame stayed still over two or more runs.
use crate::model::{Light, StageResult, Verdict};
use gtx_core::load;

pub struct Thresholds {
    /// Worsening (percent) that turns a stage yellow.
    pub yellow_pct: f64,
    /// Same, for red.
    pub red_pct: f64,
}
impl Default for Thresholds {
    fn default() -> Self {
        Thresholds { yellow_pct: 10.0, red_pct: 30.0 }
    }
}

fn bump(l: Light, m: String, light: &mut Light, why: &mut Vec<String>) {
    if l > *light {
        *light = l;
    }
    why.push(m);
}

/// `base` holds the clean baseline runs (see `history::baseline_for`).
pub fn judge(cur: &StageResult, base: &[&StageResult], t: &Thresholds) -> Verdict {
    let mut light = Light::Green;
    let mut why: Vec<String> = Vec::new();
    let samples = cur.samples();
    if cur.status == "skipped" {
        bump(Light::Yellow, format!("not run: {}", cur.note), &mut light, &mut why);
        return Verdict { light, reasons: why };
    }
    let clean = cur.clean();
    let noisy = samples.iter().filter(|r| r.noisy).count();
    if clean.is_empty() {
        let fatals: u32 = samples.iter().map(|r| r.fatals).sum();
        let extra = if fatals > 0 { format!("; {fatals} fatal line(s) seen, check the log and rerun") } else { String::new() };
        bump(Light::Yellow, format!("inconclusive: all {noisy} run(s) were noisy (machine busy){extra}"), &mut light, &mut why);
        return Verdict { light, reasons: why };
    }
    if noisy > 0 {
        why.push(format!("{noisy} of {} runs noisy, not counted", samples.len()));
    }
    let n = clean.len();
    let errors: Vec<&&StageResult> = clean.iter().filter(|r| r.status == "error").collect();
    if !errors.is_empty() {
        let l = if errors.len() * 2 > n { Light::Red } else { Light::Yellow };
        bump(l, format!("could not run in {} of {n}: {}", errors.len(), errors[0].note), &mut light, &mut why);
        if errors.len() == n {
            return Verdict { light, reasons: why };
        }
    }
    let failed: Vec<&&StageResult> = clean.iter().filter(|r| r.status == "fail").collect();
    if !failed.is_empty() {
        let l = if failed.len() * 2 > n { Light::Red } else { Light::Yellow };
        let what = if failed[0].failed.is_empty() { "scenario failed".to_string() } else { failed[0].failed.join(", ") };
        bump(l, format!("check failed in {} of {n}: {what}", failed.len()), &mut light, &mut why);
    }
    let fatals: u32 = clean.iter().map(|r| r.fatals).sum();
    if fatals > 0 {
        bump(Light::Red, format!("{fatals} fatal line(s) in the log"), &mut light, &mut why);
    }
    if base.is_empty() {
        why.push("no baseline yet".into());
        return Verdict { light, reasons: why };
    }
    if base.iter().all(|b| b.field_at.is_some()) && clean.iter().all(|r| r.field_at.is_none() && r.status == "pass") {
        bump(Light::Red, "field no longer reached (baseline reached it)".into(), &mut light, &mut why);
    }
    let values = |rs: &[&StageResult], f: fn(&StageResult) -> Option<f64>| rs.iter().filter_map(|r| f(r)).collect::<Vec<_>>();
    let has_cpu = load::compare(&values(base, |r| r.cpu_ms), &values(&clean, |r| r.cpu_ms)).map_or(false, |c| c.measured);
    let metrics: [(&str, fn(&StageResult) -> Option<f64>, bool, Light); 4] = [
        ("cpu_ms_per_frame", |r| r.cpu_ms, false, Light::Red),
        ("fps_mean", |r| r.fps_mean, true, if has_cpu { Light::Yellow } else { Light::Red }),
        ("fps_min", |r| r.fps_min, true, if has_cpu { Light::Yellow } else { Light::Red }),
        ("field_at_secs", |r| r.field_at, false, if has_cpu { Light::Yellow } else { Light::Red }),
    ];
    for (name, f, higher_better, worst) in metrics {
        let Some(c) = load::compare(&values(base, f), &values(&clean, f)) else { continue };
        let worse = if higher_better { -c.pct } else { c.pct };
        if worse < t.yellow_pct {
            continue;
        }
        let what = format!("{name} {:.1} -> {:.1} ({:+.0}%, spread {:.1})", c.base.median, c.new.median, c.pct, c.noise());
        if c.beyond {
            let l = if worse >= t.red_pct { worst } else { Light::Yellow };
            bump(l, what, &mut light, &mut why);
        } else if c.measured {
            why.push(format!("within noise: {what}"));
        } else {
            why.push(format!("unproven (one run a side, use --repeat): {name} {:.1} -> {:.1}", c.base.median, c.new.median));
        }
    }
    let hashes: Vec<&String> = base.iter().filter_map(|r| r.hash.as_ref()).collect();
    let now: Vec<&String> = clean.iter().filter_map(|r| r.hash.as_ref()).collect();
    if hashes.len() >= 2 && !now.is_empty() {
        if hashes.windows(2).all(|w| w[0] == w[1]) {
            if !now.contains(&hashes[0]) {
                bump(Light::Yellow, format!("last frame differs from a still baseline ({} -> {})", hashes[0], now[now.len() - 1]), &mut light, &mut why);
            }
        } else {
            why.push("last frame moves between baseline runs; not compared".into());
        }
    }
    Verdict { light, reasons: why }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok(fps: f64, cpu: f64, hash: &str) -> StageResult {
        StageResult { id: "s".into(), status: "pass".into(), fps_mean: Some(fps), fps_min: Some(fps), field_at: Some(20.0), cpu_ms: Some(cpu), hash: Some(hash.into()), ..Default::default() }
    }
    fn many(v: &[StageResult]) -> StageResult {
        crate::model::aggregate("s", v.to_vec())
    }
    fn refs(v: &[StageResult]) -> Vec<&StageResult> {
        v.iter().collect()
    }
    fn base() -> Vec<StageResult> {
        vec![ok(30.0, 20.0, "a"), ok(28.0, 20.6, "a"), ok(31.0, 19.8, "a")]
    }
    #[test]
    fn an_fps_swing_inside_the_spread_is_not_flagged() {
        // the farm's old red: fps min fell by half once, the other numbers held
        let b = vec![ok(29.5, 20.0, "a"), ok(20.0, 20.4, "b")];
        let cur = many(&[ok(20.2, 20.3, "c"), ok(29.0, 19.9, "d")]);
        let v = judge(&cur, &refs(&b), &Thresholds::default());
        assert_eq!(v.light, Light::Green, "{:?}", v.reasons);
        assert!(v.reasons.iter().any(|r| r.contains("within noise")) || v.reasons.iter().any(|r| r.contains("not compared")), "{:?}", v.reasons);
    }
    #[test]
    fn a_cpu_cost_beyond_the_spread_is_flagged() {
        let b = base();
        let t = Thresholds::default();
        let y = many(&[ok(30.0, 23.0, "a"), ok(29.0, 23.2, "a")]);
        assert_eq!(judge(&y, &refs(&b), &t).light, Light::Yellow);
        let r = many(&[ok(30.0, 30.0, "a"), ok(29.0, 30.2, "a")]);
        assert_eq!(judge(&r, &refs(&b), &t).light, Light::Red);
        // one run only: the spread is unknown, so it is reported and not flagged
        let one = judge(&ok(30.0, 30.0, "a"), &refs(&b), &t);
        assert_eq!(one.light, Light::Green);
        assert!(one.reasons[0].contains("unproven"), "{:?}", one.reasons);
    }
    #[test]
    fn noisy_runs_decide_nothing() {
        let t = Thresholds::default();
        let mut bad = ok(5.0, 60.0, "z");
        bad.noisy = true;
        bad.status = "fail".into();
        bad.fatals = 1;
        let v = judge(&many(&[bad.clone(), bad.clone()]), &refs(&base()), &t);
        assert_eq!(v.light, Light::Yellow);
        assert!(v.reasons[0].contains("inconclusive") && v.reasons[0].contains("fatal"));
        let v = judge(&many(&[bad, ok(30.0, 20.1, "a"), ok(29.0, 20.0, "a")]), &refs(&base()), &t);
        assert_eq!(v.light, Light::Green, "{:?}", v.reasons);
        assert!(v.reasons[0].contains("noisy"));
    }
    #[test]
    fn hash_is_compared_only_when_the_baseline_stayed_still() {
        let t = Thresholds::default();
        let v = judge(&ok(30.0, 20.0, "b"), &refs(&base()), &t);
        assert_eq!(v.light, Light::Yellow);
        assert!(v.reasons.iter().any(|r| r.contains("still baseline")));
        let moving = vec![ok(30.0, 20.0, "a"), ok(30.0, 20.0, "c")];
        assert_eq!(judge(&ok(30.0, 20.0, "b"), &refs(&moving), &t).light, Light::Green);
        assert_eq!(judge(&ok(30.0, 20.0, "b"), &refs(&moving[..1]), &t).light, Light::Green, "one baseline run proves nothing");
    }
    #[test]
    fn failures_and_gaps() {
        let t = Thresholds::default();
        let mut bad = ok(30.0, 20.0, "a");
        bad.status = "fail".into();
        bad.failed = vec!["no_fatal-0 (x)".into()];
        assert_eq!(judge(&bad, &[], &t).light, Light::Red);
        assert_eq!(judge(&many(&[bad.clone(), ok(30.0, 20.0, "a"), ok(30.0, 20.0, "a")]), &[], &t).light, Light::Yellow, "1 of 3 is not red");
        let mut lost = ok(30.0, 20.0, "a");
        lost.field_at = None;
        assert_eq!(judge(&lost, &refs(&base()), &t).light, Light::Red);
        let sk = StageResult { id: "s".into(), status: "skipped".into(), note: "budget".into(), ..Default::default() };
        assert_eq!(judge(&sk, &[], &t).light, Light::Yellow);
        let er = StageResult { id: "s".into(), status: "error".into(), ..Default::default() };
        assert_eq!(judge(&er, &[], &t).light, Light::Red);
        assert_eq!(judge(&ok(30.0, 20.0, "a"), &[], &t).light, Light::Green);
    }
}
