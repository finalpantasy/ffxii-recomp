//! ffxii-dev: drive a running FFXII recomp through its dev port
//! (FFXII_DEVPORT, src/dev_server.cpp) instead of replaying input scripts.
//! The same commands are MCP tools under `ffxii-dev mcp` (mcp.rs).

mod cheat;
mod mcp;
mod analysis;
mod dxbc;
mod logtl;
mod phyre;
mod texmap;
mod texcheck;
mod classic;
mod datadiff;
mod nexus;
mod hookpoints;
mod textfmt;
mod vbf;
mod pbrmaps;
mod texpack;
mod textpack;
mod recap;
mod scenario;
mod bench;
mod sheet;
mod walk;
mod viewer;
mod replaycheck;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const PRELUDE: &str = include_str!("prelude.luau");
pub const DEFAULT_PORT: u16 = 7750;

const USAGE: &str = "\
ffxii-dev [--port N] <command> ...   (port: --port, FFXII_DEVPORT, or 7750)

DXBC shaders (offline):
  shaders <dir> [--log game.log] [--hash H] [--sort size|draws]
                               table of dumped shaders (stage, size, cbuffers, textures, passes using each); --hash prints one
  dxbc <file|dir> [--out DIR] [--grep TEXT]
                               fxc-style disassembly of sh-*.dxbc (FFXII_D3D_DUMP_SHADERS=1); --grep keeps shaders containing TEXT

Session recap (offline):
  recap <transcript.jsonl> [--max 12]
                               what changed, what was checked, what is open, from a Claude Code transcript

Scenario (starts a hidden muted game, warps, shoots, stops, builds strip.png):
  scenario <name> --base <data dir> [--map HEX[:ENT]] [--story N] [--shots 12] [--gap 3] ...
                               scenario --help lists every option

Frame capture (offline, no game needed):
  sheet <dir> [--log f] [--only 0,3-9] [--cols 4] [--cell 480] [--out f.png]
                               rt-*.ppm dumps (FFXII_DUMP_TARGETS) -> labeled PNG contact sheet
  bars <img...> [--thresh 12]    letterbox: black rows/columns at each edge and the content rectangle
  diff <a> <b> [--out d.png] [--amp 8] [--thresh 8]
                               mean error, PSNR, % pixels changed, changed bounding box, amplified diff image
  barscan <dir|img...> [--thresh 12] [--min-bar 4]
                               letterbox bars across a shot series in natural order; marks changes, names the first shot with bars
  timeline <game.log> [--all]    run log as events, frame rate between shots and problem lines
  phyre <info|png|pack|verify> ...  PhyreEngine .dds.phyre textures to PNG and back (phyre --help)
  texmap <root> [--dump DIR] [--out texmap.tsv]  engine texture hash of every .dds.phyre (texmap --help)
  texmap coverage <root> --base DATA --dump DIR [--runs MAP@STORY,..]  scenario runs with a texture dump, coverage per character
  texcheck <mod dir> --map texmap.tsv [--log game.log]  validate a mod's textures (hash, format, mips, applied in a run)
  pbrmaps <original root> --mod DIR [--masters DIR] [--only cNNNN]  generate <HASH>_orm.dds and <HASH>_h.dds companion maps for the character PBR shader
  datadiff <orig> <mod> [-o patch.txt] [--verify] | --dir <orig root|vbf> <mod root> -o OUT  turn whole-file data mods into patch lines
  classic build <Past .zip or folder> <mods dir> [--vbf P] [--force]  build the Classic rules mod from the player's own copy of The Insurgent's Past
  hookpoints build                                       write analysis/maps/hookpoints.tsv (every hookable point)
  view open|on|off|set|target|hud|shot|turntable ...  in-engine model viewer (orbit camera, HUD hidden; `view help`)
  hooks search <text> | info <VA> | list --kind K | add <VA> <name> [--why T] [--dry-run] [--relift|--relift-dry]  find hook points; add a probe to lifter.manifest
  nexus import <mod .zip or folder> <mods dir> [--vbf P] [--all] [--force]  turn a downloaded External File Loader mod into mod folders (Lua kept under legacy-lua/, not run)
  texdiff <name> --mods DIR [scenario flags]  run a scenario without and with a mods folder, diff the shots
  texpack <png> <orig.dds.phyre> --mod DIR | --masters DIR --orig DIR --mod DIR  pack a texture mod (texpack --help)
  textpack init|check <mod dir>   scaffold and check a retranslation text mod (textpack without args for help)
  regress <baseline dir> <new dir> [--max-changed 1.0] [--min-psnr 35] [--out r.png] [--bless]
                               compare two shot series by file name; PASS or FAIL, failing pairs as a sheet
  strip <dir|img...> [--match s] [--cols 4] [--cell 480] [--out f.png]
                               contact sheet of png/ppm shots labeled with file names
  passes <log> [--frame N] [--detail] [--ps HASH]
                               print the [passlog] pass table (FFXII_D3D_PASSLOG) from a game log

