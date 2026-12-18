# gtx parity

Retail-vs-recomp parity oracle, and recomp-vs-recomp (two builds, or 60 against 120 fps) with
tick-aligned comparison. Rust only; JSON on stdout; exit 0 identical, 1 divergence, 2 bad usage.

**Retail is never started by this tool.** Retail runs are forbidden until the owner allows them
(a retail run once clipped the owner's mouse). The retail side is an import of a peek log from a run
somebody else made with `tools/retail/run_retail.sh` after the owner's go-ahead; the XInput proxy
(`tools/retail/xinput_proxy.c`) blocks `ClipCursor`/`SetCursorPos` (analysis/retail-compare.md,
runs r1-r4) and must be confirmed again before each retail run.

## Model

A **capture** (`capture.json`) is what one side looked like at chosen ticks. Each snapshot holds the
named memory regions (hex), optionally a frame image (PPM, relative path) and an audio hash.
Snapshots are keyed by **tick** = the game's 1/60 s counter (0x208F570) relative to the moment the
field is ready, so 60 and 120 fps runs align by tick, not by frame. `compare` joins two captures on
tick and reports, per tick and region: bytes differing, first offset and VA, both values, largest f32
difference (f32 regions use an absolute tolerance), frame mean error / changed fraction (same
thresholds as `ffxii-dev diff`, via `gtx_scenario::image`), audio hash equality. The report names
the **first divergence** (earliest tick, channel, region, offset), a per-region summary and every
diverging or unmatched tick (`--all-ticks` lists identical ones too). Store `report.json` in the
farm.

Regions come from the adapter's `parity` section (`games/ffxii-parity.json`): `header`
(`src/guest_globals.h`, each `Global<T> kName{0xVA}` becomes a region sized by `T`), `include`,
`exclude`, `sizes` (length for a global that starts a bigger block), explicit `regions` (name, va, len,
kind `bytes|f32`, tol, `ignore: [[offset,len]]` for clocks and checksums), and `override` per name.

## Commands

```
gtx parity regions --game games/ffxii-parity.json
gtx parity capture --port 7795 --out DIR --game ADAPTER --ticks 60,120,180   # attach to a running recomp
gtx parity run --game ADAPTER --out DIR --quick --map 1BF:2 --from 30 --to 600 --every 30 \
     --a-env FFXII_FPS=60 --b-env FFXII_FPS=120 [--frame-every 4] [--input pad.txt]
gtx parity compare A/capture.json B/capture.json --out report.json [--only kView,char_table_a] [--no-images]
gtx parity retail-script --game ADAPTER --t0 20 --period 1 --count 60      # peek lines for ffxii_pad.txt
gtx parity import-retail ffxii_pad.log --game ADAPTER --base-tick N --out retail/capture.json
```

The game runs with the data folder's own GameSetting.ini (`--settings keep`); both sides use the same file, and it is never rewritten.

`capture` waits until the field flags equal 0x41, pauses, steps frames and reads regions at the wanted
relative ticks (a step is sized from the observed ticks per frame, so it works at any frame rate;
if a step jumps past a wanted tick the snapshot is labelled with the actual tick and shows up as
unmatched). `--input` takes `<tick> pad <hex> [lx ly rx ry lt rt]` lines applied when that relative
tick is reached; the same file drives both sides. `--frame-every K` writes a frame at every Kth
snapshot; the dev port's `shot` steps two frames, so use it sparsely and treat frames at different
rates as informational (`--no-images` to skip). `run` launches each build through `ffxii-dev launch`
(hidden desktop, muted, BelowNormal, PID recorded, 600 s cap) and stops it by PID.

Retail: the proxy logs `peek <VA>: <hex>` lines. `retail-script` makes a tick peek, each region, and
a second tick peek per sample; `import-retail` drops groups whose two tick reads differ (torn: the
game ran while the monitor thread copied) and groups missing a region, and reports both counts.
`--base-tick` is the retail tick counter at the equivalent of "field ready" (read it from the log).
Audio: put a hash string in a snapshot's `audio` (for example of an SDL `disk` capture up to that
tick); equal strings pass.

## Limits

* Memory is read while the game is paused at a frame boundary on the recomp, but retail is sampled
  live, so retail comparisons are for state that is stable between ticks (tables, flags), not for
  fast-changing values.
* RNG, load timing and clocks differ run to run: mask them with `ignore` or compare only regions that
  are deterministic. Run `A` against `A` first; it should pass.
* At 60 against 120 fps, sub-tick state (animation, camera ease) legitimately differs; the report
  shows by how much per region (`max_abs_f32`).

## Proposed INDEX row

| parity | Retail-vs-recomp and recomp-vs-recomp parity oracle: tick-aligned memory regions, frames, audio hashes; per-tick divergence report, first divergence, farm-storable JSON | `gtx parity` (tools/gtx/crates/parity) |

## Evidence (2026-12-17, recomp-vs-recomp, hidden and muted, quick start from the scenario data's save)

Command: `gtx parity run --game games/ffxii-parity.json --data <copy of the scenario data with FrameLimit=60> --out DIR --port 7795 --quick --from 30 --to 300 --every 30 --frame-every 5 --a-env FFXII_FPS=60 --b-env FFXII_FPS=<60|120>`.
Reports (outside git): `A:/AI/ffxii-win/gtx-parity/aa60e/report.json` and `.../x60v120e/report.json`.

* **A against A (60 / 60 fps):** 10 ticks compared, 19 regions (char tables with the per-record clock field
  at +0x13C ignored, camera and render matrices, frame-timing globals, pad word): memory identical at
  every tick. The frame channel differs at 2 of 2 compared frames (mean error 0.011 and 0.008, 12% and 8% of
  pixels changed); cause not investigated (the `shot` request steps frames; frames are informational).
* **60 against 120 fps, tick-aligned:** 10 ticks, all 10 diverge, and only in the four frame-timing globals
  that are meant to differ: `kFramesPerTick` 2 vs 4, `kFramesPerTickF` (max abs 2.0), `kFrameTimeScale` (0.25)
  and `kDecayPerFrame` (0.134). Character tables, view matrices and pad state match at every tick.
  First divergence: tick 30, `kFramesPerTick`.
* Findings while building it: the field flags (0x215F1C0..) read 0 in the field after `--quick`, so `run` waits
  for the log line "in the field" instead (`--ready-log`); after a pause the game's tick counter can jump
  (catch-up), so snapshots are keyed by the wanted tick and the tick actually reached is reported per side
  (`actual_tick`); `kHalfRateParity` and `kFrameRepeat` flip with frame phase and are excluded in the adapter;
  record +0x13C of the character tables is a clock (changes by ~40 per 30 ticks) and is ignored.
* `FFXII_FPS` only applies with `FrameLimit=60` in `GameSetting.ini`; with 30 both runs stay at 30 fps.

## Retail run request (not done)

Needs the parent session's go-ahead and a fresh check that the proxy blocks `ClipCursor`. Plan: build
`XINPUT9_1_0.dll` from `tools/retail/xinput_proxy.c`, write `ffxii_pad.txt` with the input lines plus
`gtx parity retail-script` output, run `tools/retail/run_retail.sh`, delete the script, then
`gtx parity import-retail ffxii_pad.log --base-tick <tick at field ready> ...` and `compare`.
