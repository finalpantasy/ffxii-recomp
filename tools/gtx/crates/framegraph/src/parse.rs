//! Readers: the recomp's text logs (`[passlog]`, `[cbscan]`, `rt N:` dump lines) and the
//! generic JSON capture (`gtx-framegraph/1`, see the README) for engines without a text log.
use crate::model::*;
use serde_json::Value;

fn parse_target(s: &str) -> Option<Target> {
    // "1024x576/28"
    let (dim, fmt) = s.split_once('/')?;
    let (w, h) = dim.split_once('x')?;
    let f: u32 = fmt.parse().ok()?;
    Some(Target { w: w.parse().ok()?, h: h.parse().ok()?, fmt: dxgi_name(f) })
}

fn hash_or_empty(s: &str) -> String {
    if s.chars().all(|c| c == '0') {
        String::new()
    } else {
        s.to_ascii_uppercase()
    }
}

/// Parses every recognised line of a text log into `cap`. Unknown lines are skipped, and a marker
/// may sit in the middle of a line (the game's own stderr text is sometimes glued in front).
pub fn parse_text(text: &str, source: &str, cap: &mut Capture) {
    cap.sources.push(source.to_string());
    let mut cur: Option<usize> = None; // index of the frame being filled
    for line in text.lines() {
        if let Some(p) = line.find("[passlog]") {
            let rest = &line[p + 9..];
            if let Some(h) = rest.trim_start().strip_prefix("frame ") {
                // "frame 1: 7 passes, 5 draws"
                let mut fr = Frame::default();
                let (n, tail) = h.split_once(':').unwrap_or((h, ""));
                fr.frame = n.trim().parse().unwrap_or(0);
                let t: Vec<&str> = tail.split_whitespace().collect();
                if t.len() >= 4 {
                    fr.claimed_passes = t[0].parse().ok();
                    fr.claimed_draws = t[2].parse().ok();
                }
                cap.frames.push(fr);
                cur = Some(cap.frames.len() - 1);
                continue;
            }
            let Some(fi) = cur else { continue };
            let toks: Vec<&str> = rest.split_whitespace().collect();
            if toks.is_empty() {
                continue;
            }
            let frame = &mut cap.frames[fi];
            if rest.starts_with("    ") || toks[0] == "vp" {
                if let Some(p) = frame.passes.last_mut() {
                    p.details.push(rest.trim().to_string());
                }
                continue;
            }
            // "f1 p01 ..."
            if toks.len() < 3 || !toks[0].starts_with('f') || !toks[1].starts_with('p') {
                continue;
            }
            let idx: usize = toks[1][1..].parse().unwrap_or(usize::MAX);
            match toks[2] {
                "rt" => frame.passes.push(parse_pass(idx, &toks)),
                // Documented extensions (README, "Capture text format"): per-pass buffers and names.
                "cb" => {
                    if let Some(p) = frame.passes.iter_mut().find(|p| p.index == idx) {
                        p.cbs.push(parse_cb(&toks[3..]));
                    }
                }
                "name" => {
                    if let Some(p) = frame.passes.iter_mut().find(|p| p.index == idx) {
                        p.name = toks[3..].join(" ");
                    }
                }
                _ => {}
            }
            continue;
        }
        if let Some(p) = line.find("[cbscan]") {
            parse_cbscan(&line[p + 8..], &mut cap.cbscan);
            continue;
        }
        if let Some(d) = parse_dump(line) {
            cap.dumps.push(d);
        }
    }
}

fn parse_pass(index: usize, t: &[&str]) -> Pass {
    // f1 p01 rt 1 1024x576/28 ds 1024x576/44 draws 1 disp 0 clears 0 vs H ps H nps 1
    let mut p = Pass { index, ..Default::default() };
    let get = |k: &str| t.iter().position(|x| *x == k).and_then(|i| t.get(i + 1)).copied();
    p.rts = get("rt").and_then(|v| v.parse().ok()).unwrap_or(0);
    if let Some(i) = t.iter().position(|x| *x == "rt") {
        p.target = t.get(i + 2).and_then(|s| parse_target(s)).unwrap_or_default();
    }
    p.depth = get("ds").and_then(parse_target);
    p.draws = get("draws").and_then(|v| v.parse().ok()).unwrap_or(0);
    p.dispatches = get("disp").and_then(|v| v.parse().ok()).unwrap_or(0);
    p.clears = get("clears").and_then(|v| v.parse().ok()).unwrap_or(0);
    p.vs = get("vs").map(hash_or_empty).unwrap_or_default();
    p.ps = get("ps").map(hash_or_empty).unwrap_or_default();
    p.nps = get("nps").and_then(|v| v.parse().ok()).unwrap_or(0);
    p
}

fn parse_cb(t: &[&str]) -> Cb {
    // slot 0 size 928 [hash H] owner view block text...
    let mut c = Cb::default();
    let mut i = 0;
    while i < t.len() {
        match t[i] {
            "slot" => c.slot = t.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(-1),
            "size" => c.size = t.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0),
            "hash" => c.hash = t.get(i + 1).map(|s| s.to_string()).unwrap_or_default(),
            "owner" => {
                c.owner = t[i + 1..].join(" ");
                break;
            }
            _ => {}
        }
        i += 2;
    }
    c
}

