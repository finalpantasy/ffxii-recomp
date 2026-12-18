# Display and presentation options

## Ultrawide (21:9, 32:9)

Already handled by `src/overrides.cpp` (hooks 0x1DD120 display aspect and 0x1D8B20 fade quad;
`FFXII_ASPECT=retail` turns both off). History: `open-issues.md`, "Ultrawide".

Checked 2026-12-17 in hidden windows from save 029:

| Window | Screen | Result |
|---|---|---|
| 2560x1080 | field | wider view (Hor+), nothing stretched, minimap and party list in the centred 16:9 column |
| 2560x1080 | party menu, world map | centred 16:9 with black side bars, not stretched |
| 3840x1080 | field | same as 21:9, correct proportions |

Movies are pillarboxed at 16:9 (checked 2026-12-15, `open-issues.md`).

Left as is, on purpose: HUD and menus stay in the 16:9 column. They are authored for 16:9.

Not verified: a real 21:9 or 32:9 monitor (this PC has a 16:9 one). The game's fullscreen
mode list keeps only 59/60 Hz modes (0x1DD420), so a mode listed only at a higher refresh rate
is not offered in fullscreen; borderless and windowed are not affected.

The matrix of 2026-12-18 ran 21:9 and 32:9 with D3D11 and Vulkan: no FATAL, same layout.

## How it was checked (2026-12-18)

Hidden, muted runs from save 029 at 1920x1080 and 60 fps: the start spot (map 215) and
Dalmasca Westersand (`--map 0EC:0`), field shot then party menu. No FATAL. With
`FFXII_D3D_DEBUG=1 FFXII_D3D_RECORD=1` the debug layer reported no errors, only two
warnings (no sampler in slot 0, no render target in slot 1) that also appear with all
options off. With every option off the new build matches a build without these changes
that has the same `ffxii_recomp.ini` (desert party menu 59 dB PSNR; field differences
are animation).

## Battery saver

`--battery-saver auto|on|off`, ini `BatterySaver`, launcher Picture card; default auto
(on while Windows reports battery power; `FFXII_POWER=battery|ac` fakes it for tests).
Active: FrameLimit 30, low game effects, port extras off (sharpen, interpolation,
character shading, draw distance), shadow scale 0.5, supersampling off. GameSetting.ini
keeps the player's values. An explicit `--fps` keeps the 60 fps game mode (the saver
would otherwise run the game about 30% fast); then only effects are lowered.

| Saved ini / flags / power | Result (FPS overlay) |
|---|---|
| FrameRate 120, auto, AC | no saver, about 118 fps |
| FrameRate 120, auto, battery | saver, 30.0 fps, 59.9 ticks/s |
| same, `--battery-saver off` | no saver (flag wins) |
| BatterySaver off, battery | no saver |
| BatterySaver on, AC | saver, 29.9 fps, 60.0 ticks/s |
| BatterySaver on, `--battery-saver auto`, AC | no saver (flag wins) |

A crash found and fixed here: `FFXII_D3D_INTERP=0` still turned interpolation pacing on and
crashed in the NVIDIA driver (SwARc patch 0101). Gaps: no real laptop, read once at start
(unplugging later changes nothing), no Config row or live switch, power draw not measured.

## Sharp text

`--hd-text on|off`, ini `HdText`, launcher toggle; default off (SwARc patches 0100, 0102).
Redraws the game's font atlases with Catmull-Rom sampling. The difference is modest, most
visible at 4K. Ini on plus `--hd-text off` draws the original. No Config row and no live
switch. One load with it on hung; two reruns and the whole matrix did not.

## Draw distance (experimental, no visible effect)

`--draw-distance K`, ini `DrawDistance`, 1 to 4. The far plane does move (1000 to 4000 at
4x), but no difference was seen in map 215, Golmore or the desert, so it is not in the
launcher. Objects and detail levels are hidden by other code; finding it (actor radius,
`PLODLevel`) is the open step. K=1 installs no hook.

## Vulkan against D3D11

Party menu and world map match (world map pixel-identical in one pair); field differences
are animation. Sharp text, ultrawide and the battery saver run the same on both.
Not compared: MSAA, HDAO, depth of field, glare, soft particles, self-shadows, movies,
interpolation.

## Open: characters drawn without heads

Seen 3 times: twice under Vulkan, once under D3D11 (battery saver, 2560x1080), each time
while the PC was busy and loading was slow (minutes in the Vulkan cases). Follow-up on
2026-12-18: 36 loads of the start spot, 18 on the build from before this work (3cc3037)
and 18 with it, started alternately: default settings on D3D11 (8 at once, then 6 on
4 cores), the failing shot's low effects (6 on 2 cores, then 8), and the same under
Vulkan (8 on 4 cores). No missing head in any shot. So it is still not known whether it
is old or new, and there was nothing to bisect. These loads took 20-35 s, not minutes,
so they did not recreate the original conditions.

## Battle and 120 fps (2026-12-18, merged build 31bc41d)

Dalmasca Westersand, `--map 0EC:0 --fps 120`, walking into a hyena with gambits on, sharp
text on and off: 116-120 fps at 59-60 ticks per second on the overlay, no FATAL. Names,
HP, action names and the combat log draw correctly; the action gauges look the same with
sharp text on and off.

## Not covered

Live switching (only the
existing launcher and ini/CLI paths), real ultrawide or laptop hardware.

## Frame-time cost

`ffxii-dev bench` (preset party, Golmore, 800x600 low settings, limit 120, 15 s, 2 runs
each), new build against the earlier one, while other games and a compile were running
(both about 40 fps, so only the comparison means anything):

| Options on the new build | Mean fps (earlier build / new) | Frame p50 ms |
|---|---|---|
| all off | 40.6 / 41.9 (+3%) | 24.32 / 24.22 |
| sharp text, draw distance 4x | 43.1 / 42.0 (-2.5%) | 25.48 / 24.74 |

Both are within run-to-run noise. Not benchmarked: Vulkan, 60 fps, high resolutions, where
sharp text has more work.
