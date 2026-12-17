//! Turns a parsed capture into the report model: passes with roles, render-target groups,
//! shader and constant-buffer tables, and consistency findings.
use crate::model::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Names and roles an adapter or the user supplies; every map may be empty.
#[derive(Default, Debug, Clone)]
pub struct Labels {
    /// shader hash (upper case) -> name
    pub shaders: BTreeMap<String, String>,
    /// "WxH" render-target size -> role (for example the shadow atlas)
    pub target_roles: BTreeMap<String, String>,
    /// constant-buffer byte size -> name
    pub cb_sizes: BTreeMap<u64, String>,
}

pub struct Analysis {
    pub model: Value,
    pub findings: Vec<(String, String, Value)>,
    pub summary: Value,
}

fn kind_of(p: &Pass, l: &Labels) -> String {
    if !p.name.is_empty() {
        return p.name.clone();
    }
    if let Some(r) = l.target_roles.get(&format!("{}x{}", p.target.w, p.target.h)) {
        return r.clone();
    }
    if p.dispatches > 0 {
        return "compute".into();
    }
    if p.draws == 0 && p.clears > 0 {
        return "clear".into();
    }
    if p.rts == 0 {
        return "depth-only".into();
    }
    // A single full-screen triangle (3 vertices over the whole target) is a post or resolve pass.
    let full = p.draws <= 2
        && p.details.iter().any(|d| {
            d.contains(" n 3 ") && d.split_whitespace().nth(2).map_or(false, |s| s == format!("{}x{}", p.target.w, p.target.h))
        });
    if full {
        return "fullscreen".into();
    }
    "draw".into()
}

fn signature(f: &Frame) -> String {
    f.passes.iter().map(|p| format!("{}|{}|{}|{}|{}", p.target.label(), p.vs, p.ps, p.draws, p.clears)).collect::<Vec<_>>().join(";")
}

