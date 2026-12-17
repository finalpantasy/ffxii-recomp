# Player modding toolkit (`ffxii-mod`)

Goal: let players edit and mod the game quickly, from a shell, an AI assistant (MCP) or a local web page,
without touching the game install. Every result is an ordinary mod folder that the recomp's mod loader
already understands (`mod.ini`, `files/`, `patch/*.txt`, `textures/`, `scripts/*.luau`), so mods made
with the tool merge with hand-made ones and show in the launcher's Mods tab and the in-game Mods menu.

## Architecture

`tools/ffxii-mod` (Rust, one exe). One core (`ops.rs`: a catalog of operations with JSON schemas and one
`call(op, args)` entry) behind three faces:

- CLI: `ffxii-mod <command>` (`--json` for machine output, `ops` lists everything, `call <op> [JSON]`
  runs any operation).
- MCP over stdio: `ffxii-mod mcp`. tools/list is the op catalog, tools/call runs an op.
- Local JSON API: `ffxii-mod serve [--port 8724]` on 127.0.0.1. `GET /api/ops`, `POST /api/<op>` with
  JSON arguments. Requests with a non-local `Origin` header get 403, so a web page cannot drive it. Bodies
  are limited to 1 MiB.

The tool reads the archive through the VBF reader and the text and pack code of `tools/ffxii-dev`
(shared with `#[path]`, not copied). The mods folder is `--mods`, else `FFXII_MODS_DIR`, else `./mods`.
It refuses any folder inside the game install except `<game dir>/mods`. Tool state for a mod (shop edits,
randomizer seed and settings) is kept in `<mod>/ffxii-mod.json`, so reruns rebuild from the archive
original, not from the last output.

## Slice 1 (done, 2026-12-17)

| Op | What it writes |
| --- | --- |
| `mod_new`, `mods_list` | `mod.ini` (id, name, version, priority, kind, description) |
| `items_list`, `item_show`, `fields` | read only: names, ids and the field catalog |
| `item_set` | `p 13 r <rec> <off> <type> <op> <value>` lines in every language's `battle_pack.bin` patch |
| `shops_list`, `shop_show`, `shop_edit` | `e 39 file shop_section_039.bin` in every language's `battle_pack.bin` patch |
| `chests_list`, `randomize`, `check` | `e 0 <off> = <hex>` lines in each map script's patch, plus `spoiler.txt` |

Verified:

- `cargo test --release`: 9 of 9 pass. They cover the shop tree round trip, chest encoding, settings and
  RNG, the lock-out check over 50 seeds, a forced lock-out being caught, patch lines, the logic file, a
  byte-identical rebuild of the archive's `shop_data.bin` and a chest scan of a known map.
- The recomp's `--mods-list` on a folder with an item mod, a shop mod and a randomizer mod exits 0. It
  merges 9 `battle_pack.bin` patches and 2,922 map script patches, and serves the shop file.
- Live, in a hidden and muted run (`ffxii-dev scenario`, save 029, the 9aa913f exe):
  - Broadsword read attack 99 and price 7 in the loaded pack (records start at section + 0x20 at
    runtime).
  - After a warp to Giza Plains (map 0x0FD), the game served `sav_d01.ebp` as "merged text" from the
    randomizer mod.
  - The run had no fatal error. Logs are in `lanes/scenarios/modkit1` and `modkit2`.
- MCP: `initialize`, `tools/list`, `item_show` and `item_set` work, and `item_set` wrote a patch line. The
  HTTP API answered `shops_list` and returned 403 for a foreign Origin.

Closed on 2026-12-17 (hidden, muted runs; evidence in `A:/AI/ffxii-win/modkit/live1` and `live4`):

- Giza Plains chest 3 gave "You obtain a Dispel Mote!", its randomized item (the original gave a Chronos
  Tear or a Phoenix Down): `live1/chest3-open.png`.
- The Clan Provisioner sold Excalibur, added to every stock list by a test mod: `live4/prov.png`. This
  needed the shop fix below and a recomp built from this branch (`lanes/modkit-build`).

## Data formats used

- Gear, section 13 of `battle_pack.bin`: 557 records of 0x34 bytes; id = 0x1000 + record. Fields: price
  u16 0x12, defense 0x18, magick resist 0x19, attack 0x1A, evade 0x1D.
