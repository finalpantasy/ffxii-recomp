// A client for the recomp's dev port (FFXII_DEVPORT, default 7750): one request line, an optional body,
// and a reply "ok N\n<N bytes>" or "err N\n<N bytes>". Same protocol as tools/ffxii-dev.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub fn port() -> u16 {
    std::env::var("FFXII_DEVPORT").ok().and_then(|p| p.parse().ok()).unwrap_or(7750)
}

pub struct Client {
    r: BufReader<TcpStream>,
    w: TcpStream,
}

impl Client {
    pub fn connect(port: u16) -> Result<Client, String> {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let s = TcpStream::connect_timeout(&addr, Duration::from_millis(500))
            .map_err(|e| format!("no game on the dev port 127.0.0.1:{port} ({e}); start it with FFXII_DEVPORT={port} (ffxii-dev launch)"))?;
        s.set_read_timeout(Some(Duration::from_secs(60))).ok();
        Ok(Client { r: BufReader::new(s.try_clone().map_err(|e| e.to_string())?), w: s })
    }

    pub fn req(&mut self, line: &str, body: Option<&[u8]>) -> Result<String, String> {
        let mut out = line.as_bytes().to_vec();
        out.push(b'\n');
        if let Some(b) = body {
            out.extend_from_slice(b);
        }
        self.w.write_all(&out).map_err(|e| e.to_string())?;
        let mut head = String::new();
        self.r.read_line(&mut head).map_err(|e| e.to_string())?;
        let (status, n) = head.trim_end().split_once(' ').ok_or_else(|| format!("bad reply: {head:?}"))?;
        let n: usize = n.parse().map_err(|_| format!("bad reply: {head:?}"))?;
        let mut buf = vec![0u8; n];
        self.r.read_exact(&mut buf).map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&buf).into_owned();
        if status == "ok" { Ok(text) } else { Err(text) }
    }

    /// Runs Luau on the game thread; globals persist between calls.
    pub fn lua(&mut self, code: &str) -> Result<String, String> {
        self.req(&format!("lua {}", code.len()), Some(code.as_bytes()))
    }
}
