// The one core behind every face: each operation takes JSON arguments and returns JSON. The CLI, the MCP server
// and the local HTTP API all call `call`, so they always agree.
use crate::chests::{self, Chest};
use crate::game::{self, Game};
use crate::items;
use crate::modfs::Mods;
use crate::rando::{self, Logic, MapChests, Rng, Settings};
use crate::shops;
use crate::vbf;
use serde_json::{json, Value};

pub struct Ctx {
    pub vbf_path: String,
    pub mods_arg: Option<String>,
    game: Option<Game>,
    chest_cache: Option<Vec<MapChests>>,
    data: Option<crate::gamedata::Data>,
}

impl Ctx {
    pub fn new(vbf: Option<&str>, mods: Option<&str>) -> Ctx {
        Ctx { vbf_path: game::vbf_path(vbf), mods_arg: mods.map(str::to_string), game: None, chest_cache: None, data: None }
    }
    pub fn game_mut(&mut self) -> Result<&mut Game, String> {
        self.game()
    }
    pub(crate) fn data(&mut self) -> Result<&crate::gamedata::Data, String> {
        if self.data.is_none() {
            let d = crate::gamedata::Data::load(self.game()?)?;
            self.data = Some(d);
        }
        Ok(self.data.as_ref().unwrap())
    }
    pub(crate) fn game_data(&mut self) -> Result<(&mut Game, &crate::gamedata::Data), String> {
        self.data()?;
        Ok((self.game.as_mut().unwrap(), self.data.as_ref().unwrap()))
    }
    pub(crate) fn game(&mut self) -> Result<&mut Game, String> {
        if self.game.is_none() {
            self.game = Some(Game::open(&self.vbf_path)?);
        }
        Ok(self.game.as_mut().unwrap())
    }
    pub(crate) fn mods(&self) -> Result<Mods, String> {
        Mods::locate(self.mods_arg.as_deref(), &self.vbf_path)
    }
}