- Consumables, section 18: 64 records of 0x0C bytes; price u16 at 0x0A.
- Names, section 61: word tables.
- Raw `0xOFF:type=value` edits reach any other byte until it has a name.
- Shop stock is `battle_pack.bin` section 39 (the game never opens `test_battle/*/shop_data.bin`, an identical
  copy; found with `ffxii-mod find-bytes`). It is a tree of 12-byte nodes:
  - Header: u16 kind (low byte 0x64; high byte 0 map, 1 switch, 2 list), u16 0, u16 element size,
    u16 count, u32 absolute element pointer.
  - Map elements: u32 key and a node pointer.
  - Switch elements: u16 condition (2 = story >= value, 0 = otherwise, 3 = unknown), u16 value and a node
    pointer.
  - List elements: u16 item ids, padded to 4 bytes.
  - The layout is depth first. The rebuild is byte-identical, so stock lists can grow or shrink.
- Treasure chests are records of 0x18 bytes in EBP2 section 0 of each map script
  (`plan_master/<lang>/plan_map/<area>/<map>/global/<map>.ebp`); layout in `level-editing-research.md`.
  - The scanner takes the first strict run of slots 0, 1, 2… below section offset 0x1000. It finds 1,661
    chests in 326 maps and no key items.
  - The game opens the `us` script for the field (`in` only for area `.ard` files). The randomizer
    therefore patches every language copy, and finds the record by its bytes where a language moved it
    (de/es/fr/it copies of mic_b06, mic_c01 and mic_c02).

## Randomizer and logic

- Seed plus settings string (`pool=global|area|map,armlet=1,kind=1,spawn=0`): splitmix64 seeded with
  FNV-1a, so the same seed and settings give the same mod.
- Logic (`logic/ffxii.logic`, extendable with `--logic FILE` or the `logic` argument):
  - `gate <story> <items>`: a story gate needs these items.
  - `progression <items>`: items that must always be obtainable.
  - `sphere <map|area> <story>`: when a place opens.
  - Story spheres come from `tools/storyrun/mapstages.tsv`. Places not listed there count as reachable
    only after the last gate, the safe side.
- Progression items are placed first (assumed fill) into chests that always spawn and never give gil.
  Everything else is shuffled within its pool. Chest slots, positions, opened flags and spawn data are
  kept.
- `verify` replays the result before anything is written. It checks that no chest was emptied, that
  every progression item is present and certain, and that every gate stays passable. If it fails, the
  mod is not written.
- No chest holds a key item, so the built-in gate list is empty today. The solver matters once shops,
  drops or key items join the pool.
- The spoiler log goes only to `<mod>/spoiler.txt`.

## Limits found

- New items: the tables are fixed-count st2e sections. Rebuilt resident tables must not grow past their
  original size (`config-menu-rows.md`), so "add an item" means repurposing unused or test records until
  a runtime table extension exists.
- Shops: only shop 2 is placed so far (the Clan Provisioner, Muthru Bazaar 0x122, talk id 300016). Keys
  679–685 look like the Rabanastre shops. Condition 3 is clan rank: shop 2 unlocks one list per rank
  (rank 3 Gauntlets, 4 Drain, ...).
- Index cost (2026-12-17): with the 2,922-file randomizer mod `--mods-list` took 2.1-2.5 s (0.1 s with
  no mods). The text merge now runs per file on up to 8 threads and the archive inflates outside its
  lock (`src/text_mods.cpp`, `src/vbf_reader.cpp`; `FFXII_MERGE_THREADS=1` for serial A/B). The merge
  alone fell from 1.26 s to 0.23 s with byte-identical output (`tests/text_merge_bench.cpp`), and the
  whole `--mods-list` run to 1.4 s; the rest is scanning the files and opening the archive.

## Mod Studio (desktop app, 2026-12-17)

`ffxii-mod.exe` with no arguments (or `ffxii-mod gui`) opens FFXII Mod Studio, an egui/eframe editor (see "Editor shell" below). The CLI, `mcp` and `serve` are unchanged. Installed next to `FFXII_TZA.exe`, it reads that folder's VBF and writes to `<exe dir>/mods`. Every action runs an existing op on a worker thread, so the AI and MCP can do the same things.

