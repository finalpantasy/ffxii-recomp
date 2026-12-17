//! The HTTP side: 127.0.0.1 only, one thread per connection, backend calls serialized by a mutex.
use crate::backend::{hex_encode, json_addr};
use crate::views::{encode_value, hooks_json, read_maps, read_table};
use crate::App;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

const PAGE: &str = include_str!("page.html");

pub struct Req {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

pub struct Resp {
    pub status: u16,
    pub ctype: &'static str,
    pub body: Vec<u8>,
}

fn json_resp(status: u16, v: Value) -> Resp {
    Resp { status, ctype: "application/json", body: v.to_string().into_bytes() }
}
fn err(status: u16, m: impl Into<String>) -> Resp {
    json_resp(status, json!({"ok": false, "error": m.into()}))
}

pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => o.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    o.push(v);
                    i += 2;
                } else {
                    o.push(b'%');
                }
            }
            c => o.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}

pub fn parse_request(r: &mut impl BufRead) -> Result<Req, String> {
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    let mut it = line.split_whitespace();
    let (method, target) = (it.next().ok_or("empty request")?.to_string(), it.next().ok_or("no target")?.to_string());
    let (path, qs) = target.split_once('?').unwrap_or((&target, ""));
    let query = qs.split('&').filter(|p| !p.is_empty()).map(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        (pct_decode(k), pct_decode(v))
    }).collect();
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        r.read_line(&mut h).map_err(|e| e.to_string())?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let n: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if n > (4 << 20) {
        return Err("body too large".into());
    }
    let mut body = vec![0u8; n];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    Ok(Req { method, path: path.to_string(), query, headers, body })
}

fn host_ok(req: &Req, port: u16) -> bool {
    let h = req.headers.get("host").map(|s| s.as_str()).unwrap_or("");
    h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}")
}

