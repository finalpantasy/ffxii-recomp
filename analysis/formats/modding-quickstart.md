# Modding quick start (recomp build)

The recompiled game reads loose files before the archive, so a mod is a folder of files. You don't repack `FFXII_TZA.vbf`.

1. Find the path. List the archive with `python tools/vbf.py list <FFXII_TZA.vbf> --grep <text>`, or boot with `FFXII_MODS_LOG=1` to log every path the game opens and then run `python tools/vbf.py opened <FFXII_TZA.vbf> <log> [--grep <text>]`. That prints each opened path once, in first-open order, with its archive size and open count. A "missing" path is one the game tries but the archive lacks, which a NEW loose file can supply.
2. Extract the original: `python tools/vbf.py extract <FFXII_TZA.vbf> "<path>" <mods dir>`. The extract keeps the archive's folder layout, so the file lands where the override looks for it.
3. Edit the file in place.
4. Check the folder: `python tools/vbf.py mods <FFXII_TZA.vbf> <mods dir>`. Each file is labeled OVERRIDE (replaces an archive entry), NEW (a path the archive lacks), SAME (byte-identical to the archive, so delete it) or CASE (has uppercase letters; the game asks for the lowercase path, so on Linux the file never loads). It exits 1 if any file is CASE.
5. Run the recomp. The mods folder is `<game dir>/mods`, or set `FFXII_MODS_DIR=<mods dir>`. Each file it loads is logged as `[mods] <path> (<bytes> bytes)`.

Notes:

- Paths are lowercase with `/`, as the game normalizes them.
- A loose file can add a path the archive lacks. The game tries language folders in order (`us/` before `in/` for title images), so a file in an earlier folder wins.
- The override covers files opened through the game's VFS open (`0x59EE90`). Anything read another way is untested.
- Implementation and layouts: `vbf-runtime-read-path.md`. Archive format: `vbf.md`.

## Editing dialog

1. Extract the script: `python tools/vbf.py extract <FFXII_TZA.vbf> "*ps2data/plan_master/us/event/<area>/<script>/<script>.ebp" <work dir>`. To find a line, boot with `FFXII_MODS_LOG=1`; the scene's script is among the paths it opens.
2. `python -I tools/ff12text.py dump <script>.ebp -o lines.json`, edit the `text` fields, and keep `{..}` groups as they are.
3. `python -I tools/ff12text.py build <script>.ebp lines.json -o <mod>/files/ps2data/plan_master/us/event/<area>/<script>/<script>.ebp`.

The character set and file layout are in `text.md`.

Menu, help and battle text works the same way with the files in `ps2data/image/ff12/test_battle/us/binaryfile/`. Battle messages and names (commands, items, abilities) come from `battle_pack.bin`: the game never opens the separate `battle_message.bin` or `word.bin`, so edit the pack.

## mod.ini, ranking and compatibility patches

A mod is a folder with a `mod.ini` under the mods folder:

```
id = better-swords          # unique; the folder name if left out
name = Better Swords
version = 1.2
priority = 0                # higher ranks above
requires = base-fixes>=1.0  # off when a required mod is missing, off or older
conflicts = other-swords    # the lower-ranked side of the pair is turned off
load_after = base-fixes     # rank this mod above base-fixes
load_before = hard-mode     # rank this mod below hard-mode
patches = a-mod, b-mod      # compatibility patch for these mods
enabled = 1
```

**Ranking** decides every overlap: higher `priority` first, then the smaller id. `load_after` and `load_before` then override that order, including the priority numbers: the mod that declares the line moves next to the one it names, and the report notes the change (`order b above a (b load_after a), over priority 0 < 10`). A name that is not installed or is off is ignored. Lines that form a cycle are an error (`load order cycle: ...`): the lines between the mods of that cycle are ignored and `--mods-list` exits 1.

**Compatibility patches.** A mod with `patches = a-mod, b-mod` is on only while every named mod is on, and it ranks above all of them, so it settles their overlaps. Being inactive for that reason is not an error (`patch inactive: b-mod is not installed`). In a data file it can also restore a value: its `=` to the original value counts as a change, and its `=` discards the relative operations and `=?` lines of the mods it patches on that field. A whole copy it ships that adds or removes strings covers those mods' changes to the file (`covered by compatibility patch`).