- Items, Shops, Randomizer tabs: `item_set`, `shop_edit`, `randomize` (lock-out check included). Shops now name gambits (section 7 names) and technicks (action names 0x9E+n).
- Gambits tab: pick a save (`save_list`), pick a character and set, edit 12 slots with condition and action pickers (`gambit_options`), Save (`gambit_set`). Auto-setup presets (Best performance, Cover every angle, Healer, Damage, Items only) fill the editor through `gambit_auto` (preview unless `write: true`). Writes refuse condition/action pairs whose target types do not match (0x327A10 check), back up the save to `<save>.<yyyymmdd-hhmmss>.bak`, and re-encrypt with a decode-back check.
- Save reading (`src/save.rs`): new-layout images only (353,936 bytes); older 321,168-byte saves are refused with a message. Offsets are in `analysis/formats/save.md` and `analysis/formats/gambits.md`.
- Verified: a `gambit_set` write on a copy of Steam save 009 loaded in game with the four edited rows in the Gambits menu and in the live evaluator list (0x2089378), no fatal.
- Test hooks: `FFXII_MOD_SHOT=<png>` saves a screenshot and exits; `FFXII_MOD_TAB`, `FFXII_MOD_FIND`, `FFXII_MOD_PICK`, `FFXII_MOD_SAVE`, `FFXII_MOD_SAVE_DIR`, `FFXII_MOD_ID` set up the view. Run it on the hidden desktop.
- Equipment tab (`equip_options`, `equip_optimize`, `equip_set`): the game reads the live inventory copy at 0x52DD4, so writes update it and the save copy at 0x6948. License Board tab (`boards_list`, `board_show`, `board_edit`, `license_cost`): `board_N.bin` is "licd", 24x24 u16 license ids (0xFFFF empty), boards 1-12 in zodiac order; costs are `p 12 r <i> 0x4 u8 = <cost>`.
- Balancer tab (`balance`): foe stats are per area (`plan_map/<area>/area/<area>.ard`), so whole-file data patches would mean hundreds of copies. The op writes a Luau mod instead: hooks on 0x2F8BB0 (EXP per kill) and 0x2F90C0 (LP per kill) scale the return; a hook on actor init 0x23A570 scales the loaded foe tables (st2e at globals 0x2EBF148 base and 0x2EBF140 per-level, records 0x38: +0x20 max HP, +0x26 STR, +0x27 MAG, +0x2B attack, +0x2F LP, +0x30 gil (0 everywhere), +0x34 EXP) once per load, remembering what it wrote. The four runtime values are `setting =` sliders, so the launcher and in-game Mods menu change them too. Shop prices are `*=` lines on sections 13 (+0x12) and 18 (+0x0A). Verified in Golmore: base HP 1573 -> 787 and per-level 120 -> 60 at 50%, a kill gave each member 813 EXP (271 unscaled) at 300% and 3 LP (1) at 250%. Not done: enemy damage directly (strength scaling instead), drop rates.
- Placement tab (`chest_maps`, `map_chests`, `chest_place`): chest records hold x, z in tenths of a world unit; `chest_place` rewrites only that map's chest patch (the randomizer still replaces all of them). Verified in Golmore (gol_a01 is map 0x1BF): chest 3 moved to (64.5, 62.7) with spawn 100% stood exactly there as talk object #18, and opening it gave a Potion. Not done: adding new chests (the table size is fixed), NPCs and enemies.
- Open: older 321,168-byte saves (Steam 011-030) are still refused by the save tabs.
- Open: the technick id mapping (0x4000+n = action 0x9E+n) is inferred from three known pairs.

## Editor shell (2026-12-17)

- Layout after Spira Studio: top bar (Play/Edit/Review, Simple/Pro, active mod, tools, Undo/Redo/Compare/Save), icon rail (Data, Saves, Board, World, Mods, AI) with a searchable outliner, work surface, inspector with the layer stack, and a deck (Ask, History, Diff, Actions) over a status strip. Theme in `src/theme.rs`, shell in `gui.rs`, grids and inspector in `gui_grid.rs`, deck, layers, palette and Simple mode in `gui_deck.rs`.
- Data model in `src/layers.rs`: each table is the game's table plus every enabled mod's patch lines, merged in the same order as the runtime (highest rank wins a plain set, `=?` only on the original value, relative operations lowest rank first), with the mods behind each cell. Ops: `tables`, `table`, `formula`, `table_export`, `table_import`, `layers`, `mod_set`, `diff`, `snapshot`, `restore`, `pack_records`.
- Edits are patch lines in the active mod. A change first copies the mod folder or save to `<mods root>/../ffxii-mod-studio/history`, and one batch (replace, action, prompt) is one undo step per mod or save. Recorded actions are JSON files in `ffxii-mod-studio/actions`.
- The Ask bar is a local phrase parser, not a language model: plain changes, formulas, ops, `replace price *= 2 where name ~ potion`, `record`, `stop`, `play NAME`, `undo`, `redo`. AI clients use the same ops through MCP.
- The live view (Play mode) shows frames from a running game through the dev port (`FFXII_DEVPORT`, default 7750); checked against a hidden run.
- Ability records (battle_pack section 14, 0x3C bytes, 543 records by action id; magicks 0x00-0x50, technicks 0x9E-0xB5): +0x5 hit, +0x6 radius, +0x8 effect type, +0xA MP, +0xC target bits, +0x10 power, +0x12 chance %, +0x13 element bits, +0x18 status mask. Checked in game for MP: with `p 14 r 0 0xa u8 *= 3` the loaded table held 24 for Cure (8) and a character with every license paid 16, while the untouched 8 MP magicks cost 5 (`modkit/live-mag1`). Power matches known values; the other fields are read from the data only.
- Not done: enemies as a table (stats are per area, so the Balancer changes them at runtime), and older saves are refused.

