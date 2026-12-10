# Mod API reference, gap list, first-mod guide (static read, 2026-12-10)

Proposal document: Kimi owns the mod system. Sources read: src/luau_mods.cpp (813 lines), luau_mods.h, mod_index.cpp/.h, native_mods.cpp, include/ffxii_mod.h, analysis/formats/modding-quickstart.md, examples/luau-fov. Nothing was run. Line numbers are in src/luau_mods.cpp unless noted.

## 1. Reference

### 1.1 mod.ini keys (parser: mod_index.cpp ParseModIni, ~lines 300-385)
Format `key = value`, `#` comments. Unknown key is an error line (mod still loads, error listed).
| Key | Meaning |
|---|---|
| id | unique, defaults to folder name; duplicate id skips the mod |
| name, version | free text; version used by `requires = x>=1.2` |
| priority | integer, higher ranks above (wins file clashes) |
| enabled | true/1/yes or false/0/no |
| requires | `a, b>=1.2`; mod turns off if missing/off/older, cascades |
| conflicts | lower-ranked side of an enabled pair turns off |
| load_after / load_before | rank this mod above / below the named mod, overrides priority; cycles are reported and ignored |
| patches | compatibility patch: active only while all named mods are on, ranks above them |
| native / scripts / wasm | comma lists of paths inside the mod folder (no drive, no leading slash, no `..`) |
| save_version | uint32 handed to `on_load` as stored version |
| save | `required` or `optional` |
| language | label only (launchers, mod lab) |

Mod folder layout: `mod.ini`, `files/<archive path>` (replaces or adds VBF archive entries, case-insensitive), `patch/<archive path>.txt` (string and data-field patches, merged per field across mods).

### 1.2 Load order and lifecycle
1. Mod index built (mods root: $FFXII_MODS_DIR, else exe dir/mods, else game dir/mods; $FFXII_MODS_DISABLE turns ids off).
2. Rank assigned (priority, id, load_after/before, patches).
3. native_mods.cpp LoadNativeModules (~line 268-360): per mod in rank order lowest first: native DLLs (`ffxii_mod_init`), then scripts, then wasm. All before the game entry point. Scripts run top-to-bottom once, in `scripts =` order, in one sandboxed Luau state per mod (luaL_sandbox: no io/os/require). `--no-native-mods` skips DLLs only. `--luau-interp` disables native codegen.
4. After load, only hooks run: the script has no tick, no event loop. A hook runs on whatever guest thread called; one mod's hooks are serialized by a per-mod recursive mutex (RunChunk takes m->mu).
5. Later registrations are refused: `ffxii.hook` and `ffxii.save.on_*` error unless the script is loading (lines ~201-220, ~537-541). Hook budget: 512 slots across all mods (kSlots, line 40).

### 1.3 The `ffxii` global (OpenApi, lines 569-612)
| Call | Behavior |
|---|---|
| `ffxii.hook(va, fn) -> bool` | fn(cpu, original, a0, a1, a2, a3). va is a guest address (image base 0x120000, so file offset style values like 0x3820C0 are already guest VAs in the examples). Returns false and logs "refused" if va is not a lifted function entry. Load time only. Hooks chain, later mod wraps earlier. |
| `original(cpu)` | runs the rest of the chain and returns to the caller. |
| `ffxii.ret(cpu)` | replaces the function: pops the return address. Exactly one of original/ret per call; if the hook errors or does neither, the original runs and the log warns. |
| `cpu.rax ... cpu.r15` | get/set registers (doubles; above 2^53 loses low bits). cpu is valid only while its hook runs. Each access costs a call (~25 ns). |
| `ffxii.arg(cpu, i)` | arg i: 0-3 from rcx, rdx, r8, r9; 4+ from stack at rsp+8+8i. |
| `ffxii.xmm_f32(cpu, i)`, `ffxii.set_xmm_f32(cpu, i, v)` | low float lane of xmm0-15. |
| `ffxii.call(cpu, va, a1..a8)` | call a guest function (through the dispatcher, so hooks on it run); returns rax; max 8 args; needs the hook's cpu. |
| `ffxii.read_u8/u16/u32/u64/i8/i16/i32/f32/f64(va)` | guest memory read, returns number. Range-checked (committed pages) in the native build, unchecked in the mod lab. |
| `ffxii.write_u8..u64/i8/i16/i32/f32/f64(va, v)` | guest write; range check requires writable. Ints go through ToU64 (NaN to 0, clamps). |
| `ffxii.log(...)`, `print(...)` | tab-joined line to the log, prefixed `[mod <id>]`. |
| `ffxii.save.get(key)` / `save.set(key, value)` | typed values (nil, bool, finite number, string, nested tables, depth limit 64) in this mod's namespace. set(nil) deletes. Each call reads and rewrites the whole document (ReadDocument/SaveSet, lines ~440-505). Errors if save handlers are unset. |
| `ffxii.save.on_new_game(fn)`, `on_load(fn(stored_version))`, `on_save(fn)` | registered at load time only; one per event per mod, later registration replaces. on_save runs before the sidecar is serialized. on_new_game clears this mod's old state first. Emitted from save_runtime.cpp (lines 164, 189, 271). |
| `ffxii.settings.get(name)` | signed int32 of a game setting (names from settings.cpp kDefinitions: Language, Resolution, ScreenMode, Quality, VSync, Anisotropic, Shadow, MSAA, PostAA, HDAO, FrameLimit, ...); nil before init. |
| `ffxii.settings.set(name, v)` | label, enum index or int32; process-lifetime only, does not rewrite the game INI. Logged. |
| `ffxii.mod_id`, `ffxii.game_version` | strings. |
Standard Luau libs are available (bit32, string, math, table), read-only.