**Settings.** A mod can declare options that players change in the launcher's Mods tab and in the in-game Mods menu (F5, or pad Back + Y):

```
setting = length | Gambit list length | choice 12, 24, 36 | 24 | Shown as help text.
setting = fast   | Faster walking     | toggle | on
setting = pages  | Extra pages        | slider 1 6 | 2
```

Each line is `key | label | kind | default | help`; the kind is `toggle`, `choice a, b, c` or `slider min max` (whole numbers). Values are saved in `settings.ini` in the mod's folder. Turning a mod on or off in the Mods menu takes effect for data and text files at once; Luau and WebAssembly scripts reload live too (see "Live reload" below); native modules change at the next start.

## Patches and merging

A whole edited copy of a file blocks every other mod that edits the same file. A patch changes only the strings and data fields it names: `<mod>/patch/<archive path>.txt`, one line per change.

```
# <mod>/patch/ps2data/image/ff12/test_battle/us/binaryfile/battle_pack.bin.txt
p 61 w 4 1 = {00}{00}Magicks (patch)
p 61 w 4 3 = {00}{00}Items (patch)
p 13 r 1 0x1A u8 *= 2
p 13 r 1 0x12 u16 = 500
```

- String keys: `s <i>` is string i of an event script or st2e table, `w <t> <e>` is entry e of word sub-table t, and in a pack (`battle_pack.bin`) `p <k>` comes first and names the section. `ff12text.py dump` lists the strings in the same order: the key index is the position in the JSON list.
- Text uses the `ff12text.py` form: `{XX}` for a raw byte, `\n` for a line break and `\` for a backslash. Word entries start with `{00}{00}`, as in the dump.
- Data keys: `r <i>` is record i of an st2e data table (`p <k> r <i>` in a pack). A data line is `<record> <byte offset> <type> <op> <value>`. Types are `u8 u16 u32 i8 i16 i32 f32`, little-endian. Offsets and integers may be hex (`0x1A`) or negative.
- Operations: `=` sets the field. `=?` sets it only if no other mod changed it. `+=`, `-=` and `*=` add, subtract and multiply; integer results round and stop at the type's limits. `|=` and `&~=` set and clear bits.
- `add` and `remove` lines change the record list of a data table (a table without strings); see "Adding and removing records". `remove <string key>` (`remove s 40`, `remove p 61 w 4 3`) drops a string or word entry; in an st2e table its paired record goes too. A removal and another mod's edit of the same string go by rank and the report says "needs-patch".
- Word entries: trailing `{00}`s in your text set the entry's zero padding (`{00}{00}Sword{00}{00}{00}{00}`); without them the entry keeps its old padding.
- Event script code: `e <section> <offset> = <hex bytes>` changes bytes of EBP2 section 0-27 other than the text (section 2) without changing its size, merged byte by byte like records. `e <section> file <name>.bin` replaces the whole section with a file beside the patch, any size; it wins over other mods' `e` lines for that section ("needs-patch"), and your own `e` lines apply on top of it.
- Lines starting with `#` are comments. One space after `=` is dropped from text; any further spaces are kept.

Example: section 13 of `battle_pack.bin` holds 557 equipment records of 52 bytes. Record 1 is the Broadsword (word table 1, entry 1); u16 0x12 looks like the price and u8 0x1A is attack (confirmed in game). Menus show an attack change at once, but battles use a copy of the stats kept in the save: a new game picks the change up, and on an old save the prologue battle still used the old value. The copy is byte +0x36 of each character record in the save (`save.md`); add `examples/luau-recompute-stats`, which recomputes it from the merged table when a save loads.

When the index is built, the recomp reads each patched or contested file from the archive and merges every mod's version against it. A version is a mod's whole copy (if it ships one) with its strings and `=` sets applied.

