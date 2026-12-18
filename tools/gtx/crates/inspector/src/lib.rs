//! gtx inspector: a local web page (127.0.0.1 only, no network, one self-contained HTML file)
//! that inspects and edits a running game through a backend.
//!
//! Backends: the FFXII recomp's dev port (default), any program speaking the generic JSON line
//! protocol (`--backend json --addr HOST:PORT`, see `backend.rs`), or an in-process mock image.
//! Panels come from the adapter file (`--game FILE.json`): struct definitions parsed from C++
//! headers, tables of structs (party, tasks), watched globals (camera), the hook catalog and a
//! map table. Writes need a per-run token, a confirm in the page, and are refused with `--read-only`.
mod backend;
mod cparse;
mod http;
mod views;

use backend::{Backend, DevPort, JsonLine, Mock};
use gtx_core::{flag, opt, usage, Game, PASS, USAGE};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub use backend::{handle_json, serve_json_lines};
pub use cparse::Defs;

const TOOL: &str = "inspector";
const HELP: &str = "[--game FILE.json] [--root DIR] [--backend ffxii-dev|json|mock] [--port DEVPORT=7750] [--addr HOST:PORT] [--listen PORT=8725] [--header FILE]... [--read-only] [--check]\n\
  serves http://127.0.0.1:<listen>/ ; --check parses the definitions, connects, prints a JSON summary and exits (no server)";

pub struct App {
    pub defs: Defs,
    pub tables: Vec<views::Table>,
    pub watches: Vec<(String, Vec<String>)>,
    pub catalog: std::collections::HashMap<u64, views::CatalogEntry>,
    pub maps: Option<Value>,
    pub warp: bool,
    pub be: Mutex<Box<dyn Backend>>,
    pub token: String,
    pub read_only: bool,
    pub game: String,
    pub maps_cache: Mutex<Option<Vec<Value>>>,
}

fn find_root(game: &Game, args: &[String], probe: &str) -> Option<PathBuf> {
    if let Some(r) = opt(args, "--root") {
        return Some(r.into());
    }
    if let Ok(r) = std::env::var("FFXII_REPO_ROOT") {
        return Some(r.into());
    }
    if let Ok(c) = std::env::current_dir() {
        let mut p: Option<&Path> = Some(&c);
        while let Some(d) = p {
            if d.join(probe).exists() {
                return Some(d.to_path_buf());
            }
            p = d.parent();
        }
    }
    game.root.clone().filter(|r| r.join(probe).exists())
}

pub fn build_app(args: &[String]) -> Result<App, String> {
    let game = Game::load(args)?;
    let mut defs = Defs::default();
    let mut headers: Vec<String> = game.raw["headers"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    headers.extend(args.windows(2).filter(|w| w[0] == "--header").map(|w| w[1].clone()));
    let probe = headers.first().cloned().unwrap_or_else(|| "analysis".into());
    let root = find_root(&game, args, &probe);
    for h in &headers {
        let p = if Path::new(h).is_absolute() { PathBuf::from(h) } else { root.clone().ok_or("no repo root: pass --root DIR")?.join(h) };
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        defs.add_source(&t);
    }
    if let Some(s) = game.raw["extra_structs"].as_str() {
        defs.add_source(s);
    }
    if let Some(s) = game.raw["extra_globals"].as_array() {
        for g in s {
            let (Some(n), Some(va)) = (g["name"].as_str(), views::num_field(&g["va"])) else { continue };
            let ty = g["type"].as_str().and_then(|t| defs.resolve_type(t)).unwrap_or(cparse::Ty::Prim(cparse::Prim::U32));
            defs.globals.push(cparse::Global { name: n.into(), ty, va });
        }
    }
    let mut tables = Vec::new();
    for t in game.raw["tables"].as_array().into_iter().flatten() {
        tables.push(views::Table::from_json(t)?);
    }
    let watches = game.raw["watch"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|w| Some((w["name"].as_str()?.to_string(), w["globals"].as_array()?.iter().filter_map(|g| g.as_str().map(String::from)).collect())))
                .collect()
        })
        .unwrap_or_default();
    let catalog = match (game.raw["hook_catalog"].as_str(), &root) {
        (Some(c), Some(r)) => std::fs::read_to_string(r.join(c)).map(|t| views::parse_catalog(&t)).unwrap_or_default(),
        _ => Default::default(),
    };
    let be: Box<dyn Backend> = match opt(args, "--backend").as_deref().unwrap_or("ffxii-dev") {
        "ffxii-dev" => Box::new(DevPort::new(opt(args, "--port").and_then(|p| p.parse().ok()).or_else(|| std::env::var("FFXII_DEVPORT").ok().and_then(|p| p.parse().ok())).unwrap_or(7750))),
        "json" => Box::new(JsonLine::connect(&opt(args, "--addr").ok_or("--backend json needs --addr HOST:PORT")?)?),
        "mock" => Box::new(demo_mock(&defs)),
        b => return Err(format!("unknown backend {b}")),
    };
    // a token from the clock and the pid: it only has to be unguessable by other web pages
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
    let token = format!("{:016x}{:08x}", (t as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ((t >> 64) as u64), std::process::id());
    Ok(App {
        defs,
        tables,
        watches,
        catalog,
        maps: game.raw.get("maps").cloned().filter(|m| !m.is_null()),
        warp: game.raw["warp"].as_str() == Some("ffxii"),
        be: Mutex::new(be),
        token,
        read_only: flag(args, "--read-only"),
        game: if game.name.is_empty() { "generic".into() } else { game.name.clone() },
        maps_cache: Mutex::new(None),
    })
}

/// A small memory image for `--backend mock`: one value per global, so every panel has something to show.
fn demo_mock(defs: &Defs) -> Mock {
    let mut m = Mock::new(0, 0x300_0000);
    for (i, g) in defs.globals.iter().enumerate() {
        if (g.va as usize) + 64 < m.mem.len() {
            let o = g.va as usize;
            m.mem[o..o + 4].copy_from_slice(&((i as u32 + 1) * 3).to_le_bytes());
        }
    }
    m
}

pub fn run(args: &[String]) -> i32 {
    if flag(args, "--help") || flag(args, "-h") {
        return usage(TOOL, HELP);
    }
    let app = match build_app(args) {
        Ok(a) => a,
        Err(e) => return usage(TOOL, &e),
    };
    if flag(args, "--check") {
        let caps = app.be.lock().unwrap().caps();
        let ping = app.be.lock().unwrap().ping().ok();
        let mut sum = json!({"game": app.game, "structs": app.defs.structs.len(), "globals": app.defs.globals.len(), "tables": app.tables.len(),
            "catalog_entries": app.catalog.len(), "warnings": app.defs.warnings, "caps": caps, "ping": ping});
        let probe = app.be.lock().unwrap().read(app.defs.globals.first().map(|g| g.va).unwrap_or(0), 4);
        sum["memory_read"] = match probe {
            Ok(b) => json!(backend::hex_encode(&b)),
            Err(e) => json!({"error": e}),
        };
        println!("{}", serde_json::to_string_pretty(&sum).unwrap_or_default());
        return if sum["memory_read"].is_object() || !app.defs.warnings.is_empty() { 1 } else { PASS };
    }
    let port: u16 = opt(args, "--listen").and_then(|p| p.parse().ok()).unwrap_or(8725);
    match http::serve(std::sync::Arc::new(app), port) {
        Ok(()) => PASS,
        Err(e) => {
            eprintln!("gtx {TOOL}: {e}");
            USAGE
        }
    }
}
