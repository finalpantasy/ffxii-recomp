//! MCP server on stdio (newline-delimited JSON-RPC 2.0): the ffxii-dev
//! commands as tools, so an agent can drive a live game run directly.

use crate::{buttons, launch, shot, stick, stop, Client, LaunchOpts};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

fn tools() -> Value {
    let port = json!({"type": "integer", "description": "dev port (default FFXII_DEVPORT or 7750)"});
    json!([
        {"name": "game_launch", "description": "Start the FFXII recomp on the hidden desktop (ghost_launch, muted, BelowNormal, mouse never grabbed, low settings at 800x600 unless keep_settings) with its dev port open; it is killed after `secs` (default 600). Returns once the port answers.",
         "inputSchema": {"type": "object", "required": ["data"], "properties": {
            "data": {"type": "string", "description": "data folder (XDG_DATA_HOME) holding the saves; use a copy per run"},
            "run_dir": {"type": "string", "description": "working folder for logs and frame dumps"},
            "secs": {"type": "integer"}, "input": {"type": "string", "description": "optional FFXII_TEST_INPUT script (name in FFXII_INPUT_DIR or a path), e.g. a load-the-save script"},
            "exe": {"type": "string"}, "game": {"type": "string"},
            "env": {"type": "object", "description": "extra environment, e.g. {\"FFXII_MODS_DIR\": \"...\"}"}, "keep_settings": {"type": "boolean", "description": "leave GameSetting.ini as is (default: force low settings)"}, "port": port}}},
        {"name": "game_stop", "description": "Kill the recomp that game_launch started on this port (by PID).",
         "inputSchema": {"type": "object", "properties": {"port": port}}},
        {"name": "game_ping", "description": "Frames so far, whether the game thread is paused, and the player x y z in the field (y is up).",
         "inputSchema": {"type": "object", "properties": {"port": port}}},
        {"name": "game_lua", "description": "Run Luau on the game thread with the ffxii mod API (ffxii.read_u32/write_u32/..., ffxii.call, ffxii.hook) and the dev.* helpers (dev.party(), dev.ko(slot|'all'), dev.hp, dev.revive, dev.flags(), dev.ticks(), dev.watch(va)). Globals persist between calls. Returns printed lines and return values.",
         "inputSchema": {"type": "object", "required": ["code"], "properties": {"code": {"type": "string"}, "port": port}}},
        {"name": "game_memory", "description": "Read (hex dump) or write guest memory. va is a guest virtual address in hex (image at 0x120000).",
         "inputSchema": {"type": "object", "required": ["op", "va"], "properties": {
            "op": {"enum": ["read", "write"]}, "va": {"type": "string"}, "len": {"type": "integer"}, "hex": {"type": "string"}, "port": port}}},
        {"name": "game_party", "description": "Party members (slots 0-5 Vaan, Ashe, Fran, Balthier, Basch, Penelo; 13 the guest): show HP and status, set HP, KO (status 1 and 0 HP) or revive.",
         "inputSchema": {"type": "object", "properties": {
            "op": {"enum": ["show", "hp", "ko", "revive"]}, "slot": {"type": "string", "description": "slot number or 'all'"},
            "value": {"type": "integer"}, "port": port}}},
        {"name": "game_input", "description": "Input: press pad buttons (a b x y lb rb back start ls rs dpup dpdown dpleft dpright, joined with +; press counts game frames: hold (3) then gap (4), reliable at any frame rate), move the left stick (x, y in -1..1, up positive) for secs, or press a keyboard key by SDL name (Return, Escape, Up). Prompts in this game open with key Return, move with the pad d-pad.",
         "inputSchema": {"type": "object", "required": ["kind"], "properties": {
            "kind": {"enum": ["press", "stick", "key"]}, "buttons": {"type": "string"}, "key": {"type": "string"},
            "x": {"type": "number"}, "y": {"type": "number"}, "secs": {"type": "number"}, "hold": {"type": "integer"}, "gap": {"type": "integer"}, "port": port}}},
        {"name": "game_shot", "description": "Screenshot of the next presented frame (PNG). scale 2 (default) is half size.",
         "inputSchema": {"type": "object", "properties": {"scale": {"type": "integer"}, "path": {"type": "string"}, "port": port}}},
        {"name": "game_time", "description": "Pause the game thread at the frame limiter, resume it, or step n frames (requests still run while paused).",
         "inputSchema": {"type": "object", "required": ["op"], "properties": {"op": {"enum": ["pause", "resume", "step"]}, "frames": {"type": "integer"}, "port": port}}},
        {"name": "game_cheat", "description": "Dev powers on the live game. op and args as the CLI takes them (slot: 0-5 Vaan Ashe Fran Balthier Basch Penelo, a list 0,3, or all). chars [slot]: level, EXP, LP, licenses, HP, MP. heal [slot]: HP, MP and Mist bars (rec8 +0x4E) to max. lead [slot]: show or set the party leader. act <id hex> [user] [target]: run battle action id through the executor 0x385F60 (user/target: slot 0-5, foe, none or a record address; default leader on a live foe) - covers foe abilities, Esper attacks, Concurrences without menus. lineup [slots]: show or set the battle party (up to 3 slots in order, e.g. 0,2,5; the first leads). status [slot] [name|bit] [off] [raw]: show statuses, or inflict or cure (off) one through the game routine 0x30E360 (ko petrify stone stop blind poison silence oil slow disease protect berserk, or bit 0-31). gil [n|+n]. lp <slot> <n|+n>. level <slot> <L> (the game's own level-up, raise only). exp <slot> <n>. licenses <slot> all|none|<92 hex>. maxout [slot] (level 99 + every license). give <hex id|lo-hi|name> [n] [set] through the game's handlers (00xx items, 10xx-11xx gear, 20xx loot, 30xx magicks, 40xx technicks, 60xx gambits, 80xx key items). items [filter]: givable ids and names (items, gear, loot, magicks); gear [filter]: gear only. names <sub> [filter] or names find <text>: word-table lookup.",
         "inputSchema": {"type": "object", "required": ["op"], "properties": {"op": {"enum": ["chars", "heal", "status", "lead", "lineup", "act", "talkables", "foes", "tpfoe", "touches", "tptouch", "gil", "lp", "level", "exp", "licenses", "maxout", "give", "items", "inventory", "gear", "names", "gambit"]}, "args": {"type": "string", "description": "space-separated arguments, e.g. \"all 50\" for level, \"4 0 foe: nearest visible then flare\" for gambit"}, "port": port}}},
        {"name": "game_nav", "description": "Move around without playing. warp: load map `map` (hex id from coverage-run/maps.tsv, e.g. 122 = Rabanastre Muthru Bazaar) at entrance `ent` by exiting to title and reloading the newest save (armed: true only arms it for the next map load). tp: teleport the player to ground point x, z (y kept unless given). walkto: walk to ground point x, z with position feedback (camera-calibrated stick). npcs: actors the talk search sees near the player with their positions, nearest first, plus the current talk target (non-zero = pressing B talks). find: guest addresses in [lo, hi) holding hex bytes. talk: stand at talk object `id` (hex, as talkables prints it) and turn until it is the talk target (counters from the customer side); open: true also presses B, saves `shot` if given, and closes the dialog with A first so no fare or shop default is accepted.",
         "inputSchema": {"type": "object", "required": ["op"], "properties": {"op": {"enum": ["warp", "tp", "walkto", "npcs", "find", "talk"]}, "map": {"type": "string"}, "id": {"type": "string"}, "open": {"type": "boolean"}, "shot": {"type": "string"}, "ent": {"type": "integer"}, "armed": {"type": "boolean"}, "slow": {"type": "boolean"}, "x": {"type": "number"}, "z": {"type": "number"}, "tol": {"type": "number"}, "secs": {"type": "number"}, "lo": {"type": "string"}, "hi": {"type": "string"}, "hex": {"type": "string"}, "align": {"type": "integer"}, "port": port}}}
        ,{"name": "shot_tools", "description": "Offline analysis of shots, dumps, logs and shaders (no running game needed). op bars: black letterbox rows/columns and content aspect of image files. diff: two same-size images, mean error, PSNR, changed box, optional diff PNG (args: a b --out d.png). strip: labeled contact sheet of a folder or list of PNG/PPM shots. sheet: labeled contact sheet of rt-*.ppm render-target dumps (--log game.log). passes: the [passlog] pass table from a game log (--frame N --detail --ps HASH). dxbc: disassemble sh-*.dxbc shader dumps (--grep TEXT, --out DIR). recap: what changed/checked/open from a Claude Code transcript .jsonl. args is the CLI argument list, e.g. [\"s1.png\", \"s2.png\", \"--out\", \"d.png\"].",
         "inputSchema": {"type": "object", "required": ["op", "args"], "properties": {"op": {"enum": ["bars", "texmap", "texcheck", "datadiff", "classic", "nexus", "bench", "texpack", "pbrmaps", "phyre", "timeline", "barscan", "diff", "regress", "strip", "sheet", "passes", "dxbc", "shaders", "recap"]}, "args": {"type": "array", "items": {"type": "string"}}}}},
        {"name": "hook_points", "description": "The hook point catalog (analysis/maps/hookpoints.tsv): every lifted function entry, probe, replace, crt line, dispatch target, task handler, named global and known label. op live: hooks installed in the running game (needs the dev port; va optional; catalog=true adds catalog names): VA, order, via engine/native/luau/wasm, owner, how entry/direct/dispatch. op search: text in names, notes or addresses (query). info: one address (va): its row, containing function, other points in it, nearby probes. list: all rows of one kind (kind: entry, probe, replace, crt, dispatch, task, global, known). add: append `hook <va> <name>` to analysis/maps/lifter.manifest (va, name, optional why); it must be an instruction start inside a lifted function with no probe yet. add changes a file and needs confirm=true; dry_run=true shows the line without writing; after add run `bash tools/relift.sh`.",
         "inputSchema": {"type": "object", "required": ["op"], "properties": {"op": {"enum": ["search", "info", "list", "add", "live"]}, "catalog": {"type": "boolean"}, "query": {"type": "string"}, "va": {"type": "string"}, "kind": {"type": "string"}, "name": {"type": "string"}, "why": {"type": "string"}, "limit": {"type": "integer"}, "dry_run": {"type": "boolean"}, "confirm": {"type": "boolean"}}}},
        {"name": "game_view", "description": "In-engine model viewer: an orbit camera around a character with the HUD hidden, for reviewing models and textures. op open: start the game in the viewer scene (Dalmasca Westersand by day), args [--data, DIR, --res, 2560x1440, --map, 0EC:0]. on|off|state. set: args [yaw=180, pitch=8, dist=3, height=1] (degrees, metres; yaw 180 faces the default party). target: args [player | actor hex from game_nav npcs | x,y,z]. hud: args [on|off]. shot: one clean image (args [path, --scale, 1]). turntable: a labeled sheet of n views around the target, returned as an image (args [--n, 8, --pitch, 8, --dist, 3, --height, 1, --scale, 2]). solo: battle party of one (args [slot 0-5 or name]; a story guest stays). party: restore the party solo changed. reload: warp back into the current map so edited files load again (viewer state stays; texture edits in the mods folder show live without it).",
         "inputSchema": {"type": "object", "required": ["op"], "properties": {"op": {"enum": ["open", "on", "off", "state", "set", "target", "hud", "shot", "turntable", "solo", "party", "reload"]}, "args": {"type": "array", "items": {"type": "string"}}}}},
        {"name": "game_scenario", "description": "Run a whole scenario: copy a base data folder, start the hidden muted game with quick start, optionally write a story value and warp to a map, take a shot series, stop the game, build strip.png. Blocks for minutes. args is the CLI list: [name, --base, dir, --map, 1BF:2, --story, N, --shots, 12, --gap, 3, ...]; [name, --help] lists options. Needs FFXII_DEV_EXE and FFXII_GAME_DIR.",
         "inputSchema": {"type": "object", "required": ["args"], "properties": {"args": {"type": "array", "items": {"type": "string"}}, "port": port}}}
    ])
}

