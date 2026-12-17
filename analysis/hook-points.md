# Hook points for native modules

Native modules (`include/ffxii_mod.h`) hook a function through the
dispatcher (SwARc `ReplaceDispatch`), so a hook catches only calls that
reach the function through a pointer. This note records which functions
those are and how to find more. Addresses are absolute (image base
0x120000).

## Measuring: the dispatch census

`FFXII_DISPATCH_STATS=1` counts every indirect call into the EXE by target.
Every 30 s it logs the 40 busiest targets in calls per second
(`[dispatch]` lines), and it writes `dispatch-targets.tsv` (target, total
calls) to the run folder. A target in that file is hookable.

`maps/dispatch-targets-load2.tsv` is the census of one run (2026-11-22,
`win-dstat1.log`): boot, then `load2.txt` loads the newest Steam save
(Ogir-Yensa Sandsea refinery cutscene) and walks in the field. It has
2,942 targets. 2,678 are Ghidra function entries; the rest are
lifter-discovered entries, among them the cases of unresolved switch tables
(the runs at 0x616EA8-0x616EF4 have 4- and 8-byte spacing). A different
scene calls other targets, so the list is a sample, not a bound.

The busiest targets were 0x148B70 (5.4 million calls), 0x5A0120 and
0x5A0240 (3.6 million each). Calls per second in the field are in the log.

## The task system

0x244F50 creates a task: `task* Create(int size, handler fn, void* arg)`.
- size 0 means 0xC0; a size above 0x120 skips the free-slot search.
- The pool pointer is at 0x208EA58: 0x70 slots of 0x120 bytes. A slot is in
  use when bit 0x4000 of its dword at +0x40 is set or its byte at +0xA2 is
  nonzero.
- 0x2497B0 allocates the task, and 0x2465F0 initialises it: the handler
  goes at task+0, replaced by a default handler when fn is null.
- 0x247AE0 sets up the pool at startup.

Creation sites pass the handler in rdx. `tools/find_fnptr_args.py
generated/full analysis/maps/functions.tsv --callee 244F50` lists them; with
0x245000, a variant, there are 292 call sites and 202 distinct handlers. 47
of the 202 appear in the census above, so task handlers run through the
dispatcher. A native module can therefore hook every task's per-frame
logic.

Handlers take messages: `handler(task* rcx, msg* rdx)`. A hook on 15
handlers logged the return address of their 1st, 10th, 100th, ... calls
(`examples/native-sample` reads [rsp]; `win-task2.log`) and found these
call sites:
- 0x24674A, in the init 0x2465F0: the first call, at creation, with a
  message built on the stack.
- 0x2480FB, in the task-list runner 0x248030, `call [rbx]` with
  rdx = 0x915108: the per-tick update. The runner is described in
  `frame-timing.md`: it walks one task tree once per frame, using the
  parity bit 17 of +0x40, and the drivers 0x250540 and 0x2507C0 run it on
  the lists at 0x208EA20-0x208EA50. Bit 18 of +0x40 skips the handler, and
  bit 10 takes the 0x2482E0 path instead.
- 0x24635C and 0x2462D2, in 0x245E60 (called from 0x2450D2, 0x245132 and
  0x24637A), and 0x246C53, in 0x246C20 (called from 0x2449A9): other
  messages, not yet decoded.

So a hook on a handler sees its creation, every tick and the other
messages, and it can tell them apart by rdx.

### Message ids

A message is a record whose first dword is its id: the constants at
0x915108 (id 2), 0x915120 (25), 0x9151C0 (3), 0x9151D8 (4) and 0x9151F0
(5) are 24 bytes each, and others are built on the stack. The sample
module logs the first call of each id per hooked handler. 16 task handlers
hooked through a save-load run (`win-task3.log`) received these ids. A
sender is the function containing the call; meanings are given only where
the code shows them.

| id | sender (call site) | what the code shows |
|---|---|---|
| 1 | 0x2465F0 (0x24674A) | creation: the init, from create 0x244F50/0x245000 |
| 2 | 0x248030 (0x2480FB) | per-tick update from the list runner |
| 3 | 0x245E60 (0x2462D2) | draw walk: sent after the task's matrices are copied |
| 4 | 0x245E60 (0x24635C) | draw walk: draw, before the children (recursion at 0x24637A) |
| 5 | 0x245E60 (0x2463BE) | draw walk: after the children, when bit 12 of +0x40 is set and bit 24 matches 0x208F564 |
| 6, 7 | 0x2473F0 (0x247450), 0x247490 (0x2474D2) | |
| 8, 9 | 0x244830 (0x2448AF, 0x244880) | |
| 10, 11 | 0x250540 (0x25066B) | the per-frame driver |
| 12 | 0x247510 (0x247549) | |
| 14 | 0x246AD0 (0x246C0B), and a non-task path (0x3CB861) | |
| 15 | 0x244DD0 (0x244EF7) | |
| 16 | 0x2494F0 (0x249564), 0x2495C0 (0x249634), and a non-task path (0x3C216B) | |
| 18 | 0x245020 (0x24505C), 0x2473B0 (0x2473CB) | 0x245020 then calls 0x2482E0 |
| 19, 20, 25 | 0x246C20 (0x24703B, 0x24706D, 0x246C53) | called from 0x2449A9 |
| 24 | 0x2482E0 (0x2483B4) | the runner's bit-10 path; the runner saves the next sibling before calling it, so the task is probably removed (destroy) |

