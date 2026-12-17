//! gtx perfdiff: compare two profiles function by function or metric by metric.
//!
//! Inputs (auto-detected): hotprof text (`tools/hotprof`), JSON (the Spira `ST bench` shape or any
//! JSON: numeric leaves become dotted metric names; arrays of objects are keyed by their
//! `name`/`id`/`case`/`suite` field), and plain `name value` tables.
//! Usage: `gtx perfdiff BASE NEW [--threshold PCT] [--min-share V] [--top N] [--threads N]
//!   [--kinds owner,leaf,incl] [--higher-better a,b] [--metric pct|samples]`
//! Exit 1 when a regression beyond the threshold exists.
use gtx_core::{opt, positional, usage, Report};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub type Metrics = BTreeMap<String, f64>;

/// hotprof output: header thread lines give the rank (busiest first); each `== thread T, KIND`
/// section lists `pct samples name`. Names become `t<rank>.<kind>:<func>`, since thread ids differ per run.
pub fn parse_hotprof(text: &str, threads: usize, kinds: &[String], samples: bool) -> Metrics {
    let mut m = Metrics::new();
    let mut rank: Vec<String> = Vec::new();
    let mut cur: Option<(usize, String)> = None;
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("thread ") {
            // "thread 158092: CPU 11.0% of a core; samples 1142 busy of 4165 (27.4%)"
            if let Some((id, tail)) = rest.split_once(':') {
                let r = rank.len();
                rank.push(id.trim().to_string());
                if r < threads {
                    if let Some(c) = tail.trim().strip_prefix("CPU ").and_then(|s| s.split('%').next()) {
                        if let Ok(v) = c.trim().parse::<f64>() {
                            m.insert(format!("t{r}.cpu_pct"), v);
                        }
                    }
                }
            }
            continue;
        }
        if let Some(rest) = l.strip_prefix("== thread ") {
            // "158092, owner (top 30) =="
            let id = rest.split(',').next().unwrap_or("").trim();
            let kind = rest.split(',').nth(1).unwrap_or("").trim().split_whitespace().next().unwrap_or("");
            cur = rank
                .iter()
                .position(|x| x == id)
                .filter(|&r| r < threads && kinds.iter().any(|k| k == kind))
                .map(|r| (r, kind.to_string()));
            continue;
        }
        if let Some((r, kind)) = &cur {
            let mut it = l.splitn(3, char::is_whitespace);
            let (p, s, name) = (it.next().unwrap_or(""), it.next().unwrap_or("").trim(), it.next().unwrap_or("").trim());
            // splitn on a run of spaces yields empty pieces; re-split robustly.
            let toks: Vec<&str> = l.split_whitespace().collect();
            let _ = (p, s, name);
            if toks.len() >= 3 {
                if let (Some(p), Ok(s)) = (toks[0].strip_suffix('%').and_then(|x| x.parse::<f64>().ok()), toks[1].parse::<f64>()) {
                    let name = toks[2..].join(" ");
                    m.insert(format!("t{r}.{kind}:{name}"), if samples { s } else { p });
                }
            }
        }
    }
    m
}

fn key_of(v: &Value, i: usize) -> String {
    for k in ["name", "id", "case", "suite", "scene", "label"] {
        if let Some(s) = v.get(k).and_then(|x| x.as_str()) {
            return s.to_string();
        }
    }
    i.to_string()
}

pub fn flatten(prefix: &str, v: &Value, out: &mut Metrics) {
    let join = |k: &str| if prefix.is_empty() { k.to_string() } else { format!("{prefix}.{k}") };
    match v {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                out.insert(prefix.to_string(), f);
            }
        }
        Value::Object(o) => o.iter().for_each(|(k, x)| flatten(&join(k), x, out)),
        Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| flatten(&join(&key_of(x, i)), x, out)),
        _ => {}
    }
}

