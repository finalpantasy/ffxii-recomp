//! Judge one stage result against its baseline: green / yellow / red with plain reasons.
//! Fps and field-time moves go through `gtx_perfdiff::compare` (the same threshold logic as `gtx perfdiff`).
use crate::model::{Light, StageResult, Verdict};
use gtx_perfdiff::{compare, Opts};

pub struct Thresholds {
    /// Fps drop or field-time rise (percent) that turns a stage yellow.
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

pub fn judge(cur: &StageResult, base: Option<&StageResult>, t: &Thresholds) -> Verdict {
    let mut light = Light::Green;
    let mut why: Vec<String> = Vec::new();
    match cur.status.as_str() {
        "skipped" => {
            bump(Light::Yellow, format!("not run: {}", cur.note), &mut light, &mut why);
            return Verdict { light, reasons: why };
        }
        "error" => {
            bump(Light::Red, format!("could not run: {}", cur.note), &mut light, &mut why);
            return Verdict { light, reasons: why };
        }
        "fail" => {
            for f in &cur.failed {
                bump(Light::Red, format!("check failed: {f}"), &mut light, &mut why);
            }
            if cur.failed.is_empty() {
                bump(Light::Red, "scenario failed".into(), &mut light, &mut why);
            }
        }
        _ => {}
    }
    if cur.fatals > 0 && cur.status != "fail" {
        bump(Light::Red, format!("{} fatal line(s) in the log", cur.fatals), &mut light, &mut why);
    }
    let Some(b) = base else {
        why.push("no baseline yet".into());
        return Verdict { light, reasons: why };
    };
    if b.field_at.is_some() && cur.field_at.is_none() && cur.status == "pass" {
        bump(Light::Red, "field no longer reached (baseline reached it)".into(), &mut light, &mut why);
    }
    let o = Opts { threshold: t.yellow_pct, min_share: 0.0, higher_better: vec!["fps".into()] };
    let (reg, _wins, _) = compare(&b.metrics(), &cur.metrics(), &o);
    for c in reg {
        let (Some(x), Some(y), Some(p)) = (c.base, c.new, c.pct) else { continue };
        let l = if p.abs() >= t.red_pct { Light::Red } else { Light::Yellow };
        bump(l, format!("{} {:.1} -> {:.1} ({:+.0}%)", c.name, x, y, p), &mut light, &mut why);
    }
    if let (Some(a), Some(h)) = (&b.hash, &cur.hash) {
        if a != h {
            bump(Light::Yellow, format!("last frame differs from baseline ({a} -> {h})"), &mut light, &mut why);
        }
    }
    Verdict { light, reasons: why }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok(fps: f64, field: f64, hash: &str) -> StageResult {
        StageResult { id: "s".into(), status: "pass".into(), fps_mean: Some(fps), fps_min: Some(fps), field_at: Some(field), hash: Some(hash.into()), ..Default::default() }
    }
    #[test]
    fn same_is_green() {
        let v = judge(&ok(60.0, 20.0, "a"), Some(&ok(60.0, 20.0, "a")), &Thresholds::default());
        assert_eq!(v.light, Light::Green);
    }
    #[test]
    fn fps_drop_yellow_then_red() {
        let t = Thresholds::default();
        assert_eq!(judge(&ok(52.0, 20.0, "a"), Some(&ok(60.0, 20.0, "a")), &t).light, Light::Yellow);
        assert_eq!(judge(&ok(30.0, 20.0, "a"), Some(&ok(60.0, 20.0, "a")), &t).light, Light::Red);
        assert_eq!(judge(&ok(90.0, 20.0, "a"), Some(&ok(60.0, 20.0, "a")), &t).light, Light::Green);
    }
    #[test]
    fn slower_field_is_yellow_hash_yellow() {
        let t = Thresholds::default();
        assert_eq!(judge(&ok(60.0, 23.0, "a"), Some(&ok(60.0, 20.0, "a")), &t).light, Light::Yellow);
        let v = judge(&ok(60.0, 20.0, "b"), Some(&ok(60.0, 20.0, "a")), &t);
        assert_eq!(v.light, Light::Yellow);
        assert!(v.reasons[0].contains("differs"));
    }
    #[test]
    fn failures_and_gaps() {
        let t = Thresholds::default();
        let mut bad = ok(60.0, 20.0, "a");
        bad.status = "fail".into();
        bad.failed = vec!["no_fatal-0 (x)".into()];
        assert_eq!(judge(&bad, None, &t).light, Light::Red);
        let mut lost = ok(60.0, 20.0, "a");
        lost.field_at = None;
        assert_eq!(judge(&lost, Some(&ok(60.0, 20.0, "a")), &t).light, Light::Red);
        let sk = StageResult { id: "s".into(), status: "skipped".into(), note: "budget".into(), ..Default::default() };
        assert_eq!(judge(&sk, None, &t).light, Light::Yellow);
        let er = StageResult { id: "s".into(), status: "error".into(), ..Default::default() };
        assert_eq!(judge(&er, None, &t).light, Light::Red);
        assert_eq!(judge(&ok(60.0, 20.0, "a"), None, &t).light, Light::Green);
    }
}
