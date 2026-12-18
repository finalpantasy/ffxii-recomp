# New rendering effects (D3D11 path), 2026-12-18

SwARc `win32/post_fx.cpp` and `win32/hdr.cpp`; options in `src/render_fx.cpp`.
Every effect is off by default. With all off, no game state is touched.

| Effect | ini key | CLI flag | State |
|---|---|---|---|
| Ambient occlusion (GTAO) | `AmbientOcclusion` 0/1/2 | `--ao original\|gtao\|high` | Works; needs the game's Ambient Occlusion setting on. Mainly shading under feet and in corners |
| Ground haze | `VolumetricFog` | `--fog off\|on` | Works; subtle in Westersand by day. Uses the game's own fog colour and range |
| Light shafts | `LightShafts` | `--light-shafts off\|on` | Works; visible when facing the sun |
| Drifting clouds | `Sky` | `--sky off\|on` | Works; clearly visible |
| Water reflections | `Reflections` | `--reflections off\|on` | Works in Garamsythe Waterway (grm_a02, grm_b01); subtle (below) |
| HDR10 output | `HDR` 0/1/2 | `--hdr off\|on\|force` | Runs; not yet seen on an HDR display. Applies at the next start |
| Temporal upscaling / DLSS | | | Blocked: `temporal-upscaling.md` |

`--hdr-paper N` and `--hdr-peak N` (ini `HDRPaperWhite`, `HDRPeak`) set the nits.
The options are also in the launcher (Graphics tab, "New effects") and the in-game Mods menu.
The graphics Config page is full, so they have no Config rows.
Test variables take numbers, not words: `FFXII_FX_AO|FOG|SHAFTS|SSR|SKY`, and `FFXII_HDR=0|1|2`
(there is no `FFXII_FX_HDR`).

## How it hooks the frame

- GTAO replaces the game's HBAO pixel shader (6266DDC7A09FA1C7).
- Haze, shafts, reflections and clouds are one pass drawn before the first YEBIS post pass
  (526C11076835A665), so bloom and tone mapping apply to them. Scene depth is taken from the
  two-target world pass; fog and sun constants from the world shaders' `$Globals`.
  The first world draw of a frame has fog off, so constants are sampled from several draws.
- World up is -Y.
- HDR: 10-bit flip swap chain, BT.2020 PQ pass last before Present. The scene itself is 8-bit,
  so this lifts highlights and restores no detail. The game asks for an 8-bit view of the back
  buffer and quits if refused, so that view takes the buffer's format.
  On an SDR screen, `force` looks washed out; that is the PQ encoding.

## Reflections: which water counts

The mask redraws every draw whose pixel shader samples `RefractionSampler` or `WaterBgSampler`.
The second is the Garamsythe Waterway's water (map 0x138 grm_a02 and 0x13E grm_b01); the first
set drew on none of the maps tried. The mask shader is compiled to match each water shader's
inputs, because one fixed shader failed D3D11's stage-linkage check (error 343) and drew nothing
valid. Checked with `debug=2` in `FFXII_FX_CONTROL`, which tints the mask cyan.

- grm_a02: clear on the sloped channel (camera pitch 7, distance 10). grm_b01: faint.
- Hair over water is part of the mask, because hair does not write depth.
- Sloped or churning water is skipped (SwARc 0163, 2026-12-18): the surface normal comes from
  depth taps 3 pixels out on both sides, only level water (within about 10 degrees) with matching
  normals on both sides reflects, and bright foam keeps its own colour. Before this, the pool under
  the grm_a02 falls showed jagged glassy triangles and a mirror over the white water.
- Other maps tried for water (0x1CF, 0x1F1, 0x0EC, 0x0A7, 0x240, 0x07C) showed no
  open water from the arrival point.
- Polished floors are not done: nothing in the frame says which surfaces are glossy.

## Gaps

- The passes run on the immediate context only, so they are off with `--interp`.
- Clouds are drawn only over bright, not green, sky pixels, so night skies get few or none.

## Cost

GPU time of each added pass (`FFXII_FX_TIMING=1`, timestamp queries, median of 60-frame averages,
8x MSAA, viewer in Westersand). Other test games were using the same GPU, so allow about 0.1 ms.

| | 1920x1080 | 3840x2160 |
|---|---|---|
| Game's own ambient occlusion (baseline) | 0.21 ms | 1.1 ms |
| GTAO / GTAO High, instead of it | 0.26 / 0.56 ms | 1.5 / 4.0 ms |
| Ground haze alone | 0.10 ms | 1.1 ms |
| Light shafts alone | 0.46 ms | 1.1 ms |
| Clouds alone | 0.28 ms | 0.6 ms |
| Reflections alone (no water drawn: the fixed overhead) | 0.20 ms | 1.3 ms |
| Haze, shafts, reflections and clouds together | 0.43 ms | 2.2 ms |
| HDR pass | | 0.1 ms |

`ffxii-dev bench` could not measure these: with three other test games running, runs with an
effect on were faster than runs with it off, and three runs timed out in the boot movie.

## Test results, 2026-12-18

Scripted, hidden, muted; effects toggled on a held camera. Characters and particles move between
shots, so pictures were compared by eye. Pictures stay local (game content):
`A:\AI\ffxii-win\lanes\render-fx-run\matrix`.

| Run | Result |
|---|---|
| Westersand by day, 1920x1080, D3D11 debug layer on | Every effect and value; no fatal, no debug errors |
| Rabanastre street | Every effect and value; no fatal |
| Golmore Jungle | Every effect and value; no fatal |
| 2560x1080, 120 fps | Every effect and value; no fatal |
| Vulkan (DXVK), 60 fps | Every effect and value; no fatal |
| HDR forced, D3D11 with debug layer, and Vulkan | Runs; no fatal, no debug errors |
| Staged battle (sav_a01), every effect on plus forced HDR | About 3,600 actions; no fatal, no debug errors |
| All off against a build from before the effects (Rabanastre, same camera) | Differences no larger than between two shots of one build (mean 0.22 to 0.89 of 255) |
| Water, grm_a02 and grm_b01 | Reflections appear; mask covers the water |
| `--fog off` over ini `VolumetricFog = 1`, and `--fog on` over 0 | The flag wins (checked by the pass log) |
| Launcher, Graphics tab | Shows the values saved in the ini |
| Mods menu (F5) | Toggling clouds changes the picture at once and saves to the ini |
| All off | No pass runs and no shader is swapped |

Found and fixed by these runs: GTAO darkened the whole ground when the camera tilted up; clouds
were painted into Golmore's dark canopy.

The debug-layer results above are from 2026-12-18 after a fix. Before it, debug messages printed
only while frame recording was on, so earlier "no debug messages" results checked nothing. The
runs still log warnings (severity 2): missing render target slot 1, missing sampler slot 0, a
query restarted before it was read (source not checked), and, from the scene pass, a constant
buffer smaller than declared at slots 2 to 4. The first two also appear with every effect off.

Not tested: HDR on an HDR display; fps cost under a quiet machine; Config menu rows (the page is
full, so there are none); the reflection cost with water on screen.
