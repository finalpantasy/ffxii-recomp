//! Where the inspector's bytes come from. Three backends:
//!
//! * `ffxii-dev`: the recomp's dev port (`FFXII_DEVPORT`, 127.0.0.1): `read`, `write`, `hooks`,
//!   `ping`, `pause`/`resume`/`step`, `shot`, `lua`.
//! * `json`: any program that speaks the generic line protocol below (Spira, GAW, a test double).
//! * `mock`: an in-process memory image, for demos and tests.
//!
//! Generic JSON line protocol: TCP, one JSON object per line each way. Requests carry `op`;
//! replies carry `ok` (and `error` when false). Addresses are numbers or `"0x.."` strings.
//!
//! ```text
//! {"op":"info"}                          -> {"ok":true,"name":"spira","caps":["memory","hooks","control"]}
//! {"op":"read","addr":4096,"len":16}     -> {"ok":true,"hex":"00ff..."}
//! {"op":"write","addr":4096,"hex":"00"}  -> {"ok":true}
//! {"op":"hooks"}                         -> {"ok":true,"hooks":[{"va":..,"owner":"..","via":"..","how":"..","order":0}]}
//! {"op":"ping"}                          -> {"ok":true,"frames":1234,"paused":false}
//! {"op":"pause"|"resume"} / {"op":"step","n":1} -> {"ok":true}
//! {"op":"shot"}                          -> {"ok":true,"bmp_hex":"..."}  (optional)
//! ```
//! `memory` is required, every other capability is optional and listed in `caps`.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct Hook {
    pub va: u64,
    pub order: u32,
    pub via: String,
    pub owner: String,
    pub how: String,
}

pub trait Backend: Send {
    fn name(&self) -> String;
    fn caps(&self) -> Vec<&'static str>;
    fn read(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String>;
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), String>;
    fn hooks(&mut self) -> Result<Vec<Hook>, String> {
        Err("hooks not supported".into())
    }
    fn ping(&mut self) -> Result<Value, String> {
        Err("ping not supported".into())
    }
    /// `pause`, `resume` or `step` (with a frame count).
    fn control(&mut self, _op: &str, _n: u32) -> Result<(), String> {
        Err("control not supported".into())
    }
    /// The next presented frame as a 24-bit BMP.
    fn shot(&mut self) -> Result<Vec<u8>, String> {
        Err("screenshots not supported".into())
    }
    /// Runs Luau on the game thread (dev port only).
    fn lua(&mut self, _code: &str) -> Result<String, String> {
        Err("lua not supported".into())
    }
}

pub fn hex_encode(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

pub fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if s.len() % 2 != 0 {
        return Err("odd number of hex digits".into());
    }
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| format!("bad hex at {}", i * 2))).collect()
}

/// An address given as a JSON number or a `"0x.."` / plain hex string.
pub fn json_addr(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => {
            let t = s.trim();
            match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                Some(h) => u64::from_str_radix(h, 16).ok(),
                None => t.parse().ok().or_else(|| u64::from_str_radix(t, 16).ok()),
            }
        }
        _ => None,
    }
}

pub fn parse_hooks_text(t: &str) -> Vec<Hook> {
    t.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 5 {
                return None;
            }
            Some(Hook { va: u64::from_str_radix(f[0], 16).ok()?, order: f[1].parse().ok()?, via: f[2].into(), owner: f[3].into(), how: f[4..].join(" ") })
        })
        .collect()
}

// ------------------------------------------------------------------ dev port

pub struct DevPort {
    port: u16,
    conn: Option<(BufReader<TcpStream>, TcpStream)>,
    shot_seq: u32,
}

const CHUNK: usize = 16384;