- Strings merge whole: a string that one mod changed is kept. If two mods change it to the same bytes the report says "identical"; if they differ, the higher-ranked mod wins and the report says "priority".
- Records merge byte by byte, so two mods that change different fields of one record both apply. Where they change the same bytes differently, the higher-ranked mod wins ("priority").
- `=?` lines then apply where the field still holds the original value; otherwise the report says the line was not applied.
- Relative operations (`+=`, `-=`, `*=`, `|=`, `&~=`) from every mod apply last, on top of the merged value, lowest-ranked mod first. Where several mods change one field this way, the report lists them in order ("operation"). Two mods that each multiply attack by 2 give 4 times the attack.
- A whole copy that adds or removes strings cannot be merged: the best-ranked such copy is used as it is, and every other mod's change to that file is listed as "needs-patch".

### Adding and removing records

```
add p 13 r mymod.sword = r 1          # a new record, copied from original record 1
add p 27 r mymod.extra = 00 1a ff 03  # or every byte of the record, in hex
p 13 r mymod.sword 0x1A u8 = 60       # field lines address it by name
remove p 13 r 556                     # drop original record 556
```

- Records merge by key, not by position. An original record's key is its original number; an added record's key is the name after `r` (letters, digits, `_ . - :`, not starting with a digit). Prefix names with your mod id, because two mods that use one name mean the same record.
- Additions and removals from every mod apply together. Two mods adding one name from the same starting bytes share the record; from different bytes, the higher-ranked mod's record is used ("priority"). Field lines from any mod apply to it.
- A record that one mod removes and another changes goes by rank, in either direction ("priority").
- By default, added records follow the kept original ones, lowest-ranked mod first. With `--stable-ids` (`FFXII_STABLE_IDS=1`), each named addition keeps a permanent number in `resource-ids.ini`, even when another mod is disabled; gaps retain the disabled record's template. The report gives each final number.
- A whole copy with a different number of records is lined up with the original by content, so its added and removed records merge like patch lines. A copy that removes one record and adds another (same count) is still compared by position.
- **The game refers to many records by number** (equipment id is 0x1000 plus the record number in section 13). Removing a record that others follow moves them down, and the report says so. Use `remove` only on the last records of a table, or on a table you know is walked as a list. An added equipment record has been given, equipped and used by the game's stat recalculation in a live run; other record types still need their own capacity tests. See `mod-save-namespaces.md`.

The report labels each overlap:

| Label | Meaning |
|---|---|
| merged | both changes applied |
| identical | the same change twice, counted once |
| operation | relative operations from several mods, applied in rank order |
| priority | the higher-ranked mod's change won |
| needs-patch | the change could not be merged; write a compatibility patch |

The report (`mods-report.txt`, `--mods-list`) has a `merge <path>` block for each merged file. A line naming a record that does not exist or a field past the record's end is skipped and reported. `--mods-list` exits 1 on a patch line it could not apply.

## Section files (External File Loader layout)

Mods made for the retail External File Loader replace one section of a container with
`<archive path>.dir/section_NNN.bin` (`section_4.bin` also works). They work unchanged under a
mod's `files/` folder or in the loose root, for example
`files/ps2data/plan_master/in/plan_map/gol_a/area/gol_a.ard.dir/section_004.bin`.

- Supported containers: `.ard` (`FF12AR03`, slots 0x08-0x30, sections padded to 0x10), offset-table packs
  (u32 0 is the table size, padded to 0x40) and EBP2 scripts. A section starts at its slot and runs to the
  next larger slot or the file end. Slots of 0 or 0xFFFFFFFF are empty and cannot be replaced.
- A replaced section is written at the old start and zero-padded to the alignment. Every later slot
  moves by the size change. Nothing is appended.
- Each section is ranked on its own: the highest-ranked mod wins, and two mods on one section show as a
  conflict (`<path>.dir/section_NNN`). Sections apply on top of the highest-ranked whole copy, then text
  and data patches apply. The report's `sections` lines say which mod supplied each section and what it
  was applied to.
- An unknown container, an empty or missing section, a nested `.dir` or a lower-ranked whole copy that
  cannot be merged is reported in `mods-report.txt`. In the first two cases the file is served unchanged.

