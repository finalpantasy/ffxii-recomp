// The MCP server (stdio, newline-delimited JSON-RPC 2.0) and the local JSON API (HTTP on 127.0.0.1) over ops::call.
use crate::ops::{self, Ctx};
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};

pub fn mcp(ctx: &mut Ctx) -> Result<String, String> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            let _ = writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}));
            continue;
        };
        let id = req.get("id").cloned();
        let method = req["method"].as_str().unwrap_or("");
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => Ok(json!({
                "protocolVersion": req["params"]["protocolVersion"].as_str().unwrap_or("2024-11-05"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "ffxii-mod", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Player modding toolkit for the FFXII recomp. Every change is written into a normal mod folder (mod.ini, patch/, files/) under the mods folder; the game install is never touched. Start with items_list / shops_list / chests_list to find ids, then item_set, shop_edit or randomize.",
            })),
            "tools/list" => Ok(json!({"tools": ops::catalog().into_iter().map(|(n, d, s)| json!({"name": n, "description": d, "inputSchema": s})).collect::<Vec<_>>()})),
            "tools/call" => {
                let name = req["params"]["name"].as_str().unwrap_or("");
                let args = req["params"].get("arguments").cloned().unwrap_or(json!({}));
                Ok(match ops::call(ctx, name, &args) {
                    Ok(v) => json!({"content": [{"type": "text", "text": serde_json::to_string_pretty(&v).unwrap()}]}),
                    Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
                })
            }
            "ping" => Ok(json!({})),
            m if m.starts_with("notifications/") => continue,
            m => Err((-32601, format!("unknown method {m}"))),
        };
        if id.is_none() {
            continue;
        }
        let resp = match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((c, m)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": c, "message": m}}),
        };
        writeln!(out, "{resp}").map_err(|e| e.to_string())?;
        out.flush().ok();
    }
    Ok(String::new())
}

/// GET /api/ops lists the operations; POST /api/<op> with a JSON body runs one. Binds 127.0.0.1 only.
pub fn serve(ctx: &mut Ctx, port: u16) -> Result<String, String> {
    let l = std::net::TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
    eprintln!("ffxii-mod API on http://127.0.0.1:{port}/api/ (GET ops, POST <op> with JSON); Ctrl+C stops");
    for s in l.incoming() {
        let Ok(mut s) = s else { continue };
        let (code, body) = match handle(ctx, &mut s) {
            Ok(v) => (200, v),
            Err((c, e)) => (c, json!({"error": e})),
        };
        let b = serde_json::to_string_pretty(&body).unwrap();
        let _ = write!(s, "HTTP/1.1 {code} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", if code == 200 { "OK" } else { "Error" }, b.len());
    }
    Ok(String::new())
}

fn handle(ctx: &mut Ctx, s: &mut std::net::TcpStream) -> Result<Value, (u16, String)> {
    let mut r = std::io::BufReader::new(s.try_clone().map_err(|e| (500, e.to_string()))?);
    let mut first = String::new();
    r.read_line(&mut first).map_err(|e| (400, e.to_string()))?;
    let mut len = 0usize;
    let mut origin = false;
    loop {
        let mut h = String::new();
        r.read_line(&mut h).map_err(|e| (400, e.to_string()))?;
        let t = h.trim();
        if t.is_empty() {
            break;
        }
        let low = t.to_lowercase();
        if let Some(v) = low.strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
        // refuse browser cross-site requests: a web page must not be able to write mods
        if low.starts_with("origin:") && !low.contains("127.0.0.1") && !low.contains("localhost") {
            origin = true;
        }
    }
    if origin {
        return Err((403, "cross-origin requests are refused".into()));
    }
    if len > 1 << 20 {
        return Err((413, "body too large".into()));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).map_err(|e| (400, e.to_string()))?;
    let parts: Vec<&str> = first.split_whitespace().collect();
    let (method, path) = (parts.first().copied().unwrap_or(""), parts.get(1).copied().unwrap_or(""));
    let op = path.strip_prefix("/api/").ok_or((404, "use /api/<op>".to_string()))?;
    if method == "GET" && (op == "ops" || op.is_empty()) {
        return Ok(Value::Array(ops::catalog().into_iter().map(|(n, d, s)| json!({"op": n, "description": d, "args": s})).collect()));
    }
    if method != "POST" {
        return Err((405, "POST /api/<op> with a JSON body".into()));
    }
    let args: Value = if body.is_empty() { json!({}) } else { serde_json::from_slice(&body).map_err(|e| (400, format!("bad JSON: {e}")))? };
    ops::call(ctx, op, &args).map_err(|e| (422, e))
}