Ids 13, 17, 21-23 and 26+ did not appear in this run. The message
table at 0x9150F0-0x915200 also holds ids 0x0B, 0x11, 0x15, 0x16 and
0x17 with nonzero second fields.

### Replacing a message (2026-11-22)

`count.txt` lines of the form `VA skip=N` make the sample swallow message N:
the hook sets rax = 0 and returns through `api->ret` without running the
original. With id 4 (draw) swallowed on the 10 handlers that received it in
`win-task3.log` (0x366B80, 0x2D2DB0, 0x29D340, 0x582860, 0x2CA1F0, 0x57FE80,
0x57EDB0, 0x57E610, 0x2C0BE0, 0x3CB4F0), `load2.txt` still loaded the save
and played the refinery cutscene for 600 s with no fatal; each handler
swallowed the message more than 1,000 times (`win-skip4b.log`). The
cutscene frames came out grayscale and smeared, where the pass-through run
(`win-pass4b.log`, same script and dump window) shows the scene in full
color. So the replace path works, and at least one of those handlers draws
part of the post-processing chain.

## Lua

Lua 5.2.1 is linked in, but the game registers no C functions of its own:
- lua_pushcclosure is 0x810470.
- Its only callers are luaL_setfuncs (0x8135B0) and the standard library
  openers.
- `tools/find_lua_regs.py` finds 13 luaL_Reg tables, all of them standard
  libraries.

The openers (`luaopen_*`, table 0x1CCB3E0) were never dispatched in the
boot, save-load or field runs. Game scripting is not Lua.

## Direct calls

Direct calls between lifted functions do not go through the dispatcher.
For example, the field handler 0x22A770 is only called directly, and a
dispatcher hook on it saw no calls (`win-native2.log`).

`src/direct_hooks.h` lists functions whose hooks catch direct calls too:
0x22A770 (field frame handler), 0x2507C0 (field driver), 0x250540 (main
driver), 0x259240 (frame body step), 0x2E0FA0 (field state flags), 0x2647D0
(talk target), 0x248030 (task list run) and 0x244F50 (task create). Each
has a `replace` wrapper that first calls `direct::Enter<VA>`; a module's
`original` is a trampoline that skips the hook once, so chains of modules
work as through the dispatcher. `hook_covers_direct` returns 1 for them.
With the sample counter on all eight and the window procedure 0x798FF0,
`fight7.txt` at `--fps 120` counted more than 10,000 calls of 0x22A770,
0x2507C0, 0x248030 and 0x2E0FA0 and more than 100 of 0x244F50 and
0x2647D0, with no fatal (`win-direct2.log`).

Every other lifted function is covered by entry hooks (2026-11-22). The
manifest line `entry_hooks` makes the SwARc lifter start each of the
43,311 functions with `LIFT_ENTRY_HOOK(row)`, a load of slot `row` in
`g_entry_hooks` (generated `table.cpp`) and an untaken branch.
`recomp::SetEntryHook` (SwARc `x86/lifted_table.cpp`) fills the slot and
hands back the previous hook, or for the first one a trampoline that skips
the hook once for its thread and calls the table entry. `ApiHook` uses
`direct_hooks.h` for its eight functions and entry hooks for the rest,
without changing the dispatcher, so a dispatched call is hooked once. In
`win-entry1.log` (`fight7-x.txt`, `--fps 120`, 87% machine load) the sample
counted more than 10,000 calls of the axis filter 0x32D3D0 and its caller
0x32C910, which are only called directly, and more than 100,000 of the
probe-wrapped 0x3DA5A0, with no fatal. The exe grew from 322 to 366 MB. The
fps cost of the check is not measured yet: the machine was loaded.

## Tools

- `tools/find_fnptr_args.py <generated dir> <functions.tsv>` ranks callees
  by how many function-address arguments they receive (`lea r, [fn]` before
  a call). The top callee, 0x808B90, takes 813; it is probably the CRT's
  atexit registration, from the dynamic initialisers. `--callee VA` lists
  one callee's call sites.
- `tools/find_lua_regs.py <exe> <functions.tsv>` lists luaL_Reg tables.
- `examples/native-sample` counts calls to listed VAs in game.

## Entry-hook cost (2026-11-23)

Same source built with and without the manifest's `entry_hooks` line (`A:/AI/ffxii-win/build-noeh`), alternated on `fight7.txt` from the Inner Ward save, fps over 150-250 s (`win-ehab-*.log`, frame lines every 240 frames): round 1 entry hooks 29.4 fps at 95% machine load against 53.6 at 94% (the 29.4 run had a 12 fps stretch, likely a load spike); round 2 50.9 at 80% against 56.9 at 86%. Read as roughly 10% slower with entry hooks under load, with wide error. A run at low machine load would settle it.

