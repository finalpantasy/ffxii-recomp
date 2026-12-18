# perflab report: ffxii-golmore

Machine load during the sweep: 7% to 39% (gate 40%). Cost is the change in `frame_ms_p50` against the baseline; a run at the frame cap hides cost, so it is marked.

| setting | value | cost ms | frame ms p50 | p95 | fps | busiest thread % | mem MB | note |
|---|---|---|---|---|---|---|---|---|
| render_scale | 0.5 | 1.32 | 26.58 | 39.98 | 38.0 | 72 | 1200 |  |
| render_scale | 1.0 | 0.00 | 25.26 | 31.02 | 39.3 | 66 | 1338 | baseline |
| render_scale | 2.0 | - | - | - | - | - | - | not measured |
| shadow_scale | 0.5 | - | - | - | - | - | - | not measured |
| shadow_scale | 1.0 | 0.00 | 25.26 | 31.02 | 39.3 | 66 | 1338 | baseline |
| shadow_scale | 2.0 | 0.75 | 26.01 | 42.01 | 39.1 | 63 | 1349 |  |
| dof | off | 0.00 | 25.26 | 31.02 | 39.3 | 66 | 1338 | baseline |
| dof | on | 0.61 | 25.87 | 43.35 | 34.9 | 68 | 1348 |  |
| char_pbr | 0 | 0.00 | 25.26 | 31.02 | 39.3 | 66 | 1338 | baseline |
| char_pbr | 1 | - | - | - | - | - | - | not measured |
| char_pbr | 2 | 1.16 | 26.42 | 35.45 | 35.7 | 64 | 1371 |  |
| fps | 60 | - | - | - | - | - | - | not measured |
| fps | 120 | - | - | - | - | - | - | not measured |
| fps | 165 | - | - | - | - | - | - | not measured |
| fps | 240 | 0.00 | 25.26 | 31.02 | 39.3 | 66 | 1338 | baseline |

## Suggested defaults per machine class

Model: predicted frame ms = slowdown x (baseline + sum of costs); slowdown is an assumption, not measured.

- **very-low-end** (30.0 fps, slowdown 6.0x, budget 28.3 ms): {"char_pbr":0,"dof":"off","fps":30,"render_scale":0.5,"shadow_scale":1.0} predicted 159.5 ms (does not fit)
- **low-end** (60.0 fps, slowdown 3.0x, budget 14.2 ms): {"char_pbr":0,"dof":"off","fps":60,"render_scale":0.5,"shadow_scale":1.0} predicted 79.8 ms (does not fit)
- **mid** (120.0 fps, slowdown 1.5x, budget 7.1 ms): {"char_pbr":0,"dof":"off","fps":120,"render_scale":0.5,"shadow_scale":1.0} predicted 39.9 ms (does not fit)
- **high-end** (240.0 fps, slowdown 1.0x, budget 3.5 ms): {"char_pbr":0,"dof":"off","fps":240,"render_scale":0.5,"shadow_scale":1.0} predicted 26.6 ms (does not fit)

## Budgets

- FAIL base-p95 `frame_ms_p95` run base = 31.02 (limit <= 8.3) 
- FAIL render-scale-2x `frame_ms_p50` run  = - (limit <= 4) no run for that setting (or baseline)
- PASS shadow-2x `frame_ms_p50` run shadow_scale=2.0 = 0.75 (limit <= 1.5) cost against baseline
- PASS dof-on `frame_ms_p50` run dof=on = 0.61 (limit <= 1) cost against baseline
- FAIL char-pbr-high `frame_ms_p50` run char_pbr=2 = 1.16 (limit <= 1) cost against baseline
- PASS busiest-thread `cpu_t1_pct` run base = 66.50 (limit <= 90) 
- PASS busiest-thread `cpu_t1_pct` run render_scale=0.5 = 72.13 (limit <= 90) 
- PASS busiest-thread `cpu_t1_pct` run shadow_scale=2.0 = 63.33 (limit <= 90) 
- PASS busiest-thread `cpu_t1_pct` run dof=on = 67.88 (limit <= 90) 
- PASS busiest-thread `cpu_t1_pct` run char_pbr=2 = 63.61 (limit <= 90) 
- PASS memory `mem_mb` run base = 1337.57 (limit <= 8000) 
- PASS memory `mem_mb` run render_scale=0.5 = 1200.24 (limit <= 8000) 
- PASS memory `mem_mb` run shadow_scale=2.0 = 1349.16 (limit <= 8000) 
- PASS memory `mem_mb` run dof=on = 1347.91 (limit <= 8000) 
- PASS memory `mem_mb` run char_pbr=2 = 1371.46 (limit <= 8000) 
- PASS load-time `load_s` run base = 10.00 (limit <= 90) 
- PASS load-time `load_s` run render_scale=0.5 = 26.00 (limit <= 90) 
- FAIL load-time `load_s` run shadow_scale=2.0 = 100.00 (limit <= 90) 
- PASS load-time `load_s` run dof=on = 52.00 (limit <= 90) 
- PASS load-time `load_s` run char_pbr=2 = 12.00 (limit <= 90) 
- PASS exe-size `exe_mb` run base = 259.20 (limit <= 500) 
- PASS exe-size `exe_mb` run render_scale=0.5 = 259.20 (limit <= 500) 
- PASS exe-size `exe_mb` run shadow_scale=2.0 = 259.20 (limit <= 500) 
- PASS exe-size `exe_mb` run dof=on = 259.20 (limit <= 500) 
- PASS exe-size `exe_mb` run char_pbr=2 = 259.20 (limit <= 500) 
