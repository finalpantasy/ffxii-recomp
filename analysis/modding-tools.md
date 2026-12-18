# Modding tools (ffxii-mod)

The twenty modding tools live in `tools/ffxii-mod/src/tools/<name>.rs`, one file each, registered in `tools/mod.rs`. Every op is the same in the CLI (`ffxii-mod call`), the MCP server, the JSON API and Mod Studio (Modding tools page and command palette). All output is a normal mod folder. Tests that need the game archive skip without it.

# Data tools

Six tools in `tools/ffxii-mod/src/tools/`. Each plugs into the tool registry (`catalog()` and `call()`). All tests are host-side. Tests that need the game archive skip when it is missing. No game run was done for any of them.

## mapview (`map_view`)
- Without `map`: lists maps. With `map`: everything placed on that map that we can read, which today is the treasure chests. The result has `found` (kinds read) and `not_found` (NPCs, enemies, spawn points and pickups, whose placement data is not decoded).
- `png: true` writes a top-down PNG with numbered chest markers (`size` sets the side length).
- Verified: a synthetic render and PNG write test; a real-map test when the archive exists.
- Not verified: marker positions against the in-game map.

## gambit_build (`gambit_conditions`, `gambit_build`)
- `gambit_conditions`: every condition grouped Foe, Ally, Self, with a plain description decoded from the condition id. With a save and character, each one is marked unlocked or not.
- `gambit_build`: takes up to 12 rules, as `"Ally: HP < 50% -> Cure"` or `{condition, action, on}`. Names match without regard to case and spacing. A number that does not exist falls back to the closest one, with a warning. It checks each pair, warns about conditions and actions the character has not unlocked (`strict` makes that an error), snapshots the save, writes through the same calls as `gambit_set`, then reads the set back. `dry_run` shows the result without writing.
- Verified: name matching, description decoding, dispatch, a real-data listing (archive needed).
- Not verified: a full write on a real save; unlock warnings for items.

## formulas (`formula_stages`, `formula_set`)
- Stages with a real hook: `exp` (0x2F8BB0) and `lp` (0x2F90C0), the same hooks the Balancer uses. `damage` (0x390F20, result at 0x2AEE014) comes from static analysis only (`analysis/re-2026-12-10/damage-formula.md`) and is marked so. Steal rate, poach, gil and item drops, hit chance and MP cost are listed as unknown and refused.
- `formula_set` validates the expression (only `base`, `min max floor ceil abs`, numbers and arithmetic), snapshots the mod, writes `formulas.json` and `formulas.luau`, adds the script to `mod.ini` without removing other scripts, and reads it back. An empty expression removes the stage. Results are rounded and clamped; a failing expression leaves the original value.
- Verified: expression validation, script text, set/remove round trip on a temp mod.
- Not verified: the generated Luau running in game, and the damage stage in game.

## saveedit (`save_get`, `save_set`, `save_undo`, `save_history`)
- Reads and edits gil, steps, play time, per-character level, HP, MP, EXP, LP, license ownership and item counts. Every set snapshots the save first, writes, re-opens and checks. Undo restores a snapshot. Out-of-range values and unconfirmed edits are refused.
- Verified: tests on a synthetic encoded save (`get_set_undo_history`, `refuses_unconfirmed_and_out_of_range`).
- Not verified: loading an edited real save in the game.

## drops (`drop_sim`)
- Simulates chest contents with the real odds for a map or chest (`attempts`, `seed`, `armlet`, `assume_spawned`) and compares measured rates with the exact odds. Enemy drops are refused because they are not decoded.
- Verified: odds add up, seeded repeatability, refusal of `enemy`; a real-map test when the archive exists.
- Not verified: against in-game chest results.

## sheets (`sheet_export`, `sheet_import`)
- Exports game data tables to CSV sheets and imports edited sheets back as mod patches (default mod `sheets`, `dry_run` available).
- Verified: export then import round trip (archive needed, skipped otherwise).
- Not verified: the imported patches in game.

# Mod management tools

## Board tools (boardx.rs)
Ops: `board_fill`, `board_mirror`, `board_shift`, `board_validate`, `board_export`, `board_import`. They edit a mod's license-board data as patch lines, snapshot first and read back after writing. Verified: 5 unit tests (fill rect and path, mirror twice restores, shift refuses edges, validate, export/import). Not verified: any effect in game; the board layout assumptions come from the archive format notes only.

## Conflicts (conflicts.rs)
Ops: `mods_conflicts`, `mods_patch_new`. Shows which mods are on and why not (requires cascade, declared conflicts, patch mods whose targets are off), who wins each file, and each overlap per mod pair (identical, priority, operation, needs-patch) with a suggested fix. `mods_patch_new` creates a compatibility patch mod skeleton. Mirrors `src/mod_index.cpp` rules. Verified: 3 unit tests. Not verified: agreement with the C++ index on every edge case (no side-by-side run).

## Package (package.rs)
Ops: `mod_package`, `mod_package_check`. Zips a mod for sharing with its own zip writer, writes a readme, leaves out local `settings.ini`, and refuses mods holding whole game files (`files/`) unless `allow_files` and `acknowledge` are given. Verified: unit tests including zip read-back and the refusal. Not verified: opening the zip in third-party tools, Nexus acceptance.

## Translate (translate.rs)
Ops: `tr_export`, `tr_import`, `tr_status`. Exports strings as TSV (file, key, source, translation) from a mod's patch lines or from the archive, imports translations as patch lines for a language after checking each string encodes, and reports coverage. Verified: 3 unit tests plus an archive round trip that skips without the archive. Not verified: in-game display of imported text.

