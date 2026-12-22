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
the bound targets change scale). Correction (12-18): retail rebuilds the atlas live, not only
at start; since 12-18 every Shadows change applies at once (see "Live render options" below).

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
**TAA choices (2026-12-22).** The row now has six choices: 4 is "TAA" and 5 "TAA + Sharpen". Both keep the game
value on SMAA 1x (`AaGame`), are saved as `TemporalAA` and call SwARc `motion::SetTaa` at once. `--taa on|off`
overrides. See `temporal-upscaling.md`.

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

## Where shadow softness comes from, and Shadow Sharpness (12-16)
Ultra looked close to Medium because the scaled atlas never narrowed the filter of the ground
shadows. Findings:
- The shaders are a modified Microsoft CascadedShadowMaps11 sample. `FFXII_D3D_DUMP_SHADERS=1`
  (SwARc 0072) writes every created shader blob as `sh-<stage>-<hash>.dxbc` in the run folder; the
  system `d3dcompiler_47.dll` `D3DDisassemble` reads them, names included (c6691: 207 shaders).
  All 30 pixel shaders that read `g_txShadow` take `SceneWideParameterConstantBuffer` as cb1, the
  1520-byte block. Named fields: 0x520 `mShadowColor`, 0x540 `m_fShadowMinBorderPadding`, 0x544
  `MaxBorderPadding`, 0x548 `m_fShadowCascadeBlendArea` (0.1), 0x54C `m_fShadowBiasFromGUI`
  (0.0002), 0x550 `m_fShadowPartitionSize` (1/3), 0x554 `m_fShadowTexelSize`, 0x558
  `m_fShadowNativeTexelSizeInX`, 0x55C `mShadowDecayDistance` (10), 0x560 `mShadowEnableDecay`,
  0x564 `shadowLevel` (int, 4 at High), 0x568 `iShadowCascade_selection`, 0x56C
  `iShadowBlend_between_cascade`, 0x5A8-0x5B4 `m_i{Map,Chr}PCFBlurForLoop{Start,End}` (-1, 4),
  0x5B8 `mMapEnableHeightFade`, 0x5C0 `mMapShadowValueLerpMin` (0.65, how light a shadow is),
  0x5D0-0x5DC fade speeds and ranges.
- Filter: Poisson-disk taps, offsets from the shader's immediate table times (0x558, 0x554). The
  tap count is the table entry at `shadowLevel * 3 + clamp(PCFEnd - cascade, 2, 4) - 2`: 4, 7 or 13
  taps (1 at level 0 on the nearest cascade), with an early out when the first 4 agree. 0x554 and
  0x558 are used for nothing else; `shadowLevel` only picks the table row. `g_txChrAlpha` (the RGBA8
  atlas target) adds a blocker-height fade on top.
- The block is uploaded four times a frame: once with the atlas size at 0x168 (shadow casting)
  and three times with the screen size (1920,1080) there, which are the passes that draw the ground
  shadows. The 0071 fix only matched the first, so at x2 the ground kept 1/1024 texel spacing and
  the same blur in world units. Overrides on the first copy (c6693-c6699) changed nothing visible;
  on all copies (c6700) they did.
- SwARc 0072 finds the atlas height in the screen-size copies from 0x554 = 1/h and 0x558 = 1/3h
  and scales them too, using the scale the newest atlas was created with. Ultra is now visibly
  sharper than High (c6701 against c6702). The texel-constant test of c6688/c6689 hit only the
  casting copy, which is why it showed no change.
- **Shadow Sharpness** (main Config page, borrowed id 0x26, `ShadowSharpness` in
  `ffxii_recomp.ini`, `--shadow-sharpness 0|1|2`, `FFXII_D3D_SHADOW_SHARP`): Original; Sharp halves
  0x554/0x558; Sharpest also sets `shadowLevel` to 0. Applies at once through
  `g_shadow_sharp_live`. Shots at High: c6702 (Original), c6704 (Sharp, before Sharpest also
  halved the radius), c6705 (Sharpest), c6706 (Ultra + Sharp). Sharp and Sharpest at Ultra show
  some stair-stepping on the edges. Menu: c6709 shows the row, its help line and choices, and
  stepping it logged sharpness 1 and 2 and wrote the ini. c6710 loaded Sharpest
  (half radius plus one tap) from the ini at start: crisp edges without the stair-stepping. c6711
  changed it to Sharpest in the menu mid-game: the next field shot had the crisp edge at once.