Live game (needs a recomp started with FFXII_DEVPORT):
  ping                         frames so far, paused or not
  pos                          player x y z in the field (y is up)
  lua <code> | lua -f <file>   run Luau on the game thread (globals persist;
                               the dev.* helpers load with the helper commands)
  read <va> <len>              guest bytes as hex        write <va> <hex>
  party                        party HP and status       state  (ticks, flags, party)
  hp <slot|all> <value>        set current HP            ko <slot|all>   KO (status 1, HP 0)
  revive <slot|all> [hp]       clear KO
  watch <va>                   count calls of a lifted function; counts  lists them
  press <buttons> [secs]       pad buttons: a b x y lb rb back start ls rs dpup dpdown
                               dpleft dpright, joined with + (or hex bits)
  tap <buttons> [hold] [gap]   press for hold game frames (3), then wait gap frames (4);
                               use this in menus: wall-time presses drop or repeat
                               when the game runs slowly
  stick <x> <y> [secs]         left stick, -1..1, up positive
  walkto <x> <z> [tol] [secs]  walk to a ground point with pos feedback (tol 1.0,
                               secs 60); the stick map is measured, not assumed
  walk <dx> <dz> [tol] [secs]  same, relative to the current position
  talk <id> [open [shot.png]]  stand at talk object id (hex, as `talkables` prints it) and
                               turn until it is the talk target; counters from the customer
                               side. open: press B, save the shot, close with A (then B for
                               plain text) so no fare or shop default is accepted
  warp <map hex> [ent] [armed|slow]  load map (ids: maps.tsv) at entrance ent; from the
                               field through the game's own map change (5-25 s, keeps
                               the live party and story); else, or with slow, by exit
                               to title and reloading the newest save; armed: only
                               arm the reload for the next map load
  tp <x> <z> [y]               teleport in hops of 1.5 units (pauses,
                               rewrites the position
                               record, runs one frame)
  npcs                         actors the talk search sees: address of x y z, distance
  find <lo> <hi> <hex> [align] guest addresses holding a byte pattern (64 max)
  key <name> [secs]            SDL key name (Return, Escape, Up, ...)
  shot <out.png> [scale]       next presented frame as PNG (scale 2 = half size)
  fps [R]                      the running frame rate; with R (30, or 60 and up) switch
                               live at the next frame body, game speed unchanged (not saved)
  trace <0|1>                    toggle runtime import tracing
  pause | resume | step [n]    hold the game thread at the frame limiter
  trace <path.tsv>            start all-entry tracing after the game is ready

Process:
  launch --data <dir> [--run-dir <dir>] [--secs 600] [--input <script>] [--exe <exe>]
         [--game <dir>] [--env K=V]... [--settings low|keep]
                               start the recomp on the hidden desktop (ghost_launch),
                               muted, BelowNormal, FFXII_BACKGROUND=1, killed after
                               --secs; forces low settings at 800x600 unless keep
  stop                         kill the recomp this port's launch started (by PID)
  mcp                          MCP server on stdio (tools game_*)

Replays:
  replay-check ... | replay-diff <a.state> <b.state> [--strict]
                               see analysis/determinism.md

Launch defaults come from FFXII_DEV_EXE, FFXII_GAME_DIR, FFXII_DEV_GHOST
(default ~/.claude/skills/ghost-godot/ghost_launch.py), FFXII_DEV_PATH (prepended
to PATH for the exe's DLLs) and FFXII_INPUT_DIR (where --input names resolve).
";

pub fn die(msg: impl AsRef<str>) -> ! {
    eprintln!("ffxii-dev: {}", msg.as_ref());
    std::process::exit(1);
}

/// One connection to the dev port.
pub struct Client {
    r: BufReader<TcpStream>,
    w: TcpStream,
}

impl Client {
    pub fn connect(port: u16) -> Result<Client, String> {
        let s = TcpStream::connect(("127.0.0.1", port))
            .map_err(|e| format!("no dev port on 127.0.0.1:{port} ({e}); start the game with FFXII_DEVPORT={port} (ffxii-dev launch)"))?;
        s.set_read_timeout(Some(Duration::from_secs(90))).ok();
        Ok(Client {
            r: BufReader::new(s.try_clone().map_err(|e| e.to_string())?),
            w: s,
        })
    }

    /// Sends one request; Ok(body) on "ok", Err(body) on "err".
    pub fn req(&mut self, line: &str, body: Option<&[u8]>) -> Result<String, String> {
        let mut out = line.as_bytes().to_vec();
        out.push(b'\n');
        if let Some(b) = body {
            out.extend_from_slice(b);
        }
        self.w.write_all(&out).map_err(|e| e.to_string())?;
        let mut head = String::new();
        self.r.read_line(&mut head).map_err(|e| e.to_string())?;
        let head = head.trim_end();
        let (status, n) = head
            .split_once(' ')
            .ok_or_else(|| format!("bad reply: {head:?}"))?;
        let n: usize = n.parse().map_err(|_| format!("bad reply: {head:?}"))?;
        let mut buf = vec![0u8; n];
        self.r.read_exact(&mut buf).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&buf).into_owned();
        if status == "ok" {
            Ok(text)
        } else {
            Err(text)
        }
    }

    pub fn lua(&mut self, code: &str) -> Result<String, String> {
        self.req(&format!("lua {}", code.len()), Some(code.as_bytes()))
    }

    /// Runs `code` after the dev.* prelude.
    pub fn helper(&mut self, code: &str) -> Result<String, String> {
        self.lua(PRELUDE)?;
        self.lua(code)
    }
}