/// name, one-line description, JSON schema of the arguments (for MCP `tools/list` and `ffxii-mod ops`).
pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let str_ = |d: &str| json!({"type": "string", "description": d});
    let arr = |d: &str| json!({"type": "array", "items": {"type": "string"}, "description": d});
    vec![
        ("mods_list", "List the mods in the mods folder.", s(json!({}), &[])),
        ("mod_new", "Create a mod folder with mod.ini (does nothing if it exists).", s(json!({"mod": str_("mod id: letters, digits, - _ ."), "name": str_("display name"), "kind": str_("cosmetic, qol, gameplay or content"), "description": str_("one line")}), &["mod"])),
        ("items_list", "List item ids and names (consumables 00xx, gear 1xxx, loot 2xxx, magicks 3xxx).", s(json!({"find": str_("text in the name"), "kind": str_("item, gear, loot, magick")}), &[])),
        ("item_show", "Show an item's stat record with named fields.", s(json!({"item": str_("hex id (0x1001) or name")}), &["item"])),
        ("item_set", "Edit an item's fields in a mod. Edits like 'attack=40', 'price*=2', '0x1C:u8=5'. Writes patch lines for every language's battle_pack.bin.", s(json!({"mod": str_("mod id (created if missing)"), "item": str_("hex id or name"), "edits": arr("field=value edits")}), &["mod", "item", "edits"])),
        ("fields", "List the named item fields and how far each is confirmed.", s(json!({}), &[])),
        ("shops_list", "List every shop with its stock lists (story-gated tiers). Optional filter by an item it sells.", s(json!({"find": str_("item id or name the shop sells")}), &[])),
        ("shop_show", "Show one shop's stock lists and the story conditions that pick them.", s(json!({"shop": json!({"type": "integer"})}), &["shop"])),
        ("shop_edit", "Change one stock list of a shop in a mod: set, add or remove items. 'stock' is the path shown by shop_show ('' for a single list).", s(json!({"mod": str_("mod id (created if missing)"), "shop": json!({"type": "integer"}), "stock": str_("stock path such as '0' or '1.2'"), "set": arr("replace the list with these items"), "add": arr("append these items"), "remove": arr("remove these items")}), &["mod", "shop"])),
        ("chests_list", "List treasure chests (map, position, spawn and gil chances, items). Filter by map name or item.", s(json!({"map": str_("map name or prefix, e.g. sav_d01 or grm"), "item": str_("item id or name"), "limit": json!({"type": "integer"})}), &[])),
        ("randomize", "Make a treasure randomizer mod from a seed and settings, with the lock-out check. Spoiler log goes to the mod folder only.", s(json!({"mod": str_("mod id (created if missing; its old randomizer patches are replaced)"), "seed": str_("any text"), "settings": str_("pool=global|area|map,armlet=1|0,kind=1|0,spawn=0|1"), "logic": str_("extra logic lines (gate/progression/sphere)")}), &["mod", "seed"])),
        ("check", "Re-run the lock-out check on a mod's written chest patches.", s(json!({"mod": str_("mod id"), "logic": str_("extra logic lines")}), &["mod"])),
        ("save_list", "List the game saves (FFXII_nnn) in the save folder or a given folder, with party level and play time.", s(json!({"dir": str_("folder with FFXII_nnn files (default: the game's save folders)")}), &[])),
        ("save_show", "Show a save's party: level, gambit slots, active set and all three gambit sets with names.", s(json!({"save": str_("path to an FFXII_nnn save")}), &["save"])),
        ("gambit_options", "What one character can put in gambit slots: owned gambits, learned magicks and technicks, items in the bag.", s(json!({"save": str_("save path"), "character": str_("0-5 or Vaan, Ashe, Fran, Balthier, Basch, Penelo")}), &["save", "character"])),
        ("gambit_set", "Write one gambit set of one character into a save (backs the save up first). Slots: [{condition, action, on}] by id or name, up to 12; pairs the game refuses are rejected.", s(json!({"save": str_("save path"), "character": str_("0-5 or name"), "set": json!({"type": "integer", "description": "1-3 (default: the active set)"}), "slots": json!({"type": "array", "items": {"type": "object"}})}), &["save", "character", "slots"])),
        ("gambit_auto", "Build gambit sets from what each character has unlocked. Presets: balanced, cover, healer, damage, items. Preview unless write=true (backs the save up first).", s(json!({"save": str_("save path"), "preset": str_("balanced, cover, healer, damage or items"), "characters": arr("characters (default: all six)"), "set": json!({"type": "integer"}), "write": json!({"type": "boolean"})}), &["save"])),
        ("equip_options", "Gear one character can equip from a save: owned, licensed and free, per slot, with stats and effects.", s(json!({"save": str_("save path"), "character": str_("0-5 or a name")}), &["save", "character"])),
        ("equip_optimize", "Equip characters from their inventory and licenses for a goal (damage, balanced, defense, magick, evade, hp, speed), meeting needs {immune:[statuses], resist:[elements], boost:[elements]} first. Damage uses the game's formula per weapon type against foe_defense/foe_magick_resist. Preview unless write=true (backs the save up first).", s(json!({"save": str_("save path"), "goal": str_("damage, balanced, defense, magick, evade, hp or speed"), "characters": arr("characters (default: the party)"), "needs": json!({"type": "object"}), "foe_defense": json!({"type": "number"}), "foe_magick_resist": json!({"type": "number"}), "write": json!({"type": "boolean"})}), &["save"])),
        ("boards_list", "The twelve license boards (one per job) with how many licenses each holds.", s(json!({"mod": str_("mod id (optional: show its edited boards)")}), &[])),
        ("board_show", "One license board as cells {x, y, license, name, cost} on a 24x24 grid, from the mod if it edits the board, else from the game.", s(json!({"board": json!({"type": "integer", "description": "1-12 or a job name"}), "mod": str_("mod id (optional)")}), &["board"])),
        ("board_edit", "Edit a license board in a mod: moves [{from:[x,y], to:[x,y]}] swap two cells (an empty target is a move), set [{x, y, license}] places a license (id, name or null to clear). Writes the whole board file; reports licenses cut off from the rest.", s(json!({"mod": str_("mod id"), "board": json!({"type": "integer"}), "job": str_("custom job id, instead of board"), "moves": json!({"type": "array"}), "set": json!({"type": "array"})}), &["mod"])),
        ("jobs_list", "The 12 job slots, the custom jobs in a mod, and every added job on the job wheel (wheel: game_id, name, mod, page, sign). A custom job either takes a slot or is added beside the 12 as game job 12-119.", s(json!({"mod": str_("mod id")}), &[])),
        ("job_new", "Make a custom job in a mod: a name (up to 20 characters), a start board (from: blank, one of the 12 jobs, or another custom job) and the job it replaces (1-12, a job name, or none to add it beside the 12 as a new job on a later job wheel page). Edit its board with board_edit job=<id>.", s(json!({"mod": str_("mod id (created if missing)"), "name": str_("job name"), "description": str_("up to two lines for the job wheel; default the start job's"), "from": str_("blank, a job name or 1-12; default the replaced job"), "replaces": str_("job it replaces, or none")}), &["mod", "name"])),
        ("job_set", "Rename a custom job, change its job wheel description, change which of the 12 jobs it replaces (none adds it beside them as a new job and restores the original), or move an added job on the job wheel (game_id 12-119: page = id / 12 + 1, sign = id % 12).", s(json!({"mod": str_("mod id"), "job": str_("job id or name"), "name": str_("new name"), "description": str_("up to two lines; empty for the start job's"), "replaces": str_("job to replace, or none"), "game_id": json!({"type": "integer", "description": "added jobs: place on the job wheel, 12-119"})}), &["mod", "job"])),
        ("job_delete", "Delete a custom job from a mod; the job it replaced comes back.", s(json!({"mod": str_("mod id"), "job": str_("job id or name")}), &["mod", "job"])),
        ("license_cost", "Set the LP cost of licenses in a mod: costs [{license, cost}] (license id or name, cost 0-255). Operation patches, so they merge with other mods.", s(json!({"mod": str_("mod id"), "costs": json!({"type": "array"})}), &["mod", "costs"])),
        ("equip_set", "Equip one character by hand: weapon, offhand, head, body, accessory (name, hex id, or \"none\"; omitted slots stay). Checks stock, licenses, shields and ammunition, then writes (backs the save up first).", s(json!({"save": str_("save path"), "character": str_("0-5 or a name"), "weapon": str_("item"), "offhand": str_("item"), "head": str_("item"), "body": str_("item"), "accessory": str_("item")}), &["save", "character"])),
        ("chest_maps", "Maps that have treasure chests, with how many each has and how many the mod changes.", s(json!({"mod": str_("mod id (optional)")}), &[])),
        ("map_chests", "The chests of one map as the mod has them: position in world units (x, z; orig_x, orig_z), spawn and gil chances, items.", s(json!({"map": str_("map name, e.g. gol_a01"), "mod": str_("mod id (optional)")}), &["map"])),
        ("chest_place", "Move or refill one chest in a mod: x, z (world units), spawn and gil_chance (%), items and armlet [2 items: name, hex id or none], reset: true starts from the original. Rewrites that map's chest patch only.", s(json!({"mod": str_("mod id"), "map": str_("map name"), "slot": json!({"type": "integer"}), "x": json!({"type": "number"}), "z": json!({"type": "number"}), "spawn": json!({"type": "integer"}), "gil_chance": json!({"type": "integer"}), "items": arr("two items"), "armlet": arr("two Diamond Armlet items"), "reset": json!({"type": "boolean"})}), &["mod", "map", "slot"])),
        ("pack_records", "Raw records of one battle_pack section as hex, with ability names for section 14 (research).", s(json!({"section": {"type": "integer"}, "from": {"type": "integer"}, "count": {"type": "integer"}}), &["section"])),
        ("tables", "The data tables Mod Studio shows as grids (key, label, columns).", s(json!({}), &[])),
        ("table", "One data table merged from the game and the visible mods: each row's cells with vanilla value, merged value and which mods set it (blame).", s(json!({"table": str_("consumables, weapons, offhand, head, body, accessories or licenses"), "mods": arr("visible mod ids, lowest rank first (default: every enabled mod)")}), &["table"])),
        ("formula", "Apply a column formula to a table in a mod, e.g. 'price *= 1.5 where attack > 40 and name ~ sword' (ops = *= += -= =?; conditions on columns, name, id). recs limits it to record numbers (a multi-select). Operation patches, folded into the mod's own earlier edit of each field.", s(json!({"mod": str_("mod id"), "table": str_("table key"), "expr": str_("formula"), "recs": json!({"type": "array", "items": {"type": "integer"}})}), &["mod", "table", "expr"])),
        ("table_export", "Write a merged table as CSV or JSON (format csv|json) to path (default <mods root>/../ffxii-mod-studio/exports/<table>.<format>).", s(json!({"table": str_("table key"), "format": str_("csv or json"), "path": str_("file path")}), &["table"])),
        ("table_import", "Read a CSV (id column plus column names) or JSON table and write a set line into the mod for every cell that differs from the merged value.", s(json!({"mod": str_("mod id"), "table": str_("table key"), "path": str_("file path")}), &["mod", "table", "path"])),
        ("layers", "The mods as layers, lowest rank first: id, name, priority, enabled, patch and file counts.", s(json!({}), &[])),
        ("mod_set", "Turn a mod on or off in game, or change its priority (rank), in its mod.ini.", s(json!({"mod": str_("mod id"), "enabled": json!({"type": "boolean"}), "priority": json!({"type": "integer"})}), &["mod"])),
        ("diff", "Every data field the visible mods change, against vanilla: each layer's operation, the merged value, and conflicts (two mods setting one field differently, or shipping the same file).", s(json!({"mods": arr("visible mod ids (default: every enabled mod)")}), &[])),
        ("snapshot", "Copy a mod folder (mod) or a save file (save) into Mod Studio's history before a change; returns the snapshot id that restore takes (undo).", s(json!({"mod": str_("mod id"), "save": str_("save path")}), &[])),
        ("restore", "Put a snapshot back: the mod folder or save file returns to how it was when the snapshot was taken (undo and redo).", s(json!({"id": str_("snapshot id")}), &["id"])),
        ("balance", "Global balance multipliers in a mod, as percentages (100 = unchanged): enemy_hp, enemy_strength, xp, lp (a runtime Luau script, also adjustable in the launcher and in-game Mods menu) and prices (operation patches on shop prices). Omitted values keep the mod's current ones; show: true only reads them.", s(json!({"mod": str_("mod id"), "show": json!({"type": "boolean"}), "enemy_hp": json!({"type": "integer"}), "enemy_strength": json!({"type": "integer"}), "xp": json!({"type": "integer"}), "lp": json!({"type": "integer"}), "prices": json!({"type": "integer"})}), &["mod"])),
        ("archive_find", "Search the archive for a byte pattern (research: where does the game keep this data?). Returns file and offset of each hit.", s(json!({"hex": str_("bytes as hex, spaces allowed"), "glob": str_("archive path glob (default ps2data/image/ff12/*)"), "limit": json!({"type": "integer"})}), &["hex"])),
    ]
    .into_iter()
    .chain(crate::tools::catalog())
    .collect()
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Result<Value, String> {
    let arg = |k: &str| a.get(k).and_then(Value::as_str).map(str::to_string);
    let need = |k: &str| arg(k).ok_or_else(|| format!("{op}: '{k}' is required"));
    let list = |k: &str| -> Vec<String> {
        match a.get(k) {
            Some(Value::Array(v)) => v.iter().filter_map(|x| x.as_str().map(str::to_string).or_else(|| x.as_u64().map(|n| format!("0x{n:X}")))).collect(),
            Some(Value::String(s)) => s.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
            _ => vec![],
        }
    };
    match op {
        "mods_list" => Ok(json!({"root": ctx.mods()?.root.display().to_string(), "mods": ctx.mods()?.list()})),
        "mod_new" => {
            let m = need("mod")?;
            let d = ctx.mods()?.ensure(&m, arg("name").as_deref(), arg("kind").as_deref(), arg("description").as_deref())?;
            Ok(json!({"mod": m, "dir": d.display().to_string()}))
        }
        "items_list" => items::list(ctx.game()?, arg("find").as_deref(), arg("kind").as_deref()),
        "item_show" => {
            let g = ctx.game()?;
            let id = g.resolve(&need("item")?)?;
            items::show(g, id)
        }
        "fields" => Ok(Value::Array(
            items::FIELDS.iter().map(|f| json!({"field": f.name, "section": f.section, "offset": format!("{:#x}", f.off), "type": f.ty, "for": f.applies, "confirmed": f.confirmed, "help": f.help})).collect(),
        )),
        "item_set" => {
            let m = need("mod")?;
            let edits = list("edits");
            if edits.is_empty() {
                return Err("item_set: give at least one edit such as attack=40".into());
            }
            let g = ctx.game()?;
            let id = g.resolve(&need("item")?)?;
            let name = g.name(id);
            let lines = edits.iter().map(|e| items::edit_line(id, e)).collect::<Result<Vec<_>, _>>()?;
            let targets = items::pack_targets(g);
            let mods = ctx.mods()?;
            mods.ensure(&m, None, Some("gameplay"), None)?;
            let mut files = vec![];
            for t in &targets {
                files.push(mods.set_patch_lines(&m, t, &lines)?.display().to_string());
            }
            Ok(json!({"mod": m, "item": format!("{id:04X}"), "name": name, "lines": lines, "files": files,
                "note": "Menus show the change at once. Battles read cached stats from the save: start a new game or add examples/luau-recompute-stats."}))
        }
        "shops_list" | "shop_show" => {
            let g = ctx.game()?;
            let tree = shops::parse(&g.shop_data()?)?;
            let nm = g.namer();
            let all = shops::shops_json(&tree, &nm);
            if op == "shop_show" {
                let n = a.get("shop").and_then(Value::as_u64).ok_or("shop_show: 'shop' (a number) is required")? as usize;
                return all.get(n).cloned().ok_or_else(|| format!("no shop {n}"));
            }
            let want = match arg("find") {
                Some(f) => Some(format!("{:04X}", g.resolve(&f)?)),
                None => None,
            };
            Ok(Value::Array(
                all.as_array()
                    .unwrap()
                    .iter()
                    .filter(|s| want.as_ref().is_none_or(|w| s.to_string().contains(&format!("\"id\":\"{w}\""))))
                    .map(|s| {
                        let st = s["stocks"].as_array().unwrap();
                        let first: Vec<&str> = st.iter().flat_map(|x| x["items"].as_array().unwrap().iter()).filter_map(|i| i["name"].as_str()).take(6).collect();
                        json!({"shop": s["shop"], "key": s["key"], "stocks": st.len(), "items": st.iter().map(|x| x["items"].as_array().unwrap().len()).sum::<usize>(), "sample": first.join(", ")})
                    })
                    .collect(),
            ))
        }
        "shop_edit" => {
            let m = need("mod")?;
            let shop = a.get("shop").and_then(Value::as_u64).ok_or("shop_edit: 'shop' (a number) is required")? as usize;
            let path = arg("stock").unwrap_or_default();
            let (set, add, rem) = (list("set"), list("add"), list("remove"));
            if set.is_empty() && add.is_empty() && rem.is_empty() && a.get("set").is_none() {
                return Err("shop_edit: give set, add or remove".into());
            }
            let g = ctx.game()?;
            let orig = g.shop_data()?;
            let mut tree = shops::parse(&orig)?;
            let mods = ctx.mods()?;
            mods.ensure(&m, None, Some("gameplay"), None)?;
            let mut state = mods.state(&m);
            // current list: this mod's earlier edit, else the original
            let key = format!("{shop}:{path}");
            let g = ctx.game.as_mut().unwrap();
            let mut cur: Vec<u16> = match state["shops"].get(&key).and_then(Value::as_array) {
                Some(v) => v.iter().filter_map(|x| x.as_str()).map(|s| u16::from_str_radix(s, 16).unwrap_or(0xFFFF)).collect(),
                None => shops::list_mut(shops::shop_mut(&mut tree, shop)?, &path)?.clone(),
            };
            if a.get("set").is_some() {
                cur = set.iter().map(|s| g.resolve(s)).collect::<Result<_, _>>()?;
            }
            for s in &add {
                let id = g.resolve(s)?;
                if !cur.contains(&id) {
                    cur.push(id);
                }
            }
            for s in &rem {
                let id = g.resolve(s)?;
                cur.retain(|&x| x != id);
            }
            if cur.len() > 0xFFFF {
                return Err("too many items".into());
            }
            state["shops"][&key] = json!(cur.iter().map(|i| format!("{i:04X}")).collect::<Vec<_>>());
            mods.save_state(&m, &state)?;
            // rebuild the whole file from the original and every shop edit this mod holds
            let mut tree = shops::parse(&orig)?;
            for (k, v) in state["shops"].as_object().unwrap() {
                let (s, p) = k.split_once(':').unwrap_or((k, ""));
                let ids: Vec<u16> = v.as_array().unwrap().iter().filter_map(|x| x.as_str()).filter_map(|s| u16::from_str_radix(s, 16).ok()).collect();
                *shops::list_mut(shops::shop_mut(&mut tree, s.parse().map_err(|_| "bad shop key in state")?)?, p)? = ids;
            }
            let bytes = shops::build(&tree);
            // One section file per language pack whose shop section is the same as the us one.
            let mut files = Vec::new();
            let mut skipped = Vec::new();
            for lang in g.pack_langs() {
                let d = g.read(&game::Game::pack_path(lang))?;
                if crate::textfmt::pack_sections(&d).and_then(|s| s.get(game::SHOP_SECTION).cloned())
                    .is_some_and(|s| s.starts_with(&orig) && s[orig.len()..].iter().all(|&b| b == 0))
                {
                    let pack = game::Game::pack_path(lang);
                    let name = format!("shop_section_{:03}.bin", game::SHOP_SECTION);
                    files.push(mods.write_patch_file(&m, &pack, &name, &bytes)?.display().to_string());
                    mods.set_patch_lines(&m, &pack, &[format!("e {} file {name}", game::SHOP_SECTION)])?;
                    // Earlier versions wrote a .dir section file, which packs do not take.
                    let _ = std::fs::remove_dir_all(mods.dir(&m)?.join("files").join(format!("{pack}.dir")));
                } else {
                    skipped.push(lang);
                }
            }
            // Earlier versions wrote the unused test file; drop it.
            let _ = std::fs::remove_file(mods.dir(&m)?.join("files").join(game::SHOP_PATH));
            Ok(json!({"mod": m, "shop": shop, "stock": path, "items": cur.iter().map(|&i| json!({"id": format!("{i:04X}"), "name": g.name(i)})).collect::<Vec<_>>(), "files": files, "skipped_languages": skipped,
                "note": "Each language gets an `e 39 file` patch line on battle_pack.bin: another mod that also replaces section 39 wins or loses by rank."}))
        }
        "chests_list" => {
            let maps = load_chests(ctx)?;
            let g = ctx.game()?;
            let nm = g.namer();
            let want = match arg("item") {
                Some(f) => Some(g.resolve(&f)?),
                None => None,
            };
            let mapf = arg("map").map(|s| s.to_lowercase());
            let limit = a.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize;
            let mut out = vec![];
            let mut total = 0;
            for m in &maps {
                if mapf.as_ref().is_some_and(|f| !m.map.starts_with(f.as_str())) {
                    continue;
                }
                for c in &m.chests {
                    if want.is_some_and(|w| !c.items.contains(&w) && !c.armlet.contains(&w)) {
                        continue;
                    }
                    total += 1;
                    if out.len() < limit {
                        let mut j = chests::to_json(c, &nm);
                        j["map"] = json!(m.map);
                        out.push(j);
                    }
                }
            }
            Ok(json!({"total": total, "shown": out.len(), "chests": out}))
        }
        "randomize" => {
            let m = need("mod")?;
            let seed = need("seed")?;
            let st = Settings::parse(&arg("settings").unwrap_or_default())?;
            let logic = Logic::load(arg("logic").as_deref())?;
            let orig = load_chests(ctx)?;
            let settings = st.to_string();
            let mut rng = Rng::new(&seed, &settings);
            let out = rando::randomize(&orig, &st, &logic, &mut rng)?;
            let problems = rando::verify(&orig, &out.maps, &logic);
            if !problems.is_empty() {
                return Err(format!("lock-out check failed, nothing written:\n{}", problems.join("\n")));
            }
            let mods = ctx.mods()?;
            mods.ensure(&m, Some(&format!("Treasure Randomizer ({seed})")), Some("gameplay"), Some(&format!("ffxii-mod treasure randomizer, seed {seed}, {settings}")))?;
            let written = write_chest_patches(ctx, &m, &orig, &out.maps)?;
            let g = ctx.game()?;
            let nm = g.namer();
            let spoiler = spoiler_log(&seed, &settings, &orig, &out.maps, &nm);
            let mods = ctx.mods()?;
            let sp = mods.write_text(&m, "spoiler.txt", &spoiler)?;
            let mut state = mods.state(&m);
            state["randomizer"] = json!({"seed": seed, "settings": settings, "logic": arg("logic"), "version": env!("CARGO_PKG_VERSION")});
            mods.save_state(&m, &state)?;
            Ok(json!({"mod": m, "seed": seed, "settings": settings, "chests": orig.iter().map(|x| x.chests.len()).sum::<usize>(),
                "items_moved": out.moved, "progression_placed": out.progression_placed.len(), "patch_files": written.0, "patch_lines": written.1, "skipped": written.2,
                "lockout_check": "passed", "spoiler": sp.display().to_string()}))
        }
        "check" => {
            let m = need("mod")?;
            let mods = ctx.mods()?;
            mods.require(&m)?;
            let logic = Logic::load(arg("logic").as_deref())?;
            let orig = load_chests(ctx)?;
            let (now, lines) = mod_chests(ctx, &m)?;
            let problems = rando::verify(&orig, &now, &logic);
            Ok(json!({"mod": m, "chest_lines": lines, "lockout_check": if problems.is_empty() { "passed" } else { "failed" }, "problems": problems}))
        }
        "save_list" => {
            let dirs: Vec<std::path::PathBuf> = match arg("dir") {
                Some(d) => vec![d.into()],
                None => crate::save::save_dirs(),
            };
            let mut out = vec![];
            for d in dirs {
                for p in crate::save::list_saves(&d) {
                    let mut e = json!({"save": p.display().to_string(), "slot": p.file_name().map(|n| n.to_string_lossy()[6..].to_string())});
                    match crate::save::SaveFile::open(&p) {
                        Ok(s) => {
                            let frames = s.u32(0x10) as u64;
                            e["level"] = json!(s.u32(0x48));
                            e["play_time"] = json!(format!("{}:{:02}", frames / 216_000, frames / 3600 % 60));
                            e["gil"] = json!(s.gil());
                            e["map"] = json!(s.u32(0x4C));
                        }
                        Err(err) => e["error"] = json!(err),
                    }
                    out.push(e);
                }
            }
            Ok(Value::Array(out))
        }
        "save_show" => {
            let s = crate::save::SaveFile::open(std::path::Path::new(&need("save")?))?;
            Ok(crate::gambits::show(ctx.data()?, &s))
        }
        "gambit_options" => {
            let s = crate::save::SaveFile::open(std::path::Path::new(&need("save")?))?;
            let c = character(a.get("character"))?;
            Ok(crate::gambits::options(ctx.data()?, &s, c))
        }
        "gambit_set" => {
            let mut s = crate::save::SaveFile::open(std::path::Path::new(&need("save")?))?;
            let c = character(a.get("character"))?;
            let set = match a.get("set").and_then(Value::as_u64) {
                Some(n @ 1..=3) => n as usize - 1,
                Some(_) => return Err("gambit_set: set is 1, 2 or 3".into()),
                None => s.active_set(c),
            };
            let d = ctx.data()?;
            let slots = a.get("slots").and_then(Value::as_array).ok_or("gambit_set: 'slots' is an array")?;
            if slots.len() > 12 {
                return Err("gambit_set: at most 12 slots".into());
            }
            let mut g = s.gambit_set(c, set);
            let mut warnings = vec![];
            let k = crate::gambits::kit(d, &s, c);
            for i in 0..12 {
                let sl = slots.get(i).cloned().unwrap_or(Value::Null);
                let cond = crate::gambits::parse_id(&sl["condition"], d, true)?;
                let action = crate::gambits::parse_id(&sl["action"], d, false)?;
                if (cond == 0xFFFF) != (action == 0xFFFF) {
                    return Err(format!("slot {}: give both a condition and an action, or neither", i + 1));
                }
                d.pair_ok(cond, action).map_err(|e| format!("slot {}: {e}", i + 1))?;
                if cond != 0xFFFF && !k.gambits.contains(&cond) {
                    warnings.push(format!("slot {}: '{}' is not owned in this save", i + 1, d.gambit_name(cond)));
                }
                g.slots[i] = crate::save::Slot { cond, action, on: cond != 0xFFFF && sl.get("on").and_then(Value::as_bool).unwrap_or(true) };
            }
            s.set_gambit_set(c, set, &g);
            let backup = s.write()?;
            Ok(json!({"save": s.path.display().to_string(), "backup": backup.display().to_string(), "character": crate::gambits::char_name(c), "set": set + 1,
                      "slots": crate::gambits::set_json(d, &g), "warnings": warnings}))
        }
        "equip_options" => {
            let s = crate::save::SaveFile::open(std::path::Path::new(&need("save")?))?;
            let c = character(a.get("character"))?;
            let d = ctx.data()?;
            let db = crate::equip::Db::new(d.gear.clone(), &d.licenses);
            let stock = crate::equip::free_stock(&db, &s, &[c]);
            let mut slots = serde_json::Map::new();
            for (k, name) in crate::equip::SLOTS.iter().enumerate() {
                let v: Vec<Value> = db
                    .gear
                    .iter()
                    .filter(|g| g.slot == k && stock.get(&g.id).copied().unwrap_or(0) > 0 && db.licensed(&s, c, g.id))
                    .map(|g| {
                        let mut j = crate::equip::gear_json(g);
                        j["free"] = json!(stock[&g.id]);
                        j
                    })
                    .collect();
                slots.insert(name.to_string(), json!(v));
            }
            let base = db.base(&s, c);
            let foe = crate::equip::Foe { defense: 0.0, magick_resist: 0.0 };
            Ok(json!({"character": c, "name": crate::gambits::char_name(c), "level": base.level, "current": crate::equip::loadout_json(&db, &db.loadout(&s, c)), "stats": crate::equip::totals_json(&db.totals(&base, &db.loadout(&s, c), foe)), "slots": slots}))
        }
        "equip_optimize" => {
            let mut s = crate::save::SaveFile::open(std::path::Path::new(&need("save")?))?;
            let goal = arg("goal").unwrap_or_else(|| "balanced".into());
            if !crate::equip::GOALS.iter().any(|g| g.0 == goal) {
                return Err(format!("equip_optimize: goal is one of {}", crate::equip::GOALS.iter().map(|g| g.0).collect::<Vec<_>>().join(", ")));
            }
            let chars: Vec<usize> = match a.get("characters") {
                Some(Value::Array(v)) if !v.is_empty() => v.iter().map(|x| character(Some(x))).collect::<Result<_, _>>()?,
                _ => s.party().into_iter().filter(|&c| c < 6).collect(),
            };
            let needs = crate::equip::parse_needs(a.get("needs").unwrap_or(&Value::Null))?;
            let foe = crate::equip::Foe {
                defense: a.get("foe_defense").and_then(Value::as_f64).unwrap_or(10.0),
                magick_resist: a.get("foe_magick_resist").and_then(Value::as_f64).unwrap_or(10.0),
            };
            let write = a.get("write").and_then(Value::as_bool).unwrap_or(false);
            let d = ctx.data()?;
            let db = crate::equip::Db::new(d.gear.clone(), &d.licenses);
            let mut stock = crate::equip::free_stock(&db, &s, &chars);
            let mut picks = vec![];
            for &c in &chars {
                let p = crate::equip::optimize(&db, &s, c, &goal, &needs, foe, &mut stock);
                picks.push((c, p));
            }
            let mut out = vec![];
            for (c, p) in &picks {
                let cur = db.loadout(&s, *c);
                out.push(json!({
                    "character": c, "name": crate::gambits::char_name(*c), "level": s.level(*c),
                    "current": crate::equip::loadout_json(&db, &cur), "new": crate::equip::loadout_json(&db, &p.loadout),
                    "changed": cur != p.loadout, "before": crate::equip::totals_json(&p.before), "after": crate::equip::totals_json(&p.after),
                    "needs_met": p.met, "needs_total": needs.total(), "notes": p.notes,
                }));
            }
            if write {
                for (c, p) in &picks {
                    crate::equip::apply(&db, &mut s, *c, &p.loadout);
                }
            }
            let mut r = json!({"goal": goal, "written": write, "characters": out});
            if write {
                r["backup"] = json!(s.write()?.display().to_string());
            }
            Ok(r)
        }
        "boards_list" | "board_show" | "board_edit" | "license_cost" => board_op(ctx, op, a),
        "jobs_list" | "job_new" | "job_set" | "job_delete" => {
            let mods = ctx.mods()?;
            crate::jobs::op(ctx.game_mut()?, &mods, op, a)
        }
        "balance" => balance_op(ctx, a),
        "pack_records" | "tables" | "snapshot" | "restore"| "table" | "formula" | "table_export" | "table_import" | "layers" | "mod_set" | "diff" => layer_op(ctx, op, a),
        "chest_maps" | "map_chests" | "chest_place" => placement_op(ctx, op, a),
        "equip_set" => {
            let mut s = crate::save::SaveFile::open(std::path::Path::new(&need("save")?))?;
            let c = character(a.get("character"))?;
            let d = ctx.data()?;
            let db = crate::equip::Db::new(d.gear.clone(), &d.licenses);
            let mut l = db.loadout(&s, c);
            for (k, slot) in crate::equip::SLOTS.iter().enumerate() {
                let Some(v) = a.get(*slot).and_then(Value::as_str) else { continue };
                let t = v.trim();
                l[k] = if t.eq_ignore_ascii_case("none") || t.is_empty() {
                    0xFFFF
                } else if let Some(id) = crate::items::parse_int(t).filter(|_| t.starts_with("0x") || t.len() == 4).map(|x| x as u16) {
                    id
                } else {
                    db.gear.iter().find(|g| g.name.eq_ignore_ascii_case(t)).map(|g| g.id).ok_or(format!("{slot}: no gear named '{t}'"))?
                };
                if l[k] != 0xFFFF && db.get(l[k]).map(|g| g.slot) != Some(k) {
                    return Err(format!("{slot}: '{}' does not go in this slot", db.name(l[k])));
                }
            }
            let stock = crate::equip::free_stock(&db, &s, &[c]);
            for (k, &id) in l.iter().enumerate() {
                if id == 0xFFFF {
                    continue;
                }
                let need_n = l.iter().filter(|&&x| x == id).count() as i32;
                if stock.get(&id).copied().unwrap_or(0) < need_n {
                    return Err(format!("{}: no free '{}' in this save", crate::equip::SLOTS[k], db.name(id)));
                }
                if !db.licensed(&s, c, id) {
                    return Err(format!("{}: {} lacks the license for '{}'", crate::equip::SLOTS[k], crate::gambits::char_name(c), db.name(id)));
                }
            }
            if let Some(w) = db.get(l[0]) {
                let off = db.get(l[1]);
                match w.needs_ammo() {
                    Some(kind) if off.and_then(|o| o.ammo_kind()) != Some(kind) => return Err(format!("{} needs {} in the off-hand", w.name, ["arrows", "bolts", "shot", "bombs"][(kind - 0x21) as usize])),
                    None if off.is_some_and(|o| o.ammo_kind().is_some()) => return Err("ammunition goes only with its weapon".into()),
                    None if !w.holds_shield() && off.is_some_and(|o| o.is_shield()) => return Err(format!("{} is two-handed: no shield", w.name)),
                    _ => {}
                }
            } else if db.get(l[1]).is_some_and(|o| o.ammo_kind().is_some()) {
                return Err("ammunition needs its weapon".into());
            }
            let base = db.base(&s, c);
            let foe = crate::equip::Foe { defense: 0.0, magick_resist: 0.0 };
            crate::equip::apply(&db, &mut s, c, &l);
            let backup = s.write()?;
            Ok(json!({"character": c, "name": crate::gambits::char_name(c), "equipment": crate::equip::loadout_json(&db, &l), "stats": crate::equip::totals_json(&db.totals(&base, &l, foe)), "backup": backup.display().to_string()}))
        }
        "gambit_auto" => {
            let mut s = crate::save::SaveFile::open(std::path::Path::new(&need("save")?))?;
            let preset = arg("preset").unwrap_or_else(|| "balanced".into());
            let chars: Vec<usize> = match a.get("characters") {
                Some(Value::Array(v)) if !v.is_empty() => v.iter().map(|x| character(Some(x))).collect::<Result<_, _>>()?,
                _ => (0..6).collect(),
            };
            let write = a.get("write").and_then(Value::as_bool).unwrap_or(false);
            let d = ctx.data()?;
            let mut out = vec![];
            for &c in &chars {
                let set = match a.get("set").and_then(Value::as_u64) {
                    Some(n @ 1..=3) => n as usize - 1,
                    _ => s.active_set(c),
                };
                let (g, notes) = crate::gambits::auto_set(d, &s, c, &preset)?;
                out.push(json!({"character": c, "name": crate::gambits::char_name(c), "set": set + 1, "slots": crate::gambits::set_json(d, &g), "notes": notes}));
                if write {
                    s.set_gambit_set(c, set, &g);
                }
            }
            let mut r = json!({"preset": preset, "written": write, "characters": out});
            if write {
                r["backup"] = json!(s.write()?.display().to_string());
            }
            Ok(r)
        }
        "archive_find" => {
            let hex: String = need("hex")?.chars().filter(|c| c.is_ascii_hexdigit()).collect();
            if hex.len() < 4 || hex.len() % 2 != 0 {
                return Err("archive_find: give at least two bytes of hex".into());
            }
            let pat: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
            let glob = arg("glob").unwrap_or_else(|| "ps2data/image/ff12/*".into());
            let limit = a.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
            let g = ctx.game()?;
            let names: Vec<String> = g.vbf.names().into_iter().filter(|n| vbf::glob_match(&glob, n)).collect();
            let mut hits = Vec::new();
            for n in &names {
                let Ok(d) = g.vbf.read(n) else { continue };
                // Pack files (battle_pack.bin): also name the section and its offset.
                let starts: Vec<usize> = if crate::textfmt::pack_sections(&d).is_some() {
                    let k = u32::from_le_bytes(d[0..4].try_into().unwrap()) as usize;
                    (0..=k).map(|i| u32::from_le_bytes(d[4 + 4 * i..8 + 4 * i].try_into().unwrap()) as usize).collect()
                } else {
                    Vec::new()
                };
                for (i, w) in d.windows(pat.len()).enumerate() {
                    if w == &pat[..] {
                        let mut h = json!({"path": n, "offset": format!("{i:#x}")});
                        if let Some(sec) = starts.windows(2).position(|w| w[0] <= i && i < w[1]) {
                            h["section"] = json!(sec);
                            h["section_offset"] = json!(format!("{:#x}", i - starts[sec]));
                        }
                        hits.push(h);
                        if hits.len() >= limit {
                            break;
                        }
                    }
                }
                if hits.len() >= limit {
                    break;
                }
            }
            Ok(json!({"pattern": hex, "glob": glob, "files_searched": names.len(), "hits": hits}))
        }
        _ => crate::tools::call(ctx, op, a).unwrap_or_else(|| Err(format!("unknown operation '{op}' (see `ffxii-mod ops`)"))),
    }
}