- `FFXII_D3D_SHADOW_POKE="1380i0,1472f0"` (research only) overwrites fields of every copy by
  decimal offset, `i` int or `f` float; it acts only while the atlas is scaled or Sharpness is on.
- Shadow Distance, still open: the cascade matrices are at the start of the block and 0x548 is
  the cascade blend width; the split distances are not found yet.

Soft (value 3, SwARc 0073): doubles the Poisson spread (0x554 and 0x558 x2). With Ultra shadows
(atlas x2, whose texel constants 0071/0072 halve) that gives High's world-space blur at twice the
resolution: soft edges without High's stair-stepping. Owner feedback 12-16: the soft edge looks
better than the sharp ones, so Soft + Ultra is the suggested high-end setting. Shots: c6720
(High, Original), c6731 (Ultra, Original), c6732 (Ultra, Soft); crop in
`build/compare/shadow-soft.png`. `--shadow-sharpness 3` sets it from the command line.

## Resident text tables must not grow (2026-12-16)

`menu_command.bin` and `help_menu.bin` are loaded at boot by the request runner 0x1A0CF0 into a buffer whose size (request +0x110) is preset to the original file size rounded up (0x16C0 for the English menu_command, 5,800 bytes). The mods Read hook clamps to that length, so a rebuilt file that is longer loses its tail, and strings past the buffer read the next heap block ("Graphical Qua" plus garbage). `St2Build` now falls back to a compact layout (shared tails and duplicates) when the normal layout is too long, and `fps_menu.cpp` `RebuildFitting` drops replacements from a fixed order until the file fits, logging each one it leaves as in the game. English menu_command now rebuilds to 5,788 bytes; help_menu cannot fit any of the six added help lines, so those stay as in the game. A cleaner fix would find the requester that presets +0x110 and enlarge it.

Heap-served text (2026-12-16): `RebuildFitting` no longer loses the strings it drops. Each dropped key goes to `config_rows::ServeText(table, key, text)`, which encodes the text, allocates it on the guest process heap and records it. `PatchResidentText()` then rewrites that string's u32 offset slot (relative to the base at 0x1F83530; table header 0x2F973C0 + 8t, presence 0x2EC3D80 + 8t) so it points at the heap copy. It runs at BuildPage, at the GetWrap hook and every frame from the FOV frame hook, because the tables can reload. The base u64 reads 0 in the recomp, so the offsets are plain guest addresses and a served string must sit below 4 GB (it logs "out of the text base's reach" otherwise); an early check that skipped a zero base left the labels blank in run pcf1. In the desert runs pb0-pb20 the English menu_command served `s 243` and `s 239` from the heap, and help_menu served all eight added help lines, which were missing before. Run pcf2 shows the Black Bars and Character Shading labels and the Character Shading help line.

## Minimum and Maximum at the ends of quality ladders (2026-12-17)
Owner rule: every quality ladder tops out at the same word, so the highest step of a word ladder
reads "Maximum" and its lowest step "Minimum". An "Off" choice stays "Off"; then the lowest real
level is the one named Minimum. Number choices (16x, 200%, 240 FPS, MSAA 8x) keep their numbers.
- Graphical Quality (row 1): Minimum, Medium, Maximum (game values Low, Medium, High).
- Water Shader (row 0xD): Minimum, High, Maximum (Low, High, High with the replacement water
  shader, `analysis/water-shaders.md`).