### 1.4 Persistence
- Per-save, not per-mod-global: save.* lives in the `<slot>.mods` sidecar next to the save (save_state.cpp; 1 MiB cap per mod, 64 MiB total; `.mods.bak` and `.mods.tmp` kept, hash mismatch moves the sidecar to `.mods.orphan`).
- Nothing persists outside a save: no config file, no global state. Script globals die with the process. The fov example uses `FOV_FIELD = FOV_FIELD or 1.25` globals edited in the source.
- Native DLLs get the same store as one opaque blob (`save_read/save_write` in ffxii_mod.h).

## 2. Gap list

Effort: S under a day, M a few days, L a week or more. "Place" is where the change goes.

| Need | Today | Place | Effort |
|---|---|---|---|
| Per-mod settings persisted to a file | None. save.* is per-save slot; settings.* is the game's own list. Users edit constants in the script. | New `ffxii.config.get(key, default)/set` in OpenApi (luau_mods.cpp ~line 585, beside `settings`), backed by `<mod_dir>/config.ini` or `<mods root>/config/<id>.ini` read at NewMod (line ~793) and written atomically; handlers injected like SetSaveHandlers (luau_mods.h, native_mods.cpp ~293). Optional `[settings]` schema in mod.ini for a launcher UI. Keep it out of the save sidecar so it survives new games. | S (file only), M with schema/UI |
| Hotkeys | No input access at all. A hook on the game's input poll could emulate it but nobody provides key state. | Add `ffxii.input.down(vk)`, `pressed(vk)` (GetAsyncKeyState, or the game's own input struct) in OpenApi; edge-detection needs a per-frame tick (next row). Declare binding in mod.ini (`hotkey.name = F7`) and `ffxii.on_hotkey(name, fn)` registered at load. | M |
| Per-frame tick / generic events | Only hooks on lifted VAs. Mods copy the fov pattern: hook the per-frame camera update 0x3820C0. | New `ffxii.on_frame(fn)`: native_mods.cpp registers one internal hook on the game's main-loop function and dispatches to each mod's `frame_ref` (model after save_ref/EmitSaveEvent, luau_mods.cpp ~695). Requires finding a stable frame VA (analysis/maps/functions.tsv). | M |
| on-map-load event | Not exposed. save events fire only on load/new/save. | `ffxii.on_event("map_load", fn(map_id))`: hook the field/area load function via an internal hook in native_mods.cpp, call EmitEvent(name, args) in luau_mods.cpp next to EmitSaveEvent. Needs RE of the map-change VA and a map-id global (analysis). Also `battle_start`, `battle_end` the same way. Share one `EmitEvent` for all names. | M each after one RE pass, plus the shared plumbing S |
| on-battle-start / end | Not exposed; example luau-cached-attack and luau-gambit-* hook battle internals by raw VA. | As above: find battle init and teardown VAs, emit "battle_start"/"battle_end" with enemy-group id. | M |
| Item/ability/enemy table edits | Works through data patches: `patch/<archive path>.txt` lines like `p 13 r 1 0x1A u8 *= 2` (text_merge.cpp, quickstart "Patches and merging"), merged across mods with conflict reporting. Runtime edits possible only by raw `ffxii.write_*` to table addresses. | For script ergonomics add `ffxii.tables.item(id).field = v` backed by a generated struct-offset file (analysis/formats/*.md has no item-table layout page yet). Place: new `tables.cpp` + OpenApi entry. A static `.tsv` of table base VAs and record sizes would be enough. | M (layout RE is the cost) |
| Text replacement | Works for archive text via `patch/` string lines (`p 61 w 4 1 = ...`) and whole files in `files/`, merged per string (text_mods.h). No runtime string API, no ffxii.text. | Optional `ffxii.text.set(section, index, str)` is not needed for static edits; for dynamic text hook the string fetch function. Document the existing patch syntax in the first-mod guide instead. | S (docs), L (runtime API) |
| Texture override hooks | Whole-file replacement only (`files/<path>`, served by Find/Read/Release hooks in mods.cpp lines 1-40). No per-texture event, no DDS/PNG format conversion, no live swap. | Add a loose-texture path in mods.cpp Find: accept png/dds at the archive texture path and convert at serve time (needs the texture container spec in analysis/formats, currently none). Scripted hook `ffxii.on_texture_load(name, fn)` would sit on the D3D resource loader. | L |
| UI overlay drawing | Nothing. A script cannot draw. Native DLLs can hook D3D but get no helper. | New `ffxii.ui.text(x, y, str, color)` queue drained by the renderer's present path (find in the graphics backend, not in mods lane). Immediate mode, flushed each frame; needs on_frame. A debug overlay via the existing fps_menu.h (mods.cpp includes it) is the cheaper first step: `ffxii.ui.menu_item(label, getter, setter)`. | L (draw), M (menu item) |
| Save-safe state | Exists: save.get/set, versioned, orphan handling, new_game/load/on_save. Gaps: no whole-table bulk write (every call rewrites the document), 1 MiB cap, values only (no int64 precision), no schema migration helper besides stored_version. | In SaveSet (lines 483-505) cache the decoded document per mod and flush in `on_save`; dirty flag. Add `save.get_all()`. | S |
| Misc gaps seen | (a) 512 shared hook slots; (b) no `ffxii.alloc`/guest scratch memory; (c) no signature scan, so VA-based mods break on a game update (game_version is only a string); (d) hook errors are logged only, no mod disabling; (e) `scripts` have no `require`/multi-file module system. | (a) kSlots line 40; (b) new OpenApi call using the guest heap; (c) `ffxii.find(pattern)` in OpenApi using a scan over the image; (e) preload other script files into a table in RunChunk (line ~733). | S to M each |

Recommended order: config file (S), per-frame tick plus hotkeys (M), save document cache (S), map/battle events (M), then tables, then UI.

## 3. Write your first mod: examples/luau-fov

1. Folder. Create `mods/luau-fov/` (under the game's `mods` folder, or $FFXII_MODS_DIR) with two files. The ready-made copy is A:/AI/ffxii-win/lanes/coverage/examples/luau-fov.
2. `mod.ini`:
```
id = luau-fov
name = Field of view scale
version = 1
priority = 0
scripts = fov.luau
```
`id` must be unique. `scripts` is the Luau file(s) in the folder, run once at startup before the game starts.
3. Settings as globals at the top of `fov.luau`:
```lua
FOV_FIELD = FOV_FIELD or 1.25   -- gameplay camera multiplier
FOV_SCENE = FOV_SCENE or 1.0    -- cutscene/dialog multiplier
```
Edit these numbers to change behavior (there is no config file yet, see the gap list).
4. Find the right function and memory. The author found 0x3820C0 (per-frame camera update, a lifted function entry) and two data addresses: the camera fov float 0x2AED568 and a never-written delta float 0x2AEDF9C that the game adds to fov before building projection. Addresses come from analysis/maps/functions.tsv; `ffxii.hook` returns false and logs "refused" if the VA is not a lifted entry.
5. Hook it:
```lua
ffxii.hook(0x3820C0, function(cpu, original)
  ... decide a delta ...
  ffxii.write_f32(FOV_DELTA, delta)   -- before the game reads it
  original(cpu)                       -- run the real camera update
  -- optional: read results after
end)
```
Rules: call `original(cpu)` exactly once (or set `cpu.rax` and `ffxii.ret(cpu)` to replace the function). Work before `original` changes what the function sees; work after changes what the caller sees.
6. Read game state with `ffxii.read_u32(addr)` (the example ORs 16 flag words and tests bit 0x10000 for "cutscene active"). Use `bit32.band/bor`. Writes use `ffxii.write_f32`.
7. Log once: `ffxii.log(string.format(...))`. It appears in the game log as `[mod luau-fov] ...`; check it to confirm the script loaded (a syntax error shows as `[luau] luau-fov: ... failed: <message>` in stderr).
8. Run the game; verify by the log line and by looking. Remove the folder or set `enabled = false` to uninstall. To keep state between sessions use `ffxii.save.set/get` (per save slot) with `ffxii.save.on_load`.
Tips: read a register into a local once; keep per-frame hooks cheap; numbers are doubles; guest addresses are exact below 2^53.
