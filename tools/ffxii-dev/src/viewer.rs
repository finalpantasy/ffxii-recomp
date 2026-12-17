//! `ffxii-dev view ...`: the in-engine model viewer (src/viewer.cpp,
//! analysis/model-viewer.md). `open` starts the game in the default viewer
//! scene (Dalmasca Westersand by day, map 0EC), `turntable` shoots a ring of
//! orbit views into one labeled sheet for review; anything else goes to the
//! dev port's `view` command as it is.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::analysis::load;
use crate::sheet::{fit, write_png, Img};
use crate::{launch, shot, Client, LaunchOpts};

pub const DEFAULT_MAP: &str = "0EC:0"; // Dalmasca Westersand, daytime

pub const HELP: &str = "view open --data DIR [--mods DIR] [--map 0EC:0] [--res 2560x1440] [--secs 900] [--run-dir DIR]
    start the game in the viewer scene (sunlit desert), orbit camera on, HUD hidden
view on|off | state | hud on|off
view set yaw=D pitch=D dist=M height=M      orbit around the target (degrees, metres; yaw 180 faces the default party)
view target player|<actor hex>|x,y,z        what the camera orbits (actor addresses: `npcs`)
view turntable [--n 8] [--pitch 8] [--dist 3] [--height 1] [--scale 2] [--cols 4] [--keep-hud] [--out sheet.png]
    one shot per yaw step, labeled sheet for review
view shot OUT.png [--scale 1]               one clean shot (HUD hidden for it)
view solo [slot|name]                       only that character in the battle party (default: the leader); the story guest stays
view party                                  put back the party view solo replaced
view reload                                 reload the current map so changed mod models and textures are read again
";

fn opt<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}
fn num(args: &[String], key: &str, d: f64) -> Result<f64, String> {
    opt(args, key).map_or(Ok(d), |v| v.parse().map_err(|_| format!("bad {key} {v}")))
}

/// Writes viewer-friendly settings into every GameSetting.ini under `data`.
fn viewer_settings(data: &Path, res: &str) -> Result<usize, String> {
    let (w, h) = res.split_once('x').ok_or("--res WxH")?;
    let res = format!("{w}*{h}");
    let sets = [
        ("Resolution", res.as_str()),
        ("WindowSize", res.as_str()),
        ("Quality", "VQ_HIGH"),
        ("Shadow", "High"),
        ("CharacterSelfShadow", "On"),
        ("Anisotropic", "16"),
        ("FrameLimit", "60"),
    ];
    let mut n = 0;
    let mut stack = vec![data.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().map_or(false, |f| f == "GameSetting.ini") {
                let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
                let out: Vec<String> = text
                    .lines()
                    .map(|l| {
                        let k = l.split('=').next().unwrap_or("");
                        sets.iter().find(|(s, _)| *s == k).map_or(l.to_string(), |(s, v)| format!("{s}={v}"))
                    })
                    .collect();
                std::fs::write(&p, out.join("\r\n") + "\r\n").map_err(|e| e.to_string())?;
                n += 1;
            }
        }
    }
    Ok(n)
}

