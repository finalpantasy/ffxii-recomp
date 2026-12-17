//! The comparison engine: two captures in, per-tick divergence out.
use crate::capture::{Capture, Snapshot};
use crate::regions::{Kind, Region};
use serde_json::{json, Value};
use std::path::Path;

pub struct Opts {
    /// Mean absolute error (fraction of 255) above which two frames differ.
    pub image_mean: f64,
    /// Fraction of pixels changed (channel off by more than 8) above which two frames differ.
    pub image_changed: f64,
    /// Compare frame images (they are one or two frames after the snapshot, so at different frame
    /// rates they are informational only).
    pub images: bool,
    /// Regions to compare; empty = all regions both captures hold.
    pub only: Vec<String>,
    /// Ticks with a snapshot on one side only count as divergence.
    pub missing_is_divergence: bool,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts { image_mean: 0.002, image_changed: 0.01, images: true, only: vec![], missing_is_divergence: false }
    }
}

pub struct RegionDiff {
    pub region: String,
    pub bytes_differ: usize,
    pub first_offset: usize,
    pub first_va: u64,
    pub a: String,
    pub b: String,
    /// Largest absolute f32 difference (f32 regions).
    pub max_abs: Option<f64>,
}

/// Compares two byte buffers of one region.
pub fn diff_region(r: &Region, a: &[u8], b: &[u8]) -> Option<RegionDiff> {
    if a.len() != b.len() {
        return Some(RegionDiff { region: r.name.clone(), bytes_differ: a.len().max(b.len()), first_offset: 0, first_va: r.va,
            a: format!("{} bytes", a.len()), b: format!("{} bytes", b.len()), max_abs: None });
    }
    let ignored = |o: usize| r.ignore.iter().any(|(s, l)| o >= *s && o < s + l);
    let mut n = 0;
    let mut first = None;
    let mut max_abs: Option<f64> = None;
    if r.kind == Kind::F32 && a.len() % 4 == 0 {
        for w in (0..a.len()).step_by(4) {
            if (w..w + 4).all(&ignored) || a[w..w + 4] == b[w..w + 4] {
                continue;
            }
            let (x, y) = (f32::from_le_bytes(a[w..w + 4].try_into().unwrap()), f32::from_le_bytes(b[w..w + 4].try_into().unwrap()));
            let d = (x as f64 - y as f64).abs();
            let within = x.is_finite() && y.is_finite() && d <= r.tol;
            if !within {
                n += 4;
                first.get_or_insert(w);
                if d.is_finite() {
                    max_abs = Some(max_abs.map_or(d, |m: f64| m.max(d)));
                }
            }
        }
    } else {
        for o in 0..a.len() {
            if a[o] != b[o] && !ignored(o) {
                n += 1;
                first.get_or_insert(o);
            }
        }
    }
    let f = first?;
    let show = |s: &[u8]| s[f..(f + 8).min(s.len())].iter().map(|x| format!("{x:02x}")).collect::<String>();
    Some(RegionDiff { region: r.name.clone(), bytes_differ: n, first_offset: f, first_va: r.va + f as u64, a: show(a), b: show(b), max_abs })
}

pub struct TickResult {
    pub tick: u64,
    pub status: &'static str, // same | diff | only_a | only_b
    pub mem: Vec<RegionDiff>,
    pub image: Option<Value>,
    pub image_differs: bool,
    pub audio_differs: bool,
    pub actual: (Option<u64>, Option<u64>),
}

fn load_ppm(dir: &Path, rel: &str) -> Result<gtx_scenario::image::Ppm, String> {
    let p = dir.join(rel);
    gtx_scenario::image::parse_ppm(&std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?)
}

