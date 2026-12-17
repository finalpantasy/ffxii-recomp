//! `scenario`: one command from nothing to a shot series. Copies a base data folder,
//! starts the hidden muted game with quick start, optionally writes a story value,
//! warps to a map, takes shots on a timer, stops the game and builds a contact sheet.
//! This is what lanes/coverage-run/lbx.sh did, without the shell glue.

use crate::{launch, shot, stop, walk, Client, LaunchOpts};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const HELP: &str = "scenario <name> --base <data dir> [options]
  --root DIR      scenario folder (default A:/AI/ffxii-win/lanes/scenarios, or FFXII_SCEN_ROOT);
                  the run goes in <root>/<name>/ and its data copy in <root>/data-<name>/
  --map HEX[:ENT] warp here after the field is up (default: no warp)
  --story N       write story value N (u16 at 0x2164480) before the warp
  --story-addr VA where to write it (default 0x2164480)
  --shots N       shots to take (12)       --gap S   seconds between shots (3)
  --scale K       shot downscale (2)       --pre S   wait after ready before acting (2)
  --wait TEXT     log text that means ready (default \"[quick] in the field\")
  --lua CODE      Luau to run after ready, before the warp (repeatable)
  --env K=V       env for the game (repeatable; FFXII_QUICK=1 is always set)
  --fps N         FrameLimit written into GameSetting.ini (60)
  --secs N        game watchdog seconds (240)    --keep-data   do not recopy the base data
  --capture-at S  frame capture: pass log + render-target dumps (+ shaders with --shaders) of the frame
                  S seconds after the first Present (the field is up around 20-30 s with --quick);
                  after the run writes sheet.png, passes.txt and shaders/ into the run folder
  --shaders       with --capture-at: also dump and disassemble the shaders
  --preset NAME   a named setup (list below); your other flags override it, and --base defaults to FFXII_SCEN_BASE
                  or A:/AI/ffxii-win/lanes/coverage-run/data-029
  --orbit S       after the warp, hold the right stick S seconds (negative turns the other way) before the shots
  --orbit-deg D   after the warp wait 9 s, then turn the camera D degrees (closed loop on the camera yaw)
  presets: party (Golmore, story 1700), field (map 3F0, story 3000), late (map 29C, story 5500),
           zoom (party, FFXII_FOV=0.5), face (zoom and the camera turned 180 degrees to the front of the party)
Writes s1.png.. and strip.png into the run folder; prints their paths.";

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let (s, d) = (e.path(), to.join(e.file_name()));
        if s.is_dir() {
            copy_dir(&s, &d)?;
        } else {
            std::fs::copy(&s, &d).map_err(|e| format!("{}: {e}", s.display()))?;
        }
    }
    Ok(())
}

fn find_ini(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                find_ini(&p, out);
            } else if p.file_name().map_or(false, |n| n == "GameSetting.ini") {
                out.push(p);
            }
        }
    }
}

fn patch_ini(data: &Path, fps: u32, extra: &[(String, String)]) -> Result<usize, String> {
    let mut v = Vec::new();
    find_ini(data, &mut v);
    for p in &v {
        let t = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
        let mut o = String::new();
        for l in t.lines() {
            if l.starts_with("FrameLimit=") {
                o.push_str(&format!("FrameLimit={fps}\n"));
            } else if let Some((k, v)) = extra.iter().find(|(k, _)| l.starts_with(&format!("{k}="))) {
                o.push_str(&format!("{k}={v}\n"));
            } else if l.starts_with("Language=") {
                o.push_str("Language=us\n");
            } else {
                o.push_str(l);
                o.push('\n');
            }
        }
        std::fs::write(p, o).map_err(|e| e.to_string())?;
    }
    Ok(v.len())
}