/// `name value` per line; `#` comments and unparseable lines are skipped; a trailing unit is dropped.
pub fn parse_table(text: &str) -> Metrics {
    let mut m = Metrics::new();
    for l in text.lines() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = l.split(|c: char| c.is_whitespace() || c == '=' || c == ',').filter(|s| !s.is_empty()).collect();
        if parts.len() >= 2 {
            let num = parts[1].trim_end_matches(|c: char| c.is_alphabetic() || c == '%');
            if let Ok(v) = num.parse::<f64>() {
                m.insert(parts[0].to_string(), v);
            }
        }
    }
    m
}

pub fn parse_any(text: &str, threads: usize, kinds: &[String], samples: bool) -> Result<Metrics, String> {
    let t = text.trim_start_matches('\u{feff}');
    if t.starts_with("hotprof:") {
        return Ok(parse_hotprof(t, threads, kinds, samples));
    }
    if t.trim_start().starts_with('{') || t.trim_start().starts_with('[') {
        let v: Value = serde_json::from_str(t).map_err(|e| e.to_string())?;
        let mut m = Metrics::new();
        flatten("", &v, &mut m);
        return Ok(m);
    }
    Ok(parse_table(t))
}

#[derive(Debug, Clone)]
pub struct Change {
    pub name: String,
    pub base: Option<f64>,
    pub new: Option<f64>,
    /// Signed percent change; None for new/removed metrics or a zero baseline.
    pub pct: Option<f64>,
}

pub struct Opts {
    pub threshold: f64,
    pub min_share: f64,
    pub higher_better: Vec<String>,
}

/// Returns (regressions, wins, count hidden as noise or below the minimum share).
pub fn compare(a: &Metrics, b: &Metrics, o: &Opts) -> (Vec<Change>, Vec<Change>, usize) {
    let (mut reg, mut win, mut quiet) = (Vec::new(), Vec::new(), 0usize);
    let names: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    for n in names {
        let (x, y) = (a.get(n).copied(), b.get(n).copied());
        let lname = n.to_lowercase();
        let hb = o.higher_better.iter().any(|s| !s.is_empty() && lname.contains(s));
        let big = x.unwrap_or(0.0).abs().max(y.unwrap_or(0.0).abs());
        if big < o.min_share {
            quiet += 1;
            continue;
        }
        let (pct, up) = match (x, y) {
            (Some(x), Some(y)) if x != 0.0 => (Some((y - x) / x.abs() * 100.0), y > x),
            (Some(x), Some(y)) => (None, y > x),
            (None, Some(_)) => (None, true),
            (Some(_), None) => (None, false),
            _ => continue,
        };
        match pct {
            Some(p) if p.abs() < o.threshold => {
                quiet += 1;
                continue;
            }
            None if x == y => continue,
            _ => {}
        }
        let worse = if hb { !up } else { up };
        let c = Change { name: n.clone(), base: x, new: y, pct };
        if worse {
            reg.push(c)
        } else {
            win.push(c)
        }
    }
    // Largest absolute move first: that is what shifts the profile.
    let mag = |c: &Change| (c.new.unwrap_or(0.0) - c.base.unwrap_or(0.0)).abs();
    reg.sort_by(|p, q| mag(q).partial_cmp(&mag(p)).unwrap_or(std::cmp::Ordering::Equal));
    win.sort_by(|p, q| mag(q).partial_cmp(&mag(p)).unwrap_or(std::cmp::Ordering::Equal));
    (reg, win, quiet)
}

fn jc(c: &Change) -> Value {
    json!({"name": c.name, "base": c.base, "new": c.new, "change_pct": c.pct.map(|p| (p * 100.0).round() / 100.0)})
}

