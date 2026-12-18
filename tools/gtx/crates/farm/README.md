# gtx farm: whole-game regression farm

Runs a suite of `gtx scenario` files one at a time, keeps a history per stage per exe build, judges
each run against its baseline and writes one morning page (HTML and markdown).

```
gtx farm gen-story MAPSTAGES.tsv --template SCENARIO.json --out DIR [--secs 90] [--only 100,105] [--game ADAPTER.json]
gtx farm check SUITE.json
gtx farm run SUITE.json [--game ADAPTER.json] [--store DIR] [--build TAG] [--budget 3600] [--max-load 60]
                        [--load-wait 120] [--repeat N] [--only a,b] [--limit N] [--yellow-pct 10] [--red-pct 30] [--report-dir DIR]
gtx farm report SUITE.json | --store DIR [--run ID]     re-render a page from stored data
gtx farm baseline --store DIR RUN_ID                    pin a run as the baseline (default: newest run that passed that stage)
gtx farm runs --store DIR
```

Exit 0 = no red stage, 1 = at least one red stage, 2 = bad usage or suite.

## How it behaves

- **Game adapter.** A suite names a `game` adapter file (or `--game`); every stage is run as
  `gtx scenario run FILE --game ADAPTER --out STORE/evidence/RUN/STAGE`, so any game with a scenario
  driver (FFXII dev port, `driver: command` for Spira and GAW) uses the same farm. Spira/GAW write their
  own suite file (`examples/spira-suite.json` shows the shape) and adapter.
- **Budget.** Stages run one at a time; `--repeat N` runs N rounds over the whole suite so a busy spell
  falls on every stage alike. Before each run the farm needs `secs + 60` s left in `--budget`, else it is
  skipped. Each game is limited to the scenario's `secs` (at most 600), launched hidden, muted and BelowNormal
  by the scenario driver, and killed only by the PID it started. The farm itself kills only its own
  `gtx scenario` child, on a timeout of `secs + 240`.