fn decode_record(off: usize, b: &[u8]) -> Chest {
    let u = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    Chest { off, slot: b[0], x: u(4) as i16, z: u(6) as i16, flags: b[8], opened: b[9], spawn: b[0xA], gil_chance: b[0xB], items: [u(0xC), u(0xE)], armlet: [u(0x10), u(0x12)], gil: [u(0x14), u(0x16)] }
}

/// Every map script with a chest table (the in/ copies; offsets are the same in every language, checked on write).
pub fn load_chests(ctx: &mut Ctx) -> Result<Vec<MapChests>, String> {
    if let Some(c) = &ctx.chest_cache {
        return Ok(c.clone());
    }
    let g = ctx.game()?;
    let paths: Vec<String> = g.vbf.names().into_iter().filter(|n| n.starts_with("ps2data/plan_master/in/plan_map/") && n.contains("/global/") && n.ends_with(".ebp")).collect();
    let mut v = vec![];
    for p in paths {
        let d = g.read(&p)?;
        let c = chests::scan(&d);
        if !c.is_empty() {
            let map = p.rsplit('/').next().unwrap().trim_end_matches(".ebp").to_string();
            v.push(MapChests { map, path: p, chests: c });
        }
    }
    ctx.chest_cache = Some(v.clone());
    Ok(v)
}

