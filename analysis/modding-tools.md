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


## Checked in game (2026-12-18)

Hidden, muted runs of `ffxii_recomp-ej.exe` with the `mods-bal` mods, `FFXII_HOOKPROF=1` and `--quick`, driven over the dev port (ports 7861 and 7862). No FATAL.

- `live_status`: frames, battle_pack address, gil 76,845 and ticks read.
- `live_item_get` / `live_item_set`: Broadsword attack 0 → 99 changed in memory and read back.
- `live_party`: panicked on the level field (+0x1CA lies past the 0x1C8 stride); it now reads 8 more bytes. Fixed and rechecked: Vaan level 19, HP 1997/1997.
- `live_read {"at":"gil"}`: 76,845.
- `text_find` (battle_pack, "Potion"): 13 matches; `text_preview` swapped "Potion" in guest memory (1 copy).
- `mods_profile`: the balance mods hook only actor init, so the field showed no rows. A dev-port Luau hook on 0x22A580 showed up as owner `dev`, 90 calls in 3 s.
- Not checked: `live_foes` (needs a battle), `live_write`, `live_item_set keep`, a text preview on a screen that redraws.
# Asset tools

Tools under `tools/ffxii-mod/src/tools/`. Every action is an op (CLI and MCP). Tests that need the game archive skip when it is missing.

## Event timeline editor (`events.rs`)

Lists EBP2 event scripts and decodes them into a timeline of their text lines.

Ops:
- `events_list {lang, map, find, limit, offset}` lists `ps2data/plan_master/<lang>/event/**.ebp`.
- `event_show {script}` returns the entry functions and the instruction count. Its timeline lists the text calls in code order, each with entry, pc, syscall and line index. It also gives every text line (`s <i>`, flagged if the timeline uses it), the syscall counts and the decode errors.
- `event_set_line {mod, script, line, text, whole}` encodes the new text and rebuilds the script. It then checks three things: the line reads back, no other line changed, and the decoded calls and instruction count are unchanged. Only after that does it snapshot the mod and write either a `patch/` line (`s <i> = text`) or the whole file under `files/`.

What is decoded:
- The header, entry table, code ranges and integer table.
- The 100-opcode table with its operand sizes (CALL is 0x58).
- A constant stack fed by PUSHI/PUSHII/PUSHI0-3. Text line ids are read from it for syscalls 0x82 (5 arguments, id in the second) and 0x14A (2 arguments).

What is not decoded: camera, wait and actor commands. They count as syscalls only, with no named fields.

Verified by tests: `op_table_sizes`, `op_events_list`, `op_event_show` and `op_event_set_line`. The last one writes both modes and decodes the written file again to find the edited line. An out-of-range line is refused.

Gaps:
- Timing values and opcode-level edits are not offered, because no field has been proven.
- An edited line was not checked in game by this tool. The text-merge path itself was checked before (`win-text4.log`).

## Texture workbench (`textures.rs`)

Ops:
- `tex_list {find, limit, offset}` gives each `.dds.phyre` path with its size, format, mip count and engine hash. The hash is XXH64 over [xxh64(mip0), dxgi, w<<32|h], as in the recomp's texture loader.
- `tex_export {path, out}` writes mip 0 to a PNG. Only the ARGB8 and BC5 formats are mapped. Other formats get no engine hash and are not exported or imported.
- `tex_import {mod, path, png}` encodes to the original format with a full mip chain. It writes `<mod>/textures/<hash>.dds` after a snapshot, then runs a texcheck: it parses the DDS again and checks the size, format, mip count and level byte sizes.
- `tex_diff {a, b}` compares two images per pixel.

Verified by tests: `xxh64_vectors` (published vectors), `op_tex_list`, and `op_tex_export_import_diff` (round trip on an ARGB8 character texture).

Gaps:
- The in-game load of an imported texture was not run by this tool. The loader path was verified before (`lanes/coverage-run/tload4`).
- Only ARGB8 is covered by the round-trip test. BC5 export and import are untested, and BC1-BC3/BC7 are not supported.

## Model swap (`models.rs`)

Ops:
- `models_list {find, limit, offset}` lists `*.dae.phyre` models under `chr/`, grouped by model root folder, with a file count.
- `model_check {target, source}` matches files by relative path, with the model id replaced by `{id}`. For each matched `.dae.phyre` it compares the class instance counts for PSkeletonJointBounds, PSkinBoneRemap, PNode and PMeshSegment from the cluster list headers. It also compares the texture and shader import names, and lists the files each side lacks (animation-like names are counted). It warns on every difference.
- `model_swap {mod, target, source}` runs the check, snapshots the mod and writes each matched source file at the target's archive path under `files/`. It then reads each file back.

Verified by tests: `root_and_key`, `op_models_list`, and `op_model_check_and_swap`. In that test a model checks clean against itself, and the bytes of a two-model swap match the source.

Gaps:
- In game: not run.
- Bone names and hierarchy are not compared, only counts.
- Animation compatibility is judged by file names only.
- Files without a counterpart stay original. That can mix the two models' parts.

## Sound bank tool (`sound.rs`)

Ops:
- `sound_list {find, limit, offset}` lists `.sab`, `.mab`, `.seb` and `.snd` files.
- `sound_entries {file}` shows the sabf/mabf magic, declared size and bank name, plus each stream's codec, offset, size, channels and rate. Streams are found by scanning for Ogg pages and HCA headers. An HCA stream's size is its header size plus blocks times block size.
- `sound_export {file, entry, out}` writes `.ogg` (page-walked) or the raw `.hca`. The output is checked to parse back to its own length.
- `sound_replace {mod, file, entry, input, whole}` replaces one stream with a file that matches it in codec, channels and rate (and cipher type, for HCA) and is no larger. The rest of the slot is zero-padded. It checks that the stream list parses back unchanged before the snapshot and write. With `whole`, it replaces the full bank if the magic matches.

Archive census, every 20th bank:
- All streams found in `.sab`/`.mab` are HCA. No Ogg Vorbis was found.
- `.seb` (SeBlock) and `.snd` (PKFL) hold no stream the scan recognizes.

Verified by tests: `op_sound_list_entries` and `op_sound_export_replace`. The second test exports an HCA stream, writes it back into its slot (the bank comes out byte-identical) and refuses an oversized input.

Gaps:
- Nothing is decoded or encoded: no WAV, Vorbis or HCA codec. Replacement HCA files must come from an outside encoder with the same cipher type.
- The sead material table is not parsed. The declared stream size and loop points stay at the old values, and a shorter stream is untested in game.
- The SeBlock and PKFL layouts are not decoded.
- The Ogg path is untested on game data, because the archive has no Ogg streams.
- In game: not run.