- **Load gate** (`gtx_core::load`, shared with perflab). Before each run the machine CPU load must be at or
  under `--max-load`, waiting at most `--load-wait` s, then the run is skipped with a timeout message. While
  the game runs, `gtx scenario` samples the load from *other* work (machine load minus the game's own share).
  A run is `noisy` when that load averaged over the limit, was over it in more than a fifth of the samples, or
  the machine was still over it after the game stopped. `load_before`, `load_after`, `ext_load` are stored.
- **Judging.** Noisy runs never decide a light; a stage with only noisy runs is yellow, "inconclusive" (a
  fatal line seen in one is named there). Clean runs: a fatal line, or a check failing in most of them, is red.
  A performance number moves a light only when the median change passes `--yellow-pct` / `--red-pct` **and**
  exceeds the spread (max - min) of the repeats on both sides, so it needs `--repeat 2` or more; otherwise the
  page says "within noise" or "unproven". The primary number is game-thread CPU ms per presented frame
  (busiest thread, thread cycle counter, last 25 s); fps and field time can then only turn a stage yellow.
  CPU ms per frame is less sensitive to load than fps but not independent of it (shared cores and clocks), and
  it does not see GPU cost. The last frame is compared only when the baseline frame stayed identical over two
  or more clean runs of the same build.
- **History.** `<store>/runs/<run>.json` per run (default store `%LOCALAPPDATA%/gtx-farm/<suite>`, outside git;
  it holds evidence with frames and logs). The baseline is the pinned run, else the newest passing clean runs
  of one build.
- **Page.** Counts, the first bad stage in suite order (first red, else first yellow), what moved since the
  previous run (lights, build change, new stages) and a table per stage. Output carries stage ids and numbers
  only; the generator uses map codes, not story text.
- **Story suite.** `gen-story` turns `tools/storyrun/mapstages.tsv` (138 rows) into one scenario per stage
  (`story-<value>`, map warp with `--quick`). It warps the map only; it does not force the story value the way
  `tools/storyrun` does (that needs a scenario field for it; follow-up). Area sweeps and
  `checkpoint-sweep.sh` rows are added the same way: write scenario files with a `map` and list them in a suite.
  Mod-profile stages are scenarios whose `env`/launch args pick a profile (`--profile`).

## Real run

Lane exe copy (`A:/AI/ffxii-win/gtx-scenario/ffxii_recomp.exe`), 3 story-stage maps warped from a late save, 60 s each, hidden/muted/BelowNormal, one game at a time, load cap 90%. Store `A:/AI/ffxii-win/gtx-farm/store2` (pages in `reports/<run>/morning.html|md`, scenario evidence in `evidence/<run>/<stage>`).

- Run 1 (`r1797538186`): no baseline, 3 green, exit 0. Run 2 (`r1797538393`), same exe: stage 1 red (fps min 28.9 to 13.8, mean 29.5 to 20.2), the other two yellow (last frame differs). The page listed all three light changes and named the first red stage. Exit 1.
- Both are noise, not regressions: the same exe ran under load from other sessions, and the last-frame hash is not deterministic across runs of a live game. So the hash yellow is a prompt to look, not a verdict; for a stricter farm pin `frame_hash` with `expect` only on stages known to be still, and run on a quiet machine (`--max-load 30`).
- v0.4.0 exe (copy in `A:/AI/ffxii-win/gtx-farm/v040`, SHA-256 d58afd45f2f2f6fb, own data copy, `FFXII_BACKGROUND=1`), same 3 stages, store `A:/AI/ffxii-win/gtx-farm/store-v040`: run 1 (`r1797538725`) 3 green; run 2 (`r1797538955`) 1 red (fps min 26.7 to 14.5), 2 yellow (hash), no fatals. Same noise pattern as above; use v0.4.0 as the baseline build for later nightly runs.
- **Load gate and spread-aware judging, v0.4.0 copy (2026-12-18).** Same 3 stages, `--repeat 3 --max-load 60 --load-wait 300`, four runs of the same exe:
  - Runs 1 and 2 (PC at 60-95% from other sessions): run 1 had every repeat noisy (3 yellow "inconclusive"); run 2 had 2 green and 1 inconclusive. 0 red.
  - Runs 3 and 4 (calmer, still spiking): 2 green + 1 inconclusive, then 3 green. 0 red, no fatals.
  - The earlier red/yellow flip is noise. All 12 repeats of each stage produced a different last-frame hash, so the old hash yellows came from a moving frame. Noisy repeats ran from fps min 25.6 to 40.1 while clean ones held 29.9-30, and only clean repeats now decide.
  - Game-thread CPU ms per frame between clean runs 3 and 4: story-100 5.3 to 4.0, story-105 11.6 to 9.5, story-115 8.1 (noisy) to 6.4. A 20-25% swing on one exe: treat smaller CPU changes on these stages as unproven. Each light rests on 1-2 clean repeats.
- A first attempt with the field-quick template (requires a "field reached" log line) went 4 of 4 red: a map warp does not print that line. Use `examples/story-template.json` for warped stages.
- Not run: the full 138 stages (about 3 h), the other sweeps, mod profiles. Unit tests: 16 (suite parsing and generator, judging, history baselines, budget/load/only/limit through fake executor, page rendering).

## Proposed INDEX.md row

| **farm** whole-game regression farm: runs `gtx scenario` suites in sequence under a time budget and load cap, stores per-stage history per exe build, writes a red/yellow/green morning page | `gtx farm run SUITE.json --game ADAPTER.json [--store DIR] [--budget SECS] [--max-load PCT]` (`gen-story` builds the story-stage suite; `report`, `baseline`, `runs`) | HTML + markdown page and JSON summary; exit 0 = no red stage, 1 = a red stage, 2 = bad usage; store outside git (`%LOCALAPPDATA%/gtx-farm`) | `A:\dev\worktree\...\tools\gtx` |