/// Write `e 0 <offset> = <record>` lines for every changed chest into every language copy of its script whose
/// original record bytes match the in/ copy. Returns (files, lines, skipped notes).
fn write_chest_patches(ctx: &mut Ctx, m: &str, orig: &[MapChests], now: &[MapChests]) -> Result<(usize, usize, Vec<String>), String> {
    let mods = ctx.mods()?;
    let d = mods.require(m)?;
    // a re-run replaces the previous randomizer output
    let _ = std::fs::remove_dir_all(d.join("patch").join("ps2data/plan_master"));
    write_map_patches(ctx, m, orig, now)
}

/// Rewrite the chest patch of each given map from scratch (a map with no changes left loses its patch files).
fn write_map_patches(ctx: &mut Ctx, m: &str, orig: &[MapChests], now: &[MapChests]) -> Result<(usize, usize, Vec<String>), String> {
    let d = ctx.mods()?.require(m)?;
    let mods = ctx.mods()?;
    let g = ctx.game()?;
    let (mut files, mut lines, mut skipped) = (0, 0, vec![]);
    for (a, b) in orig.iter().zip(now) {
        let changed: Vec<(&Chest, &Chest)> = a.chests.iter().zip(&b.chests).filter(|(x, y)| x != y).collect();
        if changed.is_empty() {
            for lang in game::LANGS {
                let _ = std::fs::remove_file(d.join("patch").join(format!("{}.txt", a.path.replacen("/in/", &format!("/{lang}/"), 1))));
            }
            continue;
        }
        for lang in game::LANGS {
            let path = a.path.replacen("/in/", &format!("/{lang}/"), 1);
            if !g.vbf.has(&path) {
                continue;
            }
            let data = g.read(&path)?;
            let Some((s, e)) = chests::section(&data, 0) else {
                skipped.push(format!("{path}: no section 0"));
                continue;
            };
            let mut out = vec![format!("# ffxii-mod chests: {} changed in {}", changed.len(), a.map)];
            let mut ok = true;
            for (x, y) in &changed {
                // Same offset as in/ in most copies; a few languages move section 0 data, so look the record up.
                let want = chests::encode(x);
                let sec = &data[s..e];
                let off = if x.off + chests::REC <= sec.len() && sec[x.off..x.off + chests::REC] == want {
                    Some(x.off)
                } else {
                    let hits: Vec<usize> = (0..sec.len().saturating_sub(chests::REC)).step_by(4).filter(|&o| sec[o..o + chests::REC] == want).collect();
                    (hits.len() == 1).then(|| hits[0])
                };
                let Some(off) = off else {
                    ok = false;
                    break;
                };
                let hex: String = chests::encode(y).iter().map(|b| format!("{b:02x}")).collect();
                out.push(format!("e 0 {off:#x} = {hex}"));
            }
            if !ok {
                skipped.push(format!("{path}: chest bytes differ from in/, left unchanged"));
                continue;
            }
            lines += out.len() - 1;
            files += 1;
            mods.write_text(m, &format!("patch/{path}.txt"), &(out.join("\n") + "\n"))?;
        }
    }
    Ok((files, lines, skipped))
}