## Hook point catalog (2026-12-17)

`analysis/maps/hookpoints.tsv` lists every point a hook can go on, one row per address (no game bytes): `va`, `kind`, `name`, `function` (the lifted function containing it), `probe` (yes when the manifest already has a `hook` line there), `xmm_clean`, `calls` (dispatch census), `notes` and `sources`. Kinds: `entry` (every lifted function: 43,312, all hookable through `entry_hooks`), `probe` (manifest `hook`/`probe` lines), `replace` and `crt` (manifest lines), `dispatch` (targets seen in `dispatch-targets-load2.tsv`, with call counts), `task` (labels that call a task handler), `global` (`src/guest_globals.h`) and `known` (addresses that `analysis/*.md` and `src/*` mention, with a window of the surrounding words as the note). One address can carry several kinds. `xmm_clean` (yes or no per lifted entry) is read from `kXmmClean[]` in the generated `table.cpp`, where the lifter already writes it (row i of `kLiftedFunctions`; patch 0040), so no separate export is needed. An optional `analysis/maps/xmm-clean.tsv` (one VA per line) overrides it. Entries only; probes and other kinds stay unknown. `ffxii-dev hookpoints build` regenerates the file (0.3 s; it reads the lifted `generated/full/table.cpp` when present, and `FFXII_GENERATED_DIR` or `FFXII_REPO_ROOT` override the paths).

Finding a point: `ffxii-dev hooks search <text>` (names, addresses, notes; best hits first), `hooks info <VA>` (the row, the function's range, other points in it, probes within 0x100) and `hooks list --kind K`. The MCP tool `hook_points` does the same.

Entry or probe: a function entry needs nothing added; hook it with `SetEntryHook`, a native module `hook`, or Luau. Note that an entry hook on an XMM-clean function turns the XMM-clean call fast path off everywhere. A point in the middle of a function needs a probe: a `hook <VA> <name>` line in `lifter.manifest`, which splits the function at that instruction, followed by a relift.

Adding a probe: `ffxii-dev hooks add <VA> <name> [--why text] [--dry-run] [--relift]`. It refuses an address that is outside functions.tsv, is not an instruction start (the generated code has no `{ // <VA> ` site comment there), is a function entry, or already has a probe, or a name that is already used. Otherwise it appends `# why` and `hook <VA> <name>` to the manifest (keeping its line endings) and prints `bash tools/relift.sh`; `--relift` runs it (Git Bash is found automatically, `FFXII_BASH` overrides) and `--relift-dry` runs `relift.sh --dry-run`, which lifts into a scratch copy and only lists the generated files that would change (no compile, safe next to a lane build). A failed relift makes the command fail. Tested 2026-12-17 on a scratch root: one probe relifted in 46 s and changed only gen_018.cpp; the real compile step was not run, to leave the shared build tree alone. Under Git Bash set `MSYS_NO_PATHCONV=1` when passing `FFXII_LIFTER` or other WSL paths. In the MCP tool, `add` needs `confirm=true` (or `dry_run=true`).

## Installed hooks at runtime (2026-12-17)

`src/hook_registry.{h,cpp}` records every hook as it is installed: the VA, the owner (engine file stem, or the mod id), `via` (engine, native, luau, wasm; the dev port's Luau reports as luau with owner `dev`), `how` (entry: the lifted entry check, so direct calls are caught too; direct: a project `replace` wrapper from `direct_hooks.h`; dispatch: dispatcher only, so direct calls are missed) and the install order (later hooks on one VA run outermost). Records are never removed.

- Engine code installs through `ffxii::hooks::Install(va, fn, &orig, "<file>")` instead of `recomp::SetEntryHook`.
- C ABI (appended to `ffxii_api`, check `size`): `hook_from(api, via, va, fn, &orig)` records the hook under `api->mod_id`; plain `hook()` records under the mod whose `ffxii_mod_init` is running on that thread. `hooks_list(out, capacity)` fills `ffxii_hook_info` records and returns the total.
- Luau: `ffxii.hooks.list([va])` returns `{ va, owner, via, how, order }` tables; `ffxii.hooks.covers_direct(va)`.
- Dev port: `hooks [va]` prints `VA order via owner how` lines.

Verified in run hreg (Golmore with `examples/luau-gambits-plus`): 27 hooks listed from Luau through the dev port, engine ones from save_runtime, overrides, vp8_host, quickstart, render_scale, config_rows and frame_rate, plus `305CC0 luau gambitsplus entry` and `248030 luau gambitsplus direct`; `covers_direct(0x22A770)` true; no FATAL. Native DLL hooks go through the same function but were not run.

`ffxii-dev hooks live [VA] [--catalog]` asks the running game (dev port, `hooks` request) for its installed hooks: `VA order via owner how` (via engine/native/luau/wasm, how entry/direct/dispatch); `--catalog` adds the catalog name. `hooks info <VA>` appends the live installs when a port answers; the MCP tool `hook_points` has op `live`.