pub fn buttons(spec: &str) -> Result<u16, String> {
    if let Some(h) = spec.strip_prefix("0x") {
        return u16::from_str_radix(h, 16).map_err(|e| e.to_string());
    }
    let mut b = 0u16;
    for name in spec.split('+') {
        b |= match name.to_ascii_lowercase().as_str() {
            "dpup" => 0x1,
            "dpdown" => 0x2,
            "dpleft" => 0x4,
            "dpright" => 0x8,
            "start" => 0x10,
            "back" => 0x20,
            "ls" => 0x40,
            "rs" => 0x80,
            "lb" => 0x100,
            "rb" => 0x200,
            "a" => 0x1000,
            "b" => 0x2000,
            "x" => 0x4000,
            "y" => 0x8000,
            other => return Err(format!("unknown button {other}")),
        };
    }
    Ok(b)
}

pub fn stick(c: &mut Client, x: f64, y: f64, secs: f64) -> Result<String, String> {
    let v = |f: f64| (f.clamp(-1.0, 1.0) * 32767.0).round() as i32;
    // Held for game frames, not wall time (30 per second of `secs`): under
    // machine load the game drops to a few fps and a wall-time hold moves the
    // player almost nowhere. Wall time is capped at 20x secs (min 30 s).
    let want = (secs.max(0.0) * 30.0).round().max(1.0) as u64;
    let start = frames(c)?;
    c.req(&format!("pad 0 {} {}", v(x), v(y)), None)?;
    let t = Instant::now();
    let cap = Duration::from_secs_f64((secs * 20.0).max(30.0));
    let mut done = Ok(());
    loop {
        std::thread::sleep(Duration::from_millis(15));
        match frames(c) {
            Ok(f) if f >= start + want => break,
            Ok(_) if t.elapsed() > cap => break,
            Ok(_) => {}
            Err(e) => {
                done = Err(e);
                break;
            }
        }
    }
    c.req("pad 0 0 0", None)?;
    done.map(|_| String::new())
}

/// Presented frames so far (from ping).
pub fn frames(c: &mut Client) -> Result<u64, String> {
    let p = c.req("ping", None)?;
    p.split_whitespace()
        .skip_while(|t| *t != "frames")
        .nth(1)
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("bad ping: {p}"))
}

/// Asks for the next frame as PPM, converts it to PNG at `out` (box-scaled
/// down by `scale`), and returns the PNG's bytes.
pub fn shot(c: &mut Client, out: &Path, scale: u32) -> Result<Vec<u8>, String> {
    let ppm = out.with_extension("ppm");
    let abs = std::path::absolute(&ppm).map_err(|e| e.to_string())?;
    // A dump can be counted done without a file (swap-chain readback failed)
    // or time out at very low fps; retry a few frames before giving up.
    let mut last = String::new();
    let mut png = None;
    for _ in 0..4 {
        std::fs::remove_file(&abs).ok();
        if let Err(e) = c.req(&format!("shot {}", abs.display()), None) {
            last = e;
            continue;
        }
        match std::fs::read(&abs)
            .map_err(|e| format!("{}: {e}", abs.display()))
            .and_then(|d| ppm_to_png(&d, scale.max(1)))
        {
            Ok(p) => {
                png = Some(p);
                break;
            }
            Err(e) => last = e,
        }
    }
    let png = png.ok_or(last)?;
    std::fs::write(out, &png).map_err(|e| e.to_string())?;
    std::fs::remove_file(&abs).ok();
    Ok(png)
}

