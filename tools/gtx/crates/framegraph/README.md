# gtx framegraph

Turns one captured frame into passes, render targets, shader hashes and constant-buffer owners.
Writes a JSON report on stdout and, with `--out DIR`, `framegraph.html` (one file, inline CSS/JS,
no network, no images) plus `framegraph.json` (the full model).

```
gtx framegraph <capture...> [--frame N] [--out DIR] [--names FILE.tsv] [--game games/ffxii-framegraph.json]
```

- Captures may be several files mixed: a game log (`[passlog]`, `[cbscan]` and `rt N:` lines) and/or a
  `gtx-framegraph/1` JSON file. `--frame N` keeps one captured frame (0-based order in the inputs).
- `--names` is a TSV of `HASH<TAB>name`; the adapter file adds `shader_names`, `target_roles`
  (render-target size to role, e.g. `3072x1024` = shadow atlas) and `cb_sizes` (buffer bytes to name).
- Exit 0 clean, 1 findings, 2 bad usage. Findings: `count-mismatch` (the capture's own header counts
  disagree with its pass lines) and `unhashed-draws` (a pass draws but no vertex shader hash was
  recorded).
- The page: pass list with a draw bar, target colour and shader chips, click a pass for its viewport
  lines and buffers; tables for render targets, shaders (draws, passes, names), per-pass buffers, the
  constant-buffer upload scan and the render-target dump list; filter box; frame picker (default: the
  frame with most draws). Each frame is marked "same as previous" when its pass list is identical.

## Capture text format (what the recomp writes today)

| Source | Lines | Gives |
|---|---|---|
| `FFXII_D3D_PASSLOG=<secs>` (SwARc `d3d11.cpp`, `passlog::Dump`) | `[passlog] frame N: P passes, D draws`; `[passlog] fN pNN rt K WxH/FMT ds WxH/FMT\|- draws D disp X clears C vs H ps H nps K`; `[passlog]     vp x,y WxH n COUNT vs H ps H` (first 8 draws of small passes) | passes, first target and depth, draw/dispatch/clear counts, first vs/ps hash |
| `FFXII_DUMP_TARGETS=<secs>` | `rt N: WxH format F samples S, P% not black, ... max a b c ... -> rt-NNN.ppm` | the dumped target list (not tied to passes) |
| `FFXII_CBSCAN=1` (`src/cbscan.cpp`) | `[cbscan] N frames; uploads by size: SZ:COUNT ...`, `[cbscan]   bind 0xB size SZ off 0xO KIND xCOUNT` | which buffer sizes carry the camera view or shadow-atlas sizes, whole run, not per pass |

Hashes are the first 8 bytes of the DXBC checksum (the same ids as `analysis/cinema-bars.md`).

### Requested log lines (not in the runtime yet)

The existing logs cannot say which buffer a pass binds, which shader each draw used past the first
eight draws, or which textures a pass samples. The parser already reads these lines, so a runtime
change can add them without touching the tool (SwARc `passlog::*` in `d3d11.cpp`, needs a parent request):

1. `[passlog] fN pNN cb slot S size BYTES [hash H] owner TEXT`, one per constant buffer bound at the
   pass's first draw (VS/PS slot, `ByteWidth`, optional content hash, owner = engine system or the
   cbscan classification such as `view`). Appears after the pass's `rt` line.
2. `[passlog] fN pNN name TEXT`, a stable pass name from the render-scale / shader-replacement work.
3. Optional: a complete per-draw list (`vs`, `ps`, `n`, viewport, bound cb sizes) for every draw,
   not just the first 8 of passes with at most 8 draws; and an RT id on each `rt N:` dump line's pass.

Until then the "Constant buffers bound per pass" table is empty and the size-level owners come from
`[cbscan]` (a size is named only when the adapter knows it).

## Generic JSON capture (`gtx-framegraph/1`, for Spira and others)

```json
{"frames":[{"frame":1,"passes":[
  {"name":"shadow","targets":[{"w":2048,"h":2048,"format":"Depth32Float"}],"depth":{"w":2048,"h":2048,"format":"Depth32Float"},
   "draws":9,"dispatches":0,"clears":1,"shaders":["VSHASH","PSHASH"],
   "buffers":[{"slot":0,"size":64,"owner":"camera"}],"notes":["free text per pass"]}]}]}
```

Spira Engine (`F:\AI\Spira Engine`, read only) has no pass capture or debug dump today: its only
render-graph description is the contract in `docs/display/architecture.md` section 2 (color, depth,
motion, reactive mask inputs). A wgpu capture would have to emit this JSON from the render graph
(pass name, attachments, draw count, pipeline ids); then `gtx framegraph spira.json` works unchanged.

## Evidence

Real run, 2026-12-17 (no new game run; saved outputs only): `gtx framegraph
A:/AI/ffxii-win/lanes/coverage-run/c6517/dev-7967.log A:/AI/ffxii-win/run/win-cbs1.log
--game tools/gtx/games/ffxii-framegraph.json --out A:/AI/ffxii-win/lanes/framegraph-real`.
Result: 3 frames of 109 passes, 974/974/973 draws, 17 target groups, 55 shaders, 14 buffer sizes from
the cbscan, exit 0, no findings. The second frame is the same as the first. The page was opened in
the in-app browser from a local static server: no console errors, 110 pass rows, a clicked pass shows its
viewport lines and the named UI vertex shader. Output is only hashes and sizes (no screenshots, no
scene content), not committed. `FFXII_DUMP_TARGETS` lines exist in other logs
(`A:/AI/ffxii-win/lanes/scenarios/cap1/dev-7790.log`, 50 targets) and parse into the dump table.

Tests: `cargo test -p gtx-framegraph` (7: pass/detail parsing with a glued marker, dump and cbscan
lines, grouping and roles, header mismatch finding, JSON capture and frame stability, self-contained HTML,
empty input is usage error 2).

## Proposed INDEX.md row

`| gtx framegraph | Turns a captured frame (recomp [passlog]/[cbscan]/rt log lines, or gtx-framegraph/1 JSON) into passes, render targets, shader hashes and constant-buffer sizes; one self-contained HTML page plus JSON | tools/gtx/crates/framegraph |`
