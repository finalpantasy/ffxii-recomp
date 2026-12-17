// ffxii-mod: player modding toolkit for the FFXII recomp. One core (ops.rs) with three faces: this CLI, an MCP
// server (`ffxii-mod mcp`) and a local JSON API (`ffxii-mod serve`). Output is always a normal mod folder.
#[allow(dead_code)]
#[path = "../../ffxii-dev/src/vbf.rs"]
mod vbf;
#[allow(dead_code)]
#[path = "../../ffxii-dev/src/textfmt.rs"]
mod textfmt;
mod chests;
mod faces;
mod game;
mod items;
mod modfs;
mod ops;
mod rando;
mod shops;
#[cfg(test)]
mod tests;

use serde_json::{json, Value};

const USAGE: &str = "ffxii-mod [--vbf FFXII_TZA.vbf] [--mods DIR] [--json] <command>

Mods go to --mods DIR, else FFXII_MODS_DIR, else ./mods. The archive is --vbf, else FFXII_VBF,
else FFXII_GAME_DIR/FFXII_TZA.vbf, else the default Steam path. The game install is never written.

  mods                                     list mods in the mods folder
  new <mod> [--name N] [--kind gameplay] [--description D]
  items [--find TEXT] [--kind item|gear|loot|magick]
  item <id|name>                           stat record with named fields
  item-set <mod> <id|name> <field=value>... e.g. attack=40 price*=2 0x1C:u8=5
  fields                                   named fields and how far each is confirmed
  shops [--find ITEM]                      every shop, its stock lists and a sample
  shop <n>                                 one shop's stock lists and story conditions
  shop-set <mod> <n> [--stock PATH] <items...>     replace a stock list
  shop-add <mod> <n> [--stock PATH] <items...>
  shop-remove <mod> <n> [--stock PATH] <items...>
  chests [--map NAME] [--item ITEM] [--limit N]
  randomize <mod> --seed S [--settings pool=global,armlet=1,kind=1,spawn=0] [--logic FILE]
  check <mod> [--logic FILE]               lock-out check of a randomizer mod's written patches
  find-bytes <hex...> [--glob PAT] [--limit N]  search archive files for bytes (research)
  ops                                      operations with their JSON arguments (for MCP and the API)
  call <op> [JSON]                         run any operation with JSON arguments
  mcp                                      MCP server on stdio (any AI client)
  serve [--port 8724]                      JSON API on http://127.0.0.1:PORT/api/<op>

Items are hex ids (0x1001 or 1001) or names (Broadsword). Output is JSON with --json.";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |flag: &str| -> Option<String> {
        let i = args.iter().position(|a| a == flag)?;
        args.remove(i);
        (i < args.len()).then(|| args.remove(i))
    };
    let vbf = take("--vbf");
    let mods = take("--mods");
    let json_out = if let Some(i) = args.iter().position(|a| a == "--json") {
        args.remove(i);
        true
    } else {
        false
    };
    let mut ctx = ops::Ctx::new(vbf.as_deref(), mods.as_deref());
    match run(&mut ctx, args, json_out) {
        Ok(s) => {
            if !s.is_empty() {
                println!("{s}");
            }
        }
        Err(e) => {
            eprintln!("ffxii-mod: {e}");
            std::process::exit(1);
        }
    }
}

fn opt(args: &mut Vec<String>, flag: &str) -> Option<String> {
    let i = args.iter().position(|a| a == flag)?;
    args.remove(i);
    (i < args.len()).then(|| args.remove(i))
}

