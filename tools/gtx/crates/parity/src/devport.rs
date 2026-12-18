//! Talking to a running recomp (dev port) and launching one through `ffxii-dev launch`.
use crate::capture::{unhex, Capture, Snapshot};
use crate::regions::Region;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const TICK_VA: u64 = 0x208F570;
const FLAG_BASE: u64 = 0x215F1C0;

pub struct Dev {
    r: BufReader<TcpStream>,
    w: TcpStream,
}

impl Dev {
    pub fn connect(port: u16, wait: Duration) -> Result<Dev, String> {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let t0 = Instant::now();
        loop {
            match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
                Ok(s) => {
                    s.set_read_timeout(Some(Duration::from_secs(90))).ok();
                    let r = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
                    return Ok(Dev { r, w: s });
                }
                Err(e) if t0.elapsed() > wait => return Err(format!("dev port {port}: {e}")),
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
    }
    pub fn req(&mut self, line: &str) -> Result<String, String> {
        self.w.write_all(format!("{line}\n").as_bytes()).map_err(|e| e.to_string())?;
        let mut head = String::new();
        self.r.read_line(&mut head).map_err(|e| e.to_string())?;
        let head = head.trim_end();
        let (st, n) = head.split_once(' ').ok_or_else(|| format!("bad reply {head:?}"))?;
        let n: usize = n.parse().map_err(|_| format!("bad reply {head:?}"))?;
        let mut buf = vec![0u8; n];
        self.r.read_exact(&mut buf).map_err(|e| e.to_string())?;
        let t = String::from_utf8_lossy(&buf).trim().to_string();
        if st == "ok" { Ok(t) } else { Err(t) }
    }
    pub fn read(&mut self, va: u64, len: usize) -> Result<Vec<u8>, String> {
        unhex(&self.req(&format!("read {va:x} {len}"))?)
    }
    pub fn tick(&mut self) -> Result<u64, String> {
        let b = self.read(TICK_VA, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64)
    }
    pub fn flags(&mut self) -> Result<u32, String> {
        let b = self.read(FLAG_BASE, 0x44)?;
        Ok(b.chunks(4).fold(0u32, |a, c| a | u32::from_le_bytes([c[0], c[1], c[2], c[3]])))
    }
    pub fn frames(&mut self) -> Result<u64, String> {
        let p = self.req("ping")?;
        p.split_whitespace().skip_while(|t| *t != "frames").nth(1).and_then(|n| n.parse().ok()).ok_or(format!("bad ping {p:?}"))
    }
}

/// A scripted pad line: at relative tick `tick`, send `pad <args>`.
pub fn parse_input(text: &str) -> Result<Vec<(u64, String)>, String> {
    let mut v = Vec::new();
    for (n, l) in text.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (t, rest) = l.split_once(char::is_whitespace).ok_or(format!("input line {}: need `<tick> pad <bits> ...`", n + 1))?;
        let rest = rest.trim();
        if !rest.starts_with("pad ") {
            return Err(format!("input line {}: only `pad` lines are supported", n + 1));
        }
        v.push((t.parse().map_err(|_| format!("input line {}: bad tick", n + 1))?, rest.to_string()));
    }
    v.sort_by_key(|x| x.0);
    Ok(v)
}

pub struct CaptureOpts {
    pub port: u16,
    pub regions: Vec<Region>,
    pub ticks: Vec<u64>,
    /// Take a frame image at every Nth snapshot (0 = never). A shot steps two frames.
    pub frame_every: usize,
    pub wait_flags: u32,
    /// When set, ready means this log says "in the field" (the recomp's `--quick` line) instead of the flags.
    pub ready_log: Option<std::path::PathBuf>,
    pub ready_timeout: u64,
    pub settle_frames: u64,
    pub input: Vec<(u64, String)>,
    pub out: std::path::PathBuf,
    pub side: String,
    pub label: String,
    pub fps: Option<u32>,
}

