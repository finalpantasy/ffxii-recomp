# New rendering effects (D3D11 path), 2026-12-18

SwARc `win32/post_fx.cpp` and `win32/hdr.cpp`; options in `src/render_fx.cpp`.
Every effect is off by default. With all off, no game state is touched.

| Effect | ini key | CLI flag | State |
|---|---|---|---|
| Ambient occlusion (GTAO) | `AmbientOcclusion` 0/1/2 | `--ao original\|gtao\|high` | Works; needs the game's Ambient Occlusion setting on. Mainly shading under feet and in corners |
| Ground haze | `VolumetricFog` | `--fog off\|on` | Works; subtle in Westersand by day. Uses the game's own fog colour and range |
| Light shafts | `LightShafts` | `--light-shafts off\|on` | Works; visible when facing the sun |
| Drifting clouds | `Sky` | `--sky off\|on` | Works; clearly visible |
| Water reflections | `Reflections` | `--reflections off\|on` | **Built, never seen working** (below) |
| HDR10 output | `HDR` 0/1/2 | `--hdr off\|on\|force` | Runs; not yet seen on an HDR display. Applies at the next start |
| Temporal upscaling / DLSS | | | Blocked: `temporal-upscaling.md` |

`--hdr-paper N` and `--hdr-peak N` (ini `HDRPaperWhite`, `HDRPeak`) set the nits.
The options are also in the launcher (Graphics tab, "New effects") and the in-game Mods menu.
The graphics Config page is full, so they have no Config rows.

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

## Reflections: what blocks verification

The mask is filled by the six pixel shaders that sample `RefractionSampler`
(3af9183b..., 5af8e772..., 69d6f929... among them). They load, but none drew on gil_a01,
dst_b01, dst_c01, grm_a01, bog_a01, mrm_a01 or rwf_a01, including views with visible water.
That water is drawn by other shaders, which are not yet identified. Next step: dump the draws
of one water view and add those shaders to the water set.
Polished floors are not done: nothing in the frame says which surfaces are glossy.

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
| Westersand by day, 1920x1080, D3D11 debug layer on | Every effect and value; no fatal, no debug messages |
| Rabanastre street | Every effect and value; no fatal |
| Golmore Jungle | Every effect and value; no fatal |
| 2560x1080, 120 fps | Every effect and value; no fatal |
| Vulkan (DXVK), 60 fps | Every effect and value; no fatal |
| HDR forced, D3D11 with debug layer, and Vulkan | Runs; no fatal, no debug messages |
| `--fog off` over ini `VolumetricFog = 1`, and `--fog on` over 0 | The flag wins (checked by the pass log) |
| Launcher, Graphics tab | Shows the values saved in the ini |
| Mods menu (F5) | Toggling clouds changes the picture at once and saves to the ini |
| All off | No pass runs and no shader is swapped; no comparison build had the viewer |

Found and fixed by these runs: GTAO darkened the whole ground when the camera tilted up; clouds
were painted into Golmore's dark canopy.

Not tested: a staged battle; reflections on any water (see above); HDR on an HDR display; Config
menu rows (the page is full, so there are none); fps cost under a quiet machine.
