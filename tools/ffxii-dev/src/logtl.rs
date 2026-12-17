//! `timeline <game.log>`: a run log boiled down to what happened when. The recomp's logs carry
//! few timestamps, so the time axis comes from the lines that have one: `[quick] ... at X s`
//! and the shot lines `frame N (T s)`, which also give the frame rate between shots.

use std::collections::BTreeMap;

fn num_after(s: &str, key: &str) -> Option<f64> {
    let i = s.find(key)? + key.len();
    let t: String = s[i..].chars().skip_while(|c| *c == ' ').take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    t.parse().ok()
}

pub fn run(args: &[String]) -> Result<String, String> {
    let path = args.first().ok_or("timeline: usage: timeline <game.log> [--all]")?;
    let all = args.iter().any(|a| a == "--all");
    let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let text: String = String::from_utf8_lossy(&raw).replace('\0', "");
    let mut out = String::new();
    let mut last_t: Option<f64> = None;
    let mut frames: Vec<(f64, f64)> = Vec::new(); // (frame, seconds)
    let mut events: Vec<(Option<f64>, String)> = Vec::new();
    let mut tags: BTreeMap<String, u32> = BTreeMap::new();
    let (mut fatals, mut warns) = (0, BTreeMap::<String, u32>::new());
    for line in text.lines() {
        // Interleaved writers can glue a "frame N (T s)" shot line onto another line.
        if let Some(p) = line.find("frame ") {
            let rest = &line[p + 6..];
            if let (Some(n), Some(t)) = (
                rest.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()),
                rest.find('(').and_then(|q| num_after(&rest[q..], "(")),
            ) {
                if rest.contains(" s)") {
                    frames.push((n, t));
                    last_t = Some(t);
                    events.push((Some(t), format!("shot at frame {n:.0}")));
                }
            }
        }
        if let Some(tag) = line.strip_prefix('[').and_then(|l| l.split(']').next()) {
            if tag.len() < 20 {
                *tags.entry(tag.to_string()).or_default() += 1;
            }
        }
        let low = line.to_lowercase();
        if line.starts_with("[quick]") {
            if let Some(t) = num_after(line, " at ") {
                last_t = Some(t);
            }
            events.push((last_t, line.trim().to_string()));
        } else if low.contains("fatal") || low.contains("unimplemented") || low.contains("access violation") {
            fatals += 1;
            events.push((last_t, format!("!! {}", line.trim().chars().take(160).collect::<String>())));
        } else if line.starts_with("[save] written") || line.starts_with("[mods]") || low.contains("load failed") || line.starts_with("[native]") {
            events.push((last_t, line.trim().chars().take(160).collect()));
        } else if let Some(w) = line.strip_prefix("warning:") {
            let k: String = w.trim().chars().take(60).collect();
            *warns.entry(k).or_default() += 1;
        }
    }
    out.push_str(&format!("# Timeline of {path}\n\n## Events (time = last known second)\n"));
    let mut shown = 0;
    for (t, e) in &events {
        if !all && e.starts_with("shot at") {
            continue;
        }
        out.push_str(&format!("{:>7}  {e}\n", t.map_or("-".into(), |t| format!("{t:.1} s"))));
        shown += 1;
        if shown > 80 && !all {
            out.push_str("   ... (--all for everything)\n");
            break;
        }
    }
    if frames.len() >= 2 {
        out.push_str("\n## Frame rate between shots\n");
        let mut rates = Vec::new();
        for w in frames.windows(2) {
            let dt = w[1].1 - w[0].1;
            if dt > 0.0 {
                let r = (w[1].0 - w[0].0) / dt;
                rates.push(r);
                out.push_str(&format!("{:>7.1} s -> {:>6.1} s  {:>6.1} fps\n", w[0].1, w[1].1, r));
            }
        }
        if !rates.is_empty() {
            let mean = rates.iter().sum::<f64>() / rates.len() as f64;
            let min = rates.iter().cloned().fold(f64::MAX, f64::min);
            let max = rates.iter().cloned().fold(0.0, f64::max);
            out.push_str(&format!("mean {mean:.1}, min {min:.1}, max {max:.1} fps over {} intervals\n", rates.len()));
        }
    } else {
        out.push_str("\n(no shot lines with frame numbers, so no frame rates)\n");
    }
    out.push_str(&format!("\n## Problems\nfatal/unimplemented/access-violation lines: {fatals}\n"));
    if !warns.is_empty() {
        let mut w: Vec<_> = warns.into_iter().collect();
        w.sort_by(|a, b| b.1.cmp(&a.1));
        out.push_str("top warnings:\n");
        for (k, n) in w.iter().take(8) {
            out.push_str(&format!("  {n:>4} x {k}\n"));
        }
    }
    let mut t: Vec<_> = tags.into_iter().collect();
    t.sort_by(|a, b| b.1.cmp(&a.1));
    out.push_str(&format!("\nlog tags: {}\n", t.iter().take(10).map(|(k, n)| format!("[{k}] {n}")).collect::<Vec<_>>().join(", ")));
    Ok(out)
}