fn open(port: u16, args: &[String]) -> Result<String, String> {
    let data = opt(args, "--data").ok_or("view open needs --data DIR (a copy of a save folder)")?;
    let n = viewer_settings(Path::new(data), opt(args, "--res").unwrap_or("2560x1440"))?;
    if n == 0 {
        return Err(format!("no GameSetting.ini under {data}"));
    }
    let map = opt(args, "--map").unwrap_or(DEFAULT_MAP);
    let o = LaunchOpts {
        data: Some(data.into()),
        run_dir: opt(args, "--run-dir").map(String::from),
        secs: num(args, "--secs", 900.0)? as u64,
        keep_settings: true,
        env: {
            let mut e = vec![("FFXII_QUICK".into(), "1".into()), ("FFXII_QUICK_MAP".into(), map.into()), ("FFXII_MODS_WATCH".into(), "1".into())];
            if let Some(m) = opt(args, "--mods") {
                e.push(("FFXII_MODS_DIR".into(), m.into()));
            }
            e
        },
        ..Default::default()
    };
    let mut out = launch(port, &o)?;
    // Quick start reaches the field in about 20 s; `pos` answers once it has.
    let end = Instant::now() + Duration::from_secs(120);
    let mut c = Client::connect(port)?;
    loop {
        if c.req("pos", None).is_ok() {
            break;
        }
        if Instant::now() > end {
            return Err(out + "the field did not come up in 120 s\n");
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    std::thread::sleep(Duration::from_secs(3)); // the "Load complete." box closes
    c.req("view on", None)?;
    out += &c.req("view hud off", None)?;
    Ok(out)
}

const SLOTS: [&str; 6] = ["Vaan", "Ashe", "Fran", "Balthier", "Basch", "Penelo"];

/// Battle party slots from `lineup` output ("party Balthier Basch Ashe guest D | ...").
fn lineup_slots(text: &str) -> Vec<usize> {
    text.split('|')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .skip(1)
        .take_while(|w| *w != "guest")
        .filter_map(|w| SLOTS.iter().position(|s| *s == w))
        .collect()
}

fn solo(c: &mut Client, slot: Option<&str>) -> Result<String, String> {
    let lineup = |c: &mut Client, s: &str| {
        crate::cheat::run(c, "lineup", &[s.to_string()]).unwrap_or_else(|| Err("lineup unavailable".into()))
    };
    let now = crate::cheat::run(c, "lineup", &[]).unwrap_or_else(|| Err("lineup unavailable".into()))?;
    let cur = lineup_slots(&now);
    let want = match slot {
        Some(s) => s
            .parse::<usize>()
            .ok()
            .or_else(|| SLOTS.iter().position(|n| n.eq_ignore_ascii_case(s)))
            .filter(|n| *n < 6)
            .ok_or("view solo takes slot 0-5 or a name: Vaan Ashe Fran Balthier Basch Penelo")?,
        None => *cur.first().ok_or("no battle party")?,
    };
    // Keep the first lineup seen, so `view party` restores the real party.
    if cur.len() > 1 || slot.is_none() {
        let list: Vec<String> = cur.iter().map(|n| n.to_string()).collect();
        c.lua(&format!("if VIEW_PARTY == nil then VIEW_PARTY = '{}' end return 1", list.join(",")))?;
    }
    lineup(c, &want.to_string())
}

/// Reloads the current map at its entrance, so changed mod files (models,
/// textures) are read again; the viewer camera and HUD setting stay.
fn reload(c: &mut Client) -> Result<String, String> {
    let s = c.lua("return string.format('%X %d', ffxii.read_u32(0x2164280 + 0x1244), ffxii.read_u32(0x2164280 + 0x1240))")?;
    let mut it = s.split_whitespace();
    let map = u32::from_str_radix(it.next().unwrap_or(""), 16).map_err(|e| e.to_string())?;
    let ent: u32 = it.next().and_then(|e| e.parse().ok()).unwrap_or(0);
    let r = crate::walk::warp_any(c, map, ent, false, false)?;
    Ok(r + &c.req("view state", None)?)
}

fn grab(c: &mut Client, out: &Path, scale: u32) -> Result<(), String> {
    // Let two frames pass so the new camera is the one presented.
    std::thread::sleep(Duration::from_millis(120));
    shot(c, out, scale).map(|_| ())
}

fn turntable(c: &mut Client, args: &[String]) -> Result<String, String> {
    let n = num(args, "--n", 8.0)?.max(1.0) as usize;
    let scale = num(args, "--scale", 2.0)?.max(1.0) as u32;
    let cols = num(args, "--cols", 4.0)?.max(1.0) as usize;
    let out = PathBuf::from(opt(args, "--out").unwrap_or("view-turntable.png"));
    let dir = out.with_extension("frames");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    c.req("view on", None)?;
    if !args.iter().any(|a| a == "--keep-hud") {
        c.req("view hud off", None)?;
    }
    c.req(
        &format!(
            "view set pitch={} dist={} height={}",
            num(args, "--pitch", 8.0)?,
            num(args, "--dist", 3.0)?,
            num(args, "--height", 1.0)?
        ),
        None,
    )?;
    let base = num(args, "--yaw", 180.0)?;
    let mut frames = Vec::new();
    for k in 0..n {
        let yaw = (base + 360.0 * k as f64 / n as f64) % 360.0;
        c.req(&format!("view set yaw={yaw}"), None)?;
        let f = dir.join(format!("yaw{:03}.png", yaw.round() as i64));
        grab(c, &f, scale)?;
        frames.push((yaw, f));
    }
    // Labeled sheet: cells at the shots' own aspect, at most 640 wide.
    let first = load(&frames[0].1)?;
    let cw = first.w.min(640);
    let ch = cw * first.h / first.w.max(1);
    let (label_h, pad) = (12usize, 4usize);
    let rows = (frames.len() + cols - 1) / cols;
    let mut sheet = Img::new(cols * (cw + pad) + pad, rows * (ch + label_h + pad) + pad, 24);
    for (k, (yaw, f)) in frames.iter().enumerate() {
        let (cx, cy) = (pad + (k % cols) * (cw + pad), pad + (k / cols) * (ch + label_h + pad));
        let th = fit(&load(f)?, cw, ch);
        for y in 0..th.h {
            let d = ((cy + label_h + y) * sheet.w + cx) * 3;
            sheet.rgb[d..d + th.w * 3].copy_from_slice(&th.rgb[y * th.w * 3..(y + 1) * th.w * 3]);
        }
        sheet.text(cx, cy + 2, &format!("YAW {:.0}", yaw), [255, 255, 0]);
    }
    write_png(&out, &sheet)?;
    Ok(format!("{} ({} views, frames in {})\n", out.display(), frames.len(), dir.display()))
}

pub fn run(port: u16, args: &[String]) -> Result<String, String> {
    match args.first().map(|s| s.as_str()) {
        None | Some("help" | "--help" | "-h") => Ok(HELP.into()),
        Some("open") => open(port, &args[1..]),
        Some("solo") => solo(&mut Client::connect(port)?, args.get(1).map(|s| s.as_str())),
        Some("party") => {
            let mut c = Client::connect(port)?;
            let saved = c.lua("return VIEW_PARTY or ''")?;
            let saved = saved.trim();
            if saved.is_empty() {
                return Err("no lineup saved by view solo".into());
            }
            crate::cheat::run(&mut c, "lineup", &[saved.to_string()]).unwrap_or_else(|| Err("lineup unavailable".into()))
        }
        Some("reload") => reload(&mut Client::connect(port)?),
        Some("turntable") => turntable(&mut Client::connect(port)?, &args[1..]),
        Some("shot") => {
            let out = args.get(1).ok_or("view shot OUT.png")?;
            let mut c = Client::connect(port)?;
            let state = c.req("view state", None)?;
            c.req("view hud off", None)?;
            let r = grab(&mut c, Path::new(out), num(args, "--scale", 1.0)?.max(1.0) as u32);
            if state.contains("hud shown") {
                c.req("view hud on", None)?;
            }
            r.map(|_| format!("{out}\n"))
        }
        Some(_) => Client::connect(port)?.req(&format!("view {}", args.join(" ")), None),
    }
}