fn spoiler_log(seed: &str, settings: &str, orig: &[MapChests], now: &[MapChests], nm: &dyn Fn(u16) -> String) -> String {
    let mut s = format!("FFXII treasure randomizer spoiler log\nseed: {seed}\nsettings: {settings}\n\nmap  chest  (x, z)  spawn%  gil%: normal items | armlet items   (was: ...)\n");
    for (a, b) in orig.iter().zip(now) {
        for (x, y) in a.chests.iter().zip(&b.chests) {
            if x == y {
                continue;
            }
            let f = |c: &Chest| format!("{} / {} | {} / {}", nm(c.items[0]), nm(c.items[1]), nm(c.armlet[0]), nm(c.armlet[1]));
            s += &format!("{} {:>2} ({:.1}, {:.1}) {}% {}%: {}   (was: {})\n", a.map, x.slot, x.x as f32 / 10.0, x.z as f32 / 10.0, y.spawn, y.gil_chance, f(y), f(x));
        }
    }
    s
}

/// A character by index (0-5) or party name.
fn character(v: Option<&Value>) -> Result<usize, String> {
    let c = match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(99) as usize,
        Some(Value::String(s)) => match s.trim().parse::<usize>() {
            Ok(n) => n,
            Err(_) => crate::save::PARTY_NAMES.iter().position(|n| n.eq_ignore_ascii_case(s.trim())).ok_or_else(|| format!("no character '{s}'"))?,
        },
        _ => return Err("'character' is required (0-5 or a name)".into()),
    };
    if c >= 6 {
        return Err("character is 0-5 (Vaan, Ashe, Fran, Balthier, Basch, Penelo)".into());
    }
    Ok(c)
}

