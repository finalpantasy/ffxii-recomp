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

fn patch_ini(data: &Path, fps: u32) -> Result<usize, String> {
    let mut v = Vec::new();
    find_ini(data, &mut v);
    for p in &v {
        let t = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
        let mut o = String::new();
        for l in t.lines() {
            if l.starts_with("FrameLimit=") {
                o.push_str(&format!("FrameLimit={fps}\n"));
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
    let name = args[0].clone();
    let root_default = std::env::var("FFXII_SCEN_ROOT").unwrap_or_else(|_| "A:/AI/ffxii-win/lanes/scenarios".into());
    let (mut root, mut base, mut map, mut story) = (root_default, None::<String>, None::<String>, None::<u32>);
    let mut story_addr = "0x2164480".to_string();
    let (mut shots, mut gap, mut scale, mut pre, mut fps, mut secs) = (12u32, 3u64, 2u32, 2u64, 60u32, 240u64);
    let mut wait = "[quick] in the field".to_string();
    let (mut luas, mut envs) = (Vec::<String>::new(), Vec::<(String, String)>::new());
    let mut keep = false;
    let (mut capture_at, mut shaders) = (None::<f64>, false);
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
    let n = patch_ini(&data, fps)?;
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
            std::thread::sleep(Duration::from_secs(2));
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
