# Config > Graphics Settings: where rows come from

Code: `src/config_rows.cpp` (rows, hooks, ini), `src/fps_menu.cpp` (text patching).

## Mechanism (retail, VA absolute)
- The page is built by 0x23BD40 from a static table at 0x914710: 24 slots (0x18, hard-coded loop at
  0x23BFC0-0x23C053) of 5 dwords `[id, kind, caption, label id, help id]`. The slot count cannot grow
  without a relift, so new rows REUSE slots whose rows are unused. Slot index == row id.
- Kind 2 with caption 0x10 is an option row (value cycles through a count). Counts are in the choice
  table at 0x914900 (36 bytes per row id, count first).
- Row handlers are keyed by row id (ids 1..0x17): step 0x17DB90 (ecx=id, edx=value, r8 = direction),
  get 0x17E070, set 0x17E540, value text 0x23B530 (r8 = output buffer, one-byte game charset).
- Label string id = 1000 + index in `menu_command.bin`; help id = 3000 + index in `help_menu.bin`.
  Free entries used: label 0x506 (s 286), 0x507 (s 287), 0x50C (s 292, was Display Adapter);
  help 0xCE8 (s 304), 0xCE9 (s 305), 0xD0B (s 339). Strings are replaced by `text::Rebuild`.
- Widget 0x23B6F0: row at +0xC0, value +0xC4, disabled flag +0x1CC (event 0x2CA2 sets, 0x2CA3 clears).

## How rows are added
`BuildPage` hook (0x23BD40) rewrites slots 2, 3, 4 and their choice counts, then runs the original.
Step/Get/Set/Text hooks serve those ids and delegate every other id to the original. A hook that
replaces a function without calling the original MUST pop the return address (`c.rsp += 8`), or the
stack cookie check fails (C0000409).

Rows: id 2 FPS Overlay (`FpsOverlay`), id 3 Render Scale (`RenderScale`), id 4 Renderer (`Renderer`).
Values go to `<exe dir>/ffxii_recomp.ini`; at start `ApplyIni()` turns Renderer and FpsOverlay into
`FFXII_RENDERER` / `FFXII_FPS_OVERLAY` unless set already (CLI flags set the same env, so they win).

## Gotcha: row id 4 starts greyed
With one display adapter (0x17FDA0 returns 1) the page sends the disable event stored at 0x914CB0 to
the widget of row 4 (Display Adapter). The enable event is at 0x914CC0. `BuildPage` copies the enable
event over the disable one, so row 4 is usable. The page mask at [page+0x720] stays 0.

## Verified (hidden, muted, 800x600 run)
All three rows show, cycle and write their ini keys; help text shows; Display Buffer toggles
Double/Triple (original handler); no FATAL. A saved `Renderer = vulkan` reached the renderer start.

## Shadows row: Lowest and Ultra (2026-12-16)
Retail row 0xF (Shadows) has three choices, Low/Medium/High (512/1024/2048 tiles; the atlas is
3 tiles wide: 1536x512, 3072x1024, 6144x2048, made at start by the generic texture-create
0x61FDA0, caller 0x6200E8). `BuildPage` raises its choice count to 5 and the Step/Get/Set/Text
hooks map the shown value: 0 Lowest (game Low, atlas x0.5), 1-3 the retail choices (retail
localized labels), 4 Ultra (game High, atlas x2). The game setting stays 0-2; the scale is
`ShadowScale` in `ffxii_recomp.ini` and reaches SwARc's D3D11 layer as `FFXII_D3D_SHADOW_SCALE`
(patch 0067; `--shadow-scale K`, 0.5-4, overrides). The row does not wrap at its ends, so every
change of the game value is one retail step the original step function makes. The layer scales
2D render/depth textures shaped like the atlas (W = 3H, H in 512/768/1024/2048, 1 mip, 1 layer,
1 sample; clamped to 16384) and the viewports and scissors set while one is bound (re-sent when
the bound targets change scale). Retail builds the atlas only at start, so every Shadows change
applies at the next start, as before.