pub fn run(args: &[String]) -> i32 {
    let valued = ["--threshold", "--min-share", "--top", "--threads", "--kinds", "--higher-better", "--metric", "--game"];
    let pos = positional(args, &valued);
    if pos.len() != 2 {
        return usage("perfdiff", "BASE NEW [--threshold PCT=5] [--min-share V=0] [--top N=20] [--threads N=2] [--kinds owner,leaf,incl] [--higher-better fps,..] [--metric pct|samples]");
    }
    let num = |n: &str, d: f64| opt(args, n).and_then(|s| s.parse::<f64>().ok()).unwrap_or(d);
    let top = num("--top", 20.0) as usize;
    let threads = num("--threads", 2.0) as usize;
    let kinds: Vec<String> = opt(args, "--kinds").unwrap_or_else(|| "owner,leaf".into()).split(',').map(|s| s.trim().to_string()).collect();
    let samples = opt(args, "--metric").as_deref() == Some("samples");
    let o = Opts {
        threshold: num("--threshold", 5.0),
        min_share: num("--min-share", 0.0),
        higher_better: opt(args, "--higher-better").unwrap_or_else(|| "fps,throughput,per_sec,ips,hz".into()).split(',').map(|s| s.trim().to_lowercase()).collect(),
    };
    let load = |p: &str| -> Result<Metrics, String> {
        let t = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
        parse_any(&t, threads, &kinds, samples).map_err(|e| format!("{p}: {e}"))
    };
    let (a, b) = match (load(&pos[0]), load(&pos[1])) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("gtx perfdiff: {e}");
            return gtx_core::USAGE;
        }
    };
    if a.is_empty() || b.is_empty() {
        eprintln!("gtx perfdiff: no metrics found in {}", if a.is_empty() { &pos[0] } else { &pos[1] });
        return gtx_core::USAGE;
    }
    let (reg, win, quiet) = compare(&a, &b, &o);
    let mut r = Report::new("perfdiff");
    r.summary = json!({
        "base": pos[0], "new": pos[1], "metrics_base": a.len(), "metrics_new": b.len(),
        "threshold_pct": o.threshold, "min_share": o.min_share,
        "regressions": reg.len(), "wins": win.len(), "within_noise_or_below_min": quiet,
        "wins_top": win.iter().take(top).map(jc).collect::<Vec<_>>(),
    });
    for c in reg.iter().take(top) {
        let msg = match (c.base, c.new, c.pct) {
            (Some(x), Some(y), Some(p)) => format!("{}: {x:.4} -> {y:.4} ({p:+.1}%)", c.name),
            (None, Some(y), _) => format!("{}: new ({y:.4})", c.name),
            (Some(x), None, _) => format!("{}: gone (was {x:.4})", c.name),
            (Some(x), Some(y), None) => format!("{}: {x:.4} -> {y:.4}", c.name),
            _ => c.name.clone(),
        };
        r.finding("regression", msg, jc(c));
    }
    r.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn o(t: f64, m: f64) -> Opts {
        Opts { threshold: t, min_share: m, higher_better: vec!["fps".into()] }
    }
    fn ko() -> Vec<String> {
        vec!["owner".to_string(), "leaf".to_string()]
    }
    const A: &str = "hotprof: pid 1\n\nthread 10: CPU 11.0% of a core; samples 100 busy of 400 (25.0%)\nthread 20: CPU 5.0% of a core; samples 50 busy of 400 (12.0%)\n\n== thread 10, owner (top 30) ==\n  4.00%      40  f_A\n  2.00%      20  f_B\n== thread 10, leaf (top 30) ==\n  1.00%      10  f_C\n== thread 20, owner (top 30) ==\n  3.00%      15  f_A\n";
    const B: &str = "hotprof: pid 2\n\nthread 99: CPU 12.0% of a core; samples 100 busy of 400 (25.0%)\nthread 20: CPU 5.0% of a core; samples 50 busy of 400 (12.0%)\n\n== thread 99, owner (top 30) ==\n  6.00%      60  f_A\n  1.00%      10  f_B\n  0.50%       5  f_N\n== thread 99, leaf (top 30) ==\n  1.00%      10  f_C\n== thread 20, owner (top 30) ==\n  3.00%      15  f_A\n";
    #[test]
    fn hotprof_ranks_threads_not_ids() {
        let a = parse_hotprof(A, 2, &ko(), false);
        let b = parse_hotprof(B, 2, &ko(), false);
        assert_eq!(a["t0.owner:f_A"], 4.0);
        assert_eq!(b["t0.owner:f_A"], 6.0);
        assert_eq!(a["t0.cpu_pct"], 11.0);
        assert_eq!(a["t1.owner:f_A"], 3.0);
        let s = parse_hotprof(A, 2, &ko(), true);
        assert_eq!(s["t0.owner:f_A"], 40.0);
    }
    #[test]
    fn regressions_wins_and_noise() {
        let (reg, win, quiet) = compare(&parse_hotprof(A, 2, &ko(), false), &parse_hotprof(B, 2, &ko(), false), &o(5.0, 0.0));
        let r: Vec<&str> = reg.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(reg[0].name, "t0.owner:f_A"); // biggest absolute move first
        assert!(r.contains(&"t0.owner:f_N")); // new function
        assert!(r.contains(&"t0.cpu_pct")); // 11 -> 12 is +9%
        assert_eq!(win.len(), 1);
        assert_eq!(win[0].name, "t0.owner:f_B");
        assert_eq!(quiet, 3); // t0 leaf f_C, t1 f_A, t1 cpu
    }
    #[test]
    fn min_share_hides_small() {
        let (reg, _, _) = compare(&parse_hotprof(A, 2, &ko(), false), &parse_hotprof(B, 2, &ko(), false), &o(5.0, 3.0));
        assert!(reg.iter().all(|c| c.name != "t0.owner:f_N"));
    }
    #[test]
    fn json_bench_and_higher_better() {
        let a: Value = serde_json::from_str(r#"{"suites":[{"name":"city","p50_ms":10.0,"p95_ms":20.0,"fps":100}]}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"suites":[{"name":"city","p50_ms":12.0,"p95_ms":19.5,"fps":80}]}"#).unwrap();
        let (mut ma, mut mb) = (Metrics::new(), Metrics::new());
        flatten("", &a, &mut ma);
        flatten("", &b, &mut mb);
        assert_eq!(ma["suites.city.p50_ms"], 10.0);
        let (reg, win, quiet) = compare(&ma, &mb, &o(5.0, 0.0));
        let r: Vec<&str> = reg.iter().map(|c| c.name.as_str()).collect();
        assert!(r.contains(&"suites.city.p50_ms") && r.contains(&"suites.city.fps"));
        assert!(win.is_empty());
        assert_eq!(quiet, 1); // p95 -2.5%
    }
    #[test]
    fn fps_gain_is_a_win() {
        let (reg, win, _) = compare(&parse_table("fps 60\n"), &parse_table("fps 90\n"), &o(5.0, 0.0));
        assert!(reg.is_empty());
        assert_eq!(win.len(), 1);
    }
    #[test]
    fn table_and_autodetect() {
        let m = parse_any("# c\nupdate 1.5ms\nrender = 2.0\nbad\n", 2, &[], false).unwrap();
        assert_eq!(m["update"], 1.5);
        assert_eq!(m["render"], 2.0);
        let (reg, win, _) = compare(&m, &parse_table("update 1.0\nrender 2.0\n"), &o(5.0, 0.0));
        assert!(reg.is_empty());
        assert_eq!(win.len(), 1);
    }
    #[test]
    fn removed_metric_is_win_new_is_regression() {
        let (reg, win, _) = compare(&parse_table("x 1\ny 2\n"), &parse_table("x 1\nz 3\n"), &o(5.0, 0.0));
        assert_eq!(reg[0].name, "z");
        assert_eq!(win[0].name, "y");
    }
}
