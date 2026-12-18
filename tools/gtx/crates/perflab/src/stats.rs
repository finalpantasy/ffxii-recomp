//! Frame-time statistics from dev-port samples (`elapsed ms \t frame count`), the same method as `ffxii-dev bench`.
use serde_json::{json, Value};

/// Frame times in ms, one per presented frame. The counter is polled much faster than it changes, so the
/// first answer showing each new count marks a frame; a jump of k frames counts as k frames of dt/k.
pub fn frame_times(samples: &[(f64, u64)]) -> Vec<f64> {
    let mut firsts: Vec<(f64, u64)> = vec![];
    for &(t, f) in samples {
        if firsts.last().map_or(true, |l| f > l.1) {
            firsts.push((t, f));
        }
    }
    let mut out = vec![];
    for w in firsts.windows(2) {
        let (dt, df) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        for _ in 0..df.min(10_000) {
            out.push(dt / df as f64);
        }
    }
    out
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    sorted[(((sorted.len() - 1) as f64) * p).round() as usize]
}

pub fn parse_tsv(t: &str) -> Vec<(f64, u64)> {
    t.lines().filter_map(|l| l.split_once('\t')).filter_map(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?))).collect()
}

/// Metrics object, or None with fewer than 30 frames.
pub fn metrics(samples: &[(f64, u64)]) -> Option<Value> {
    let ft = frame_times(samples);
    if ft.len() < 30 {
        return None;
    }
    let total: f64 = ft.iter().sum();
    let mut s = ft.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // 1% low: mean fps over the slowest 1% of frames.
    let n = (s.len() / 100).max(1);
    let worst: f64 = s[s.len() - n..].iter().sum::<f64>() / n as f64;
    Some(json!({
        "frames": ft.len(), "fps_mean": 1000.0 * ft.len() as f64 / total, "fps_low1": 1000.0 / worst,
        "frame_ms_p50": pct(&s, 0.5), "frame_ms_p95": pct(&s, 0.95), "frame_ms_p99": pct(&s, 0.99), "frame_ms_max": *s.last().unwrap(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steady_60() {
        let s: Vec<(f64, u64)> = (0..600).map(|i| (i as f64 * 1000.0 / 60.0, i)).collect();
        let m = metrics(&s).unwrap();
        assert!((m["fps_mean"].as_f64().unwrap() - 60.0).abs() < 0.01);
        assert!((m["frame_ms_p99"].as_f64().unwrap() - 16.667).abs() < 0.01);
    }
    #[test]
    fn hitch_shows_in_tail() {
        let mut s = vec![];
        let mut t = 0.0;
        for i in 0..1000u64 {
            t += if i % 100 == 99 { 50.0 } else { 10.0 };
            s.push((t, i));
        }
        let m = metrics(&s).unwrap();
        assert!(m["frame_ms_max"].as_f64().unwrap() > 49.0 && m["fps_low1"].as_f64().unwrap() < 25.0);
        assert!(m["frame_ms_p50"].as_f64().unwrap() < 10.5);
    }
    #[test]
    fn too_few_frames() {
        assert!(metrics(&[(0.0, 0), (10.0, 1)]).is_none());
    }
    #[test]
    fn dropped_frames_spread() {
        // 3 frames arrive between polls: counts as 3 frames of dt/3
        let ft = frame_times(&[(0.0, 0), (30.0, 3)]);
        assert_eq!(ft.len(), 3);
        assert!((ft[0] - 10.0).abs() < 1e-9);
    }
}