pub fn analyze(cap: &Capture, labels: &Labels, only: Option<usize>) -> Analysis {
    let mut findings: Vec<(String, String, Value)> = Vec::new();
    let mut frames = Vec::new();
    let mut prev_sig: Option<String> = None;
    for (fi, f) in cap.frames.iter().enumerate() {
        if let Some(o) = only {
            if o != fi {
                continue;
            }
        }
        let sig = signature(f);
        let stable = prev_sig.as_deref() == Some(sig.as_str());
        prev_sig = Some(sig);
        let mut targets: BTreeMap<String, (Vec<usize>, u32)> = BTreeMap::new();
        let mut shaders: BTreeMap<(String, &'static str), (Vec<usize>, u32, bool)> = BTreeMap::new();
        let mut cbs: BTreeMap<(u64, String), Vec<usize>> = BTreeMap::new();
        let mut passes = Vec::new();
        let (mut disp, mut clears, mut empty, mut unhashed) = (0, 0, 0, 0);
        for p in &f.passes {
            let label = format!("{} ds {}", p.target.label(), p.depth.as_ref().map_or("-".into(), |d| d.label()));
            let e = targets.entry(label.clone()).or_default();
            e.0.push(p.index);
            e.1 += p.draws;
            for (h, stage) in [(&p.vs, "vs"), (&p.ps, "ps")] {
                if !h.is_empty() {
                    let s = shaders.entry((h.clone(), stage)).or_default();
                    s.0.push(p.index);
                    s.1 += p.draws;
                    s.2 |= stage == "ps" && p.nps > 1;
                }
            }
            for c in &p.cbs {
                cbs.entry((c.size, c.owner.clone())).or_default().push(p.index);
            }
            disp += p.dispatches;
            clears += p.clears;
            if p.draws == 0 && p.dispatches == 0 && p.clears == 0 {
                empty += 1;
            }
            if p.draws > 0 && p.vs.is_empty() {
                unhashed += 1;
            }
            let sh = |h: &String| if h.is_empty() { Value::Null } else { json!({"hash": h, "name": labels.shaders.get(h)}) };
            passes.push(json!({
                "index": p.index, "kind": kind_of(p, labels), "target": target_json(&p.target), "rts": p.rts,
                "depth": p.depth.as_ref().map(target_json), "group": label,
                "draws": p.draws, "dispatches": p.dispatches, "clears": p.clears,
                "vs": sh(&p.vs), "ps": sh(&p.ps), "ps_count": p.nps, "details": p.details,
                "buffers": p.cbs.iter().map(|c| json!({"slot": c.slot, "size": c.size, "owner": c.owner,
                    "name": labels.cb_sizes.get(&c.size)})).collect::<Vec<_>>(),
            }));
        }
        let draws = f.draws();
        if let Some(c) = f.claimed_passes {
            if c != f.passes.len() {
                findings.push(("count-mismatch".into(), format!("frame {fi}: header says {c} passes, parsed {}", f.passes.len()), json!({"frame": fi})));
            }
        }
        if let Some(c) = f.claimed_draws {
            if c != draws {
                findings.push(("count-mismatch".into(), format!("frame {fi}: header says {c} draws, passes add up to {draws}"), json!({"frame": fi})));
            }
        }
        if unhashed > 0 {
            findings.push((
                "unhashed-draws".into(),
                format!("frame {fi}: {unhashed} passes draw with no vertex shader hash (shader created before the log was armed?)"),
                json!({"frame": fi, "passes": unhashed}),
            ));
        }
        let top = |m: &BTreeMap<String, (Vec<usize>, u32)>| -> Vec<Value> {
            let mut v: Vec<_> = m.iter().collect();
            v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then(a.0.cmp(b.0)));
            v.into_iter().map(|(k, (p, d))| json!({"target": k, "passes": p, "draws": d})).collect()
        };
        let mut sh_rows: Vec<Value> = shaders
            .iter()
            .map(|((h, st), (p, d, partial))| json!({"hash": h, "stage": st, "name": labels.shaders.get(h), "passes": p, "draws": d, "draws_partial": partial}))
            .collect();
        sh_rows.sort_by(|a, b| b["draws"].as_u64().cmp(&a["draws"].as_u64()));
        frames.push(json!({
            "ordinal": fi, "frame": f.frame,
            "stats": {"passes": f.passes.len(), "draws": draws, "dispatches": disp, "clears": clears,
                      "empty_passes": empty, "targets": targets.len(), "shaders": shaders.len(), "same_as_previous": stable},
            "passes": passes, "targets": top(&targets), "shaders": sh_rows,
            "buffers": cbs.iter().map(|((s, o), p)| json!({"size": s, "owner": o, "name": labels.cb_sizes.get(s), "passes": p})).collect::<Vec<_>>(),
        }));
    }
    let cb = &cap.cbscan;
    let mut by_size: BTreeMap<u64, (u64, Vec<Value>)> = BTreeMap::new();
    for (sz, n) in &cb.uploads {
        by_size.entry(*sz).or_default().0 = *n;
    }
    for (bind, size, off, kind, n) in &cb.hits {
        by_size.entry(*size).or_default().1.push(json!({"bind": bind, "offset": off, "kind": kind, "count": n}));
    }
    let cb_owners: Vec<Value> = by_size
        .iter()
        .map(|(s, (n, hits))| json!({"size": s, "uploads": n, "name": labels.cb_sizes.get(s), "contents": hits}))
        .collect();
    let dumps: Vec<Value> = cap
        .dumps
        .iter()
        .map(|d| json!({"index": d.index, "w": d.w, "h": d.h, "format": d.fmt, "samples": d.samples, "percent_not_black": d.percent_not_black, "max": d.max, "file": d.file}))
        .collect();
    let model = json!({
        "format": "gtx-framegraph-report/1", "sources": cap.sources,
        "frames": frames, "render_target_dumps": dumps,
        "constant_buffer_scan": {"frames": cb.frames, "sizes": cb_owners},
    });
    let pick = frames_summary(&model);
    Analysis { model, findings, summary: pick }
}

fn frames_summary(m: &Value) -> Value {
    let fr = m["frames"].as_array().cloned().unwrap_or_default();
    json!({
        "frames": fr.len(),
        "per_frame": fr.iter().map(|f| f["stats"].clone()).collect::<Vec<_>>(),
        "render_target_dumps": m["render_target_dumps"].as_array().map_or(0, |a| a.len()),
        "constant_buffer_sizes": m["constant_buffer_scan"]["sizes"].as_array().map_or(0, |a| a.len()),
    })
}