fn compare_snap(regions: &[Region], a: &Snapshot, b: &Snapshot, dir_a: &Path, dir_b: &Path, o: &Opts) -> TickResult {
    let mut t = TickResult { tick: a.tick, status: "same", mem: vec![], image: None, image_differs: false, audio_differs: false, actual: (None, None) };
    for r in regions {
        if !o.only.is_empty() && !o.only.contains(&r.name) {
            continue;
        }
        if let (Some(x), Some(y)) = (a.mem.get(&r.name), b.mem.get(&r.name)) {
            if let Some(d) = diff_region(r, x, y) {
                t.mem.push(d);
            }
        }
    }
    t.actual = (a.actual, b.actual);
    if o.images {
        if let (Some(ia), Some(ib)) = (&a.image, &b.image) {
            match load_ppm(dir_a, ia).and_then(|x| load_ppm(dir_b, ib).and_then(|y| gtx_scenario::image::diff(&x, &y))) {
                Ok((mean, changed)) => {
                    t.image_differs = mean > o.image_mean || changed > o.image_changed;
                    t.image = Some(json!({"mean_error": mean, "changed_fraction": changed, "differs": t.image_differs}));
                }
                Err(e) => t.image = Some(json!({"error": e})),
            }
        }
    }
    if let (Some(x), Some(y)) = (&a.audio, &b.audio) {
        t.audio_differs = x != y;
    }
    if !t.mem.is_empty() || t.image_differs || t.audio_differs {
        t.status = "diff";
    }
    t
}

pub struct Outcome {
    pub ticks: Vec<TickResult>,
    pub json: Value,
    pub diverged: bool,
}