pub fn run(port: u16, args: &[String]) -> Result<String, String> {
    if args.is_empty() || args[0] == "--help" {
        return Ok(format!("{HELP}\n"));
    }
    let args = &expand_presets(args)?;
    let name = args[0].clone();
    let root_default = std::env::var("FFXII_SCEN_ROOT").unwrap_or_else(|_| "A:/AI/ffxii-win/lanes/scenarios".into());
    let (mut root, mut base, mut map, mut story) = (root_default, None::<String>, None::<String>, None::<u32>);
    let mut story_addr = "0x2164480".to_string();
    let (mut shots, mut gap, mut scale, mut pre, mut fps, mut secs) = (12u32, 3u64, 2u32, 2u64, 60u32, 240u64);
    let mut wait = "[quick] in the field".to_string();
    let (mut luas, mut envs) = (Vec::<String>::new(), Vec::<(String, String)>::new());
    let mut keep = false;
    let (mut capture_at, mut shaders) = (None::<f64>, false);
    let mut orbit = 0.0f64;
    let mut orbit_deg = 0.0f64;
    let (mut bench_secs, mut bench_settle) = (0.0f64, 8u64);
    let mut inis = Vec::<(String, String)>::new();
    let mut i = 1;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag == "--shaders" {
            shaders = true;
            i += 1;
            continue;
        }
        if flag == "--keep-data" {
            keep = true;
            i += 1;
            continue;
        }
        let v = args.get(i + 1).cloned().ok_or(format!("{flag} needs a value"))?;
        let num = |s: &str| s.parse::<u64>().map_err(|_| format!("bad {flag}"));
        match flag {
            "--root" => root = v,
            "--base" => base = Some(v),
            "--map" => map = Some(v),
            "--orbit" => orbit = v.parse::<f64>().map_err(|_| "bad --orbit")?,
            "--orbit-deg" => orbit_deg = v.parse::<f64>().map_err(|_| "bad --orbit-deg")?,
            "--bench" => bench_secs = v.parse::<f64>().map_err(|_| "bad --bench")?,
            "--bench-settle" => bench_settle = num(&v)?,
            "--ini" => {
                let (k, val) = v.split_once('=').ok_or("--ini K=V")?;
                inis.push((k.into(), val.into()));
            }
            "--res" => {
                let (w, h) = v.split_once('x').ok_or("--res WxH")?;
                inis.push(("Resolution".into(), format!("{w}*{h}")));
                inis.push(("WindowSize".into(), format!("{w}*{h}")));
            }
            "--story" => story = Some(num(&v)? as u32),
            "--story-addr" => story_addr = v,
            "--shots" => shots = num(&v)? as u32,
            "--gap" => gap = num(&v)?,
            "--scale" => scale = num(&v)? as u32,
            "--pre" => pre = num(&v)?,
            "--wait" => wait = v,
            "--lua" => luas.push(v),
            "--fps" => fps = num(&v)? as u32,
            "--secs" => secs = num(&v)?,
            "--capture-at" => capture_at = Some(v.parse::<f64>().map_err(|_| "bad --capture-at")?),
            "--env" => {
                let (k, val) = v.split_once('=').ok_or("--env K=V")?;
                envs.push((k.into(), val.into()));
            }
            o => return Err(format!("scenario: unknown option {o}")),
        }
        i += 2;
    }
    let base = PathBuf::from(base.ok_or("scenario: --base <data dir> is required")?);
    let root = PathBuf::from(root);
    let (data, run) = (root.join(format!("data-{name}")), root.join(&name));
    if !keep || !data.exists() {
        std::fs::remove_dir_all(&data).ok();
        copy_dir(&base, &data)?;
    }
    std::fs::remove_dir_all(&run).ok();
    std::fs::create_dir_all(&run).map_err(|e| e.to_string())?;
    let n = patch_ini(&data, fps, &inis)?;
    eprintln!("data copied ({n} GameSetting.ini patched, FrameLimit {fps})");

    let mut o = LaunchOpts { secs, keep_settings: true, ..Default::default() };
    o.data = Some(data.display().to_string());
    o.run_dir = Some(run.display().to_string());
    o.env.push(("FFXII_QUICK".into(), "1".into()));
    o.env.extend(envs);
    if let Some(t) = capture_at {
        o.env.push(("FFXII_D3D_PASSLOG".into(), format!("{t}")));
        o.env.push(("FFXII_DUMP_TARGETS".into(), format!("{t}")));
        if shaders {
            o.env.push(("FFXII_D3D_DUMP_SHADERS".into(), "1".into()));
        }
    }
    let launched = Instant::now();
    eprintln!("{}", launch(port, &o)?.trim_end());

    let result = (|| -> Result<String, String> {
        let log = run.join(format!("dev-{port}.log"));
        let t0 = Instant::now();
        loop {
            if std::fs::read_to_string(&log).map_or(false, |t| t.contains(&wait)) {
                break;
            }
            if t0.elapsed() > Duration::from_secs(150) {
                return Err(format!("never saw \"{wait}\" in {} after 150 s", log.display()));
            }
            std::thread::sleep(Duration::from_secs(if orbit_deg != 0.0 { 9 } else { 2 }));
        }
        eprintln!("ready after {} s", t0.elapsed().as_secs());
        std::thread::sleep(Duration::from_secs(pre));
        // The dev port serves one connection at a time: connect per command, never hold one.
        let mut c = Client::connect(port)?;
        if let Some(s) = story {
            c.lua(&format!("ffxii.write_u16({story_addr}, {s}); return 1"))?;
        }
        for code in &luas {
            let r = c.lua(code)?;
            eprintln!("lua: {}", r.trim_end());
        }
        drop(c);
        let mut warp = None;
        if let Some(m) = &map {
            let (mh, ent) = m.split_once(':').unwrap_or((m.as_str(), "0"));
            let mid = u32::from_str_radix(mh.trim_start_matches("0x"), 16).map_err(|_| "bad --map")?;
            let ent: u32 = ent.parse().map_err(|_| "bad entrance")?;
            warp = Some(std::thread::spawn(move || {
                let mut wc = Client::connect(port)?;
                walk::warp_any(&mut wc, mid, ent, false, false)
            }));
        }
        let mut warp_res = None;
        if orbit != 0.0 || orbit_deg != 0.0 {
            // turn the camera with the right stick once the warp has landed (face close-ups)
            if let Some(h) = warp.take() {
                warp_res = Some(h.join());
            }
            std::thread::sleep(Duration::from_secs(if orbit_deg != 0.0 { 9 } else { 2 }));
            let mut c = Client::connect(port)?;
            if orbit_deg != 0.0 {
                orbit_to(&mut c, orbit_deg)?;
            } else {
                c.req(&format!("pad 0 0 0 {} 0", if orbit > 0.0 { 32767 } else { -32767 }), None)?;
                std::thread::sleep(Duration::from_secs_f64(orbit.abs()));
            }
            c.req("pad 0 0 0 0 0", None)?;
            drop(c);
            std::thread::sleep(Duration::from_secs(1));
        }
        if bench_secs > 0.0 {
            if let Some(h) = warp.take() {
                warp_res = Some(h.join());
            }
            std::thread::sleep(Duration::from_secs(bench_settle));
            let s = crate::bench::sample(port, bench_secs)?;
            let tsv: String = s.iter().map(|(t, f)| format!("{t:.3}\t{f}\n")).collect();
            std::fs::write(run.join("bench.tsv"), tsv).map_err(|e| e.to_string())?;
        }
        let mut made = Vec::new();
        for k in 1..=shots {
            std::thread::sleep(Duration::from_secs(gap));
            let p = run.join(format!("s{k}.png"));
            let r = Client::connect(port).and_then(|mut c| shot(&mut c, &p, scale));
            match r {
                Ok(_) => made.push(p),
                Err(e) => eprintln!("shot {k}: {e}"),
            }
        }
        if let Some(t) = capture_at {
            // keep the game up until the capture window has passed
            let need = Duration::from_secs_f64(t + 20.0);
            if launched.elapsed() < need {
                std::thread::sleep(need - launched.elapsed());
            }
        }
        let mut out = String::new();
        if let Some(r) = warp_res {
            match r {
                Ok(Ok(s)) => out.push_str(&format!("warp: {}\n", s.trim_end())),
                Ok(Err(e)) => out.push_str(&format!("warp failed: {e}\n")),
                Err(_) => out.push_str("warp thread panicked\n"),
            }
        }
        if let Some(h) = warp {
            match h.join() {
                Ok(Ok(s)) => out.push_str(&format!("warp: {}\n", s.trim_end())),
                Ok(Err(e)) => out.push_str(&format!("warp failed: {e}\n")),
                Err(_) => out.push_str("warp thread panicked\n"),
            }
        }
        if !made.is_empty() {
            let args = vec![run.display().to_string(), "--match".into(), "s".into(), "--cols".into(), "4".into(), "--cell".into(), "400".into(), "--out".into(), run.join("strip.png").display().to_string()];
            out.push_str(&crate::analysis::strip(&args)?);
        }
        out.push_str(&format!("{} shots in {}\n", made.len(), run.display()));
        if capture_at.is_some() {
            let rd = run.display().to_string();
            let log = run.join(format!("dev-{port}.log")).display().to_string();
            match crate::sheet::sheet(&[rd.clone(), "--log".into(), log.clone(), "--cols".into(), "5".into(), "--cell".into(), "320".into(), "--out".into(), run.join("sheet.png").display().to_string()]) {
                Ok(s) => out.push_str(&s),
                Err(e) => out.push_str(&format!("no render-target dumps: {e}\n")),
            }
            match crate::sheet::passes(&[log, "--detail".into()]) {
                Ok(t) => {
                    std::fs::write(run.join("passes.txt"), &t).ok();
                    out.push_str(&format!("{} ({} lines)\n", run.join("passes.txt").display(), t.lines().count()));
                }
                Err(e) => out.push_str(&format!("no pass log: {e}\n")),
            }
            if shaders {
                match crate::dxbc::run(&[rd, "--out".into(), run.join("shaders").display().to_string()]) {
                    Ok(s) => out.push_str(&format!("shaders: {} listings in {}\n", s.lines().count(), run.join("shaders").display())),
                    Err(e) => out.push_str(&format!("shader disassembly: {e}\n")),
                }
            }
        }
        Ok(out)
    })();
    eprintln!("{}", stop(port).unwrap_or_else(|e| e).trim_end());
    result
}