## Helper (helper.rs)
Op: `help`. Rule-based and offline: turns a goal into an ordered list of op calls using only ops in the catalog. Verified: 3 unit tests (recipe order, word fallback, every named op exists). Not verified: the MCP prompt/resource side in `faces.rs`, which was not touched; it would need a prompt handler that calls `help`.

## Rebase (rebase.rs)
Ops: `mod_rebase`, `mod_base_record`. `mod_base_record` writes `<mod>/base.txt` with the archive hash and the original text of each string and field the mod changes. `mod_rebase` compares that record with the current archive and sorts each patch line into kept, rebased or needs-attention (commented in the patch), writes a new version folder (or in place with a backup under `_backups`), and verifies by read-back. Has its own SHA-256 (checked against known vectors). Verified: 6 unit tests with a fake archive. Not verified: against two real game versions.

# Live game tools

Ops of `tools/ffxii-mod`. Each runs from the CLI (`ffxii-mod call <op> '<json>'`), MCP and Mod Studio.

## live: in-game live editor

What it does: reads and writes item, party and foe fields in the running game through the dev port (`FFXII_DEVPORT`). Item fields use the names of `item_set`. The loaded `battle_pack.bin` is at global 0x208E680. Its section table holds absolute addresses, so a record lives at section + st2e start + record * size.

Ops:
- `live_status`: dev port reachable, pack pointer, gil, tick counter.
- `live_item_get`, `live_item_set`: one item's named fields. `live_item_set` writes memory, then reads it back. With `keep: true` it also writes the same edit as patch lines to a mod, like `item_set`.
- `live_party`: HP, MP and stats of the party records (0x21B290C, stride 0x1C8). `edits` with a slot writes fields.
- `live_foes`: enemy stats have no fixed address. The op installs a Luau hook on the action executor 0x385F60 that records foe records as they act, then lists them (max HP +0x24, HP +0x48, max MP +0x28, MP +0x4C). A foe shows up only after it has acted in a battle.
- `live_read`, `live_write`: named globals (gil, ticks, inventory, actors, ...) or a hex VA inside the guest image range, typed u8 to u64, f32 or raw bytes.

Verified: unit tests `live_codec_roundtrip`, `live_edits_and_fields`, `live_globals_and_va`, `live_ops_in_catalog`, `live_no_game_is_a_clear_error`. The in-game run is listed in the lead's report.

Not verified: `live_foes` in a battle; item edits changing damage in a fight.

## textlive: live text edits

What it does: edits one string of a game text file as a mod patch line (`<mod>/patch/<archive path>.txt`) and shows it in the running game where it can.

Ops:
- `text_find`: search a text file's strings by text or key.
- `text_set`: write `key = text` into the mod's patch, encoded the way the recomp merges it. For the resident tables `menu_command.bin` and `help_menu.bin` it refuses text that encodes longer than the original, because those tables must not grow.
- `text_preview`: finds the old encoded bytes in guest memory through the dev port and overwrites them with the new bytes, zero-padded, when they fit (at most 8 hits, each read back). When the text is longer, or not resident, it says so: the patch applies the next time the game opens the file (area, battle or cutscene load, or a restart for resident tables).

Verified: unit tests `text_find_unit_kinds`, `text_set_encodes_like_the_recomp`, `text_preview_swap_fits` (archive tests skip when the archive is missing).

Not verified: `text_preview` in a running game.

## testrun: mod smoke test

What it does: `mods_test` launches the game hidden and muted through `ffxii-dev launch` once per mod (or one named mod), with only that mod on (`FFXII_MODS_DISABLE` lists the others) and `FFXII_QUICK=1`. It waits for the `[quick] in the field` log line, collects FATAL lines, `[luau]`/`[wasm]`/`[native]`/`[mods]` error lines and the mod's lines in `mods-report.txt`, takes one screenshot through the dev port, and stops the game with `ffxii-dev --port P stop`. One game at a time; 180 s per mod by default, 600 s at most. Needs `data` (or `FFXII_TEST_DATA`) and `ffxii-dev` on PATH (or `FFXII_DEV_BIN`).

Returns per mod: `pass`, `seconds_to_field`, `fatal`, `errors`, `report_errors`, `screenshot`, `log`.

Verified: unit test `mods_test_caps_and_log_scan` (log and report parsing, caps).

Not verified: a full `mods_test` run against the game.

## profiler: hook cost per mod

What it does: `mods_profile` reads per-hook counters (calls, total ns, self ns) from the dev port command `hookprof` and ranks owners by self time. Self time leaves out the original game function the hook called. `action` is `read` (default), `on`, `off` or `reset`; `secs` resets, turns counting on, waits and reads.

Game side (needs a game build): `src/hook_registry.h/.cpp` (`Prof`, `ProfScope`, `OrigScope`, `ProfText`), timers in the Luau and WASM hook thunks and their `original` calls (`src/luau_mods.cpp`, `src/wasm_mods.cpp`), and the `hookprof [on|off|reset]` command in `src/dev_server.cpp`. Counting is off unless `FFXII_HOOKPROF=1` or `hookprof on`. Native C/C++ hooks are called directly and are not timed. Two mods of the same runtime on one VA share a counter.

Verified: unit test `mods_profile_parse_and_rank`; `hook_registry.cpp` passes a clang syntax check. On a game without the change the op returns "this game exe has no hook profiler".

Not verified: the C++ is not built or run, so no Luau overhead numbers exist yet.