impl DevPort {
    pub fn new(port: u16) -> DevPort {
        DevPort { port, conn: None, shot_seq: 0 }
    }
    fn connect(&mut self) -> Result<(), String> {
        if self.conn.is_some() {
            return Ok(());
        }
        let s = TcpStream::connect(("127.0.0.1", self.port)).map_err(|e| format!("dev port {}: {e}", self.port))?;
        s.set_read_timeout(Some(Duration::from_secs(60))).ok();
        s.set_nodelay(true).ok();
        let w = s.try_clone().map_err(|e| e.to_string())?;
        self.conn = Some((BufReader::new(s), w));
        Ok(())
    }
    /// One request; a broken connection is dropped so the next call reconnects.
    pub fn req(&mut self, line: &str, body: Option<&[u8]>) -> Result<String, String> {
        self.connect()?;
        let r = self.req_inner(line, body);
        if let Err(e) = &r {
            if e.starts_with("io:") {
                self.conn = None;
            }
        }
        r.map_err(|e| e.trim_start_matches("io:").to_string())
    }
    fn req_inner(&mut self, line: &str, body: Option<&[u8]>) -> Result<String, String> {
        let (r, w) = self.conn.as_mut().ok_or("not connected")?;
        let mut out = line.as_bytes().to_vec();
        out.push(b'\n');
        if let Some(b) = body {
            out.extend_from_slice(b);
        }
        w.write_all(&out).map_err(|e| format!("io:{e}"))?;
        let mut head = String::new();
        r.read_line(&mut head).map_err(|e| format!("io:{e}"))?;
        let head = head.trim_end();
        let (status, n) = head.split_once(' ').ok_or_else(|| format!("io:bad reply {head:?}"))?;
        let n: usize = n.parse().map_err(|_| format!("io:bad reply {head:?}"))?;
        let mut buf = vec![0u8; n];
        r.read_exact(&mut buf).map_err(|e| format!("io:{e}"))?;
        let text = String::from_utf8_lossy(&buf).into_owned();
        if status == "ok" {
            Ok(text)
        } else {
            Err(text.trim().to_string())
        }
    }
}

impl Backend for DevPort {
    fn name(&self) -> String {
        format!("ffxii dev port 127.0.0.1:{}", self.port)
    }
    fn caps(&self) -> Vec<&'static str> {
        vec!["memory", "hooks", "ping", "control", "shot", "lua"]
    }
    fn read(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(len);
        let mut done = 0;
        while done < len {
            let n = (len - done).min(CHUNK);
            let t = self.req(&format!("read {:x} {n}", addr + done as u64), None)?;
            out.extend(hex_decode(t.trim())?);
            done += n;
        }
        Ok(out)
    }
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), String> {
        self.req(&format!("write {:x} {}", addr, hex_encode(data)), None).map(|_| ())
    }
    fn hooks(&mut self) -> Result<Vec<Hook>, String> {
        let t = self.req("hooks", None)?;
        Ok(parse_hooks_text(&t))
    }
    fn ping(&mut self) -> Result<Value, String> {
        // "ffxii-dev 1 frames N paused P"
        let t = self.req("ping", None)?;
        let f: Vec<&str> = t.split_whitespace().collect();
        let get = |k: &str| f.iter().position(|x| *x == k).and_then(|i| f.get(i + 1)).and_then(|v| v.parse::<u64>().ok());
        Ok(json!({"frames": get("frames"), "paused": get("paused").map(|v| v != 0), "raw": t.trim()}))
    }
    fn control(&mut self, op: &str, n: u32) -> Result<(), String> {
        match op {
            "pause" | "resume" => self.req(op, None).map(|_| ()),
            "step" => self.req(&format!("step {}", n.max(1)), None).map(|_| ()),
            _ => Err(format!("unknown control {op}")),
        }
    }
    fn shot(&mut self) -> Result<Vec<u8>, String> {
        self.shot_seq += 1;
        let p = std::env::temp_dir().join(format!("gtx-inspector-{}-{}.ppm", std::process::id(), self.shot_seq));
        let ps = p.to_string_lossy().replace('\\', "/");
        self.req(&format!("shot {ps}"), None)?;
        let data = std::fs::read(&p).map_err(|e| format!("{ps}: {e}"));
        std::fs::remove_file(&p).ok();
        ppm_to_bmp(&data?)
    }
    fn lua(&mut self, code: &str) -> Result<String, String> {
        self.req(&format!("lua {}", code.len()), Some(code.as_bytes()))
    }
}

