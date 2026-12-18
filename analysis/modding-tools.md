# Modding tools (ffxii-mod)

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
