//! `bench`: the same scene on two builds, alternating runs, with frame-rate and frame-time numbers.
//!
//! Each run is a `scenario` (hidden, muted) that warps to the preset scene, settles, then reads the time of
//! every frame from the dev port (`ftimes`, noted by the game in microseconds) every 50 ms.
use crate::{frames, Client};
use std::time::{Duration, Instant};

pub const HELP: &str = "bench stats <bench.tsv>...   numbers for saved samples
bench <exeA> <exeB> [--preset NAME] [--secs N] [--runs R] [--fps F] [--res WxH] [--render-scale K]
      [--gpu] [--settle S] [--base DIR] [--name TAG] [--env K=V]... [--ini K=V]...
  Runs exeA, exeB, exeA, exeB... (R each, default 2), each: warp to the preset scene, settle S seconds (15),
  then sample N seconds (20). Prints mean fps, 1% low fps and frame-time p50/p95/p99/max per run and per build.
  --gpu       the GPU-bound setting: 3840x2160 and render scale 2.0 (override with --res / --render-scale)
  --fps F     frame rate: FrameLimit in GameSetting.ini and FFXII_FPS for the game (default 120)
  Logs and samples: <root>/<TAG>-<a|b><k>/bench.tsv (elapsed ms, frame count per answer).";