pub fn handle(app: &App, req: &Req, port: u16) -> Resp {
    // DNS rebinding: only our own host names
    if !host_ok(req, port) {
        return err(403, "bad Host header");
    }
    let post = req.method == "POST";
    if post {
        if req.headers.get("x-inspector-token").map(|t| t.as_str()) != Some(app.token.as_str()) {
            return err(403, "missing or wrong token");
        }
        if let Some(o) = req.headers.get("origin") {
            if o != &format!("http://127.0.0.1:{port}") && o != &format!("http://localhost:{port}") {
                return err(403, "bad Origin");
            }
        }
    } else if req.method != "GET" {
        return err(405, "GET or POST only");
    }
    let q = |k: &str| req.query.get(k).map(|s| s.as_str());
    let body: Value = if post { serde_json::from_slice(&req.body).unwrap_or(Value::Null) } else { Value::Null };
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => {
            let page = PAGE.replace("__TOKEN__", &app.token);
            Resp { status: 200, ctype: "text/html; charset=utf-8", body: page.into_bytes() }
        }
        ("GET", "/api/caps") => {
            let caps = app.be.lock().unwrap().caps();
            let name = app.be.lock().unwrap().name();
            json_resp(200, json!({"game": app.game, "backend": name, "caps": caps, "read_only": app.read_only,
                "tables": app.tables.iter().map(|t| json!({"name": t.name, "struct": t.strukt})).collect::<Vec<_>>(),
                "watches": app.watches.iter().map(|(n, g)| json!({"name": n, "globals": g})).collect::<Vec<_>>(),
                "maps": app.maps.is_some(), "warp": app.warp, "catalog": app.catalog.len(),
                "warnings": app.defs.warnings}))
        }
        ("GET", "/api/structs") => json_resp(200, app.defs.to_json()),
        ("GET", "/api/ping") => match app.be.lock().unwrap().ping() {
            Ok(v) => json_resp(200, json!({"ok": true, "ping": v})),
            Err(e) => err(502, e),
        },
        ("GET", "/api/read") => {
            let (Some(a), Some(l)) = (q("addr").and_then(|s| json_addr(&json!(s))), q("len").and_then(|s| s.parse::<usize>().ok())) else { return err(400, "addr and len") };
            if l > 65536 {
                return err(400, "len up to 65536");
            }
            match app.be.lock().unwrap().read(a, l) {
                Ok(b) => json_resp(200, json!({"ok": true, "addr": a, "hex": hex_encode(&b)})),
                Err(e) => err(502, e),
            }
        }
        // decode `type` (struct name, primitive, or a global's name) at `addr`
        ("GET", "/api/view") => {
            let (mut ty, mut addr) = (None, q("addr").and_then(|s| json_addr(&json!(s))));
            if let Some(g) = q("global").and_then(|g| app.defs.global(g)) {
                ty = Some(g.ty.clone());
                addr = Some(g.va);
            } else if let Some(t) = q("type") {
                ty = app.defs.resolve_type(t);
            }
            let (Some(ty), Some(addr)) = (ty, addr) else { return err(400, "need type+addr or a known global") };
            let size = app.defs.size_of(&ty);
            let bytes = match app.be.lock().unwrap().read(addr, size) {
                Ok(b) => b,
                Err(e) => return err(502, e),
            };
            let leaves = app.defs.decode_at(&ty, addr, &bytes);
            json_resp(200, json!({"ok": true, "addr": addr, "size": size, "hex": hex_encode(&bytes), "leaves": leaves.iter().map(|l| l.to_json()).collect::<Vec<_>>()}))
        }
        ("GET", "/api/table") => {
            let Some(t) = app.tables.iter().find(|t| Some(t.name.as_str()) == q("name")) else { return err(404, "no such table") };
            let names = |va: u64| Some(app.catalog.get(&va).map(|c| c.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("f_{va:08X}")));
            let mut be = app.be.lock().unwrap();
            match read_table(&app.defs, &mut **be, t, &names) {
                Ok(v) => json_resp(200, json!({"ok": true, "table": v})),
                Err(e) => err(502, e),
            }
        }
        ("GET", "/api/hooks") => match app.be.lock().unwrap().hooks() {
            Ok(h) => json_resp(200, json!({"ok": true, "hooks": hooks_json(&h, &app.catalog), "catalog": app.catalog.len()})),
            Err(e) => err(502, e),
        },
        ("GET", "/api/maps") => {
            let Some(m) = &app.maps else { return err(404, "no maps in the adapter") };
            let mut cache = app.maps_cache.lock().unwrap();
            if cache.is_none() {
                let (va, max, ent) = (json_addr(&m["table_va"]).unwrap_or(0), m["max"].as_u64().unwrap_or(0x600) as usize, m["entry_size"].as_u64().unwrap_or(24) as usize);
                match read_maps(&mut **app.be.lock().unwrap(), va, max, ent, m["path_contains"].as_str().unwrap_or("plan_map")) {
                    Ok(v) => *cache = Some(v),
                    Err(e) => return err(502, e),
                }
            }
            json_resp(200, json!({"ok": true, "maps": cache.clone().unwrap_or_default()}))
        }
        ("GET", "/api/warp_status") => {
            if !app.warp {
                return err(404, "no warp");
            }
            let code = "return string.format('%X %s', ffxii.read_u32(0x2164280 + 0x1244), tostring(FWR))";
            match app.be.lock().unwrap().lua(code) {
                Ok(s) => json_resp(200, json!({"ok": true, "status": s.trim()})),
                Err(e) => err(502, e),
            }
        }
        ("GET", "/api/shot") => match app.be.lock().unwrap().shot() {
            Ok(b) => Resp { status: 200, ctype: "image/bmp", body: b },
            Err(e) => err(502, e),
        },
        ("POST", p) if app.read_only && p != "/api/control" => err(403, "inspector started with --read-only"),
        ("POST", "/api/write") => {
            let Some(addr) = json_addr(&body["addr"]) else { return err(400, "addr") };
            let (ty, size) = (body["type"].as_str().unwrap_or(""), body["size"].as_u64().unwrap_or(0) as usize);
            let bytes = if let Some(h) = body["hex"].as_str() {
                crate::backend::hex_decode(h)
            } else {
                encode_value(ty, size, body["value"].as_str().unwrap_or(""))
            };
            let bytes = match bytes {
                Ok(b) if !b.is_empty() && b.len() <= 4096 => b,
                Ok(_) => return err(400, "empty or too long"),
                Err(e) => return err(400, e),
            };
            let mut be = app.be.lock().unwrap();
            if let Err(e) = be.write(addr, &bytes) {
                return err(502, e);
            }
            let after = be.read(addr, bytes.len()).map(|b| hex_encode(&b)).unwrap_or_default();
            json_resp(200, json!({"ok": true, "addr": addr, "wrote": hex_encode(&bytes), "readback": after}))
        }
        ("POST", "/api/control") => {
            let op = body["op"].as_str().unwrap_or("");
            match app.be.lock().unwrap().control(op, body["n"].as_u64().unwrap_or(1) as u32) {
                Ok(()) => json_resp(200, json!({"ok": true})),
                Err(e) => err(502, e),
            }
        }
        ("POST", "/api/warp") => {
            if !app.warp {
                return err(404, "no warp in the adapter");
            }
            let (Some(map), ent) = (json_addr(&body["map"]), body["ent"].as_u64().unwrap_or(0)) else { return err(400, "map") };
            // the game's own map-change request, issued from the frame task runner (tools/ffxii-dev walk.rs)
            let hook = "if not FWH then FWR='idle'; FWH=ffxii.hook(0x248030,function(cpu,original) if FW then local a=FW; FW=nil; local ok,r=pcall(ffxii.call,cpu,0x314440,a[1],a[2],10,1); FWR=ok and ('ret '..tostring(r)) or ('error '..tostring(r)) end original(cpu) end) end return FWH";
            let mut be = app.be.lock().unwrap();
            if let Err(e) = be.lua(hook) {
                return err(502, e);
            }
            match be.lua(&format!("FWR='pending'; FW={{0x{map:X},{ent}}}; return true")) {
                Ok(_) => json_resp(200, json!({"ok": true})),
                Err(e) => err(502, e),
            }
        }
        _ => err(404, "not found"),
    }
}