/// Waits for the field, pauses, then steps frame by frame and snapshots at the wanted relative ticks.
pub fn capture(o: &CaptureOpts) -> Result<Capture, String> {
    let mut d = Dev::connect(o.port, Duration::from_secs(60))?;
    std::fs::create_dir_all(&o.out).map_err(|e| e.to_string())?;
    let t0 = Instant::now();
    loop {
        let ready = match &o.ready_log {
            Some(p) => std::fs::read(p).map(|b| String::from_utf8_lossy(&b).contains("in the field")).unwrap_or(false),
            None => d.flags().map(|f| f == o.wait_flags).unwrap_or(false),
        };
        if ready {
            break;
        }
        if t0.elapsed() > Duration::from_secs(o.ready_timeout) {
            return Err(format!("flags never reached {:#X} in {} s (last {:?})", o.wait_flags, o.ready_timeout, d.flags()));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    d.req("pause")?;
    if o.settle_frames > 0 {
        d.req(&format!("step {}", o.settle_frames))?;
    }
    let base = d.tick()?;
    eprintln!("parity: field ready, base tick {base}, flags {:?}", d.flags());
    let mut cap = Capture { side: o.side.clone(), label: o.label.clone(), fps: o.fps, regions: o.regions.clone(), snaps: vec![] };
    let mut inputs = o.input.iter().peekable();
    let mut max_adv: u64 = 1;
    let mut last = base;
    let mut targets = o.ticks.iter().copied().peekable();
    let deadline = Instant::now() + Duration::from_secs(540);
    let mut taken = 0usize;
    while let Some(&want) = targets.peek() {
        if Instant::now() > deadline {
            return Err("capture ran past 9 minutes".into());
        }
        let t = d.tick()?;
        let rel = t.saturating_sub(base);
        while let Some((it, line)) = inputs.peek() {
            if *it <= rel {
                d.req(line)?;
                inputs.next();
            } else {
                break;
            }
        }
        if rel >= want {
            let mut sn = Snapshot { tick: want, actual: Some(rel), abs: Some(t), frame: d.frames().ok(), ..Default::default() };
            for r in &o.regions {
                sn.mem.insert(r.name.clone(), d.read(r.va, r.len)?);
            }
            while targets.peek().map_or(false, |&w| w <= rel) {
                targets.next();
            }
            if o.frame_every > 0 && taken % o.frame_every == 0 {
                let name = format!("frame-{want:06}.ppm");
                let p = std::path::absolute(o.out.join(&name)).map_err(|e| e.to_string())?;
                if d.req(&format!("shot {}", p.display())).is_ok() && p.is_file() {
                    sn.image = Some(name);
                }
            }
            taken += 1;
            cap.snaps.push(sn);
            continue;
        }
        let gap = want - rel;
        let n = ((gap.saturating_sub(1)) / max_adv).max(1).min(8);
        d.req(&format!("step {n}"))?;
        let t2 = d.tick()?;
        if t2 > last {
            max_adv = max_adv.max(((t2 - last) + n - 1) / n);
        }
        last = t2;
    }
    d.req("resume").ok();
    Ok(cap)
}

pub struct Launch {
    pub tool: String,
    pub exe: String,
    pub game_dir: String,
    pub data: String,
    pub port: u16,
    pub secs: u64,
    pub env: Vec<(String, String)>,
    pub run_dir: std::path::PathBuf,
}

fn tool_cmd(l: &Launch) -> Command {
    let mut c = Command::new(&l.tool);
    c.env("FFXII_DEVPORT", l.port.to_string()).current_dir(&l.run_dir).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    c
}

/// Starts the recomp hidden, muted, BelowNormal through `ffxii-dev launch` (which records the PID).
pub fn launch(l: &Launch) -> Result<String, String> {
    std::fs::create_dir_all(&l.run_dir).map_err(|e| e.to_string())?;
    let mut c = tool_cmd(l);
    c.args(["launch", "--data", &l.data, "--settings", "keep", "--run-dir"]).arg(&l.run_dir);
    c.args(["--secs", &l.secs.min(600).to_string(), "--exe", &l.exe, "--game", &l.game_dir]);
    for (k, v) in &l.env {
        c.args(["--env", &format!("{k}={v}")]);
    }
    let o = c.output().map_err(|e| format!("{}: {e}", l.tool))?;
    let text = String::from_utf8_lossy(&o.stdout).trim().to_string() + &String::from_utf8_lossy(&o.stderr);
    if o.status.success() { Ok(text.trim().to_string()) } else { Err(format!("launch failed: {}", text.trim())) }
}

/// Stops the game this launch recorded (by PID, through the tool).
pub fn stop(l: &Launch) {
    let _ = tool_cmd(l).arg("stop").stdout(Stdio::null()).stderr(Stdio::null()).status();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_script() {
        let v = parse_input("# c\n30 pad 0 0 -100\n5 pad 10\n").unwrap();
        assert_eq!(v[0], (5, "pad 10".into()));
        assert_eq!(v[1].0, 30);
        assert!(parse_input("5 tap 1").is_err());
    }
}