## Play profiles and mod kinds

mod.ini `kind = cosmetic | qol | gameplay | content` labels a mod. Unlabeled mods with scripts, native or WASM modules, `patch/` or `files/` count as gameplay; mods with only `textures/` count as cosmetic. `profiles = classic, ...` limits a mod to those play profiles. The profile comes from the Mods menu (first row), `--profile NAME` or `Profile` in `ffxii_recomp.ini`: `vanilla` runs cosmetic mods only, `classic` runs cosmetic mods plus mods that list `classic`, and `modded` (default) or a custom name runs every mod whose `profiles` is empty or names it. Each profile keeps its own list of mods turned off (`ModsDisabled` for modded, `ModsDisabled.<profile>` otherwise). `--mods-list` prints the profile and each mod's kind; excluded mods show "not in the <profile> profile".

## Textures

A mod can replace any texture the game uploads, without touching the archive. Put DDS files in `<mod>/textures/`, named `<hash>.dds` or `<hash>_<any name>.dds`. A replacement may be any size (higher resolution is the point), BC1-BC7 or uncompressed RGBA, with its own mips. The hash is XXH64 of the texture's first mip and its format and size; run the game once with `FFXII_TEX_DUMP=<dir>` to write every texture it uploads as `<hash>.dds` plus an `index.tsv`, then edit the ones you want. Enabled mods' `textures/` folders are searched highest rank first, and toggling a mod in the Mods menu updates the set. `FFXII_TEX_LOG=1` logs each replacement. Character textures map to their archive files (`artdata/chr/.../tex/*.dds.phyre`) because the archive's mip-0 pixels are the hashed bytes.

## WebAssembly modules

`wasm = a.wasm, lib/b.wasm` in `mod.ini` loads sandboxed WebAssembly modules (paths inside the mod folder; a `.wat` text file also works). The index checks that each file exists and lists it in `mods-report.txt` and `--mods-list`, which exits 1 when one is missing. The game runs the modules in Wasmtime 51, compiled to native code at load, and logs `[wasm] <id>: N modules (Wasmtime 51.0.0)`. A build configured without `FFXII_WASMTIME_DIR` logs `not loaded` instead and runs without them.

Write a module in C with `include/ffxii_wasm.h` and build it with clang's wasm32 target (no libc needed):

```
clang --target=wasm32 -O2 -nostdlib -Wl,--no-entry -Wl,--export-dynamic -I include mymod.c -o mymod.wasm
```

`examples/wasm-sample` is a complete mod (`sh build.sh` builds it). The module imports its functions from `ffxii` and nothing else, so it cannot open files, sockets or processes. After loading, the recomp calls the module's `ffxii_init` export (0 means success). A hook is an exported function `(i64, i64, i64, i64) -> ()` that receives rcx, rdx, r8 and r9; `ffxii_hook(va, "name", len)` installs it, and inside it `ffxii_original()` runs the rest of the chain or `ffxii_ret()` returns without it. Registers, stack arguments, xmm floats and `ffxii_call` work as in Luau.

The module keeps its own linear memory. It sees the game only through calls: game memory is reached with `ffxii_read_u8` ... `ffxii_read_f64`, the matching writes and `ffxii_read_bytes`/`ffxii_write_bytes`. Each call checks that the game has the pages mapped (writes also need writable pages). A bad address traps the hook, the log names the address and the function, and the game's function runs as if the hook were absent. Out-of-bounds access to the module's own memory traps the same way. Later calls run the hook again.

One hook call may run for 1,000 ms in mod code before it traps (`--wasm-time-limit MS`, `FFXII_WASM_TIME_LIMIT_MS`; 0 turns the limit off). Time spent in game code that the hook calls through `ffxii_original` or `ffxii_call` does not count, so an entry-point hook that runs the whole game is fine. Instantiation and `ffxii_init` get ten times the limit. The limit uses Wasmtime's epoch interruption: a timer thread advances the epoch every 10 ms, and compiled code checks it in loops and at function entry. In `win-wasm6.log` a module that loops forever in its window-procedure hook was stopped after a second, the log said `interrupt ... (ran longer than 1000 ms)`, and the game and the other modules carried on. The game's memory is not mapped into the module directly, because a stray pointer into an unmapped game page would then crash the game instead of trapping.