- Shadows (row 0xF): Minimum (256 x 256), Low, Medium, High, Maximum (4096 x 4096); was Lowest/Ultra.
- Character Shading (main page): Off, On, Maximum; label `s 230` (empty in retail
  `menu_command.bin`, checked by reading the US file's string table: `s 225`-`s 242` are empty),
  served like the other added strings. The retail "High" (`s 291`) is left alone, since the
  Shadows row still uses it for a middle step.
- Done in the value-text hook 0x23B530 (`TierWord` in `src/config_rows.cpp`), so the game,
  ini and CLI values are unchanged. Words follow `FFXII_LANGUAGE` (Minimale/Maximale,
  Minimal/Maximal, Mínima/Máxima, Minima/Massima). The launcher's shadow names and top preset
  read Minimum/Maximum too.
Verified (hidden, muted, runs mx1/mx2): Graphical Quality Minimum and Maximum, Water Shader
Maximum, Shadows Maximum (4096 x 4096), Character Shading Maximum; no FATAL.

## Live render options (2026-12-18)
Shadows, HDR and Frame Interpolation now change without a restart, from their menu rows, the
launcher/ini path and the dev port (`ffxii-dev opt <IniKey> <value>`: ShadowScale 0.5|1|2,
RenderScale 0.5-2, HDR 0|1|2, Interpolation 0|1; it calls the same functions as the rows).
- **Shadows.** The shadow object (made by 0x1F0850, global 0x1F82EA8) rebuilds its atlas on the
  next shadow update 0x1F0AD0 when byte +0xAFE is set: it flushes the renderer, resizes both cascade
  targets through 0x1EEE80 to 3 * [+0xB00] x [+0xB04], copies the size to +0x844/+0x848 and clears
  the flag. The retail Shadows step asks for it the same way (0x1EF520, from 0x1D4A1E), so the
  retail row was live already. `SetShadowScale` (`src/config_rows.cpp`) sets the flag with the
  current size; SwARc creates the new textures at the new scale, and `PatchConstants` follows the
  newest atlas.
- **HDR** (SwARc 0161). With `hdr::g_live` (set by `render_fx::ApplyIni`) every flip swap chain is
  10-bit from the start, so a switch is `SetColorSpace1` plus the PQ pass, with no ResizeBuffers.
  `FFXII_HDR_LIVE=0` keeps the old start-only chain.
- **Frame Interpolation** (SwARc 0162). `g_interp_live` switches at the end of a present: on, two
  deferred contexts get the immediate context's whole state and dynamic buffers are seeded from
  their kept shadows; off, the presenter finishes, the main list runs and its state goes back to
  the immediate context. Only at 60 fps or less, as before. `--interp-no-pace` and a bare
  `FFXII_D3D_RECORD` keep the fixed start-only setup.
- **Render Scale above 100% stays a next-start setting.** It works by making the game's resolution
  k times the window, and the game never rebuilds its swap chain or screen-sized targets at run
  time: storing a new mode index (0x1DC920, display object from 0x1DDAB0: mode list at +0x28,
  windowed index +0x24, fullscreen index +0x38) or rewriting Resolution/WindowSize and posting the
  app's display event 5 (0x7A03D0) changed nothing (render-fx exe, 1280x720 windowed). A live
  version would have to resize the swap chain and every screen-sized target behind the game.
  0.5-1.0 was live already.

Verified (hidden, muted, 1280x720, Dalmasca Westersand, `lanes/live-render-run`):
- run3, game running, field then a battle (Attack and Lunge actions counted): each option switched
  6 times in each place, interpolation 6 on and 6 off; frames 4,126 to 8,081; no FATAL.
- run4, the same with `FFXII_D3D_DEBUG=1` and without interpolation: no FATAL, and the debug layer
  printed only the 6 frame-0 warnings every start prints.
- run5 (`FFXII_DUMP_BLENDED=1`): blended frames after switching interpolation on at run time,
  twice, show the whole scene.
- Same-frame pairs (paused; a second shot of the unchanged scene is the noise floor, 0.81% of
  pixels changed): ShadowScale 2 changed 3.0% and 0.5 changed 4.3%, on ground-shadow edges and
  self-shadowing; RenderScale 0.5 changed 17.7% (floor 0.74%); HDR Force changed the whole frame.

Not verified: HDR on an HDR display (this PC's display is SDR; only Force was seen), clicking the
rows in the menu (the dev port calls the same setters), GPU cost of the 10-bit chain. Interpolation
with the D3D debug layer was not tested: the process ends without a message within about 600 frames
even on the unmodified exe (render-fx build) when started with `FFXII_D3D_DEBUG=1 --interp`.

### Game settings changed at run time (2026-12-18)

`ffxii.settings.set` (Luau) and the dev port `opt` used to store Shadow, Quality, MSAA, Post AA,
Anisotropic and Water values without applying them. `src/settings_runtime.cpp` now queues the
change and, on the game thread, repeats the steps the retail Config page runs after its setter
(0x1D1660: Shadows 0x1D49C1, MSAA 0x1D4A3D, Post AA 0x1D4A8A, Quality 0x1D4B7D through
0x1D5120). Quality first resets the stored value so the preset fill 0x1DE4F0 does not return
early. Checked with stepped screenshots: Shadow and Quality change live with no fatal. MSAA is
not checked visually, and draw distance far-horizon is not checked.