fn ppm_to_png(data: &[u8], scale: u32) -> Result<Vec<u8>, String> {
    // "P6\n<w> <h>\n255\n" then RGB bytes.
    let mut fields = Vec::new();
    let mut i = 0;
    while fields.len() < 4 {
        while i < data.len() && data[i].is_ascii_whitespace() {
            i += 1;
        }
        let s = i;
        while i < data.len() && !data[i].is_ascii_whitespace() {
            i += 1;
        }
        if s == i {
            return Err("short PPM".into());
        }
        fields.push(String::from_utf8_lossy(&data[s..i]).into_owned());
    }
    i += 1;
    let (w, h): (u32, u32) = (
        fields[1].parse().map_err(|_| "bad PPM")?,
        fields[2].parse().map_err(|_| "bad PPM")?,
    );
    let px = &data[i..];
    if fields[0] != "P6" || px.len() < (w * h * 3) as usize {
        return Err("bad PPM".into());
    }
    let (ow, oh) = (w / scale, h / scale);
    let mut rgb = vec![0u8; (ow * oh * 3) as usize];
    for y in 0..oh {
        for x in 0..ow {
            let mut sum = [0u32; 3];
            for dy in 0..scale {
                for dx in 0..scale {
                    let p = (((y * scale + dy) * w + x * scale + dx) * 3) as usize;
                    for k in 0..3 {
                        sum[k] += px[p + k] as u32;
                    }
                }
            }
            for k in 0..3 {
                rgb[((y * ow + x) * 3) as usize + k] = (sum[k] / (scale * scale)) as u8;
            }
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, ow, oh);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(&rgb).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

// ---- launch / stop ----

#[derive(Default)]
pub struct LaunchOpts {
    pub data: Option<String>,
    pub run_dir: Option<String>,
    pub secs: u64,
    pub input: Option<String>,
    pub exe: Option<String>,
    pub game: Option<String>,
    pub env: Vec<(String, String)>,
    /// Leave GameSetting.ini as it is instead of forcing low settings.
    pub keep_settings: bool,
}

/// Low settings for test runs (owner rule: low settings, low resolution,
/// hidden, muted). 800x600 is the smallest size the runs have verified.
const LOW_SETTINGS: &[(&str, &str)] = &[
    ("Resolution", "800*600"),
    ("WindowSize", "800*600"),
    ("ScreenMode", "SM_WINDOW"),
    ("Quality", "VQ_LOW"),
    ("Shadow", "Low"),
    ("MSAA", "MSAA2X"),
    ("VSync", "Off"),
    ("DepthofField", "Off"),
    ("Glare", "Off"),
    ("SoftParticle", "Off"),
    ("CharacterSelfShadow", "Off"),
];

/// Rewrites every GameSetting.ini under the data folder to LOW_SETTINGS.
fn force_low_settings(data: &str) -> Result<usize, String> {
    let root = Path::new(data).join("ffxii/drive_c/Documents and Settings/Player/My Documents/My Games/FINAL FANTASY XII THE ZODIAC AGE");
    let Ok(dirs) = std::fs::read_dir(&root) else {
        return Ok(0);
    };
    let mut n = 0;
    for d in dirs.flatten() {
        let ini = d.path().join("GameSetting.ini");
        let Ok(text) = std::fs::read_to_string(&ini) else {
            continue;
        };
        let out: Vec<String> = text
            .lines()
            .map(|l| {
                match l
                    .split_once('=')
                    .and_then(|(k, _)| LOW_SETTINGS.iter().find(|(lk, _)| *lk == k))
                {
                    Some((k, v)) => format!("{k}={v}"),
                    None => l.to_string(),
                }
            })
            .collect();
        std::fs::write(&ini, out.join("\r\n") + "\r\n")
            .map_err(|e| format!("{}: {e}", ini.display()))?;
        n += 1;
    }
    Ok(n)
}

/// Our own stdout/stderr must not leak into the game: an inherited pipe
/// keeps the caller (a shell capturing output) waiting until the game exits.
#[cfg(windows)]
fn stop_std_inherit() {
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
    unsafe {
        for h in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let h = GetStdHandle(h);
            if !h.is_null() {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}
#[cfg(not(windows))]
fn stop_std_inherit() {}

fn state_file(port: u16) -> PathBuf {
    std::env::temp_dir().join(format!("ffxii-dev-{port}.pid"))
}

fn env_or(key: &str, given: &Option<String>) -> Option<String> {
    given
        .clone()
        .or_else(|| std::env::var(key).ok())
        .filter(|s| !s.is_empty())
}

/// Starts the recomp hidden (ghost_launch), returns its PID once the dev port answers.
pub fn launch(port: u16, o: &LaunchOpts) -> Result<String, String> {
    if !port_free(port, 10) {
        return Err(format!(
            "something already answers on port {port}; stop it first"
        ));
    }
    let exe = env_or("FFXII_DEV_EXE", &o.exe).ok_or("no exe: --exe or FFXII_DEV_EXE")?;
    let game = env_or("FFXII_GAME_DIR", &o.game).ok_or("no game dir: --game or FFXII_GAME_DIR")?;
    let data = o
        .data
        .clone()
        .ok_or("--data <dir> (the save/data folder, XDG_DATA_HOME) is required")?;
    // The game and ghost_launch run with the run dir as cwd; relative paths would break.
    let data = std::path::absolute(&data)
        .map_err(|e| e.to_string())?
        .display()
        .to_string();
    let ghost = std::env::var("FFXII_DEV_GHOST")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("USERPROFILE")
                .or_else(|_| std::env::var("HOME"))
                .unwrap_or_default();
            Path::new(&home).join(".claude/skills/ghost-godot/ghost_launch.py")
        });
    if !ghost.is_file() {
        return Err(format!(
            "ghost_launch.py not found at {} (FFXII_DEV_GHOST); refusing to start a visible window",
            ghost.display()
        ));
    }
    let run_dir = std::path::absolute(o.run_dir.clone().unwrap_or_else(|| ".".into()))
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
    let pidfile = run_dir.join(format!("dev-{port}.ghostpid"));
    std::fs::remove_file(&pidfile).ok();
    let log = std::fs::File::create(run_dir.join(format!("dev-{port}.log")))
        .map_err(|e| e.to_string())?;
    let settings = if o.keep_settings {
        "settings kept".to_string()
    } else {
        match force_low_settings(&data)? {
            0 => "no GameSetting.ini in the data folder; game defaults".to_string(),
            n => format!("low settings (800x600) in {n} GameSetting.ini"),
        }
    };
    stop_std_inherit();

    let mut cmd = Command::new("python");
    cmd.arg("-I")
        .arg(&ghost)
        .arg(&exe)
        .arg("--game-dir")
        .arg(&game);
    cmd.current_dir(&run_dir)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    cmd.env("XDG_DATA_HOME", &data)
        .env("SDL_AUDIO_DRIVER", "dummy")
        .env("FFXII_PROBE", "1")
        .env("FFXII_TEST_CLOCK", "game")
        .env("GHOST_PIDFILE", &pidfile)
        .env("GHOST_MEM_GB", "24");
    if let Ok(p) = std::env::var("FFXII_DEV_PATH") {
        let old = std::env::var("PATH").unwrap_or_default();
        cmd.env("PATH", format!("{p};{old}"));
    }
    if let Some(i) = &o.input {
        let dir = std::env::var("FFXII_INPUT_DIR").unwrap_or_default();
        let p = if Path::new(i).is_file() || dir.is_empty() {
            PathBuf::from(i)
        } else {
            Path::new(&dir).join(i)
        };
        cmd.env("FFXII_TEST_INPUT", p);
    }
    for (k, v) in &o.env {
        cmd.env(k, v);
    }
    // Last, so nothing above can undo them: never grab the mouse, and the port.
    cmd.env("FFXII_BACKGROUND", "1")
        .env("FFXII_DEVPORT", port.to_string());
    let mut child = cmd.spawn().map_err(|e| format!("python: {e}"))?;

    let t0 = Instant::now();
    let pid: u32 = loop {
        if let Ok(s) = std::fs::read_to_string(&pidfile) {
            if let Ok(p) = s.trim().parse() {
                break p;
            }
        }
        if let Ok(Some(st)) = child.try_wait() {
            return Err(format!(
                "ghost_launch exited ({st}) before the game started; see dev-{port}.log"
            ));
        }
        if t0.elapsed() > Duration::from_secs(30) {
            return Err("no game PID after 30 s".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    below_normal(pid);
    // Watchdog: a detached copy of this tool kills the game after --secs.
    // The state file holds "<game pid> <watchdog pid>"; stop ends both.
    // It runs from a copy in the temp folder, so a rebuild can replace this exe
    // while games run.
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let copy = std::env::temp_dir().join(format!("ffxii-dev-watchdog-{port}.exe"));
    let me = if std::fs::copy(&me, &copy).is_ok() {
        copy
    } else {
        me
    };
    let mut wd = Command::new(me);
    wd.args([
        "_watchdog",
        &pid.to_string(),
        &o.secs.to_string(),
        &port.to_string(),
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        wd.creation_flags(0x0000_0008 | 0x0000_0200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    }
    let wd_pid = wd.spawn().map_err(|e| format!("watchdog: {e}"))?.id();
    std::fs::write(state_file(port), format!("{pid} {wd_pid}")).map_err(|e| e.to_string())?;

    // Wait for the port (the server starts before the game's entry point).
    while t0.elapsed() < Duration::from_secs(60) {
        if let Ok(mut c) = Client::connect(port) {
            let p = c.req("ping", None)?;
            return Ok(format!(
                "pid {pid}, killed after {} s; {settings}; {}",
                o.secs,
                p.trim()
            ));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Err(format!(
        "pid {pid} started but port {port} never answered; see dev-{port}.log"
    ))
}

#[cfg(windows)]
fn below_normal(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, PROCESS_SET_INFORMATION,
    };
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if !h.is_null() {
            SetPriorityClass(h, BELOW_NORMAL_PRIORITY_CLASS);
            CloseHandle(h);
        }
    }
}
#[cfg(not(windows))]
fn below_normal(_pid: u32) {}

fn kill_pid(pid: u32) -> bool {
    Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Kills the process this port's launch started, by its PID only.
fn recorded(port: u16) -> Option<(u32, u32)> {
    let s = std::fs::read_to_string(state_file(port)).ok()?;
    let mut it = s.split_whitespace().map(|t| t.parse::<u32>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0)))
}

pub fn stop(port: u16) -> Result<String, String> {
    let (pid, wd) = recorded(port).ok_or_else(|| format!("no launch recorded for port {port}"))?;
    let ok = kill_pid(pid);
    if wd != 0 && wd != std::process::id() {
        kill_pid(wd);
    }
    std::fs::remove_file(state_file(port)).ok();
    // The dying process can hold the port for a few seconds; wait, so a
    // launch right after stop finds it free.
    port_free(port, 15);
    Ok(if ok {
        format!("killed pid {pid}")
    } else {
        format!("pid {pid} already gone")
    })
}

/// True once nothing answers on the port, polling for up to `secs`.
fn port_free(port: u16, secs: u64) -> bool {
    let t = Instant::now();
    loop {
        let s = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        // Free means bindable: a dying game can refuse connects while its socket
        // still holds the port, and the next game then logs "cannot listen" and
        // runs with no dev port (c312, c501).
        if TcpStream::connect_timeout(&s, Duration::from_millis(300)).is_err() && std::net::TcpListener::bind(s).is_ok() {
            return true;
        }
        if t.elapsed().as_secs() >= secs {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn watchdog(pid: u32, secs: u64, port: u16) {
    std::thread::sleep(Duration::from_secs(secs));
    // Only if this launch is still the recorded one.
    if recorded(port).map(|(p, _)| p == pid).unwrap_or(false) {
        kill_pid(pid);
        std::fs::remove_file(state_file(port)).ok();
    }
}

// ---- command line ----

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut port = std::env::var("FFXII_DEVPORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    if args.len() >= 2 && args[0] == "--port" {
        port = args[1].parse().unwrap_or_else(|_| die("bad --port"));
        args.drain(..2);
    }
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print!("{USAGE}\n{}", cheat::HELP);
        return;
    }
    let cmd = args.remove(0);
    let a = |i: usize| args.get(i).map(String::as_str);
    let need = |i: usize, what: &str| a(i).unwrap_or_else(|| die(format!("{cmd}: missing {what}")));

    let result: Result<String, String> = match cmd.as_str() {
        "bars" => analysis::bars(&args),
        "replay-check" => replaycheck::run(&args),
        "replay-diff" if args.len() == 2 || (args.len() == 3 && args[2] == "--strict") => replaycheck::report(args[0].as_ref(), args[1].as_ref(), args.len() == 3),
        "texpack" => texpack::run(&args),
        "textpack" => textpack::run(&args),
        "pbrmaps" => pbrmaps::run(&args),
        "texmap" => texmap::run_p(port, &args),
        "texcheck" => texcheck::run(&args),
        "datadiff" => datadiff::run(&args),
        "classic" => classic::run(&args),
        "nexus" => nexus::run(&args),
        "hookpoints" if args.first().map(|s| s.as_str()) == Some("build") => hookpoints::run_build(&args[1..]),
        "hooks" => hookpoints::run_hooks(port, &args),
        "view" => viewer::run(port, &args),
        "bench" => bench::run(port, &args),
        "vbf-extract" if args.len() >= 3 && args[0] == "--glob" => {
            // vbf-extract --glob PATTERN OUTDIR [vbf]: every matching archive file, under OUTDIR with its archive path.
            let v = args.get(3).map(|s| s.as_str()).unwrap_or(datadiff::DEFAULT_VBF);
            (|| -> Result<String, String> {
            let mut x = vbf::Vbf::open(v)?;
            let (mut n, mut bytes) = (0usize, 0usize);
            for name in x.names() {
                if !vbf::glob_match(&args[1], &name) {
                    continue;
                }
                let b = x.read(&name)?;
                let dest = std::path::Path::new(&args[2]).join(&name);
                if let Some(p) = dest.parent() {
                    std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                std::fs::write(&dest, &b).map_err(|e| e.to_string())?;
                n += 1;
                bytes += b.len();
            }
            Ok(format!("extracted {n} files ({bytes} bytes) to {}", args[2]))
            })()
        }
        "vbf-extract" if args.len() >= 2 => {
            let v = args.get(2).map(|s| s.as_str()).unwrap_or(datadiff::DEFAULT_VBF);
            let r = vbf::Vbf::open(v).and_then(|mut x| x.read(&args[0])).and_then(|b| std::fs::write(&args[1], b).map_err(|e| e.to_string()));
            match r { Ok(()) => println!("wrote {}", args[1]), Err(e) => { eprintln!("{e}"); std::process::exit(1) } }
            Ok(String::new())
        }
        "texdiff" => texcheck::texdiff(port, &args),
        "phyre" => phyre::run(&args),
        "timeline" => logtl::run(&args),
        "barscan" => analysis::barscan(&args),
        "regress" => analysis::regress(&args),
        "diff" => analysis::diff(&args),
        "strip" => analysis::strip(&args),
        "scenario" => scenario::run(port, &args),
        "recap" => recap::run(&args),
        "dxbc" => dxbc::run(&args),
        "shaders" => dxbc::shaders(&args),
        "sheet" => sheet::sheet(&args),
        "passes" => sheet::passes(&args),
        "mcp" => {
            mcp::serve(port);
            return;
        }
        "_watchdog" => {
            watchdog(
                need(0, "pid").parse().unwrap_or(0),
                need(1, "secs").parse().unwrap_or(600),
                need(2, "port").parse().unwrap_or(port),
            );
            return;
        }
        "launch" => {
            let mut o = LaunchOpts {
                secs: 600,
                ..Default::default()
            };
            let mut i = 0;
            while i < args.len() {
                let v = args
                    .get(i + 1)
                    .cloned()
                    .unwrap_or_else(|| die(format!("{} needs a value", args[i])));
                match args[i].as_str() {
                    "--data" => o.data = Some(v),
                    "--run-dir" => o.run_dir = Some(v),
                    "--secs" => o.secs = v.parse().unwrap_or_else(|_| die("bad --secs")),
                    "--input" => o.input = Some(v),
                    "--exe" => o.exe = Some(v),
                    "--game" => o.game = Some(v),
                    "--settings" => {
                        o.keep_settings = match v.as_str() {
                            "keep" => true,
                            "low" => false,
                            _ => die("--settings low|keep"),
                        }
                    }
                    "--env" => {
                        let (k, val) = v.split_once('=').unwrap_or_else(|| die("--env K=V"));
                        o.env.push((k.into(), val.into()));
                    }
                    other => die(format!("launch: unknown option {other}")),
                }
                i += 2;
            }
            launch(port, &o)
        }
        "stop" => stop(port),
        _ => {
            let mut c = Client::connect(port).unwrap_or_else(|e| die(e));
            match cmd.as_str() {
                "ping" | "pause" | "resume" | "pos" | "npcs" => c.req(&cmd, None),
                "trace" => c.req(&format!("trace {}", need(0, "out.tsv")), None),
                "find" => c.req(&format!("find {}", args.join(" ")), None),
                "fx" | "opt" => match c.req(&format!("opt {}", args.join(" ")).trim_end().to_string(), None) {
                    // Not one of ours: try the game's own settings (GameSetting.ini names).
                    Err(e) if e.starts_with("unknown option") && args.len() == 2 => {
                        let v = &args[1];
                        let lit = if v.parse::<i64>().is_ok() { v.clone() } else { format!("{v:?}") };
                        c.lua(&format!("ffxii.settings.set({:?}, {lit}) return {:?} .. ' ' .. tostring(ffxii.settings.get({:?}))", args[0], args[0], args[0]))
                    }
                    r => r,
                },
                "fps" => c.req(&format!("fps {}", args.join(" ")).trim_end().to_string(), None),
                "audio" | "mod" => c.req(&format!("{} {}", cmd, args.join(" ")).trim_end().to_string(), None),
                "tp" => (|| -> Result<String, String> {
                    let n =
                        |i: usize, w: &str| need(i, w).parse::<f64>().map_err(|e| e.to_string());
                    walk::tp(
                        &mut c,
                        n(0, "x")?,
                        n(1, "z")?,
                        a(2).and_then(|s| s.parse().ok()),
                    )
                })(),
                "warp" => {
                    match u32::from_str_radix(need(0, "map hex").trim_start_matches("0x"), 16) {
                        Ok(m) => {
                            let ent = a(1).and_then(|s| s.parse().ok()).unwrap_or(0);
                            walk::warp_any(&mut c, m, ent, a(2) == Some("armed"), a(2) == Some("slow"))
                        }
                        Err(e) => Err(e.to_string()),
                    }
                }
                "step" => c.req(&format!("step {}", a(0).unwrap_or("1")), None),
                "trace" => c.req(&format!("trace {}", need(0, "0|1")), None),
                "lua" => {
                    let code = match need(0, "code") {
                        "-f" => std::fs::read_to_string(need(1, "file"))
                            .unwrap_or_else(|e| die(e.to_string())),
                        "-" => {
                            let mut s = String::new();
                            std::io::stdin().read_to_string(&mut s).ok();
                            s
                        }
                        _ => args.join(" "),
                    };
                    c.lua(PRELUDE).and_then(|_| c.lua(&code))
                }
                "read" => c.req(
                    &format!(
                        "read {} {}",
                        need(0, "va").trim_start_matches("0x"),
                        need(1, "len")
                    ),
                    None,
                ),
                "write" => c.req(
                    &format!(
                        "write {} {}",
                        need(0, "va").trim_start_matches("0x"),
                        need(1, "hex")
                    ),
                    None,
                ),
                "party" | "state" => c.helper("return dev.party()"),
                "hp" => c.helper(&format!(
                    "return dev.hp({:?}, {})",
                    need(0, "slot"),
                    need(1, "value")
                )),
                "ko" => c.helper(&format!("return dev.ko({:?})", need(0, "slot"))),
                "revive" => c.helper(&format!(
                    "return dev.revive({:?}, {})",
                    need(0, "slot"),
                    a(1).unwrap_or("nil")
                )),
                "watch" => c.helper(&format!(
                    "return dev.watch(0x{})",
                    need(0, "va").trim_start_matches("0x")
                )),
                "counts" => c.helper("return dev.counts()"),
                "press" => match buttons(need(0, "buttons")) {
                    Ok(b) => c.req(&format!("press {b:x} {}", a(1).unwrap_or("0.15")), None),
                    Err(e) => Err(e),
                },
                "tap" => match buttons(need(0, "buttons")) {
                    Ok(b) => c.req(
                        &format!("tap {b:x} {} {}", a(1).unwrap_or("3"), a(2).unwrap_or("4")),
                        None,
                    ),
                    Err(e) => Err(e),
                },
                "stick" => stick(
                    &mut c,
                    need(0, "x").parse().unwrap_or(0.0),
                    need(1, "y").parse().unwrap_or(0.0),
                    a(2).and_then(|s| s.parse().ok()).unwrap_or(0.5),
                ),
                "walkto" | "walk" => (|| -> Result<String, String> {
                    let f =
                        |i: usize, d: f64| a(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(d);
                    let (mut x, mut z) = (
                        need(0, "x").parse::<f64>().map_err(|e| e.to_string())?,
                        need(1, "z").parse::<f64>().map_err(|e| e.to_string())?,
                    );
                    if cmd == "walk" {
                        let p = walk::pos(&mut c)?;
                        x += p[0];
                        z += p[2];
                    }
                    walk::walkto(&mut c, x, z, f(2, 1.0), f(3, 60.0)).map(|s| {
                        s + "
"
                    })
                })(),
                "talk" => {
                    match u32::from_str_radix(need(0, "talk id hex").trim_start_matches("0x"), 16) {
                        Ok(id) => walk::talk(
                            &mut c,
                            id,
                            a(1) == Some("open"),
                            a(2).map(std::path::Path::new),
                        ),
                        Err(e) => Err(e.to_string()),
                    }
                }
                "key" => c.req(
                    &format!("key {} {}", need(0, "name"), a(1).unwrap_or("0.15")),
                    None,
                ),
                "pad" => c.req(&format!("pad {}", args.join(" ")), None),
                "shot" => {
                    let out = PathBuf::from(need(0, "out.png"));
                    let scale = a(1).and_then(|s| s.parse().ok()).unwrap_or(1);
                    shot(&mut c, &out, scale)
                        .map(|png| format!("{} ({} bytes)\n", out.display(), png.len()))
                }
                other => cheat::run(&mut c, other, &args)
                    .unwrap_or_else(|| die(format!("unknown command {other}; ffxii-dev --help"))),
            }
        }
    };
    match result {
        Ok(s) => {
            print!("{s}");
            if !s.is_empty() && !s.ends_with('\n') {
                println!();
            }
        }
        Err(e) => die(e.trim_end()),
    }
}