/// P6 PPM to a 24-bit BMP (browsers show BMP; no encoder dependency).
pub fn ppm_to_bmp(d: &[u8]) -> Result<Vec<u8>, String> {
    let mut f = Vec::new();
    let mut i = 0;
    while f.len() < 4 {
        while i < d.len() && d[i].is_ascii_whitespace() {
            i += 1;
        }
        let s = i;
        while i < d.len() && !d[i].is_ascii_whitespace() {
            i += 1;
        }
        if s == i {
            return Err("short PPM".into());
        }
        f.push(String::from_utf8_lossy(&d[s..i]).into_owned());
    }
    i += 1;
    let (w, h): (usize, usize) = (f[1].parse().map_err(|_| "bad PPM")?, f[2].parse().map_err(|_| "bad PPM")?);
    if f[0] != "P6" || d.len() < i + w * h * 3 {
        return Err("bad PPM".into());
    }
    let px = &d[i..];
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut o = Vec::with_capacity(size);
    o.extend_from_slice(b"BM");
    o.extend_from_slice(&(size as u32).to_le_bytes());
    o.extend_from_slice(&[0, 0, 0, 0]);
    o.extend_from_slice(&54u32.to_le_bytes());
    o.extend_from_slice(&40u32.to_le_bytes());
    o.extend_from_slice(&(w as i32).to_le_bytes());
    o.extend_from_slice(&(h as i32).to_le_bytes());
    o.extend_from_slice(&1u16.to_le_bytes());
    o.extend_from_slice(&24u16.to_le_bytes());
    o.extend_from_slice(&[0u8; 24]);
    for y in (0..h).rev() {
        for x in 0..w {
            let p = (y * w + x) * 3;
            o.extend_from_slice(&[px[p + 2], px[p + 1], px[p]]);
        }
        o.resize(o.len() + row - w * 3, 0);
    }
    Ok(o)
}

// ------------------------------------------------------------------ generic JSON

pub struct JsonLine {
    addr: String,
    conn: Option<(BufReader<TcpStream>, TcpStream)>,
    pub info_name: String,
    pub info_caps: Vec<String>,
}

impl JsonLine {
    pub fn connect(addr: &str) -> Result<JsonLine, String> {
        let mut j = JsonLine { addr: addr.to_string(), conn: None, info_name: addr.to_string(), info_caps: vec!["memory".into()] };
        let v = j.call(json!({"op": "info"})).map_err(|e| format!("{addr}: {e}"))?;
        {
            if let Some(n) = v["name"].as_str() {
                j.info_name = n.to_string();
            }
            if let Some(c) = v["caps"].as_array() {
                j.info_caps = c.iter().filter_map(|x| x.as_str().map(String::from)).collect();
            }
        }
        Ok(j)
    }
    fn call(&mut self, req: Value) -> Result<Value, String> {
        if self.conn.is_none() {
            let s = TcpStream::connect(&self.addr).map_err(|e| format!("{}: {e}", self.addr))?;
            s.set_read_timeout(Some(Duration::from_secs(30))).ok();
            let w = s.try_clone().map_err(|e| e.to_string())?;
            self.conn = Some((BufReader::new(s), w));
        }
        let (r, w) = self.conn.as_mut().unwrap();
        let mut line = req.to_string();
        line.push('\n');
        let res = (|| -> Result<Value, String> {
            w.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
            let mut reply = String::new();
            if r.read_line(&mut reply).map_err(|e| e.to_string())? == 0 {
                return Err("connection closed".into());
            }
            serde_json::from_str::<Value>(&reply).map_err(|e| format!("bad reply: {e}"))
        })();
        match res {
            Err(e) => {
                self.conn = None;
                Err(e)
            }
            Ok(v) if v["ok"].as_bool() == Some(true) => Ok(v),
            Ok(v) => Err(v["error"].as_str().unwrap_or("request failed").to_string()),
        }
    }
}