Verified in game (`win-wasm4.log`, Windows GPU build). The sample hooked the entry point and the window procedure, read the exe's `MZ` header and counted 2,000 window messages. Its deliberate bad read at message 500 trapped only that call. A second module's out-of-bounds read trapped too, and the title screen came up with both modules loaded.

## Luau scripts

A mod runs Luau scripts listed in its `mod.ini`:

```
id = wndcount
name = Window procedure counter
version = 1
language = Luau
scripts = count.luau
```

Paths are inside the mod folder, like `native`. Scripts load before the game's entry point, in the same order as native modules, and run as native x64 code when the CPU supports it. `--luau-interp` (`FFXII_LUAU_INTERP=1`) runs them in the interpreter instead. `--no-native-mods` skips DLLs only; scripts still load. Each script runs in the Luau sandbox: no file, network or process access, but full access to the game.

```lua
ffxii.hook(0x798FF0, function(cpu, original)
  ffxii.log(string.format("message %d", cpu.rdx))
  original(cpu)          -- run the game's function (and any hook below this one)
end)
```

The hook gets `cpu`, `original` and the first four integer arguments (the values of rcx, rdx, r8 and r9 at entry), so `function(cpu, original, a, b)` can read its arguments without touching `cpu`. Read or set registers as `cpu.rax`, `cpu.rcx`, ... `cpu.r15`; each such access is a call into the recomp (about 25 ns on a loaded machine), so read a register into a local once instead of in a loop. Call `original(cpu)` to run the next hook or the game's function, or set `cpu.rax` and call `ffxii.ret(cpu)` to return without it. A hook that does neither runs the original and logs one warning.

| Function | Does |
|---|---|
| `ffxii.hook(va, fn)` | hook a lifted function; returns true |
| `ffxii.ret(cpu)` | return from the hooked function (pops the return address) |
| `ffxii.arg(cpu, i)` | argument i (0-3 from rcx, rdx, r8, r9; 4 and up from the stack) |
| `ffxii.xmm_f32(cpu, i)`, `ffxii.set_xmm_f32(cpu, i, v)` | low float of xmm0-15 |
| `ffxii.call(cpu, va, ...)` | call a game function with up to 8 integer arguments; returns rax |
| `ffxii.read_u8` ... `read_u64`, `read_i8` ... `read_i32`, `read_f32`, `read_f64` | read guest memory at an address |
| `ffxii.write_u8` ... `write_f64` | write guest memory |
| `ffxii.log(text)`, `print(...)` | write to the game log as `[mod <id>]` |
| `ffxii.settings.get(name)`, `ffxii.settings.set(name, value)` | read/write a named game setting; enum labels or indices are accepted |
| `ffxii.hooks.list([va])`, `ffxii.hooks.covers_direct(va)` | installed hooks (engine and mods) with owner, runtime, how they reach the function and install order (`analysis/hook-points.md`, "Installed hooks at runtime") |
| `ffxii.save.get(key)`, `ffxii.save.set(key, value)` | read/write typed values in this mod's save namespace |
| `ffxii.save.on_new_game(fn)`, `on_load(fn)`, `on_save(fn)` | register save-lifecycle callbacks while the script loads |

```lua
ffxii.save.on_load(function(stored_version)
  if stored_version < 2 then
    ffxii.save.set('times_loaded', 0) -- migrate this mod's old state
  end
  ffxii.save.set('times_loaded', ffxii.save.get('times_loaded') + 1)
end)

ffxii.save.on_save(function()
  ffxii.save.set('last_party', {leader = 'Vaan', difficulty = 2})
end)
```

`ffxii.settings.get('Anisotropic')` returns its current signed 32-bit value (4 for 16x), or nil before settings initialization. `ffxii.settings.set('Anisotropic', '16')` and `ffxii.settings.set('Shadow', 'High')` use the same names and values as `--settings-list` and `--set`. Numeric enum indices and signed integer fields are also accepted. Invalid names, unknown values and non-integer numbers raise errors. Script changes last for the process and are retained across settings reloads; they do not rewrite the game's INI file.