fn run(ctx: &mut ops::Ctx, mut a: Vec<String>, json_out: bool) -> Result<String, String> {
    if a.is_empty() || a[0] == "-h" || a[0] == "--help" || a[0] == "help" {
        return Ok(USAGE.into());
    }
    let cmd = a.remove(0);
    let pos = |a: &Vec<String>, i: usize, what: &str| a.get(i).cloned().ok_or_else(|| format!("{cmd}: missing {what}\n\n{USAGE}"));
    let (op, args): (&str, Value) = match cmd.as_str() {
        "mods" => ("mods_list", json!({})),
        "new" => {
            let (n, k, d) = (opt(&mut a, "--name"), opt(&mut a, "--kind"), opt(&mut a, "--description"));
            ("mod_new", json!({"mod": pos(&a, 0, "<mod>")?, "name": n, "kind": k, "description": d}))
        }
        "items" => {
            let (f, k) = (opt(&mut a, "--find"), opt(&mut a, "--kind"));
            ("items_list", json!({"find": f, "kind": k}))
        }
        "item" => ("item_show", json!({"item": a.join(" ")})),
        "item-set" => ("item_set", json!({"mod": pos(&a, 0, "<mod>")?, "item": pos(&a, 1, "<item>")?, "edits": a.get(2..).unwrap_or(&[])})),
        "fields" => ("fields", json!({})),
        "find-bytes" => ("archive_find", json!({"hex": a.get(0..).map(|v| v.iter().take_while(|s| !s.starts_with("--")).cloned().collect::<Vec<_>>().concat()).unwrap_or_default(), "glob": opt(&mut a, "--glob"), "limit": opt(&mut a, "--limit").and_then(|s| s.parse::<u64>().ok())})),
        "shops" => ("shops_list", json!({"find": opt(&mut a, "--find")})),
        "shop" => ("shop_show", json!({"shop": pos(&a, 0, "<n>")?.parse::<u64>().map_err(|_| "shop: <n> is a number")?})),
        "shop-set" | "shop-add" | "shop-remove" => {
            let stock = opt(&mut a, "--stock").unwrap_or_default();
            let shop = pos(&a, 1, "<n>")?.parse::<u64>().map_err(|_| "<n> is a shop number")?;
            let which = cmd.trim_start_matches("shop-");
            let mut v = json!({"mod": pos(&a, 0, "<mod>")?, "shop": shop, "stock": stock});
            v[which] = json!(a.get(2..).unwrap_or(&[]));
            ("shop_edit", v)
        }
        "chests" => {
            let (m, i, l) = (opt(&mut a, "--map"), opt(&mut a, "--item"), opt(&mut a, "--limit"));
            ("chests_list", json!({"map": m, "item": i, "limit": l.and_then(|s| s.parse::<u64>().ok())}))
        }
        "randomize" | "check" => {
            let (seed, st, logic) = (opt(&mut a, "--seed"), opt(&mut a, "--settings"), opt(&mut a, "--logic"));
            let logic = match logic {
                Some(p) => Some(std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?),
                None => None,
            };
            if cmd == "randomize" && seed.is_none() {
                return Err("randomize: --seed is required".into());
            }
            (if cmd == "randomize" { "randomize" } else { "check" }, json!({"mod": pos(&a, 0, "<mod>")?, "seed": seed, "settings": st, "logic": logic}))
        }
        "ops" => {
            let v: Vec<Value> = ops::catalog().into_iter().map(|(n, d, s)| json!({"op": n, "description": d, "args": s["properties"]})).collect();
            return Ok(if json_out { serde_json::to_string_pretty(&v).unwrap() } else { v.iter().map(|o| format!("{:<12} {}", o["op"].as_str().unwrap(), o["description"].as_str().unwrap())).collect::<Vec<_>>().join("\n") });
        }
        "call" => {
            let op = pos(&a, 0, "<op>")?;
            let args: Value = match a.get(1) {
                Some(s) => serde_json::from_str(s).map_err(|e| format!("call: bad JSON: {e}"))?,
                None => json!({}),
            };
            let v = ops::call(ctx, &op, &args)?;
            return Ok(serde_json::to_string_pretty(&v).unwrap());
        }
        "mcp" => return faces::mcp(ctx),
        "serve" => {
            let port = opt(&mut a, "--port").and_then(|p| p.parse().ok()).unwrap_or(8724);
            return faces::serve(ctx, port);
        }
        c => return Err(format!("unknown command '{c}'\n\n{USAGE}")),
    };
    let v = ops::call(ctx, op, &strip_nulls(args))?;
    Ok(if json_out { serde_json::to_string_pretty(&v).unwrap() } else { human(op, &v) })
}

fn strip_nulls(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.into_iter().filter(|(_, v)| !v.is_null()).collect()),
        v => v,
    }
}

/// Compact text for people; the JSON form has everything.
fn human(op: &str, v: &Value) -> String {
    let s = |x: &Value| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string());
    match op {
        "items_list" => v.as_array().unwrap().iter().map(|i| format!("{}  {:<9} {}", s(&i["id"]), s(&i["kind"]), s(&i["name"]))).collect::<Vec<_>>().join("\n"),
        "shops_list" => v.as_array().unwrap().iter().map(|i| format!("shop {:>2} (key {:>4}): {} stock list(s), {} items: {}", i["shop"], i["key"], i["stocks"], i["items"], s(&i["sample"]))).collect::<Vec<_>>().join("\n"),
        "shop_show" => {
            let mut o = format!("shop {} (key {})\n", v["shop"], v["key"]);
            for st in v["stocks"].as_array().unwrap() {
                let when: Vec<String> = st["when"].as_array().unwrap().iter().map(s).collect();
                o += &format!("  stock '{}' [{}]\n", s(&st["path"]), if when.is_empty() { "always".into() } else { when.join(", then ") });
                for i in st["items"].as_array().unwrap() {
                    o += &format!("    {}  {}\n", s(&i["id"]), s(&i["name"]));
                }
            }
            o
        }
        "chests_list" => {
            let mut o = String::new();
            for c in v["chests"].as_array().unwrap() {
                let it = |k: &str| c[k].as_array().unwrap().iter().map(|i| s(&i["name"])).collect::<Vec<_>>().join(" / ");
                o += &format!("{:<9} {:>2} ({:>6}, {:>6}) spawn {:>3}% gil {:>3}% {:>5}: {} | armlet {}\n", s(&c["map"]), c["slot"], c["x"], c["z"], c["spawn"], c["gil_chance"], c["gil"][0], it("items"), it("armlet_items"));
            }
            o + &format!("{} of {} chests shown", v["shown"], v["total"])
        }
        _ => serde_json::to_string_pretty(v).unwrap(),
    }
}
