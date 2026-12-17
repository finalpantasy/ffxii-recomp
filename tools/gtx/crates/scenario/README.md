# gtx scenario

Runs a recorded scenario against a game and writes pass/fail JSON per check plus an evidence folder.

```
gtx scenario run FILE.json [--game games/ffxii-scenario.json] [--out NEW_DIR]
gtx scenario check FILE.json [--game ...]      # parse and validate only
```

Exit 0 all checks pass, 1 a check failed, 2 bad scenario, launch failure or existing `--out`.
The default `--out` is `scenario-out/<name>-<unix time>`; it must not exist. Games run hidden, muted,
BelowNormal, at most `secs` (1..540) plus launch; only the PID this run started is stopped.

## Scenario file

```json
{ "name": "field-quick", "driver": "ffxii", "secs": 75, "env": {"K": "V"},
  "ffxii": { "port": 7790, "quick": true, "map": "1BF:2", "exe": "...", "game_dir": "...", "data": "...", "dev_tool": "..." },
  "launch": { "cmd": ["prog", "arg"], "cwd": "dir" },
  "checks": [ { "type": "no_fatal" }, ... ] }
```

* `ffxii` fields not given come from the adapter's `scenario` block (`games/ffxii-scenario.json`).
  `quick` sets `FFXII_QUICK=1` (newest save in `data`), `map` (`HEX[:ENT]`) sets `FFXII_QUICK_MAP`.
  `data` is a save/data folder the launch rewrites to low settings: give it a copy.
* `driver: command` runs `launch.cmd` (Spira `ST ...`, GAW) and ends when it exits or at `secs`.
* A check may carry `"id"`; default `<type>-<index>`.

| check | fields | passes when |
|---|---|---|
| `no_fatal` | `patterns` (default `["FATAL"]`) | no log line contains a pattern |
| `fps_floor` | `min`, `window` 5, `after` 0 | every `window` s span after `after` s averages at least `min` fps (no span = fail) |
| `field_reached` | `within` | the log has the quickstart "in the field" line (by `within` s) |
| `frames_min` | `min` | at least that many frames presented |
| `log_contains` / `log_absent` | `text` | substring present / absent |
| `exit_code` | `expect` 0 | the command exited with it |
| `probe` | `lua` (ffxii) or `cmd` (command), then `equals`, `contains`, `min`, `max` | the output matches; Lua runs on the game thread through the dev port |
| `frame_hash` | `expect` (hex) | FNV-1a 64 of the last frame equals it; with no `expect` it records the hash |
| `image_diff` | `reference` (PPM), `max_mean_diff` 0.02 | mean absolute pixel difference (0..1) is within the limit |

Fps comes from the dev port frame counter polled once a second. Shots are the dev port's PPM; a
reference is a PPM from an earlier run's `shot.ppm`.

## Evidence folder

`scenario.json` (copy), `result.json` (the stdout report), `samples.tsv` (seconds, frames), `log-tail.txt`
(last 200 KB of the game log), `shot.ppm` when a frame check ran, `run/` (ffxii run dir: full log, pid file) or
`launch.log` (command driver). Keep it out of git: frames and logs are game-derived.

## Drivers

`Driver` (`src/driver.rs`): `start`, `poll` (alive, frames, exit code), `probe`, `shot`, `log`, `stop`.
`Ffxii` launches through `ffxii-dev launch` (hidden desktop, muted, PID recorded, watchdog) and talks the
dev port protocol itself. `Cmd` is a plain command with an optional probe command, which is how Spira
(`ST bench`, `ST check`, see `examples/spira-bench.json`; not run here, needs a baseline) and GAW plug in.
A new live game adds one struct implementing the trait and one arm in `driver::make`.

## Real run

`examples/field-quick.json` from a copy of a late-story save, `--quick`, lane exe built 2026-12-16, 75 s:
6 of 6 checks pass (field reached at 18.4 s, 2434 frames, 30.0 fps at the cap, Lua probe `2`, frame hash
recorded), exit 0. Evidence: `A:/AI/ffxii-win/gtx-scenario/evidence/field-quick-2`. Run once earlier with a
lane exe that predates `--quick`: `field_reached` failed correctly (1 of 6), evidence `field-quick-1`.
`examples/command-smoke.json` (command driver) passes 3 of 3 (`command-smoke-1`).

## Proposed INDEX.md row

| **scenario** run a recorded game scenario (launch, load/warp, N seconds) and check fatals, fps floor, field reached, frame hash/diff, probes | `gtx scenario run SCENARIO.json --game GAME_ADAPTER.json [--out NEW_DIR]` (`check` validates only; FFXII via dev port, Spira/GAW via `driver: command`) | JSON per-check pass/fail, exit 0 = all pass, 1 = a check failed, 2 = bad scenario or launch; evidence in NEW_DIR |
