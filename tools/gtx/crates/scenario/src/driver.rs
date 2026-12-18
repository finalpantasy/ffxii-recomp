//! Game drivers: how a scenario launches a game, watches it and talks to it.
//!
//! * `ffxii`: the recomp. Launch goes through `ffxii-dev launch` (hidden desktop, muted, BelowNormal,
//!   PID recorded, watchdog); status, probes and screenshots speak the dev port protocol directly.
//! * `command`: any program. A launch command plus an optional probe command; used for Spira
//!   (`ST bench ...`, `ST check ...`) and GAW, where the run is a command that exits.
use crate::spec::Scenario;
use std::io::{BufRead, BufReader, Read, Write};use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Default)]
pub struct Poll {
    pub alive: bool,
    pub frames: Option<u64>,
    pub exit_code: Option<i32>,
}

pub trait Driver {
    fn name(&self) -> &'static str;
    /// Starts the game; returns a short note (PID etc.).
    fn start(&mut self, evidence: &Path) -> Result<String, String>;
    fn poll(&mut self) -> Poll;
    /// Runs a probe: Lua on the game thread (dev port) or a command, whichever the driver supports.
    fn probe(&mut self, lua: Option<&str>, cmd: Option<&[String]>) -> Result<String, String>;
    /// Writes the next presented frame as PPM.
    fn shot(&mut self, path: &Path) -> Result<(), String>;
    fn log(&self) -> String;
    fn stop(&mut self);
    /// The game's process id, when the driver knows it (for load and CPU sampling).
    fn pid(&self) -> Option<u32> {
        None
    }
}

pub fn make(sc: &Scenario) -> Result<Box<dyn Driver>, String> {
    match sc.driver.as_str() {
        "ffxii" => Ok(Box::new(Ffxii::new(sc)?)),
        "command" => Ok(Box::new(Cmd::new(sc))),
        d => Err(format!("unknown driver {d}")),
    }
}

fn no_window(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | 0x0000_4000); // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
    }
    let _ = c;
}

fn read_log(p: &Path) -> String {
    std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

// ---------------------------------------------------------------- ffxii

pub struct Ffxii {
    sc: Scenario,
    exe: String,
    game_dir: String,
    data: String,
    tool: String,
    run_dir: PathBuf,
    conn: Option<(BufReader<TcpStream>, TcpStream)>,
    launched: bool,
    misses: u32,
}

impl Ffxii {
    pub fn new(sc: &Scenario) -> Result<Ffxii, String> {
        let f = &sc.ffxii;
        let need = |v: &Option<String>, n: &str| v.clone().ok_or(format!("ffxii.{n} is not set (scenario or adapter file)"));
        Ok(Ffxii {
            sc: sc.clone(),
            exe: need(&f.exe, "exe")?,
            game_dir: need(&f.game_dir, "game_dir")?,
            data: need(&f.data, "data")?,
            tool: need(&f.dev_tool, "dev_tool")?,
            run_dir: PathBuf::new(),
            conn: None,
            launched: false,
            misses: 0,
        })
    }

    fn connect(&mut self) -> Result<(), String> {
        if self.conn.is_some() {
            return Ok(());
        }
        let addr = SocketAddr::from(([127, 0, 0, 1], self.sc.ffxii.port));
        let s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|e| format!("dev port {}: {e}", self.sc.ffxii.port))?;
        s.set_read_timeout(Some(Duration::from_secs(60))).ok();
        let r = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
        self.conn = Some((r, s));
        Ok(())
    }

    fn req(&mut self, line: &str, body: Option<&[u8]>) -> Result<String, String> {
        self.connect()?;
        let res = (|| {
            let (r, w) = self.conn.as_mut().unwrap();
            let mut out = line.as_bytes().to_vec();
            out.push(b'\n');
            if let Some(b) = body {
                out.extend_from_slice(b);
            }
            w.write_all(&out).map_err(|e| e.to_string())?;
            let mut head = String::new();
            r.read_line(&mut head).map_err(|e| e.to_string())?;
            let head = head.trim_end();
            let (status, n) = head.split_once(' ').ok_or_else(|| format!("bad reply {head:?}"))?;
            let n: usize = n.parse().map_err(|_| format!("bad reply {head:?}"))?;
            let mut buf = vec![0u8; n];
            r.read_exact(&mut buf).map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&buf).into_owned();
            if status == "ok" {
                Ok(text)
            } else {
                Err(text)
            }
        })();
        if res.is_err() && self.conn.is_some() {
            // A refused request (err reply) keeps the connection; an I/O failure may not, so reconnect next time.
            if let Err(e) = &res {
                if e.contains("os error") || e.contains("failed to fill") || e.contains("bad reply") {
                    self.conn = None;
                }
            }
        }
        res
    }

    fn tool_cmd(&self) -> Command {
        let mut c = Command::new(&self.tool);
        c.env("FFXII_DEVPORT", self.sc.ffxii.port.to_string()).current_dir(&self.run_dir).stdin(Stdio::null());
        no_window(&mut c);
        c
    }
}