fn board_number(v: Option<&Value>) -> Result<usize, String> {
    let v = v.ok_or("board: give 1-12 or a job name")?;
    if let Some(n) = v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())) {
        return if (1..=12).contains(&n) { Ok(n as usize) } else { Err("board: 1-12".into()) };
    }
    let s = v.as_str().unwrap_or("");
    crate::board::JOBS.iter().position(|j| j.eq_ignore_ascii_case(s)).map(|i| i + 1).ok_or(format!("board: no job named '{s}'"))
}

/// A board as a mod has it (its own file) or as the game ships it; also the original bytes.
fn load_board(ctx: &mut Ctx, m: Option<&str>, n: usize) -> Result<(crate::board::Board, Vec<u8>, bool), String> {
    let p = crate::board::path("in", n);
    let orig = ctx.game()?.read(&p)?;
    if let Some(m) = m {
        if let Ok(d) = ctx.mods()?.dir(m) {
            if let Ok(b) = std::fs::read(d.join("files").join(&p)) {
                return Ok((crate::board::Board::parse(&b)?, orig, true));
            }
        }
    }
    Ok((crate::board::Board::parse(&orig)?, orig, false))
}

/// The custom job a board call means: the one named by `job`, or the one that took the slot `board`.
fn custom_job(ctx: &mut Ctx, m: Option<&str>, a: &Value) -> Result<Option<crate::jobs::Job>, String> {
    let Some(m) = m else { return Ok(None) };
    let mods = ctx.mods()?;
    match a.get("job").and_then(Value::as_str).filter(|x| !x.is_empty()) {
        Some(k) => crate::jobs::find(&mods, m, k).map(Some),
        None => Ok(crate::jobs::in_slot(&mods, m, board_number(a.get("board"))?)),
    }
}

fn board_op(ctx: &mut Ctx, op: &str, a: &Value) -> Result<Value, String> {
    use crate::board::{self, EMPTY, H, W};
    let lic = ctx.data()?.licenses.clone();
    let m = a.get("mod").and_then(Value::as_str).map(str::to_string);
    let costs = match &m {
        Some(m) => {
            let t = crate::items::pack_targets(ctx.game()?);
            let lines = t.first().map(|t| ctx.mods().map(|x| x.read_patch_lines(m, t)).unwrap_or_default()).unwrap_or_default();
            board::mod_costs(&lines)
        }
        None => Default::default(),
    };
    let pos = |v: &Value, what: &str| -> Result<(usize, usize), String> {
        let (x, y) = match v {
            Value::Array(p) if p.len() == 2 => (p[0].as_u64(), p[1].as_u64()),
            _ => (v["x"].as_u64(), v["y"].as_u64()),
        };
        match (x, y) {
            (Some(x), Some(y)) if (x as usize) < W && (y as usize) < H => Ok((x as usize, y as usize)),
            _ => Err(format!("{what}: a cell is [x, y] with 0-23")),
        }
    };
    match op {
        "boards_list" => {
            let mut v = vec![];
            for n in 1..=12 {
                let (b, _, edited) = load_board(ctx, m.as_deref(), n)?;
                v.push(json!({"board": n, "job": board::JOBS[n - 1], "licenses": b.cells.iter().filter(|&&c| c != EMPTY).count(), "edited": edited}));
            }
            Ok(Value::Array(v))
        }
        "board_show" => {
            let j = custom_job(ctx, m.as_deref(), a)?;
            let (n, b, edited) = match &j {
                Some(j) => (j.slot.unwrap_or(0), j.board.clone(), true),
                None => {
                    let n = board_number(a.get("board"))?;
                    let (b, _, e) = load_board(ctx, m.as_deref(), n)?;
                    (n, b, e)
                }
            };
            let name = j.as_ref().map(|j| j.name.as_str()).unwrap_or_else(|| board::JOBS[n - 1]);
            let isl: Vec<Value> = b.islands().into_iter().map(|(x, y)| json!([x, y])).collect();
            Ok(json!({"board": n, "job": name, "custom": j.as_ref().map(|j| j.info()), "width": W, "height": H, "edited": edited, "cells": board::cells_json(&lic, &b, &costs), "cut_off": isl}))
        }
        "board_edit" => {
            let m = m.ok_or("board_edit: 'mod' is required")?;
            let mut j = custom_job(ctx, Some(&m), a)?;
            let n = match &j {
                Some(j) => j.slot.unwrap_or(0),
                None => board_number(a.get("board"))?,
            };
            let (mut b, orig) = match &j {
                Some(j) => (j.board.clone(), vec![]),
                None => load_board(ctx, Some(&m), n).map(|(b, o, _)| (b, o))?,
            };
            let before = b.clone();
            for mv in a.get("moves").and_then(Value::as_array).cloned().unwrap_or_default() {
                let (f, t) = (pos(&mv["from"], "moves.from")?, pos(&mv["to"], "moves.to")?);
                let (x, y) = (b.get(f.0, f.1), b.get(t.0, t.1));
                b.set(t.0, t.1, x);
                b.set(f.0, f.1, y);
            }
            for s in a.get("set").and_then(Value::as_array).cloned().unwrap_or_default() {
                let (x, y) = pos(&s, "set")?;
                b.set(x, y, board::resolve(&lic, &s["license"])?);
            }
            let mods = ctx.mods()?;
            mods.ensure(&m, None, Some("gameplay"), None)?;
            let mut files = vec![];
            if let Some(j) = j.as_mut().filter(|_| b != before) {
                j.board = b.clone();
                files = crate::jobs::save(ctx.game()?, &mods, &m, j)?;
            } else if b != before {
                let bytes = b.bytes(&orig);
                for lang in board::LANGS {
                    files.push(mods.write_game_file(&m, &board::path(lang, n), &bytes)?.display().to_string());
                }
            }
            let isl: Vec<Value> = b.islands().into_iter().map(|(x, y)| json!({"x": x, "y": y, "name": lic.get(b.get(x, y) as usize).map(|l| l.name.clone()).unwrap_or_default()})).collect();
            Ok(json!({"mod": m, "board": n, "job": j.as_ref().map(|j| j.name.clone()).unwrap_or_else(|| board::JOBS[n - 1].to_string()), "changed": b != before, "files": files, "cut_off": isl,
                "note": "Licenses cut off from the rest of the board cannot be reached. Characters keep licenses they already hold."}))
        }
        _ => {
            let m = m.ok_or("license_cost: 'mod' is required")?;
            let mut lines = vec![];
            for c in a.get("costs").and_then(Value::as_array).cloned().unwrap_or_default() {
                let id = board::resolve(&lic, &c["license"])?;
                if id == EMPTY {
                    return Err("license_cost: name a license".into());
                }
                let cost = c["cost"].as_u64().filter(|&x| x <= 255).ok_or("license_cost: cost is 0-255")?;
                lines.push(board::cost_line(id as usize, cost as u8));
            }
            if lines.is_empty() {
                return Err("license_cost: give costs [{license, cost}]".into());
            }
            let targets = crate::items::pack_targets(ctx.game()?);
            let mods = ctx.mods()?;
            mods.ensure(&m, None, Some("gameplay"), None)?;
            let mut files = vec![];
            for t in &targets {
                files.push(mods.set_patch_lines(&m, t, &lines)?.display().to_string());
            }
            Ok(json!({"mod": m, "lines": lines, "files": files}))
        }
    }
}