fn write_resp(s: &mut TcpStream, r: &Resp) {
    let reason = match r.status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        502 => "Bad Gateway",
        _ => "Error",
    };
    let head = format!("HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'self' 'unsafe-inline'; img-src 'self' blob: data:\r\n\r\n", r.status, r.ctype, r.body.len());
    s.write_all(head.as_bytes()).ok();
    s.write_all(&r.body).ok();
}

pub fn serve(app: Arc<App>, port: u16) -> Result<(), String> {
    let l = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    eprintln!("gtx inspector: http://127.0.0.1:{port}/  (backend: {}; Ctrl+C to stop)", app.be.lock().unwrap().name());
    for c in l.incoming() {
        let Ok(mut s) = c else { continue };
        let app = app.clone();
        std::thread::spawn(move || {
            s.set_read_timeout(Some(Duration::from_secs(10))).ok();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let resp = match parse_request(&mut r) {
                Ok(req) => handle(&app, &req, port),
                Err(e) => err(400, e),
            };
            write_resp(&mut s, &resp);
        });
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Mock;
    use crate::cparse::Defs;
    use std::sync::Mutex;

    fn app(ro: bool) -> App {
        let mut defs = Defs::default();
        defs.add_source("struct P { uint32_t hp; float x; };\ninline constexpr Global<P> kP{0x1000};");
        let mut m = Mock::new(0x1000, 0x100);
        m.mem[0] = 42;
        App { defs, tables: vec![], watches: vec![], catalog: Default::default(), maps: None, warp: false, be: Mutex::new(Box::new(m)), token: "tok".into(), read_only: ro, game: "t".into(), maps_cache: Mutex::new(None) }
    }
    fn get(path: &str) -> Req {
        let mut b = std::io::Cursor::new(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:9\r\n\r\n").into_bytes());
        parse_request(&mut b).unwrap()
    }
    fn post(path: &str, tok: &str, host: &str, body: &str) -> Req {
        let t = format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nX-Inspector-Token: {tok}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        parse_request(&mut std::io::Cursor::new(t.into_bytes())).unwrap()
    }
    fn j(r: &Resp) -> Value {
        serde_json::from_slice(&r.body).unwrap()
    }

    #[test]
    fn request_parsing() {
        let r = get("/api/read?addr=0x10&len=4&x=a%20b");
        assert_eq!((r.path.as_str(), r.query["addr"].as_str(), r.query["x"].as_str()), ("/api/read", "0x10", "a b"));
        assert_eq!(pct_decode("%zz%4"), "%zz%4");
    }

    #[test]
    fn view_global_and_edit_with_token() {
        let a = app(false);
        let v = j(&handle(&a, &get("/api/view?global=kP"), 9));
        assert_eq!(v["leaves"][0]["value"], "42");
        // a write needs the token, the right host and passes through type checks
        assert_eq!(handle(&a, &post("/api/write", "bad", "127.0.0.1:9", "{}"), 9).status, 403);
        assert_eq!(handle(&a, &post("/api/write", "tok", "evil.example:9", "{}"), 9).status, 403);
        let w = handle(&a, &post("/api/write", "tok", "127.0.0.1:9", r#"{"addr":4096,"type":"u32","size":4,"value":"7"}"#), 9);
        assert_eq!(w.status, 200);
        assert_eq!(j(&w)["readback"], "07000000");
        let bad = handle(&a, &post("/api/write", "tok", "127.0.0.1:9", r#"{"addr":4096,"type":"u8","size":1,"value":"999"}"#), 9);
        assert_eq!(bad.status, 400);
        let oob = handle(&a, &post("/api/write", "tok", "127.0.0.1:9", r#"{"addr":9999999,"hex":"00"}"#), 9);
        assert_eq!(oob.status, 502);
    }

    #[test]
    fn read_only_refuses_writes_and_host_is_checked() {
        let a = app(true);
        assert_eq!(handle(&a, &post("/api/write", "tok", "127.0.0.1:9", r#"{"addr":4096,"hex":"00"}"#), 9).status, 403);
        let mut g = get("/api/caps");
        g.headers.insert("host".into(), "attacker.test:9".into());
        assert_eq!(handle(&a, &g, 9).status, 403);
        assert_eq!(handle(&a, &get("/"), 9).status, 200);
    }
}