const PRESETS: &[(&str, &[&str])] = &[
    ("party", &["--map", "1BF:2", "--story", "1700"]),
    ("field", &["--map", "3F0:0", "--story", "3000"]),
    ("late", &["--map", "29C:0", "--story", "5500"]),
    ("zoom", &["--map", "1BF:2", "--story", "1700", "--env", "FFXII_FOV=0.5"]),
    ("face", &["--map", "1BF:2", "--story", "1700", "--env", "FFXII_FOV=0.5", "--orbit-deg", "180"]),
];

/// `--preset NAME` becomes the preset's flags placed right after the scenario name, so flags the user
/// gives later win; `--base` falls back to FFXII_SCEN_BASE or the coverage-run copy of save 029.
fn expand_presets(args: &[String]) -> Result<Vec<String>, String> {
    let mut out = vec![args[0].clone()];
    let mut later = Vec::new();
    let mut i = 1;
    let (mut has_base, mut has_preset) = (false, false);
    while i < args.len() {
        if args[i] == "--preset" {
            let n = args.get(i + 1).ok_or("--preset needs a name")?;
            let Some((_, p)) = PRESETS.iter().find(|(k, _)| k == n) else {
                let names: Vec<&str> = PRESETS.iter().map(|(k, _)| *k).collect();
                return Err(format!("unknown preset {n} (have: {})", names.join(", ")));
            };
            out.extend(p.iter().map(|s| s.to_string()));
            has_preset = true;
            i += 2;
            continue;
        }
        if args[i] == "--base" {
            has_base = true;
        }
        later.push(args[i].clone());
        i += 1;
    }
    if has_preset && !has_base {
        let b = std::env::var("FFXII_SCEN_BASE").unwrap_or_else(|_| "A:/AI/ffxii-win/lanes/coverage-run/data-029".into());
        out.push("--base".into());
        out.push(b);
    }
    out.extend(later);
    Ok(out)
}