fn b64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() { s.push(T[(n >> (18 - 6 * k) & 63) as usize] as char); } else { s.push('='); }
        }
    }
    s
}

fn text(s: impl Into<String>) -> Value {
    json!([{"type": "text", "text": s.into()}])
}

fn call(name: &str, a: &Value, default_port: u16) -> Result<Value, String> {
    let port = a["port"].as_u64().map(|p| p as u16).unwrap_or(default_port);
    let s = |k: &str| a[k].as_str().map(str::to_string);
    match name {
        "game_launch" => {
            let mut o = LaunchOpts { data: s("data"), run_dir: s("run_dir"), secs: a["secs"].as_u64().unwrap_or(600).min(600),
                                     input: s("input"), exe: s("exe"), game: s("game"), env: vec![],
                                     keep_settings: a["keep_settings"].as_bool().unwrap_or(false) };
            if let Some(m) = a["env"].as_object() {
                for (k, v) in m { o.env.push((k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))); }
            }
            return launch(port, &o).map(text);
        }
        "game_stop" => return stop(port).map(text),
        "shot_tools" => {
            let v: Vec<String> = a["args"].as_array().map(|x| x.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
            return match a["op"].as_str().unwrap_or("") {
                "bars" => crate::analysis::bars(&v),
                "texmap" => crate::texmap::run(&v),
                "texcheck" => crate::texcheck::run(&v),
                "datadiff" => crate::datadiff::run(&v),
                "classic" => crate::classic::run(&v),
                "nexus" => crate::nexus::run(&v),
                "texpack" => crate::texpack::run(&v),
                "pbrmaps" => crate::pbrmaps::run(&v),
                "phyre" => crate::phyre::run(&v),
                "timeline" => crate::logtl::run(&v),
                "barscan" => crate::analysis::barscan(&v),
                "diff" => crate::analysis::diff(&v),
                "regress" => crate::analysis::regress(&v),
                "strip" => crate::analysis::strip(&v),
                "sheet" => crate::sheet::sheet(&v),
                "passes" => crate::sheet::passes(&v),
                "dxbc" => crate::dxbc::run(&v),
                "shaders" => crate::dxbc::shaders(&v),
                "recap" => crate::recap::run(&v),
                o => Err(format!("unknown op {o}")),
            }.map(text);
        }
        "game_view" => {
            let op = a["op"].as_str().ok_or("op is required")?;
            let mut v: Vec<String> = vec![op.to_string()];
            if let Some(xs) = a["args"].as_array() {
                v.extend(xs.iter().filter_map(|x| x.as_str().map(String::from)));
            }
            let out = match op {
                "turntable" if !v.iter().any(|x| x == "--out") => {
                    let p = std::env::temp_dir().join(format!("ffxii-view-{port}.png"));
                    v.extend(["--out".into(), p.display().to_string()]);
                    Some(p)
                }
                "turntable" => v.iter().position(|x| x == "--out").and_then(|i| v.get(i + 1)).map(std::path::PathBuf::from),
                "shot" => {
                    if v.len() < 2 { v.push(std::env::temp_dir().join(format!("ffxii-view-shot-{port}.png")).display().to_string()); }
                    Some(std::path::PathBuf::from(&v[1]))
                }
                _ => None,
            };
            let r = crate::viewer::run(port, &v)?;
            return match out.and_then(|p| std::fs::read(&p).ok()) {
                Some(png) => Ok(json!([{"type": "image", "data": b64(&png), "mimeType": "image/png"}, {"type": "text", "text": r}])),
                None => Ok(text(r)),
            };
        }
        "hook_points" => {
            let lim = a["limit"].as_u64().unwrap_or(60) as usize;
            return match a["op"].as_str().unwrap_or("") {
                "search" => crate::hookpoints::search(a["query"].as_str().ok_or("query is required")?, lim),
                "info" => crate::hookpoints::info_live(port, a["va"].as_str().ok_or("va is required")?),
                "live" => crate::hookpoints::live(port, a["va"].as_str(), a["catalog"].as_bool().unwrap_or(false)),
                "list" => crate::hookpoints::list(a["kind"].as_str().ok_or("kind is required")?, lim),
                "add" => {
                    let dry = a["dry_run"].as_bool().unwrap_or(false);
                    if !dry && a["confirm"].as_bool() != Some(true) {
                        return Err("add edits analysis/maps/lifter.manifest: pass confirm=true (or dry_run=true to preview)".into());
                    }
                    crate::hookpoints::add_args(a["va"].as_str().ok_or("va is required")?, a["name"].as_str().ok_or("name is required")?, a["why"].as_str(), dry)
                }
                o => Err(format!("unknown op {o}")),
            }.map(text);
        }
        "game_scenario" => {
            let v: Vec<String> = a["args"].as_array().map(|x| x.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default();
            return crate::scenario::run(port, &v).map(text);
        }
        _ => {}
    }
    let mut c = Client::connect(port)?;
    match name {
        "game_ping" => {
            let p = c.req("ping", None)?;
            let pos = c.req("pos", None).unwrap_or_else(|e| e);
            Ok(text(format!("{}player {}", p, pos)))
        }
        "game_nav" => match a["op"].as_str() {
            Some("warp") => {
                let m = a["map"].as_str().ok_or("map is required")?.trim_start_matches("0x");
                let m = u32::from_str_radix(m, 16).map_err(|e| e.to_string())?;
                crate::walk::warp_any(&mut c, m, a["ent"].as_u64().unwrap_or(0) as u32, a["armed"].as_bool().unwrap_or(false), a["slow"].as_bool().unwrap_or(false)).map(text)
            }
            Some("walkto") => crate::walk::walkto(&mut c, a["x"].as_f64().ok_or("x is required")?, a["z"].as_f64().ok_or("z is required")?,
                                                  a["tol"].as_f64().unwrap_or(1.0), a["secs"].as_f64().unwrap_or(60.0)).map(text),
            Some("tp") => crate::walk::tp(&mut c, a["x"].as_f64().ok_or("x is required")?, a["z"].as_f64().ok_or("z is required")?, a["y"].as_f64()).map(text),
            Some("npcs") => c.req("npcs", None).map(text),
            Some("talk") => {
                let id = u32::from_str_radix(a["id"].as_str().ok_or("id is required")?.trim_start_matches("0x"), 16).map_err(|e| e.to_string())?;
                crate::walk::talk(&mut c, id, a["open"].as_bool().unwrap_or(false), a["shot"].as_str().map(std::path::Path::new)).map(text)
            }
            Some("find") => c.req(&format!("find {} {} {} {}", a["lo"].as_str().unwrap_or("1000000"), a["hi"].as_str().unwrap_or("16000000"),
                                           a["hex"].as_str().ok_or("hex is required")?, a["align"].as_u64().unwrap_or(1)), None).map(text),
            _ => Err("op must be warp, tp, walkto, npcs, find or talk".into()),
        },
        "game_cheat" => {
            let op = a["op"].as_str().ok_or("op is required")?;
            let args: Vec<String> = a["args"].as_str().unwrap_or("").split_whitespace().map(str::to_string).collect();
            crate::cheat::run(&mut c, op, &args).unwrap_or_else(|| Err(format!("unknown op {op}"))).map(text)
        }
        "game_lua" => {
            c.lua(crate::PRELUDE)?;
            c.lua(a["code"].as_str().ok_or("code is required")?).map(text)
        }
        "game_memory" => {
            let va = a["va"].as_str().ok_or("va is required")?.trim_start_matches("0x").to_string();
            match a["op"].as_str() {
                Some("read") => c.req(&format!("read {va} {}", a["len"].as_u64().unwrap_or(16)), None).map(text),
                Some("write") => c.req(&format!("write {va} {}", a["hex"].as_str().ok_or("hex is required")?), None).map(|_| text("written")),
                _ => Err("op must be read or write".into()),
            }
        }
        "game_party" => {
            let slot = a["slot"].as_str().map(str::to_string).or_else(|| a["slot"].as_u64().map(|n| n.to_string())).unwrap_or_else(|| "all".into());
            let v = a["value"].as_i64();
            let code = match a["op"].as_str().unwrap_or("show") {
                "show" => "return dev.party()".to_string(),
                "hp" => format!("return dev.hp({slot:?}, {})", v.ok_or("value is required")?),
                "ko" => format!("return dev.ko({slot:?})"),
                "revive" => format!("return dev.revive({slot:?}, {})", v.map(|n| n.to_string()).unwrap_or("nil".into())),
                _ => return Err("op must be show, hp, ko or revive".into()),
            };
            c.helper(&code).map(text)
        }
        "game_input" => {
            let secs = a["secs"].as_f64();
            match a["kind"].as_str() {
                Some("press") => c.req(&format!("tap {:x} {} {}", buttons(a["buttons"].as_str().ok_or("buttons is required")?)?, a["hold"].as_u64().unwrap_or(3), a["gap"].as_u64().unwrap_or(4)), None).map(|_| text("pressed")),
                Some("key") => c.req(&format!("key {} {}", a["key"].as_str().ok_or("key is required")?, secs.unwrap_or(0.15)), None).map(|_| text("pressed")),
                Some("stick") => stick(&mut c, a["x"].as_f64().unwrap_or(0.0), a["y"].as_f64().unwrap_or(0.0), secs.unwrap_or(0.5)).map(|_| text("moved")),
                _ => Err("kind must be press, stick or key".into()),
            }
        }
        "game_shot" => {
            let path = s("path").map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::env::temp_dir().join(format!("ffxii-dev-shot-{port}.png")));
            let png = shot(&mut c, &path, a["scale"].as_u64().unwrap_or(2) as u32)?;
            Ok(json!([{"type": "image", "data": b64(&png), "mimeType": "image/png"},
                      {"type": "text", "text": path.display().to_string()}]))
        }
        "game_time" => match a["op"].as_str() {
            Some("pause") => c.req("pause", None).map(|_| text("paused")),
            Some("resume") => c.req("resume", None).map(|_| text("running")),
            Some("step") => c.req(&format!("step {}", a["frames"].as_u64().unwrap_or(1)), None).map(text),
            _ => Err("op must be pause, resume or step".into()),
        },
        other => Err(format!("unknown tool {other}")),
    }
}

pub fn serve(port: u16) {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() { continue; }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let id = msg.get("id").cloned();
        let Some(id) = id else { continue }; // notifications need no reply
        let method = msg["method"].as_str().unwrap_or("");
        let reply = match method {
            "initialize" => json!({"jsonrpc": "2.0", "id": id, "result": {
                "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "ffxii-dev", "version": env!("CARGO_PKG_VERSION")}}}),
            "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
            "tools/list" => json!({"jsonrpc": "2.0", "id": id, "result": {"tools": tools()}}),
            "tools/call" => {
                let name = msg["params"]["name"].as_str().unwrap_or("");
                let args = msg["params"]["arguments"].clone();
                let result = match call(name, &args, port) {
                    Ok(content) => json!({"content": content}),
                    Err(e) => json!({"content": text(e), "isError": true}),
                };
                json!({"jsonrpc": "2.0", "id": id, "result": result})
            }
            _ => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("unknown method {method}")}}),
        };
        let _ = writeln!(out, "{reply}");
        let _ = out.flush();
    }
}