pub struct Stats {
    pub frames: u64,
    pub secs: f64,
    pub mean_fps: f64,
    pub low1_fps: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

/// Frame times in ms, one entry per presented frame: a new count that is k frames after the last one
/// counts as k frames of dt/k.
pub fn frame_times(samples: &[(f64, u64)]) -> Vec<f64> {
    // The counter is read far faster than it changes: keep the first answer that shows each new count.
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
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[(((sorted.len() - 1) as f64) * p).round() as usize]
}

fn cmp(a: &f64, b: &f64) -> std::cmp::Ordering {
    a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
}

pub fn stats(samples: &[(f64, u64)]) -> Option<Stats> {
    let ft = frame_times(samples);
    if ft.len() < 2 {
        return None;
    }
    let total: f64 = ft.iter().sum();
    let mut s = ft.clone();
    s.sort_by(cmp);
    // 1% low: the fps of the mean of the slowest 1% of frames.
    let n1 = (s.len() / 100).max(1);
    let worst: f64 = s[s.len() - n1..].iter().sum::<f64>() / n1 as f64;
    Some(Stats {
        frames: ft.len() as u64,
        secs: total / 1000.0,
        mean_fps: ft.len() as f64 / (total / 1000.0),
        low1_fps: 1000.0 / worst,
        p50: pct(&s, 0.5),
        p95: pct(&s, 0.95),
        p99: pct(&s, 0.99),
        max: *s.last().unwrap(),
    })
}

/// Collects `secs` seconds of frame times: the game notes the time of every frame (`ftimes`), and this
/// reads them every 50 ms. Returns (ms since the first frame, frame count after it). Polling `ping` in a
/// tight loop instead had cut the game from 113 to 36 fps. Builds without `ftimes` fall back to that.
pub fn sample(port: u16, secs: f64) -> Result<Vec<(f64, u64)>, String> {
    let mut c = Client::connect(port)?;
    let mut next = frames(&mut c)?;
    let t0 = Instant::now();
    let mut v = vec![];
    let mut first_us: Option<i64> = None;
    while t0.elapsed() < Duration::from_secs_f64(secs) {
        std::thread::sleep(Duration::from_millis(50));
        let r = match c.req(&format!("ftimes {next}"), None) {
            Ok(r) => r,
            Err(_) => return sample_ping(c, secs),
        };
        let mut it = r.split_whitespace().skip_while(|t| *t != "ftimes").skip(1);
        let from: u64 = it.next().and_then(|x| x.parse().ok()).ok_or_else(|| format!("bad ftimes: {r}"))?;
        let count: u64 = it.next().and_then(|x| x.parse().ok()).ok_or_else(|| format!("bad ftimes: {r}"))?;
        for (k, us) in it.filter_map(|x| x.parse::<i64>().ok()).enumerate() {
            let base = *first_us.get_or_insert(us);
            v.push(((us - base) as f64 / 1000.0, from + k as u64 + 1));
        }
        next = count;
    }
    Ok(v)
}

fn sample_ping(mut c: Client, secs: f64) -> Result<Vec<(f64, u64)>, String> {
    let t0 = Instant::now();
    let mut v = vec![];
    while t0.elapsed() < Duration::from_secs_f64(secs) {
        let f = frames(&mut c)?;
        v.push((t0.elapsed().as_secs_f64() * 1000.0, f));
    }
    Ok(v)
}

fn line(tag: &str, s: &Stats) -> String {
    format!(
        "{tag:<4} {:>7} frames {:>6.1}s  mean {:>6.1} fps  1% low {:>6.1}  frame ms p50 {:>6.2} p95 {:>6.2} p99 {:>6.2} max {:>7.2}",
        s.frames, s.secs, s.mean_fps, s.low1_fps, s.p50, s.p95, s.p99, s.max
    )
}

fn median(v: &[Stats], f: fn(&Stats) -> f64) -> f64 {
    let mut x: Vec<f64> = v.iter().map(f).collect();
    x.sort_by(cmp);
    x[x.len() / 2]
}

pub fn run(port: u16, args: &[String]) -> Result<String, String> {
    if args.len() < 2 || args[0] == "--help" {
        return Ok(format!("{HELP}\n"));
    }
    if args[0] == "stats" {
        // bench stats <bench.tsv>...: numbers for saved samples
        let mut out = String::new();
        for p in &args[1..] {
            let t = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
            let s: Vec<(f64, u64)> = t.lines().filter_map(|l| l.split_once('\t')).filter_map(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).collect();
            match stats(&s) {
                Some(st) => out += &format!("{}\n", line(p.rsplit(['/', '\\']).nth(1).unwrap_or(p), &st)),
                None => out += &format!("{p}: too few frames\n"),
            }
        }
        return Ok(out);
    }
    let exes = [args[0].clone(), args[1].clone()];
    let mut it = args[2..].iter();
    let (mut preset, mut secs, mut runs, mut fps, mut settle) = ("party".to_string(), 20u64, 2u32, 120u32, 15u64);
    let (mut res, mut rscale, mut gpu, mut base, mut tag) = (None::<String>, None::<String>, false, None::<String>, "bench".to_string());
    let (mut envs, mut inis) = (Vec::<String>::new(), Vec::<String>::new());
    while let Some(a) = it.next() {
        if a == "--gpu" {
            gpu = true;
            continue;
        }
        let v = it.next().cloned().ok_or(format!("{a} needs a value"))?;
        match a.as_str() {
            "--preset" => preset = v,
            "--secs" => secs = v.parse().map_err(|_| "bad --secs")?,
            "--runs" => runs = v.parse().map_err(|_| "bad --runs")?,
            "--fps" => fps = v.parse().map_err(|_| "bad --fps")?,
            "--settle" => settle = v.parse().map_err(|_| "bad --settle")?,
            "--res" => res = Some(v),
            "--render-scale" => rscale = Some(v),
            "--base" => base = Some(v),
            "--name" => tag = v,
            "--env" => envs.push(v),
            "--ini" => inis.push(v),
            o => return Err(format!("bench: unknown option {o}")),
        }
    }
    if gpu {
        res.get_or_insert("3840x2160".into());
        rscale.get_or_insert("2.0".into());
    }
    let root = std::env::var("FFXII_SCEN_ROOT").unwrap_or_else(|_| "A:/AI/ffxii-win/lanes/scenarios".into());
    let mut per: [Vec<Stats>; 2] = [vec![], vec![]];
    let mut out = format!(
        "preset {preset}, {secs} s after {settle} s settle, FrameLimit {fps}{}{}\n",
        res.as_ref().map(|r| format!(", {r}")).unwrap_or_default(),
        rscale.as_ref().map(|r| format!(", render scale {r}")).unwrap_or_default()
    );
    for k in 1..=runs {
        for (i, exe) in exes.iter().enumerate() {
            let which = ['A', 'B'][i];
            let name = format!("{tag}-{}{k}", which.to_ascii_lowercase());
            std::env::set_var("FFXII_DEV_EXE", exe);
            let mut a: Vec<String> = vec![
                name.clone(),
                "--preset".into(),
                preset.clone(),
                "--shots".into(),
                "0".into(),
                "--fps".into(),
                fps.to_string(),
                "--bench".into(),
                secs.to_string(),
                "--bench-settle".into(),
                settle.to_string(),
                "--secs".into(),
                (secs + settle + 150).to_string(),
            ];
            a.extend(["--env".into(), format!("FFXII_FPS={fps}")]);
            if let Some(b) = &base {
                a.extend(["--base".into(), b.clone()]);
            }
            if let Some(r) = &res {
                a.extend(["--res".into(), r.clone()]);
            }
            if let Some(r) = &rscale {
                a.extend(["--env".into(), format!("FFXII_RENDER_SCALE={r}")]);
            }
            for e in &envs {
                a.extend(["--env".into(), e.clone()]);
            }
            for e in &inis {
                a.extend(["--ini".into(), e.clone()]);
            }
            eprintln!("bench run {k}/{runs}: {which} ({exe})");
            crate::scenario::run(port, &a)?;
            let tsv = std::fs::read_to_string(format!("{root}/{name}/bench.tsv")).map_err(|e| format!("no bench.tsv for {name}: {e}"))?;
            let samples: Vec<(f64, u64)> = tsv
                .lines()
                .filter_map(|l| l.split_once('\t'))
                .filter_map(|(t, f)| Some((t.parse().ok()?, f.parse().ok()?)))
                .collect();
            let s = stats(&samples).ok_or(format!("{name}: too few frames sampled"))?;
            out += &format!("{}\n", line(&format!("{which}{k}"), &s));
            per[i].push(s);
        }
    }
    out += "\nper build (medians over runs):\n";
    for i in 0..2 {
        out += &format!(
            "{}  mean {:>6.1} fps  1% low {:>6.1}  frame ms p50 {:>6.2} p95 {:>6.2} p99 {:>6.2}  ({})\n",
            ['A', 'B'][i],
            median(&per[i], |s| s.mean_fps),
            median(&per[i], |s| s.low1_fps),
            median(&per[i], |s| s.p50),
            median(&per[i], |s| s.p95),
            median(&per[i], |s| s.p99),
            exes[i]
        );
    }
    let (ma, mb) = (median(&per[0], |s| s.mean_fps), median(&per[1], |s| s.mean_fps));
    out += &format!(
        "B vs A: {:+.1}% mean fps. Other work on the machine changes these numbers; compare only runs made together.\n",
        (mb / ma - 1.0) * 100.0
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steady_60() {
        let s: Vec<(f64, u64)> = (0..600).map(|i| (i as f64 * 1000.0 / 60.0, i)).collect();
        let st = stats(&s).unwrap();
        assert!((st.mean_fps - 60.0).abs() < 0.01 && (st.p99 - 16.667).abs() < 0.01 && (st.low1_fps - 60.0).abs() < 0.1);
    }
    #[test]
    fn a_hitch_shows_in_the_tail() {
        let mut s: Vec<(f64, u64)> = vec![];
        let mut t = 0.0;
        for i in 0..1000u64 {
            t += if i % 100 == 99 { 50.0 } else { 10.0 };
            s.push((t, i));
        }
        let st = stats(&s).unwrap();
        assert!(st.max > 49.0 && st.p50 < 10.5 && st.low1_fps < 25.0);
    }
}