Verified (hidden, muted): the row shows "Ultra (4096 x 4096)" and "Lowest (256 x 256)", stays at
the ends, writes `ShadowScale` (c6505); restarts made 768x256 at Lowest (c6506) and 12288x4096 at
Ultra (c6507); character shadows sit in the same place at 0.5x, 1x and 2x (c6501-c6504), no
FATAL. The visible gain is small, because the game blurs its shadows; GPU cost not measured.

**Missing shadow at x2, fixed (SwARc 0071, 12-16).** At x2 (Medium x2 or High x2) on the Ogir-Yensa
Sandsea (map 0xE3, `tools/storyrun`-style warp, `coverage-run/shadowshot.sh`) the center party
member's ground shadow was gone while the others drew; x1 and x0.5 were fine. The atlas itself held
the silhouette (render-target dump c6674). `FFXII_CBSCAN=1` found the cause: the 1520-byte
shadow-receiving constant buffer holds the atlas size in pixels, (3072, 1024) at 0x168, and texel
sizes at 0x540 (1/h), 0x544 (1 - 1/h), 0x554 (1/h) and 0x558 (1/w) (c6676, c6677 dump of the whole
buffer). The layer now rewrites those five values for the scaled atlas on every constant-buffer
upload of that size (`shadowscale::PatchConstants`, also on the interpolation blend worker's copy),
only when 0x168 holds a retail atlas size. Verified: Medium x2 (c6678), High x2 (c6679) and Medium
x0.5 (c6680) all draw every party shadow, 0 FATAL; the comparison images are
`build/compare/shadows-zoom-fixed.png` (local).


## Post-Process AA row: sharpening (2026-12-16)
Retail row 0x13 (Post-Process Anti-Aliasing) has FXAA and SMAA 1x. `BuildPage` raises its count
to 4 and the hooks show 0 FXAA, 1 SMAA 1x (retail labels), 2 "FXAA + Sharpen", 3 "SMAA 1x +
Sharpen"; the game value is the choice mod 2. Each step flips the game value, so the hook makes
one retail step from the game value toward the new one (back when it falls), which applies it.
The strength is `Sharpen` in `ffxii_recomp.ini` (0 off, menu on = 0.5 or the last strength the
ini held) and reaches SwARc as `g_sharpen_live` at once, or as `FFXII_SHARPEN` at start
(`--sharpen S`, 0-1, overrides). SwARc patch 0068 (`dxgi.cpp`, `SharpenDraw`) runs contrast-
adaptive sharpening (after AMD FidelityFX CAS) on the back buffer right before the fps overlay
and each host Present (all four present paths, interpolation included): it copies the back
buffer to a texture and draws one fullscreen triangle under its own `ID3DDeviceContextState`,
so the game's pipeline state is untouched. The shader is compiled at first use with
`d3dcompiler_47.dll`; if that fails the pass logs once and stays off. The HUD is sharpened too.

Verified (hidden, muted, 1024x768): strength 1 against 0 on the same save gives visibly
crisper characters and foliage with unchanged colours (c6620/c6621, PNG 1.74 MB against 1.43);
the row cycled SMAA 1x, FXAA + Sharpen, SMAA 1x + Sharpen, FXAA and back, switching the pass
on and off live (c6622); a restart with `Sharpen = 0.5` showed "SMAA 1x + Sharpen" and ran the
pass (c6623); no FATAL. Not measured: GPU cost (one 3x3 pass). On the Vulkan (DXVK) path the pass also runs: c6635 logged `sharpen: pass ready` at strength 1.00 and the frame came out sharpened with correct colors.
## Gaps
- FPS Overlay and Renderer apply at the next start: SwARc `dxgi.cpp` reads `FFXII_FPS_OVERLAY` once
  into a static; a live toggle needs that one-line change in SwARc.
- Row labels and help lines of the added rows are translated for French, German, Spanish and Italian (`MenuStrings(lang)`, `HelpStrings(lang)`; the language is the `test_battle/<lang>` folder of the file being patched). Other languages keep English. The main-page rows were checked in all four languages (c6638-c6641, `FFXII_LANGUAGE=french` etc., accents drawn correctly); the Graphics-page labels were checked in French (c6648/c6649, `tools/storyrun/grmenu.sh`). Value words the recomp writes itself (On/Off of FPS Overlay, Sharpen in the AA labels, Lowest and Ultra) follow `FFXII_LANGUAGE` through `Words()`; c6649 showed `Non` and `SMAA 1x + Netteté`. Renderer names stay as they are. A hand-edited `ShadowScale = 2` with the game's Shadows on Medium draws the doubled atlas but the row shows Medium, since Ultra is displayed only on High; the menu itself never writes that pair.

## GPU choice in the Renderer row (B19)
The game picks its GPU from `DeviceID`/`LUIDLow`/`LUIDHigh` in GameSetting.ini at start (LUID
first, then device id). Row 4 used to be Display Adapter, which set those. On a PC with more than
one GPU the Renderer row now lists every API on every GPU (`D3D11 - RTX 4090`, `Vulkan - ...`;
value = renderer * GPUs + GPU index) and writes the three settings into the live settings struct,
which the game saves to GameSetting.ini when the menu closes; it applies at the next start, as in
retail. GPUs come from host DXGI `EnumAdapters1`, without software adapters, the Microsoft basic
driver (vendor 0x1414) and repeats of the same name and device id (this PC lists its RTX 4090
twice; retail counts one GPU). With one GPU the row is plain D3D11 / Vulkan.
`FFXII_ADAPTERS_ALL=1` keeps the filtered entries, for tests.

Verified (c5470, FFXII_ADAPTERS_ALL=1): the row cycled through 3 GPUs per API, and leaving the
menu wrote DeviceID 140 and the basic driver's LUID to GameSetting.ini. At the next boot (c5471)
the game replaced that choice with the 4090, so a GPU the game does not accept cannot stick.
Not verified: a real two-GPU PC (none here).

## GPU cost of Ultra shadows and sharpening (12-16)

`tools/storyrun/gpucost.sh` (save 029 field, 1920x1080 window, render scale 1.5 so 2880x1620 inside, Shadows High, 60 fps cap) samples the game process's own SM share with `nvidia-smi pmon` for 30-40 s. Machine CPU load was about 3%; GPU-wide utilization was not usable because another program also drew on the GPU (two identical runs read 57% and 37%).

| run | shadow scale | sharpen | game SM % |
|---|---|---|---|
| c6655 | 1 | 0 | 24.4 |
| c6658 | 1 | 0 | 25.6 |
| c6656 | 2 (Ultra) | 0 | 25.5 |
| c6659 | 2 (Ultra) | 0 | 23.2 |
| c6657 | 1 | 0.5 | 24.4 |
| c6660 | 1 | 0.5 | 20.7 |

Each run swings 4-39% second by second with the scene, and the averages spread about 3 points between identical runs. Neither option moves the average beyond that, so on this card both cost under about 3% of the GPU at 60 fps. 0 FATAL in all runs. Not measured: a low-end GPU, where a 6144x2048 shadow atlas may matter more; there the Lowest choice exists.

## Where shadow softness comes from (research, 12-16)
Ultra looks close to Medium because the game softens shadows heavily, so more atlas texels add
little. Findings so far, for the planned Shadow Sharpness / Shadow Distance rows:
- Not a screen-space blur of a shadow mask. The 1920x1080 target and the three 976x544 targets
  drawn before the scene (render-target dump c6674, rt-001 and rt-003..005) are depth packed into
  green/blue, not shadow.
- Not the texel-size constants of the receiving buffer (0x540/0x554/0x558, see "Missing shadow at
  x2"): scaling them by 0.25 and by 4 at High x2 (test switch, c6688/c6689, since reverted) left
  the shadow edges unchanged.
- Next: read the DXBC of the shadow-receiving pixel shader (the draw that binds the atlas and the
  1520-byte buffer) for its filter, and check whether the RGBA8 atlas color target (format 28, next
  to the depth target) holds a pre-filtered map; other values in the same buffer (0x548 = 0.1,
  0x54C = 0.0002, 0x550 = 1/3, 0x55C = 10) are candidates for bias, cascade width and fade.
- Shadow Distance: the three cascade matrices are at the start of the same buffer; the cascade
  split distances are not identified yet.