Values may be nil, booleans, finite numbers, strings or nested tables. `on_load` receives this mod's stored `save_version`; `on_save` runs before the sidecar is serialized, so its writes are included. `on_new_game` clears the session's old mod state before its callback.


`ffxii.mod.setting('length')` returns the player's value for one of the mod's own `setting =` lines: a boolean for a toggle, a number for a slider, the choice text otherwise (a choice that looks like a number, such as `24`, comes back as that string; use `tonumber`). `ffxii.mod.on_change(function(key) ... end)`, registered when the script loads, runs when the player changes a value; it runs on the present thread with no `cpu`, so keep it short and leave guest calls to the next hook that has one. `ffxii.mod.set_setting(key, value)` stores a value without calling `on_change` (to undo a choice the mod refuses). `ffxii.mod.on_unload(function() ... end)`, also registered when the script loads, runs once when the mod is turned off or reloaded during play: undo there whatever the mod wrote into live game memory. `ffxii.ui.notice(text)` shows a short message at the top of the screen. `examples/luau-gambits-plus` uses all four.

Numbers are Luau doubles, so register and memory values above 2^53 lose their low bits. Game addresses (below 2^32) are exact.

## Mod Lab

`ffxii_modlab` (or `ffxii_recomp --mod-lab`) serves a local page at `http://127.0.0.1:8723/` and opens it. The page runs the same test mod written in C, C++ and Luau (`examples/modlab`, built into `bin/modlab`) against three stand-in game functions through the real mod API: a filter that calls the original, a replacement that reads a table, and a replacement with a 32-step loop. Each language's hooks load into a fresh hook chain, every call's result is checked against the expected value, and the page shows nanoseconds per call (median of the repeats), the cost over the game function alone, load time and the machine's CPU load during the run. Luau runs twice, as native code and in the interpreter. The game does not run; the numbers measure the hook boundary and the script itself.

Flags: `--mod-lab-dir PATH` (mods to test, default `<exe dir>/modlab`), `--mod-lab-port N`, `--no-browser`. `--mod-lab-run` runs once and prints JSON (`--mod-lab-iters N`, `--mod-lab-reps N`, `--mod-lab-only lab-c,lab-luau:native`). Any mod folder with `native` or `scripts` lines that hooks 0x1000, 0x2000 and 0x3000 (`examples/modlab/lab_targets.h`) can be added to the lab folder.

Entering a Luau hook costs about 60 ns on a loaded machine, almost all of it Luau's protected call and C-call machinery, so native code and the interpreter cost the same for short hooks. A hook that reads its argument ten times went from about 330 ns (through `cpu.rcx`) to 106 ns (through the argument). Caching registers in a Lua table was tried and was slower: emptying and walking the table on every call cost more than the C calls it saved.

WebAssembly (`examples/modlab/lab-wasm`, C built to wasm32 by CMake when Wasmtime is configured) runs the same tests through Wasmtime's unchecked call path. With checked calls each hook cost about 440 ns; unchecked calls and host functions brought it to 115-123 ns for the filter and table read and 358 ns for the 32-read loop, against 731 ns (Luau native) and 1,105 ns (Luau interpreter) in the same run (99% machine load, `modlab-wasm2.json`). All results matched. With the time limit on, the same tests took 131-137 ns and 415 ns (`modlab-wasm3.json`, 100% load).

First results (Ryzen 9 9950X3D2, machine at 100% CPU from other work, 1,000,000 calls, median of 5): game function alone about 2 ns; C and C++ add 3-4 ns for the filter and table read and about 56-59 ns for the loop; Luau adds about 105-136 ns for the filter and table read (native code and interpreter about the same, so the boundary dominates) and 796 ns (native) or 1,190 ns (interpreter) for the loop. All 15 language-test pairs returned correct results.

## HUD, input, camera and backups (Luau)

