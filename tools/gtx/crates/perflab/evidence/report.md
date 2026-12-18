# perflab report: ffxii-golmore

Machine load during the sweep: 16% to 37% (gate 40%). Cost is the change in `frame_ms_p50` against the baseline; a run at the frame cap hides cost, so it is marked.

| setting | value | cost ms | frame ms p50 | p95 | fps | busiest thread % | mem MB | note |
|---|---|---|---|---|---|---|---|---|
| render_scale | 0.5 | -0.11 | 26.60 | 78.74 | 30.5 | 83 | 1309 |  |
| render_scale | 1.0 | 0.00 | 26.71 | 37.48 | 35.3 | 10 | 1229 | baseline |
| render_scale | 2.0 | - | - | - | - | - | - | not measured |
| shadow_scale | 0.5 | - | - | - | - | - | - | not measured |
| shadow_scale | 1.0 | 0.00 | 26.71 | 37.48 | 35.3 | 10 | 1229 | baseline |
| shadow_scale | 2.0 | -0.08 | 26.63 | 143.41 | 18.7 | 28 | 1312 |  |
| dof | off | 0.00 | 26.71 | 37.48 | 35.3 | 10 | 1229 | baseline |
| dof | on | -0.96 | 25.75 | 35.65 | 37.9 | 69 | 1360 |  |
| char_pbr | 0 | 0.00 | 26.71 | 37.48 | 35.3 | 10 | 1229 | baseline |
| char_pbr | 1 | - | - | - | - | - | - | not measured |
| char_pbr | 2 | 2.12 | 28.83 | 75.03 | 29.6 | 56 | 1380 |  |
| fps | 60 | - | - | - | - | - | - | not measured |
| fps | 120 | - | - | - | - | - | - | not measured |
| fps | 165 | - | - | - | - | - | - | not measured |
| fps | 240 | 0.00 | 26.71 | 37.48 | 35.3 | 10 | 1229 | baseline |

## Suggested defaults per machine class

Model: predicted frame ms = slowdown x (baseline + sum of costs); slowdown is an assumption, not measured.

- **very-low-end** (30.0 fps, slowdown 6.0x, budget 28.3 ms): {"char_pbr":0,"dof":"off","fps":30,"render_scale":0.5,"shadow_scale":1.0} predicted 159.6 ms (does not fit)
- **low-end** (60.0 fps, slowdown 3.0x, budget 14.2 ms): {"char_pbr":0,"dof":"off","fps":60,"render_scale":0.5,"shadow_scale":1.0} predicted 79.8 ms (does not fit)
- **mid** (120.0 fps, slowdown 1.5x, budget 7.1 ms): {"char_pbr":0,"dof":"off","fps":120,"render_scale":0.5,"shadow_scale":1.0} predicted 39.9 ms (does not fit)
- **high-end** (240.0 fps, slowdown 1.0x, budget 3.5 ms): {"char_pbr":0,"dof":"off","fps":240,"render_scale":0.5,"shadow_scale":1.0} predicted 26.6 ms (does not fit)

## Budgets

- FAIL base-p95 `frame_ms_p95` run base = 37.48 (limit <= 8.3) 
- FAIL render-scale-2x `frame_ms_p50` run  = - (limit <= 4) no run for that setting (or baseline)
- PASS shadow-2x `frame_ms_p50` run shadow_scale=2.0 = -0.08 (limit <= 1.5) cost against baseline
- PASS dof-on `frame_ms_p50` run dof=on = -0.96 (limit <= 1) cost against baseline
- FAIL char-pbr-high `frame_ms_p50` run char_pbr=2 = 2.12 (limit <= 1) cost against baseline
- PASS busiest-thread `cpu_t1_pct` run base = 9.72 (limit <= 90) 
- PASS busiest-thread `cpu_t1_pct` run render_scale=0.5 = 83.33 (limit <= 90) 
- PASS busiest-thread `cpu_t1_pct` run shadow_scale=2.0 = 28.03 (limit <= 90) 
- PASS busiest-thread `cpu_t1_pct` run dof=on = 68.85 (limit <= 90) 
- PASS busiest-thread `cpu_t1_pct` run char_pbr=2 = 56.31 (limit <= 90) 
- PASS memory `mem_mb` run base = 1229.03 (limit <= 8000) 
- PASS memory `mem_mb` run render_scale=0.5 = 1308.85 (limit <= 8000) 
- PASS memory `mem_mb` run shadow_scale=2.0 = 1311.84 (limit <= 8000) 
- PASS memory `mem_mb` run dof=on = 1359.50 (limit <= 8000) 
- PASS memory `mem_mb` run char_pbr=2 = 1379.91 (limit <= 8000) 
- PASS load-time `load_s` run base = 26.00 (limit <= 90) 
- PASS load-time `load_s` run render_scale=0.5 = 30.00 (limit <= 90) 
- PASS load-time `load_s` run shadow_scale=2.0 = 16.00 (limit <= 90) 
- FAIL load-time `load_s` run dof=on = 134.00 (limit <= 90) 
- PASS load-time `load_s` run char_pbr=2 = 14.00 (limit <= 90) 
- PASS exe-size `exe_mb` run base = 258.81 (limit <= 500) 
- PASS exe-size `exe_mb` run render_scale=0.5 = 258.81 (limit <= 500) 
- PASS exe-size `exe_mb` run shadow_scale=2.0 = 258.81 (limit <= 500) 
- PASS exe-size `exe_mb` run dof=on = 258.81 (limit <= 500) 
- PASS exe-size `exe_mb` run char_pbr=2 = 258.81 (limit <= 500) 
