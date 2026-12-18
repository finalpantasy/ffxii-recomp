# gtx perflab

What each setting costs, checked against a budget file, and which defaults suit which machine class.
Serves the "very low-end PCs up to 8K" scaling goal: every cost needs a number and a setting that scales it.

```
gtx perflab run    SWEEP.json --game ADAPTER.json [--out DIR] [--max-load 40] [--wait-load SECS=900]
                               [--only id,id] [--repeat N] [--resolution WxH] [--resume] [--dry-run]
gtx perflab report RESULTS.json [--budget BUDGET.json] [--cost-metric frame_ms_p50] [--md FILE]
gtx perflab check  RESULTS.json --budget BUDGET.json
gtx perflab stats  BENCH.tsv...
```

Exit 0 = every budget holds, 1 = a budget is missed or a run failed, 2 = bad usage. JSON on stdout, notes on stderr.

## Files

- **Sweep** (`examples/ffxii-sweep.json`): the scenario (preset, seconds, settle), a `baseline` of settings and `axes`.
  Values of an axis run lowest quality to highest. `pin` axes (frame rate) are set by the machine class, not
  stepped. One run per axis value plus `base`: one setting changes at a time, so each cost is a difference
  from the baseline.
- **Adapter** (`--game`, `games/ffxii-perflab.json`, `games/spira-perflab.json`): the `perflab` section names the
  driver and maps each setting to a launch argument (`arg`), environment variable (`env`) or GameSetting.ini key
  (`ini`), any mix. Drivers: `ffxii-dev` (the recomp: `ffxii-dev scenario --bench`, hidden desktop, muted,
  BelowNormal, PID watchdog) and `command` (any program: the numeric leaves of its JSON stdout are the metrics;
  Spira `ST bench`, GAW). A new game needs an adapter file only.
- **Budget** (`examples/ffxii-budget.json`): `budgets` and `classes`.
  - budget: `metric`, `max` and/or `min`, optional `when` (settings a run must have; none = every run),
    `cost_of` (the metric change against the baseline when only those settings differ: a per-setting cost
    budget) and `optional` (not measured is not a failure).
  - class: `target_fps`, `slowdown` (how many times slower than the measuring machine; an assumption you set),
    `headroom` (share of the frame time to use, 0.85) and `pins`.

## Metrics a run records

`fps_mean`, `fps_low1`, `frame_ms_p50/p95/p99/max`, `frames` (dev-port frame counter, about 0.1 ms resolution),
`load_s` (launch to field), `exe_mb`, `mem_mb` (peak working set), `ext_load_pct` (machine load in mid-window minus the game's own cores: other work; a run over the gate is marked noisy and repeated up to twice), `cpu_cores` and `cpu_t1/t2/t3_pct`
(busiest threads, from two thread CPU-time samples taken from outside during the bench window), plus per run `load_pct_before/after`. GPU pass times are not measured: the recomp does not expose them yet (see Gaps).

## Load gate and repeats

The gate is `gtx_core::load`, shared with farm: before every run the machine CPU load must be at or under
`--max-load` (40), waiting at most `--wait-load` seconds, else the run is recorded as timed out. During the
sampled window the load from other work (machine load minus the game's own share) is read every 2 s. A run is
`noisy` when that load averaged over the limit, was over it in more than a fifth of the samples, or the machine
was still over it afterwards; it is retried twice, then kept and marked (also when a retry cannot start). `--repeat N` runs N rounds over the
whole sweep. Medians use the clean repeats only; noisy settings are not judged by any budget.

A cost counts as measured only when it exceeds the spread (max - min) of the repeats of both the setting and
the baseline; otherwise the report states a bound, `|difference| + spread`. `main_ms_per_frame` (busiest
thread CPU time per frame) is the load-tolerant companion to frame time. It does not see GPU cost.
`gpu_util_pct` is nvidia-smi for the whole machine, so other programs' GPU work is in it.

`examples/ffxii-gpu.json` is the four quality settings at 3840x2160 (`--resolution` moves any sweep).

## Report

`report` prints one JSON document (findings are failed budgets and failed runs) and, with `--md`, a Markdown file:

1. a table of cost per setting value (ms against the baseline, p50/p95, fps, busiest thread, memory), with
   "at cap" marked where the run held the frame cap (cost is then only a lower bound: run the baseline above
   what the machine can do, e.g. FrameLimit 240, or the cost is hidden);
2. suggested defaults per machine class: predicted frame ms = `slowdown` x (baseline + sum of axis costs).
   Each quality axis starts at its lowest value; the cheapest next step that stays inside
   `headroom x 1000 / target_fps` is taken until none fits. The cost model is additive and the slowdown is
   an input, so treat the result as a starting default to confirm on that class, not a measurement of it;
3. each budget as PASS or FAIL.

## Gaps

- Additive model: settings that interact (render scale with resolution, shadows with character count) are
  not modeled. Run a combined point and compare it to the prediction before shipping a default.
- GPU cost per pass is not in the data. The frame-time cost of a GPU setting appears only when the run is
  GPU-bound; on a CPU-bound machine it shows as 0. Use `framegraph` captures for pass detail.
- `slowdown` values in the example budget are placeholders until a low-end machine is measured.
- The `party` scene is CPU-limited even at 3840x2160 with render scale 2.0, so GPU settings get bounds, not costs.
- `mem_mb` and the thread figures are read through Windows APIs (Windows only).

## Proposed INDEX.md row

| perflab | `gtx perflab run/report/check`: sweeps one game setting at a time through the scenario runner (hidden, muted, BelowNormal, load gate 40%), records frame time, per-thread CPU, memory, load time and exe size per setting, checks them against a per-game JSON budget and suggests defaults per machine class. Adapter-driven (FFXII recomp, Spira `ST bench`, GAW). | `A:/dev/worktree/final-fantasy-xii/*/tools/gtx` |

## Evidence

Measured 2026-12-18, v0.4.0, 3840x2160, 3 clean repeats per setting: no setting's cost exceeded the noise. Bounds with the GPU about 86% busy: render scale 1.0 against 2.0 under 1.4 ms, shadow scale 2.0 under 0.8, depth of field under 1.4, character shading under 0.9. Tables and limits: `analysis/perflab-2026-12-18.md`. `examples/ffxii-gpu-bound.json` is that sweep (base at render scale 2.0). Older sweeps: `analysis/perflab-2026-12-17.md`.