fn balance_op(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    use crate::balance;
    let m = a.get("mod").and_then(Value::as_str).ok_or("mod is required")?.to_string();
    let targets = crate::items::pack_targets(ctx.game()?);
    let show = a.get("show").and_then(Value::as_bool).unwrap_or(false);
    let dir = ctx.mods()?.dir(&m)?;
    // Current values: settings.ini, else mod.ini defaults, else 100; prices from the patch.
    let ini = std::fs::read_to_string(dir.join("mod.ini")).unwrap_or_default();
    let sets = std::fs::read_to_string(dir.join("settings.ini")).unwrap_or_default();
    let kv = |text: &str, key: &str| -> Option<u64> {
        text.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().parse().ok()).flatten()
        })
    };
    let default_of = |key: &str| -> Option<u64> {
        ini.lines().find_map(|l| {
            let f: Vec<&str> = l.split_once('=')?.1.split('|').map(str::trim).collect();
            (l.trim_start().starts_with("setting") && f.len() >= 4 && f[0] == key).then(|| f[3].parse().ok()).flatten()
        })
    };
    let mut cur = serde_json::Map::new();
    for (k, _, lo, hi, _) in balance::sliders() {
        let old = if *k == "prices" {
            targets.first().and_then(|t| {
                ctx.mods().ok()?.read_patch_lines(&m, t).iter().find_map(|l| l.strip_prefix("p 13 r 0 0x12 u16 *= ").and_then(|v| v.trim().parse::<f64>().ok()))
            }).map(|f| (f * 100.0).round() as u64)
        } else {
            kv(&sets, k).or_else(|| default_of(k))
        }
        .unwrap_or(100);
        let v = match a.get(*k) {
            None | Some(Value::Null) => old,
            Some(v) => v.as_u64().filter(|v| (*lo as u64..=*hi as u64).contains(v)).ok_or(format!("{k}: a whole number {lo}-{hi}"))?,
        };
        cur.insert(k.to_string(), json!(v));
    }
    let cur = Value::Object(cur);
    if show {
        return Ok(json!({"mod": m, "values": cur, "exists": dir.join("balancer.luau").exists(), "sliders": balance::describe()}));
    }
    ctx.mods()?.ensure(&m, Some("Balancer"), Some("gameplay"), Some("Global multipliers for enemies, rewards and prices"))?;
    let ini = std::fs::read_to_string(dir.join("mod.ini")).unwrap_or_default();
    // mod.ini: our script and slider lines replace any earlier ones.
    let keys = balance::runtime_keys();
    let mut lines: Vec<String> = ini
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            let ours = t.starts_with("scripts") || (t.starts_with("setting") && keys.iter().any(|k| t.split_once('=').is_some_and(|(_, r)| r.trim_start().starts_with(&format!("{k} ")) || r.trim_start().starts_with(&format!("{k}|")))));
            !ours
        })
        .map(str::to_string)
        .collect();
    lines.push("scripts = balancer.luau".into());
    lines.extend(balance::ini_lines(&cur));
    let mods = ctx.mods()?;
    mods.write_text(&m, "mod.ini", &(lines.join("\n") + "\n"))?;
    mods.write_text(&m, "balancer.luau", balance::SCRIPT)?;
    let s: String = keys.iter().map(|k| format!("{k} = {}\n", cur[*k])).collect();
    mods.write_text(&m, "settings.ini", &s)?;
    // Prices: one *= line per gear and item record, in every battle_pack language.
    let pack = ctx.game()?.pack()?;
    let k = cur["prices"].as_u64().unwrap_or(100) as f64 / 100.0;
    let mut pl = vec![];
    for (sec, off) in [(13usize, 0x12), (18, 0x0A)] {
        let n = pack.get(sec).and_then(|d| crate::game::st2e(d)).map(|(_, c, _)| c).unwrap_or(0);
        pl.extend((0..n).map(|i| format!("p {sec} r {i} {off:#X} u16 *= {k}").replace("0X", "0x")));
    }
    let mods = ctx.mods()?;
    for t in &targets {
        mods.set_patch_lines(&m, t, &pl)?;
    }
    Ok(json!({"mod": m, "values": cur, "price_records": pl.len(), "sliders": balance::describe()}))
}

/// Every map's chests as a mod has them (its `e 0` patch lines over the original), and the number of records it changes.
fn mod_chests(ctx: &mut Ctx, m: &str) -> Result<(Vec<MapChests>, usize), String> {
    let mut now = load_chests(ctx)?;
    let mut lines = 0;
    for mc in &mut now {
        for l in ctx.mods()?.read_patch_lines(m, &mc.path) {
            let w: Vec<&str> = l.split_whitespace().collect();
            if w.len() >= 5 && w[0] == "e" && w[1] == "0" && w[3] == "=" {
                let off = items::parse_int(w[2]).ok_or("bad offset in patch")? as usize;
                let hex: String = w[4..].concat();
                let bytes: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or(0)).collect();
                if let Some(c) = mc.chests.iter_mut().find(|c| c.off == off) {
                    if bytes.len() == chests::REC {
                        *c = decode_record(off, &bytes);
                        lines += 1;
                    }
                }
            }
        }
    }
    Ok((now, lines))
}

/// Placement: chest_maps, map_chests and chest_place. Positions are world units (the record holds tenths).
fn placement_op(ctx: &mut Ctx, op: &str, a: &Value) -> Result<Value, String> {
    let m = a.get("mod").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let orig = load_chests(ctx)?;
    let now = match &m {
        Some(m) if ctx.mods()?.dir(m).is_ok_and(|d| d.exists()) => mod_chests(ctx, m)?.0,
        _ => orig.clone(),
    };
    let find = |maps: &[MapChests], name: &str| maps.iter().position(|x| x.map.eq_ignore_ascii_case(name));
    match op {
        "chest_maps" => Ok(Value::Array(
            orig.iter()
                .zip(&now)
                .map(|(o, n)| json!({"map": o.map, "chests": o.chests.len(), "changed": o.chests.iter().zip(&n.chests).filter(|(x, y)| x != y).count()}))
                .collect(),
        )),
        "map_chests" => {
            let name = a.get("map").and_then(Value::as_str).ok_or("map is required")?;
            let k = find(&orig, name).ok_or(format!("no chests in map '{name}'"))?;
            let nm = ctx.game()?.namer();
            let v: Vec<Value> = orig[k]
                .chests
                .iter()
                .zip(&now[k].chests)
                .map(|(o, c)| {
                    let mut j = chests::to_json(c, &nm);
                    j["x"] = json!(c.x as f64 / 10.0);
                    j["z"] = json!(c.z as f64 / 10.0);
                    j["orig_x"] = json!(o.x as f64 / 10.0);
                    j["orig_z"] = json!(o.z as f64 / 10.0);
                    j["changed"] = json!(o != c);
                    j
                })
                .collect();
            Ok(json!({"map": orig[k].map, "chests": v}))
        }
        "chest_place" => {
            let m = m.ok_or("mod is required")?;
            let name = a.get("map").and_then(Value::as_str).ok_or("map is required")?;
            let k = find(&orig, name).ok_or(format!("no chests in map '{name}'"))?;
            let slot = a.get("slot").and_then(Value::as_u64).ok_or("slot is required")? as u8;
            let i = orig[k].chests.iter().position(|c| c.slot == slot).ok_or(format!("{name} has no chest {slot}"))?;
            ctx.mods()?.ensure(&m, Some("Chest placement"), Some("content"), Some("Chests moved or refilled with ffxii-mod"))?;
            let mut map = now[k].clone();
            let c = &mut map.chests[i];
            if a.get("reset").and_then(Value::as_bool) == Some(true) {
                *c = orig[k].chests[i].clone();
            }
            let pos = |key: &str| -> Result<Option<i16>, String> {
                match a.get(key) {
                    None | Some(Value::Null) => Ok(None),
                    Some(v) => {
                        let f = v.as_f64().ok_or(format!("{key}: a number"))?;
                        if !(-3276.0..=3276.0).contains(&f) {
                            return Err(format!("{key}: -3276 to 3276"));
                        }
                        Ok(Some((f * 10.0).round() as i16))
                    }
                }
            };
            if let Some(x) = pos("x")? {
                c.x = x;
            }
            if let Some(z) = pos("z")? {
                c.z = z;
            }
            for (key, field) in [("spawn", &mut c.spawn), ("gil_chance", &mut c.gil_chance)] {
                if let Some(v) = a.get(key).and_then(Value::as_u64) {
                    *field = v.min(100) as u8;
                }
            }
            for (key, field) in [("items", 0usize), ("armlet", 1)] {
                if let Some(arr) = a.get(key).and_then(Value::as_array) {
                    for (j, v) in arr.iter().take(2).enumerate() {
                        let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                        let id = if s.eq_ignore_ascii_case("none") || s.is_empty() { 0xFFFF } else { ctx.game()?.resolve(&s)? };
                        if !chests::valid_item(id) {
                            return Err(format!("{key}: {s} cannot go in a chest"));
                        }
                        let c = &mut map.chests[i];
                        if field == 0 { c.items[j] = id } else { c.armlet[j] = id }
                    }
                }
            }
            let w = write_map_patches(ctx, &m, &orig[k..k + 1], std::slice::from_ref(&map))?;
            let nm = ctx.game()?.namer();
            let c = &map.chests[i];
            let mut j = chests::to_json(c, &nm);
            j["x"] = json!(c.x as f64 / 10.0);
            j["z"] = json!(c.z as f64 / 10.0);
            Ok(json!({"mod": m, "map": map.map, "chest": j, "patch_files": w.0, "skipped": w.2}))
        }
        _ => unreachable!(),
    }
}