| Function | Does |
|---|---|
| `ffxii.hud.layer(name, items)` | replace this mod's named layer of on-screen items; `{}` or nil clears it |
| `ffxii.hud.add(item)` | a short-lived item (`ttl` seconds, default 1) |
| `ffxii.input.pad()` | returns XInput buttons, lx, ly, rx, ry, left trigger, right trigger |
| `ffxii.input.key(vk)` | is a Windows virtual key down |
| `ffxii.input.capture(on)` | keep the pad and keys away from the game. One mod holds them at a time: returns false, and changes nothing, while another mod's screen has them |
| `ffxii.input.busy()` | another mod's screen (or the F5 Mods menu) has the pad and keys, or let go of them within the last 0.3 s. Check it before opening a screen |
| `ffxii.camera(command)` | the free orbit camera: `on`, `off`, `set yaw= pitch= dist= height=`, `target player`, `hud on`, `hud off`; call from a hook. Returns ok, reply |
| `ffxii.backups(keep)` | keep this many dated copies of each save slot in `autosave-backups` (0 turns it off) |

An item is a table. `text` draws text; `w` and `h` without text draw a filled rectangle. `x`, `y`, `w`, `h` are fractions of the game picture. `wx`, `wy`, `wz` place it at a point in the world instead. `dx`, `dy` and `rise` (upward, per second) are pixels at 720p. `color` is `0xRRGGBBAA`. Also `size` (1 is normal), `align` (`center`, `left`, `right`), `box` (dark background) and `ttl`.

```lua
ffxii.hud.add({ text = "128", color = 0xFFD23CFF, wx = x, wy = y, wz = z, rise = 40, ttl = 1.2 })
```

`examples/luau-damage-numbers`, `luau-steal-odds`, `luau-bestiary`, `luau-photo-mode` and `luau-autosave-backups` use these.

## Retranslation and text packs

`ffxii-dev textpack init <mod dir>` writes a patch file for every English text file, one commented line per string. Uncomment a line and replace its text. `ffxii-dev textpack check <mod dir>` reports bad keys, bad characters and lines left unchanged. The scaffold holds the game's text, so publish only the lines you wrote. `--filter '*battle_pack.bin'` limits it to some files.

## Live reload of Luau and WebAssembly mods

Scripts load, unload and reload while the game runs; DLL (`native`) mods stay restart-only, and the Mods menu says so.

- Turning a mod off (menu, profile switch, `enabled = false`, `FFXII_MODS_DISABLE`) unloads its scripts: its hooks stop running, its HUD layers (`<modid>/...`) are cleared and its Luau state or Wasm instance is freed. Turning it on runs `init` again.
- `--mods-watch` (`FFXII_MODS_WATCH=1`): after the file index rebuilds, a mod whose script or `.wasm`/`.wat` file changed (size or time) reloads by itself; the log prints `[mods] scripts:` with `loaded`, `unloaded` or `reloaded` per mod.
- Dev port: `ffxii-dev mod list`, `mod reload <id>`, `mod sync`. `ffxii-dev hooks live 798FF0` lists the installed hooks; a mod that is off no longer appears.
- The hook chain cannot shrink, so an unloaded mod's hook slot is retired: the call passes straight to the next hook or the original, and the hook registry hides it. Loading the same mod again reuses its slot (same mod id and address), so repeated reloads do not grow the chain.
- `ffxii.save` state is kept in the process per mod id and survives a reload (a counter went 2, 3, 4 across a disable/enable and an edit). It is written to the `.mods` sidecar at the next save as before.
- Caveat: a hook added after start on a function the lifter marked XMM-clean turns the XMM-clean fast path off for the whole run (`[lifted] hook on XMM-clean ...` in the log), as for any late hook.
- Caveat: a script that kept something outside its own state (a native allocation made through a game call, a patched byte) must undo it itself; unload removes hooks and state only.
- Observed once: a mod's first `ffxii.save.get` after a manual `mod reload` in the same run as startup returned the startup value only from the second reload on (loads=1, then 2, 3, 4). Treat the value written during the startup load as not guaranteed to survive until you have seen the log line.