impl Backend for JsonLine {
    fn name(&self) -> String {
        self.info_name.clone()
    }
    fn caps(&self) -> Vec<&'static str> {
        let mut v = vec!["memory"];
        for c in ["hooks", "ping", "control", "shot", "lua"] {
            if self.info_caps.iter().any(|x| x == c) {
                v.push(c);
            }
        }
        v
    }
    fn read(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(len);
        let mut done = 0;
        while done < len {
            let n = (len - done).min(CHUNK);
            let v = self.call(json!({"op": "read", "addr": addr + done as u64, "len": n}))?;
            let b = hex_decode(v["hex"].as_str().ok_or("reply has no hex")?)?;
            if b.len() != n {
                return Err(format!("short read: {} of {n} bytes", b.len()));
            }
            out.extend(b);
            done += n;
        }
        Ok(out)
    }
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), String> {
        self.call(json!({"op": "write", "addr": addr, "hex": hex_encode(data)})).map(|_| ())
    }
    fn hooks(&mut self) -> Result<Vec<Hook>, String> {
        let v = self.call(json!({"op": "hooks"}))?;
        Ok(v["hooks"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|h| Hook {
                        va: json_addr(&h["va"]).unwrap_or(0),
                        order: h["order"].as_u64().unwrap_or(0) as u32,
                        via: h["via"].as_str().unwrap_or("").into(),
                        owner: h["owner"].as_str().unwrap_or("").into(),
                        how: h["how"].as_str().unwrap_or("").into(),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }
    fn ping(&mut self) -> Result<Value, String> {
        self.call(json!({"op": "ping"}))
    }
    fn control(&mut self, op: &str, n: u32) -> Result<(), String> {
        self.call(json!({"op": op, "n": n})).map(|_| ())
    }
    fn shot(&mut self) -> Result<Vec<u8>, String> {
        let v = self.call(json!({"op": "shot"}))?;
        hex_decode(v["bmp_hex"].as_str().ok_or("reply has no bmp_hex")?)
    }
}

// ------------------------------------------------------------------ mock memory

/// A flat memory image at `base`, for demos and tests.
pub struct Mock {
    pub base: u64,
    pub mem: Vec<u8>,
    pub frames: u64,
    pub paused: bool,
}

impl Mock {
    pub fn new(base: u64, size: usize) -> Mock {
        Mock { base, mem: vec![0; size], frames: 0, paused: false }
    }
    fn span(&self, addr: u64, len: usize) -> Result<std::ops::Range<usize>, String> {
        let s = addr.checked_sub(self.base).ok_or("address below the image")? as usize;
        if s + len > self.mem.len() {
            return Err(format!("range {addr:#x}+{len} is outside the image"));
        }
        Ok(s..s + len)
    }
}

impl Backend for Mock {
    fn name(&self) -> String {
        format!("mock image at {:#x}, {} bytes", self.base, self.mem.len())
    }
    fn caps(&self) -> Vec<&'static str> {
        vec!["memory", "ping", "control"]
    }
    fn read(&mut self, addr: u64, len: usize) -> Result<Vec<u8>, String> {
        let r = self.span(addr, len)?;
        Ok(self.mem[r].to_vec())
    }
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), String> {
        let r = self.span(addr, data.len())?;
        self.mem[r].copy_from_slice(data);
        Ok(())
    }
    fn ping(&mut self) -> Result<Value, String> {
        if !self.paused {
            self.frames += 60;
        }
        Ok(json!({"frames": self.frames, "paused": self.paused}))
    }
    fn control(&mut self, op: &str, n: u32) -> Result<(), String> {
        match op {
            "pause" => self.paused = true,
            "resume" => self.paused = false,
            "step" => self.frames += n.max(1) as u64,
            _ => return Err(format!("unknown control {op}")),
        }
        Ok(())
    }
}