impl Driver for Ffxii {
    fn name(&self) -> &'static str {
        "ffxii"
    }

    fn start(&mut self, evidence: &Path) -> Result<String, String> {
        self.run_dir = std::path::absolute(evidence.join("run")).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.run_dir).map_err(|e| e.to_string())?;
        let f = &self.sc.ffxii;
        let mut c = self.tool_cmd();
        c.args(["launch", "--data", &self.data, "--run-dir"]).arg(&self.run_dir);
        c.args(["--secs", &(self.sc.secs + 60).min(600).to_string(), "--exe", &self.exe, "--game", &self.game_dir]);
        if f.keep_settings {
            c.args(["--settings", "keep"]);
        }
        let mut env = self.sc.env.clone();
        if f.quick {
            env.insert("FFXII_QUICK".into(), "1".into());
        }
        if let Some(m) = &f.map {
            env.insert("FFXII_QUICK_MAP".into(), m.clone());
        }
        for (k, v) in &env {
            c.args(["--env", &format!("{k}={v}")]);
        }
        let out = c.output().map_err(|e| format!("{}: {e}", self.tool))?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string() + &String::from_utf8_lossy(&out.stderr);
        if !out.status.success() {
            return Err(format!("launch failed: {}", text.trim()));
        }
        self.launched = true;
        Ok(text.trim().to_string())
    }

    fn poll(&mut self) -> Poll {
        match self.req("ping", None) {
            Ok(p) => {
                self.misses = 0;
                let frames = p.split_whitespace().skip_while(|t| *t != "frames").nth(1).and_then(|n| n.parse().ok());
                Poll { alive: true, frames, exit_code: None }
            }
            Err(_) => {
                self.misses += 1;
                // The game thread can be busy for a while (loads); call it dead after 5 misses in a row.
                Poll { alive: self.misses < 5, frames: None, exit_code: None }
            }
        }
    }

    fn probe(&mut self, lua: Option<&str>, _cmd: Option<&[String]>) -> Result<String, String> {
        let code = lua.ok_or("the ffxii driver probes with \"lua\"")?;
        self.req(&format!("lua {}", code.len()), Some(code.as_bytes()))
    }

    fn shot(&mut self, path: &Path) -> Result<(), String> {
        let abs = std::path::absolute(path).map_err(|e| e.to_string())?;
        let mut last = String::new();
        for _ in 0..4 {
            std::fs::remove_file(&abs).ok();
            match self.req(&format!("shot {}", abs.display()), None) {
                Ok(_) if abs.is_file() => return Ok(()),
                Ok(_) => last = "shot reported done but wrote no file".into(),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn pid(&self) -> Option<u32> {
        let t = std::fs::read_to_string(self.run_dir.join(format!("dev-{}.ghostpid", self.sc.ffxii.port))).ok()?;
        t.split_whitespace().next()?.parse().ok()
    }

    fn log(&self) -> String {
        read_log(&self.run_dir.join(format!("dev-{}.log", self.sc.ffxii.port)))
    }

    fn stop(&mut self) {
        self.conn = None;
        if self.launched {
            // `stop` kills only the PID this launch recorded.
            let _ = self.tool_cmd().arg("stop").stdout(Stdio::null()).stderr(Stdio::null()).status();
            self.launched = false;
        }
    }
}

// ---------------------------------------------------------------- command

pub struct Cmd {
    sc: Scenario,
    child: Option<Child>,
    exit: Option<i32>,
    log_path: PathBuf,
    t0: Option<Instant>,
}

impl Cmd {
    pub fn new(sc: &Scenario) -> Cmd {
        Cmd { sc: sc.clone(), child: None, exit: None, log_path: PathBuf::new(), t0: None }
    }
}

impl Driver for Cmd {
    fn name(&self) -> &'static str {
        "command"
    }

    fn start(&mut self, evidence: &Path) -> Result<String, String> {
        self.log_path = evidence.join("launch.log");
        let log = std::fs::File::create(&self.log_path).map_err(|e| e.to_string())?;
        let l = &self.sc.launch;
        let mut c = Command::new(&l.cmd[0]);
        c.args(&l.cmd[1..]).envs(&self.sc.env).stdin(Stdio::null()).stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log);
        if let Some(d) = &l.cwd {
            c.current_dir(d);
        }
        no_window(&mut c);
        let ch = c.spawn().map_err(|e| format!("{}: {e}", l.cmd[0]))?;
        let note = format!("pid {}", ch.id());
        self.child = Some(ch);
        self.t0 = Some(Instant::now());
        Ok(note)
    }

    fn poll(&mut self) -> Poll {
        if let Some(c) = self.child.as_mut() {
            if self.exit.is_none() {
                if let Ok(Some(st)) = c.try_wait() {
                    self.exit = Some(st.code().unwrap_or(-1));
                }
            }
        }
        Poll { alive: self.exit.is_none(), frames: None, exit_code: self.exit }
    }

    fn probe(&mut self, _lua: Option<&str>, cmd: Option<&[String]>) -> Result<String, String> {
        let cmd = cmd.filter(|c| !c.is_empty()).ok_or("the command driver probes with \"cmd\"")?;
        let mut c = Command::new(&cmd[0]);
        c.args(&cmd[1..]).envs(&self.sc.env).stdin(Stdio::null());
        no_window(&mut c);
        let o = c.output().map_err(|e| format!("{}: {e}", cmd[0]))?;
        let mut s = String::from_utf8_lossy(&o.stdout).into_owned();
        if !o.status.success() {
            s.push_str(&format!("\n[probe exit {}]", o.status.code().unwrap_or(-1)));
        }
        Ok(s)
    }

    fn shot(&mut self, _path: &Path) -> Result<(), String> {
        Err("the command driver cannot take screenshots".into())
    }

    fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(|c| c.id())
    }

    fn log(&self) -> String {
        read_log(&self.log_path)
    }

    fn stop(&mut self) {
        // Only the child this run spawned, by its handle.
        if let Some(c) = self.child.as_mut() {
            if self.exit.is_none() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}