/// `dir_a`/`dir_b` are the folders the captures were loaded from (image paths are relative to them).
pub fn compare(a: &Capture, b: &Capture, dir_a: &Path, dir_b: &Path, o: &Opts) -> Outcome {
    // Regions: those both captures describe; the definition (kind, tolerance, ignores) comes from `a`.
    let regions: Vec<Region> = a.regions.iter().filter(|r| b.regions.iter().any(|x| x.name == r.name && x.len == r.len)).cloned().collect();
    let mut ticks: Vec<TickResult> = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.snaps.len() || j < b.snaps.len() {
        let (ta, tb) = (a.snaps.get(i).map(|s| s.tick), b.snaps.get(j).map(|s| s.tick));
        match (ta, tb) {
            (Some(x), Some(y)) if x == y => {
                ticks.push(compare_snap(&regions, &a.snaps[i], &b.snaps[j], dir_a, dir_b, o));
                i += 1;
                j += 1;
            }
            (Some(x), Some(y)) if x < y => {
                ticks.push(TickResult { tick: x, status: "only_a", mem: vec![], image: None, image_differs: false, audio_differs: false, actual: (None, None) });
                i += 1;
            }
            (Some(_), None) => {
                ticks.push(TickResult { tick: ta.unwrap(), status: "only_a", mem: vec![], image: None, image_differs: false, audio_differs: false, actual: (None, None) });
                i += 1;
            }
            _ => {
                ticks.push(TickResult { tick: tb.unwrap(), status: "only_b", mem: vec![], image: None, image_differs: false, audio_differs: false, actual: (None, None) });
                j += 1;
            }
        }
    }
    let compared: Vec<&TickResult> = ticks.iter().filter(|t| t.status == "same" || t.status == "diff").collect();
    let diverged_ticks: Vec<&&TickResult> = compared.iter().filter(|t| t.status == "diff").collect();
    let first = diverged_ticks.first().map(|t| {
        let channel = if !t.mem.is_empty() { "memory" } else if t.image_differs { "frame" } else { "audio" };
        let mut v = json!({"tick": t.tick, "channel": channel});
        if let Some(d) = t.mem.first() {
            v["region"] = json!(d.region);
            v["offset"] = json!(d.first_offset);
            v["va"] = json!(format!("0x{:X}", d.first_va));
            v["a"] = json!(d.a);
            v["b"] = json!(d.b);
        }
        v
    });
    // Per-region summary: how many compared ticks differed and the first tick.
    let mut per_region = serde_json::Map::new();
    for r in &regions {
        let hits: Vec<&TickResult> = compared.iter().copied().filter(|t| t.mem.iter().any(|d| d.region == r.name)).collect();
        per_region.insert(r.name.clone(), json!({"ticks_differing": hits.len(), "first_tick": hits.first().map(|t| t.tick),
            "max_abs_f32": hits.iter().flat_map(|t| t.mem.iter().filter(|d| d.region == r.name).filter_map(|d| d.max_abs)).fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))))}));
    }
    let missing = ticks.iter().filter(|t| t.status.starts_with("only")).count();
    let ticks_json: Vec<Value> = ticks
        .iter()
        .map(|t| {
            json!({"tick": t.tick, "status": t.status,
                "memory": t.mem.iter().map(|d| json!({"region": d.region, "bytes_differ": d.bytes_differ, "first_offset": d.first_offset,
                    "first_va": format!("0x{:X}", d.first_va), "a": d.a, "b": d.b, "max_abs_f32": d.max_abs})).collect::<Vec<_>>(),
                "actual_tick": [t.actual.0, t.actual.1], "frame": t.image, "audio_differs": t.audio_differs})
        })
        .collect();
    let diverged = !diverged_ticks.is_empty() || (o.missing_is_divergence && missing > 0);
    let json = json!({
        "a": {"side": a.side, "label": a.label, "fps": a.fps}, "b": {"side": b.side, "label": b.label, "fps": b.fps},
        "ticks_compared": compared.len(), "ticks_diverged": diverged_ticks.len(), "ticks_unmatched": missing,
        "first_divergence": first, "per_region": per_region, "ticks": ticks_json});
    Outcome { ticks, json, diverged }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Snapshot;

    fn cap(side: &str, snaps: Vec<(u64, Vec<u8>)>) -> Capture {
        let mut c = Capture { side: side.into(), ..Default::default() };
        c.regions.push(Region::new("kA", 0x1000, 4));
        for (t, m) in snaps {
            let mut s = Snapshot { tick: t, ..Default::default() };
            s.mem.insert("kA".into(), m);
            c.snaps.push(s);
        }
        c
    }

    #[test]
    fn identical_captures_pass() {
        let a = cap("a", vec![(1, vec![0, 0, 0, 0]), (2, vec![1, 0, 0, 0])]);
        let o = compare(&a, &a.clone(), Path::new("."), Path::new("."), &Opts::default());
        assert!(!o.diverged);
        assert_eq!(o.json["ticks_compared"], 2);
        assert!(o.json["first_divergence"].is_null());
    }

    #[test]
    fn first_divergence_is_earliest_tick() {
        let a = cap("a", vec![(1, vec![0; 4]), (2, vec![1, 0, 0, 0]), (3, vec![2, 0, 0, 0])]);
        let b = cap("b", vec![(1, vec![0; 4]), (2, vec![1, 0, 0, 0]), (3, vec![9, 0, 0, 5])]);
        let o = compare(&a, &b, Path::new("."), Path::new("."), &Opts::default());
        assert!(o.diverged);
        assert_eq!(o.json["first_divergence"]["tick"], 3);
        assert_eq!(o.json["first_divergence"]["offset"], 0);
        assert_eq!(o.json["per_region"]["kA"]["ticks_differing"], 1);
        assert_eq!(o.ticks[2].mem[0].bytes_differ, 2);
    }

    #[test]
    fn ignore_ranges_and_float_tolerance() {
        let mut r = Region::new("kF", 0, 8);
        r.ignore.push((0, 4));
        let a = [1u8, 2, 3, 4, 0, 0, 0, 0];
        let b = [9u8, 9, 9, 9, 0, 0, 0, 0];
        assert!(diff_region(&r, &a, &b).is_none());
        let mut f = Region::new("kM", 0, 4);
        f.kind = Kind::F32;
        f.tol = 0.01;
        let x = 1.0f32.to_le_bytes();
        let y = 1.005f32.to_le_bytes();
        assert!(diff_region(&f, &x, &y).is_none());
        let z = 1.5f32.to_le_bytes();
        let d = diff_region(&f, &x, &z).unwrap();
        assert!((d.max_abs.unwrap() - 0.5).abs() < 1e-6);
        // NaN never passes a tolerance
        let n = f32::NAN.to_le_bytes();
        assert!(diff_region(&f, &x, &n).is_some());
    }

    #[test]
    fn unmatched_ticks_reported() {
        let a = cap("a", vec![(1, vec![0; 4]), (2, vec![0; 4])]);
        let b = cap("b", vec![(2, vec![0; 4]), (3, vec![0; 4])]);
        let o = compare(&a, &b, Path::new("."), Path::new("."), &Opts::default());
        assert_eq!(o.json["ticks_compared"], 1);
        assert_eq!(o.json["ticks_unmatched"], 2);
        assert!(!o.diverged);
        let o2 = compare(&a, &b, Path::new("."), Path::new("."), &Opts { missing_is_divergence: true, ..Opts::default() });
        assert!(o2.diverged);
    }
}
