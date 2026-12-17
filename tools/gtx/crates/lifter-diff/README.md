# gtx lifter-diff

Diffs two SwARc lift output folders (`gen_*.cpp`, `table.cpp`) by function. Works on any SwARc lift; no game adapter needed.

```
gtx lifter-diff OLD_DIR NEW_DIR [--examples N=3] [--max-list N=40 (0 = all)]
```

JSON on stdout. Exit 0 = identical, 1 = differences, 2 = bad usage or unreadable folder.

How it works: each `gen_*.cpp` is read in parallel (one thread per file). Every `void f_XXXXXXXX(::recomp::Ctx& c) {` .. `}` body is hashed (FNV-1a, 64 bit) in one pass, with counters (sites, `LIFT_SPILL`/`_NF`, `LIFT_RELOAD`/`_NF`, `c.xmm[`, XMM local declarations, `XHK`, `LZ`, `Probe(`). The `LIFT_ENTRY_HOOK(N)` index is ignored (it shifts when functions are added), and a function that moves to another gen file is not a change. 637 MB (360 files) scans in about 0.3 s warm.

Output:
- `functions_added` / `functions_removed`: names (capped by `--max-list`).
- `functions_changed`: `by_cause` with counts and `--examples` per cause (counters old/new and the first differing line that matches the cause), plus `by_cause_set` (exact combinations). Causes: `sites_added`, `sites_removed`, `site_text` (same count, different instruction text), `flag_pack` (spill/reload and `_NF` counts), `xmm_locals`, `probe`, `other` (body differs, no counter does).
- `table_changed`: function rows added/removed/renamed, body rows (`kLiftedBodies`), scalar counts (`kLiftedFunctionCount`, `kLiftedBodyCount`, `kLiftedEntryHooks`, `g_entry_hooks`, `kXmmClean` registration) and `kXmmClean` flips by VA.

## Evidence

Folders and JSON reports are in `A:/AI/ffxii-win/lanes/gtx-lifter-diff/` (scratch lifts under the session scratchpad, not kept).
- `diff-full-vs-relift.json`: the committed `generated/full` against a fresh lift of the current maps: 43,312 functions, 0 changed, table identical (the lift is deterministic).
- `diff-noflagsnp-hook.json`: `generated/full` against a lift made with `SWARC_NO_FLAGSNP=1` and one extra manifest line `hook 0012101C gtx_ld_demo`: 25,182 functions changed, all `flag_pack` except `f_00121000` (`flag_pack+probe`, the new probe line) and one `flag_pack+xmm_locals`; no sites added; `kXmmClean` flip: `00121000` became unclean (8,627 to 8,626 clean), which is the hook turning the fast path off for that function.
- `cargo test -p gtx-lifter-diff`: 6 tests on synthetic folders (parsing, hook-index shift and file moves ignored, add/remove, each cause, table rows and `kXmmClean`, exit codes).

## Proposed INDEX.md row

| `gtx lifter-diff OLD NEW` | Diff two SwARc lift folders by function: added/removed/changed, changed ones grouped by cause (sites, flag spills, XMM locals, probes) with examples, plus `table.cpp` rows and `kXmmClean` flips. 637 MB in 0.3 s. | `tools/gtx/crates/lifter-diff` |