fn studio_dir(ctx: &Ctx) -> Result<std::path::PathBuf, String> {
    let root = ctx.mods()?.root;
    let base = std::path::absolute(&root).unwrap_or(root);
    Ok(base.parent().map(|p| p.join("ffxii-mod-studio")).unwrap_or_else(|| std::path::PathBuf::from("ffxii-mod-studio")))
}

fn layer_op(ctx: &mut Ctx, op: &str, a: &Value) -> Result<Value, String> {
    use crate::layers;
    let visible: Option<Vec<String>> = a.get("mods").and_then(Value::as_array).map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
    let s = |k: &str| a.get(k).and_then(Value::as_str).map(str::to_string);
    let rows_of = |ctx: &mut Ctx, key: &str| -> Result<Vec<layers::Row>, String> {
        let mods = ctx.mods()?;
        let (g, data) = ctx.game_data()?;
        layers::merged(g, data, &mods, key, visible.as_deref())
    };
    let write = |ctx: &mut Ctx, m: &str, key: &str, rows: &[layers::Row], lines: Vec<String>| -> Result<usize, String> {
        let t = layers::table(key)?;
        let mods = ctx.mods()?;
        mods.ensure(m, None, Some("gameplay"), None)?;
        let targets = crate::items::pack_targets(ctx.game()?);
        let first = targets.first().cloned().unwrap_or_default();
        let folded: Vec<String> = lines
            .iter()
            .map(|l| {
                let o = layers::parse_line(l).unwrap();
                let col = t.4.iter().find(|c| c.off == o.off).unwrap();
                let merged = rows.iter().find(|r| r.rec == o.rec).and_then(|r| t.4.iter().position(|c| c.off == o.off).map(|k| r.cells[k].value)).unwrap_or(0);
                layers::fold(layers::own_op(&mods, m, &first, &crate::modfs::line_key(l)).as_ref(), l, merged, col.ty)
            })
            .collect();
        for t in &targets {
            mods.set_patch_lines(m, t, &folded)?;
        }
        Ok(folded.len())
    };
    match op {
        "pack_records" => {
            let sec = a["section"].as_u64().ok_or("section is needed")? as usize;
            let (from, n) = (a["from"].as_u64().unwrap_or(0) as usize, a["count"].as_u64().unwrap_or(64) as usize);
            let (g, data) = ctx.game_data()?;
            let secs = g.pack()?;
            let s = secs.get(sec).ok_or_else(|| format!("no section {sec} (0-{})", secs.len() - 1))?;
            let (start, count, size) = crate::game::st2e(s).ok_or("that section is not a record table")?;
            let rows: Vec<Value> = (from..count.min(from + n))
                .map(|r| json!({"rec": r, "name": if sec == 14 { data.action_name(r as u16) } else { String::new() }, "hex": s[start + r * size..start + (r + 1) * size].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")}))
                .collect();
            Ok(json!({"section": sec, "records": count, "size": size, "rows": rows}))
        }
        "tables" => Ok(Value::Array(
            layers::TABLES.iter().map(|t| json!({"table": t.0, "label": t.1, "section": t.2, "columns": t.4.iter().map(|c| c.name).collect::<Vec<_>>()})).collect(),
        )),
        "table" => {
            let key = s("table").ok_or("table is required")?;
            let rows = rows_of(ctx, &key)?;
            Ok(layers::rows_json(&key, &rows))
        }
        "formula" => {
            let (m, key, expr) = (s("mod").ok_or("mod is required")?, s("table").ok_or("table is required")?, s("expr").ok_or("expr is required")?);
            let f = layers::parse_formula(&expr)?;
            let recs: Option<Vec<usize>> = a.get("recs").and_then(Value::as_array).map(|v| v.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect());
            let rows = rows_of(ctx, &key)?;
            let lines = layers::formula_lines(&key, &rows, &f, recs.as_deref())?;
            if lines.is_empty() {
                return Ok(json!({"mod": m, "table": key, "matched": 0, "lines": 0}));
            }
            let n = write(ctx, &m, &key, &rows, lines)?;
            Ok(json!({"mod": m, "table": key, "matched": n, "lines": n}))
        }
        "table_export" => {
            let key = s("table").ok_or("table is required")?;
            let fmt = s("format").unwrap_or_else(|| "csv".into());
            let rows = rows_of(ctx, &key)?;
            let text = if fmt == "json" { serde_json::to_string_pretty(&layers::rows_json(&key, &rows)).unwrap() } else { layers::csv(&key, &rows) };
            let path = match s("path") {
                Some(p) => std::path::PathBuf::from(p),
                None => studio_dir(ctx)?.join("exports").join(format!("{key}.{fmt}")),
            };
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(json!({"table": key, "rows": rows.len(), "path": path.display().to_string()}))
        }
        "table_import" => {
            let (m, key, path) = (s("mod").ok_or("mod is required")?, s("table").ok_or("table is required")?, s("path").ok_or("path is required")?);
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
            let rows = rows_of(ctx, &key)?;
            let lines = layers::import_lines(&key, &rows, &text)?;
            let n = if lines.is_empty() { 0 } else { write(ctx, &m, &key, &rows, lines)? };
            Ok(json!({"mod": m, "table": key, "changed_cells": n}))
        }
        "layers" => {
            let mods = ctx.mods()?;
            let target = crate::items::pack_targets(ctx.game()?).into_iter().next().unwrap_or_default();
            Ok(Value::Array(
                layers::layers(&mods)
                    .iter()
                    .map(|l| {
                        let patches = layers::walk(&l.dir.join("patch")).len();
                        let files = layers::walk(&l.dir.join("files")).len();
                        let data_lines = std::fs::read_to_string(l.dir.join("patch").join(format!("{target}.txt"))).map(|s| s.lines().filter(|x| layers::parse_line(x).is_some()).count()).unwrap_or(0);
                        let ini = std::fs::read_to_string(l.dir.join("mod.ini")).unwrap_or_default();
                        let scripts = ini.lines().any(|x| x.trim_start().starts_with("scripts"));
                        json!({"id": l.id, "name": l.name, "priority": l.priority, "enabled": l.enabled, "patch_files": patches, "files": files, "data_lines": data_lines, "scripts": scripts})
                    })
                    .collect(),
            ))
        }
        "mod_set" => {
            let m = s("mod").ok_or("mod is required")?;
            let d = ctx.mods()?.require(&m)?;
            if let Some(e) = a.get("enabled").and_then(Value::as_bool) {
                layers::set_ini(&d, "enabled", if e { "true" } else { "false" })?;
            }
            if let Some(p) = a.get("priority").and_then(Value::as_i64) {
                layers::set_ini(&d, "priority", &p.to_string())?;
            }
            Ok(json!({"mod": m, "enabled": a.get("enabled"), "priority": a.get("priority")}))
        }
        "snapshot" => {
            let hist = studio_dir(ctx)?.join("history");
            let target = match (s("mod"), s("save")) {
                (Some(m), _) => {
                    if !crate::modfs::valid_id(&m) {
                        return Err(format!("bad mod id '{m}'"));
                    }
                    ctx.mods()?.root.join(m)
                }
                (None, Some(p)) => std::path::PathBuf::from(p),
                _ => return Err("mod or save is required".into()),
            };
            let id = layers::snapshot(&hist, &target)?;
            Ok(json!({"id": id, "target": target.display().to_string()}))
        }
        "restore" => {
            let id = s("id").ok_or("id is required")?;
            let t = layers::restore(&studio_dir(ctx)?.join("history"), &id)?;
            Ok(json!({"id": id, "restored": t}))
        }
        "diff" => {
            let mods = ctx.mods()?;
            let (g, data) = ctx.game_data()?;
            layers::diff(g, data, &mods, visible.as_deref())
        }
        _ => unreachable!(),
    }
}