fn parse_cbscan(rest: &str, out: &mut CbScan) {
    let t: Vec<&str> = rest.split_whitespace().collect();
    // "300 frames; uploads by size: 16:6938 32:592"
    if t.len() >= 5 && t[1] == "frames;" {
        out.frames = t[0].parse().unwrap_or(out.frames);
        for kv in &t[5..] {
            if let Some((s, c)) = kv.split_once(':') {
                if let (Ok(s), Ok(c)) = (s.parse::<u64>(), c.parse::<u64>()) {
                    match out.uploads.iter_mut().find(|u| u.0 == s) {
                        Some(u) => u.1 += c,
                        None => out.uploads.push((s, c)),
                    }
                }
            }
        }
        return;
    }
    // "  bind 0x1 size 192 off 0x14 view-row0 x151"
    if t.len() >= 7 && t[0] == "bind" && t[2] == "size" && t[4] == "off" {
        let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok();
        let (Some(bind), Some(size), Some(off)) = (hex(t[1]), t[3].parse::<u64>().ok(), hex(t[5])) else { return };
        let count: u64 = t.last().and_then(|x| x.strip_prefix('x')).and_then(|x| x.parse().ok()).unwrap_or(0);
        let kind = t[6..t.len() - 1].join(" ");
        match out.hits.iter_mut().find(|h| h.0 == bind as u32 && h.1 == size && h.2 == off && h.3 == kind) {
            Some(h) => h.4 += count,
            None => out.hits.push((bind as u32, size, off, kind, count)),
        }
    }
}

fn parse_dump(line: &str) -> Option<Dump> {
    // "warning: rt 1: 3072x1024 format 28 samples 1, 100.0% not black, mean ..., max 1 1 1, nonfinite 0 -> rt-001.ppm"
    let p = line.find(" rt ")?;
    let rest = &line[p + 4..];
    let (n, tail) = rest.split_once(": ")?;
    let index: u32 = n.parse().ok()?;
    let t: Vec<&str> = tail.split_whitespace().collect();
    let (w, h) = t.first()?.split_once('x')?;
    let fmt: u32 = t.get(2)?.parse().ok()?;
    let samples: u32 = t.get(4)?.trim_end_matches(',').parse().ok()?;
    let pct: f64 = t.get(5)?.trim_end_matches('%').parse().ok()?;
    let mi = t.iter().position(|x| *x == "max")?;
    let end = (mi + 4).min(t.len());
    let max = t[mi + 1..end].join(" ").trim_end_matches(',').to_string();
    let file = t.iter().position(|x| *x == "->").and_then(|i| t.get(i + 1)).unwrap_or(&"").to_string();
    Some(Dump { index, w: w.parse().ok()?, h: h.parse().ok()?, fmt: dxgi_name(fmt), samples, percent_not_black: pct, max, file })
}

/// `gtx-framegraph/1` JSON: {"frames":[{"frame":1,"passes":[{"name","targets":[{"w","h","format"}],
/// "depth":{...},"draws","dispatches","clears","shaders":["vs..","ps.."],"buffers":[{"slot","size","owner"}],"notes":[..]}]}]}
pub fn parse_json(v: &Value, source: &str, cap: &mut Capture) -> Result<(), String> {
    cap.sources.push(source.to_string());
    let frames = v["frames"].as_array().ok_or("json capture: no \"frames\" array")?;
    let tgt = |t: &Value| Target {
        w: t["w"].as_u64().unwrap_or(0) as u32,
        h: t["h"].as_u64().unwrap_or(0) as u32,
        fmt: t["format"].as_str().unwrap_or("").to_string(),
    };
    for (fi, f) in frames.iter().enumerate() {
        let mut fr = Frame { frame: f["frame"].as_i64().unwrap_or(fi as i64), ..Default::default() };
        for (i, p) in f["passes"].as_array().ok_or("json capture: frame without \"passes\"")?.iter().enumerate() {
            let mut ps = Pass { index: i, name: p["name"].as_str().unwrap_or("").to_string(), ..Default::default() };
            let targets = p["targets"].as_array().cloned().unwrap_or_default();
            ps.rts = targets.len() as u32;
            if let Some(t) = targets.first() {
                ps.target = tgt(t);
            }
            if p["depth"].is_object() {
                ps.depth = Some(tgt(&p["depth"]));
            }
            ps.draws = p["draws"].as_u64().unwrap_or(0) as u32;
            ps.dispatches = p["dispatches"].as_u64().unwrap_or(0) as u32;
            ps.clears = p["clears"].as_u64().unwrap_or(0) as u32;
            let sh: Vec<String> = p["shaders"]
                .as_array()
                .map(|a| a.iter().filter_map(|s| s.as_str().map(|x| x.to_ascii_uppercase())).collect())
                .unwrap_or_default();
            ps.vs = sh.first().cloned().unwrap_or_default();
            ps.ps = sh.get(1).cloned().unwrap_or_default();
            ps.nps = sh.len().saturating_sub(1) as u32;
            ps.details = p["notes"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
            for b in p["buffers"].as_array().cloned().unwrap_or_default() {
                ps.cbs.push(Cb {
                    slot: b["slot"].as_i64().unwrap_or(-1),
                    size: b["size"].as_u64().unwrap_or(0),
                    owner: b["owner"].as_str().unwrap_or("").to_string(),
                    hash: b["hash"].as_str().unwrap_or("").to_string(),
                });
            }
            fr.passes.push(ps);
        }
        cap.frames.push(fr);
    }
    Ok(())
}