/// Serves the generic JSON line protocol over a backend (used by tests and `--serve-mock`).
pub fn serve_json_lines(listener: std::net::TcpListener, mut be: Box<dyn Backend>, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    listener.set_nonblocking(true).ok();
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let Ok((s, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        s.set_nonblocking(false).ok();
        let mut w = match s.try_clone() {
            Ok(w) => w,
            Err(_) => continue,
        };
        let mut r = BufReader::new(s);
        let mut line = String::new();
        loop {
            line.clear();
            if r.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            let reply = match serde_json::from_str::<Value>(&line) {
                Err(e) => json!({"ok": false, "error": e.to_string()}),
                Ok(q) => handle_json(&mut *be, &q),
            };
            if w.write_all(format!("{reply}\n").as_bytes()).is_err() {
                break;
            }
        }
    }
}

pub fn handle_json(be: &mut dyn Backend, q: &Value) -> Value {
    let err = |e: String| json!({"ok": false, "error": e});
    match q["op"].as_str().unwrap_or("") {
        "info" => json!({"ok": true, "name": be.name(), "caps": be.caps()}),
        "read" => match (json_addr(&q["addr"]), q["len"].as_u64()) {
            (Some(a), Some(l)) => match be.read(a, l as usize) {
                Ok(b) => json!({"ok": true, "hex": hex_encode(&b)}),
                Err(e) => err(e),
            },
            _ => err("read needs addr and len".into()),
        },
        "write" => match (json_addr(&q["addr"]), q["hex"].as_str().map(hex_decode)) {
            (Some(a), Some(Ok(b))) => match be.write(a, &b) {
                Ok(()) => json!({"ok": true}),
                Err(e) => err(e),
            },
            _ => err("write needs addr and hex".into()),
        },
        "ping" => match be.ping() {
            Ok(mut v) => {
                v["ok"] = json!(true);
                v
            }
            Err(e) => err(e),
        },
        op @ ("pause" | "resume" | "step") => match be.control(op, q["n"].as_u64().unwrap_or(1) as u32) {
            Ok(()) => json!({"ok": true}),
            Err(e) => err(e),
        },
        _ => err("unknown op".into()),
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, Arc};

    #[test]
    fn hex_roundtrip_and_addr_forms() {
        assert_eq!(hex_decode("00 ff 10").unwrap(), vec![0, 255, 16]);
        assert!(hex_decode("abc").is_err());
        assert_eq!(hex_encode(&[1, 0xab]), "01ab");
        assert_eq!(json_addr(&json!(4096)), Some(4096));
        assert_eq!(json_addr(&json!("0x1000")), Some(4096));
        assert_eq!(json_addr(&json!("zz")), None);
    }

    #[test]
    fn hooks_text() {
        let h = parse_hooks_text("00248030 3 direct luau:gambits entry\n00233C10 1 dispatch native:a.dll wrap extra\nshort\n");
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].va, h[0].order, h[0].how.as_str()), (0x248030, 3, "entry"));
        assert_eq!(h[1].how, "wrap extra");
    }

    #[test]
    fn mock_bounds() {
        let mut m = Mock::new(0x1000, 16);
        m.write(0x1004, &[1, 2, 3]).unwrap();
        assert_eq!(m.read(0x1004, 3).unwrap(), vec![1, 2, 3]);
        assert!(m.read(0x100f, 2).is_err());
        assert!(m.read(0x10, 1).is_err());
    }

    #[test]
    fn json_protocol_roundtrip_over_tcp() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let mut m = Mock::new(0x2000, 64);
        m.mem[8] = 0x7f;
        let th = std::thread::spawn(move || serve_json_lines(l, Box::new(m), s2));
        let mut c = JsonLine::connect(&addr).unwrap();
        assert!(c.caps().contains(&"memory") && c.caps().contains(&"control"));
        assert_eq!(c.read(0x2008, 2).unwrap(), vec![0x7f, 0]);
        c.write(0x2010, &[9, 8]).unwrap();
        assert_eq!(c.read(0x2010, 2).unwrap(), vec![9, 8]);
        assert!(c.read(0x2040, 1).is_err());
        c.control("pause", 1).unwrap();
        assert_eq!(c.ping().unwrap()["paused"], json!(true));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        drop(c);
        th.join().unwrap();
    }

    #[test]
    fn bmp_header() {
        let ppm = b"P6\n2 1\n255\n\xff\x00\x00\x00\xff\x00";
        let b = ppm_to_bmp(ppm).unwrap();
        assert_eq!(&b[..2], b"BM");
        assert_eq!(b.len(), 54 + 8);
        assert_eq!(&b[54..57], &[0, 0, 0xff]); // BGR of the red pixel
    }
}