/// Hold the right stick until the camera (world matrix at 0x20975A0) has turned `deg` degrees.
fn orbit_to(c: &mut Client, deg: f64) -> Result<(), String> {
    let yaw = |c: &mut Client| -> Result<f64, String> {
        let h = c.req("read 0x20975A0 64", None)?;
        let h = h.trim();
        if h.len() < 128 {
            return Err(format!("camera read: {h}"));
        }
        let f = |i: usize| -> f32 {
            let b: Vec<u8> = (0..4).map(|k| u8::from_str_radix(&h[(i * 4 + k) * 2..(i * 4 + k) * 2 + 2], 16).unwrap_or(0)).collect();
            f32::from_le_bytes([b[0], b[1], b[2], b[3]])
        };
        Ok((f(8) as f64).atan2(f(10) as f64).to_degrees())
    };
    let y0 = yaw(c)?;
    let dir = if deg > 0.0 { 32767 } else { -32767 };
    c.req(&format!("pad 0 0 0 {dir} 0"), None)?;
    let t = Instant::now();
    let mut turned = 0.0;
    let mut last = y0;
    while t.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(100));
        let y = yaw(c)?;
        let mut d = y - last;
        while d > 180.0 { d -= 360.0 }
        while d < -180.0 { d += 360.0 }
        turned += d;
        last = y;
        if turned.abs() >= deg.abs() - 6.0 {
            break;
        }
    }
    eprintln!("orbit: turned {turned:.0} degrees in {:.1} s", t.elapsed().as_secs_f64());
    Ok(())
}
