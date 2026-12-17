//! gtx savediff: decode two saves with a layout file and list changed fields by name.
//!
//! Usage: `gtx savediff A B --layout L.json [--raw] [--only PREFIX] [--limit N] [--no-unmapped]`
//!
//! A layout is JSON: `containers` (steps that turn the file into the plain block, applied in
//! order) and `fields` (what lives where in the block). See README.md and
//! `games/ffxii-save-layout.json`. `--raw` skips the containers (input already decoded).
use gtx_core::{flag, opt, positional, usage, Report};
use serde_json::{json, Value};

mod container;
mod layout;
pub use container::decode;
pub use layout::{expand, Field, Layout};

const VALUED: &[&str] = &["--layout", "--only", "--limit", "--game"];

pub fn run(args: &[String]) -> i32 {
    let pos = positional(args, VALUED);
    let Some(lp) = opt(args, "--layout") else {
        return usage("savediff", "usage: savediff A B --layout L.json [--raw] [--only PREFIX] [--limit N] [--no-unmapped]");
    };
    if pos.len() != 2 {
        return usage("savediff", "need exactly two save files: savediff A B --layout L.json");
    }
    let layout = match std::fs::read_to_string(&lp).map_err(|e| format!("{lp}: {e}")).and_then(|t| Layout::parse(&t)) {
        Ok(l) => l,
        Err(e) => return usage("savediff", &e),
    };
    let raw = flag(args, "--raw");
    let mut blocks = Vec::new();
    for p in &pos {
        let bytes = match std::fs::read(p) {
            Ok(b) => b,
            Err(e) => return usage("savediff", &format!("{p}: {e}")),
        };
        let block = if raw { Ok(bytes) } else { decode(&layout.containers, &bytes) };
        match block {
            Ok(b) => blocks.push(b),
            Err(e) => return usage("savediff", &format!("{p}: {e}")),
        }
    }
    let only = opt(args, "--only");
    let limit = opt(args, "--limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(usize::MAX);
    let mut rep = diff(&layout, &blocks[0], &blocks[1], only.as_deref(), limit, !flag(args, "--no-unmapped"));
    rep.summary["a"] = json!(file_name(&pos[0]));
    rep.summary["b"] = json!(file_name(&pos[1]));
    rep.finish()
}

fn file_name(p: &str) -> String {
    std::path::Path::new(p).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Compare two decoded blocks field by field.
pub fn diff(layout: &Layout, a: &[u8], b: &[u8], only: Option<&str>, limit: usize, unmapped: bool) -> Report {
    let mut rep = Report::new("savediff");
    let fields = expand(&layout.fields);
    let mut covered = vec![false; a.len().max(b.len())];
    let (mut changed, mut skipped, mut emitted) = (0usize, 0usize, 0usize);
    if a.len() != b.len() {
        rep.finding("size", format!("block sizes differ: {} vs {} bytes", a.len(), b.len()), json!({"a": a.len(), "b": b.len()}));
    }
    for f in &fields {
        let end = f.offset + f.len;
        if end > a.len() || end > b.len() {
            skipped += 1;
            continue;
        }
        for c in &mut covered[f.offset..end] {
            *c = true;
        }
        if a[f.offset..end] == b[f.offset..end] {
            continue;
        }
        changed += 1;
        if only.map_or(false, |o| !f.name.starts_with(o)) || emitted >= limit {
            continue;
        }
        emitted += 1;
        let (va, vb) = (f.value(&a[f.offset..end]), f.value(&b[f.offset..end]));
        let mut d = json!({"field": f.name, "offset": format!("{:#x}", f.offset), "type": f.ty, "a": va.0, "b": vb.0});
        if let (Some(la), Some(lb)) = (&va.1, &vb.1) {
            d["a_label"] = json!(la);
            d["b_label"] = json!(lb);
        }
        if let Some(dl) = f.delta(&a[f.offset..end], &b[f.offset..end]) {
            d["delta"] = json!(dl);
        }
        rep.finding("changed", format!("{}: {} -> {}", f.name, va.2, vb.2), d);
    }
    let n = a.len().min(b.len());
    let mut total_unmapped = 0usize;
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for i in 0..n {
        if a[i] != b[i] && !covered[i] {
            total_unmapped += 1;
            match ranges.last_mut() {
                Some(r) if i <= r.1 + 8 => r.1 = i + 1,
                _ => ranges.push((i, i + 1)),
            }
        }
    }
    if unmapped && total_unmapped > 0 {
        let list: Vec<Value> = ranges.iter().take(50).map(|r| json!({"offset": format!("{:#x}", r.0), "len": r.1 - r.0})).collect();
        rep.finding("unmapped", format!("{total_unmapped} changed bytes outside every named field, in {} ranges", ranges.len()), json!({"bytes": total_unmapped, "ranges": ranges.len(), "first_ranges": list}));
    }
    rep.summary["fields_defined"] = json!(fields.len());
    rep.summary["fields_changed"] = json!(changed);
    rep.summary["fields_out_of_range"] = json!(skipped);
    rep.summary["unmapped_changed_bytes"] = json!(total_unmapped);
    rep.summary["block_len_a"] = json!(a.len());
    rep.summary["block_len_b"] = json!(b.len());
    rep
}

#[cfg(test)]
mod tests;