## Small tool bar and custom jobs (2026-12-17)

- Tool bar (`src/toolbar.rs`): one narrow column of 20 small icons, one per tool. Drag an icon to move it, drag the bar wider for more columns, right-click for icon size or to reset the order. The list beside it is narrower and folds away (Ctrl+B, or click the tool that is open). Ctrl +/- zooms the app. All of it, plus the mod that was open last, is kept in `%APPDATA%/ffxii-mod-studio/ui.json` (`FFXII_MOD_UI` names another file).
- A custom job (`src/jobs.rs`; ops `jobs_list`, `job_new`, `job_set`, `job_delete`, and `job` in `board_show`/`board_edit`) is a record of its own, `<mod>/jobs/<id>.json`: name, description, start job, license board, and `replaces` (slot 1-12, or null to keep it for later).
- How it reaches the game: it takes one of the 12 slots. The Studio writes `board_<n>.bin` (`in` and `ch`), the name (`menu_command.bin` string 4+n) and the job wheel description (`menu_message.bin` string 103+n, two lines plus the preview-button line) for us, fr, de, it and es. Turning the mod off, or deleting or moving the job, brings the original back. A second job put in the same slot moves the first one out but keeps it.
- What a slot keeps: its zodiac art on the wheel. Characters who already have the replaced job get the new board. Not checked: what happens to licenses they learned that the new board lacks.
- Checked in game (hidden run): the name in the party menu, board header and job wheel, the new description, and picking the job (job byte 0, no fatal).
- Other languages (kr, ch, cn, in) keep the old name and description.

### More than 12 jobs (not built)

The job record already has room: a party record stores each job as a whole byte (+0x1C3 first, +0x1C4 second, 0xFF none), and custom jobs do not depend on a slot. The limit is in the code and the menu:

1. Job setters 0x323740 (first) and 0x3236F0 (second) refuse ids above 0xB; so does the board lookup 0x3FC900, and 0x237632.
2. The 12 loaded boards are pointers at 0x2EBF1A0 (index = job byte). The next global, 0x2EBF200, is in use, so a longer list needs its own table. The loader loop is 0x2369F6-0x236A24; the other readers are 0x233E0D, 0x238319-0x2385BA, 0x3289B2, 0x55B46C, 0x55E306, 0x55E735, 0x55F8B3, 0x55F9F2, 0x5600D3 and 0x560769.
3. Names and descriptions come from fixed string numbers (5-16 and 104-115), so extra jobs need their own text lookup.
4. The job wheel draws 12 signs, so extra jobs need a second page or a list.

Plan: an engine extension with entry hooks on those functions that reads `jobs/*.json` without a slot and gives them ids from 12 up. A save that uses such an id must fall back safely when the mod is off (treat an unknown id as no job, and keep the choice in the mod save state).

## Next slices

1. Item and data editing:
   - Name more fields (equipment effects, elements, statuses), consumables,
     enemy stats (`game-data-tables.md`).
   - Add `item_add` on unused records.
   - Text edits through `patch/*.txt` key lines.
2. Randomizer:
   - Add shops and drops to the pools.
   - Add a "languages the game opens" option.
   - Check a chest opened in game.
   - Map shop indexes to merchants.
3. Graphics: `texture_export` (archive `.dds.phyre` mip 0 to DDS named by content hash) and
   `texture_import` (DDS into `<mod>/textures/<hash>.dds`, size and format check).
4. Functionality: `script_new <template>` from `analysis/maps/hookpoints.tsv` and the `ffxii.*` Luau API
   (hook, filter, settings rows declared through mod.ini `setting =`).
5. Level editing:
   - Chest move, contents and spawn as named ops (the research found the format and the smallest edit:
     move a chest by its x/z).
   - Adding a chest needs a script call to syscall 0x355210 and a free opened-flag index. NPC placement
     is not found yet.
6. Live mode:
   - `--live` writes the mod into a folder the game watches (`--mods-watch`) and reloads the area through
     the dev port.
   - Item stats can be poked directly into the loaded pack (0x208E680, section pointers absolute,
     records at section + 0x20).

Player options: the tool has no in-game option of its own yet. Mods it makes are ordinary mods, so they
already appear in the launcher's Mods tab and the in-game Mods menu (on/off and profiles). A randomizer
seed row in the Mods menu belongs with slice 2.
