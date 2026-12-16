# Vulkan renderer plan (milestone 4)

Owner decision: Vulkan is the replacement graphics backend, and the original D3D11 path stays
as the correctness reference. This note records the first step (DXVK as a switchable Vulkan
backend on the Windows exe, with a parity check against system D3D11) and the plan from there
to the project's own Vulkan renderer, with resolution scaling independent of the game's buffers
and the 120 fps / interpolation recording path.

## 1. Where rendering stands (2026-12-03)

- The game is a PhyreEngine title on D3D11 feature level 11_0. It ships DXBC shaders (it imports
  only `D3DReflect` from the compiler DLL) and uses vertex, geometry and pixel shaders. A game
  thread builds packets; a render thread (0x6106A0, 256-slot command ring, command 1 runs
  0x60A410) turns them into D3D11 calls (`analysis/frame-timing.md`, "Render thread").
- Every D3D11/DXGI call goes through SwARc's guest-COM-to-host-COM forwarders:
  `platforms/win32/src/win32/d3d11.cpp` (90 forwarded methods), `dxgi.cpp` (41) and the generic
  wrapper `dxvk.cpp` (`DxvkObject`: guest vtable, host `IUnknown*`, shadowed Map memory). The
  forwarders already hold the seams the later stages need: the buffer-upload hook
  (`g_buffer_upload_hook`, used by `src/cbscan.cpp`), frame recording on deferred contexts
  (`FFXII_D3D_RECORD`), the interpolation blend context and presenter thread
  (`FFXII_D3D_INTERP`), and frame dumps (`FFXII_DUMP_FRAMES`).
- Host backends:
  - Windows exe, default: the system `d3d11.dll`/`dxgi.dll` (the reference).
  - Windows exe, `--renderer vulkan` (new): DXVK 3.1.1-228 (d9af364, the same pin as the Linux
    build), D3D11 on Vulkan.
  - Linux/WSL: DXVK native with the SDL3 window backend (lavapipe only under WSL).

## 2. Step 1: `--renderer d3d11|vulkan` on the Windows exe

- `--renderer vulkan` (or `FFXII_RENDERER=vulkan`) makes SwARc `HostD3d()` (`dxvk.cpp`) resolve
  `D3D11CreateDevice`, `D3D11CreateDeviceAndSwapChain`, `CreateDXGIFactory` and
  `CreateDXGIFactory1` from DXVK instead of the system DLLs. These four entry points are the
  only places the forwarders reach the host runtime; every other call goes through the COM
  objects they return, so the rest of the forwarder code is shared unchanged.
- DXVK is built for Windows by `tools/build_dxvk_windows.sh` (MSYS2 UCRT64 clang, lld). The DLLs
  are renamed `dxvk_d3d11.dll` / `dxvk_dxgi.dll` (meson prefix and `.def` LIBRARY lines), and
  DXVK's d3d11 links DXVK's own dxgi. Without the rename, loading DXVK's `d3d11.dll` into a
  process that already imports the system `dxgi.dll` would bind it to the system DXGI by module
  name, and DXVK's device creation would reject the system adapter.
- The exe still imports only system DLLs (it never imports DXVK). `HostD3d()` loads the pair
  with `LoadLibraryEx` from `--dxvk-dir` / `FFXII_DXVK_DIR`, else `<exe dir>/dxvk`, else the exe
  dir. The DLLs import only system DLLs and the UCRT API sets; DXVK loads `vulkan-1.dll` itself.
  CMake option `FFXII_DXVK_WIN_DIR` copies them to `<exe dir>/dxvk` after each build.
- A missing DLL is fatal. There is no silent fallback to D3D11, so a parity run cannot measure
  the wrong renderer. The log's first renderer line says which one ran: `[renderer] d3d11 ...`
  or `[renderer] vulkan (DXVK D3D11-on-Vulkan from ...)`.
- DXVK reports NVIDIA GPUs as AMD by default (`dxgi.hideNvidiaGpu`; the RTX 4090 showed up as
  vendor 1002, device 73DF). `HostD3d()` sets `DXVK_CONFIG=dxgi.hideNvidiaGpu = False` unless the
  user set `DXVK_CONFIG`, so the game sees vendor 10DE, device 2684 on both renderers, as
  GameSetting.ini's `DeviceID=9860` expects.
- The forwarders set `DXVK_WSI_DRIVER=SDL3` for DXVK native on Linux. The Windows DXVK build has
  only the Win32 window backend and stops with "Failed to initialize WSI" on any other value, so
  `HostD3d()` sets it to `Win32` when it picks DXVK on Windows. The swap chain then presents to
  the SDL window's own HWND, as the system DXGI does.
- DXVK never calls `ClipCursor` or captures input; the game's own `ClipCursor` goes through the
  SwARc HLE, which `FFXII_BACKGROUND=1` (forced by the lane run script) turns into a no-op.
- Release packaging (done 2026-12-16): builds configured with `FFXII_DXVK_WIN_DIR` carry both DLLs
  inside the exe (`src/dxvk_embed.cpp`, `.incbin`, +13 MB). When Vulkan is chosen (ini, menu or
  `--renderer vulkan`) and `FFXII_DXVK_DIR` is not set, `config_rows::ApplyIni` writes them to
  `<exe dir>/dxvk`, skipping identical files. Verified: an exe alone in a folder with
  `Renderer = vulkan` unpacked them, logged `[renderer] vulkan` and drew the field (c5472).

## 3. Parity: DXVK against the system D3D11 (2026-12-03)

Method. Same exe, same run data (Inner Ward save `FFXII_000`, 800x600 windowed, FrameLimit 60,
VSync on, MSAA off), same script, one run per renderer, launched windowless and muted through the lane
copy of `run-win.sh`. The scripts (`vulkan-run/input/parity2.txt`, `parity3.txt`) run on the game
clock (`FFXII_TEST_CLOCK=game`), so each key or pad press lands on the same 1/60 s game tick on
both renderers however fast each one boots. Frame numbers do not line up between renderers
(catch-up frames depend on host speed, and Vulkan booted 1.2-5x slower under the machine load at
the time), so the comparison is by game state: screens that hold still (save list, a field
dialog, a paused battle), compared frame against frame. `tools/framediff` (Go) gives the
changed pixels, the pixels off by more than 8 of 255, the largest channel difference, PSNR and
the bounding box of the change, plus heat maps and side-by-side images.

| Screen | D3D11 / Vulkan dump | Changed px | Off by >8 | Max | PSNR | Where |
|---|---|---|---|---|---|---|
| Save list | `dx1` 1650 / `vk2` 1500 | 312 (0.07%) | 175 | 221 | 44.0 dB | hand cursor box only |
| Title | `dx3` 600 / `vk4` 800 | 18.7% | 11.7% | 144 | 31.1 dB | animated background art only |
| Field | `dx2` 4800 / `vk3` 4350 | 5.3% | 0.5% | 90 | 46.7 dB | the two idle characters only |
| Battle, paused | `dx3` 5700 / `vk4` 6300 | 0 | 0 | 0 | identical | (pause screen) |
| Battle, live | `dx3` 1800 / `vk4` 2900 | 7.4% | 3.9% | 236 | 25.2 dB | different camera and poses |

Dumps are in `A:/AI/ffxii-win/lanes/vulkan-run/<run>/frame-NNNNNN.ppm`, logs in
`<run>/win-<run>.log` (runs dx1, vk2, dx2, vk3, dx3, vk4), side-by-side and heat images next to
them (`side-loadlist.png`, `side-field.png`, `heat-pair.png`, `reks-zoom.png`, `grid34.png`).

Boot. Both renderers boot to the title, load the save and reach the field with no fatal and no
DXVK error (the DXVK log has one harmless "unknown interface" query from the forwarders). The
Vulkan run took longer to reach each screen (title at about 55 s against 42 s, field at 88 s
against 72 s in the v2 pair). The machine was at full load from other lanes' builds and runs, so
these times say nothing about either renderer's speed.

Save list (`dx1/frame-001650` against `vk2/frame-001500`). 312 pixels differ, all inside the
24x20 box of the animated pointing hand, which is one pixel further along its bob in one dump.
Every other pixel, including the book and the text, is identical.

Field (`dx2` against `vk3`, Basch's Party Menu tutorial in the Inner Ward). The scene does not
hold still: Basch and Reks play idle loops, and two D3D11 frames of the same run differ in 1.1%
of pixels at best. Across renderers the closest pair (`dx2/frame-004800`, `vk3/frame-004350`)
differs in 5.3% of pixels (max 90, PSNR 46.7 dB), and the heat map puts all of it on the two
characters, as outlines (sub-pixel pose differences), not as shading noise. Three crops with no
character in them (the pillar strip x 280-500, the right edge x 700-800 and the dialog strip y
525-600, 0.25 Mpx together) are bit-identical: the lit world, the post-process chain (HDR, bloom,
tone map), the UI and the text come out the same through DXVK as through the system D3D11.

Title (`dx3/frame-000600` against `vk4/frame-000800`). The changed pixels fill the box of the
animated background art (x 185-638, y 75-524). Two D3D11 title frames 100 frames apart differ
just as much (18.6%), and the closest pair over 10 D3D11 and 3 Vulkan title dumps is no better
(18.4%). Outside that box (the left 185 columns, the right 162 and the bottom 75 rows) 5 pixels
differ, all on the box's border column, by at most 9.

Battle (`parity3.txt`: B through the tutorials, battle menu, Attack, target, then Start). Both
renderers reached the first enemy in the fortress corridor: an Imperial Swordsman targeting
Reks, during Basch's target-line tutorial (`battle-side.png`); the Vulkan run also dumped the
battle HUD (HP bar, minimap) at `vk4/frame-002800`. The closest live pair (`dx3/frame-001800`,
`vk4/frame-002900`) has the same camera, one tutorial page apart: its heat map
(`heat-battle.png`) lights only Reks, the swordsman, the dialog text and the Log button, while
the floor, the walls and the red target line arc are identical (a wall crop 250x200 at x 0, y 75:
2 pixels off by 1, on the crop's edge next to Reks). The battle runs in real time and the pause
screen hides the scene, so the paused frames compare only the pause UI (bit identical). A fully
matched battle frame needs dumps keyed to the game tick and input that lands on an exact tick
(the script clock is read on the event-pump thread); that is a follow-up.

Cause of the differences seen. Animation phase only: the dumps come from different frame
numbers, so each idle loop sits at a slightly different point. No difference was found that
comes from the renderer. The run data covers 4x anisotropic filtering, low shadows, SMAA 1x
and water quality low. Not covered: MSAA, HDAO, depth of field, glare, soft particles and
character self-shadows (all off in this run data), resolutions other than 800x600, the 120 fps and interpolation paths (section 6),
and movies.

## 4. From DXVK-as-reference to the project's own renderer

The goal is a renderer the project owns, with replacement points at the level of render passes,
while the D3D11 path stays runnable for A/B checks. Four stages; each one keeps the previous
one as a reference and is checked with the same frame-dump diff.

### Stage A: DXVK as the Vulkan backend (this lane, done)

The switch above. Everything the game draws reaches Vulkan through DXVK, and the parity harness
(`tools/framediff`, paused-frame dumps) measures the difference against system D3D11.

### Stage B: own the Vulkan device, keep DXVK as the D3D11 translator

DXVK exposes Vulkan interop on its objects (`dxgi/dxgi_interfaces.h`, `d3d11/d3d11_interfaces.h`
at the pinned revision):
- `IDXGIVkInteropFactory` / `IDXGIVkInteropAdapter`: the `VkInstance` and `VkPhysicalDevice`.
- `IDXGIVkInteropDevice(1)`: `VkDevice`, the submission queue (`GetSubmissionQueue1`,
  `LockSubmissionQueue` / `ReleaseSubmissionQueue`), `TransitionSurfaceLayout`, and
  `CreateTexture2DFromVkImage` (wrap our own image as a D3D11 texture).
- `IDXGIVkInteropSurface`: the `VkImage` behind any D3D11 texture (`GetVulkanImageInfo`).
- `IDXGIVkSwapChainFactory` / `IDXGIVkSwapChain`: DXVK presents through a swap chain object
  we can supply.

With those, the project's own Vulkan code runs on the same device and queue as the game's
translated work, without copies:
1. **Own presenter.** Implement `IDXGIVkSwapChain` in the runtime. The game's Present hands us
   the back buffer's `VkImage`; we present through our own `VkSwapchainKHR` with the present
   mode, pacing (`VK_KHR_present_wait`, `VK_KHR_present_id`) and latency control
   (`VK_NV_low_latency2` where present) we choose. The interpolation presenter thread moves here
   (section 6). This is also where output scaling and the final upscaler run (section 5).
2. **Pass hooks.** The forwarder already sees every `OMSetRenderTargets`, draw and clear. A pass
   is a run of draws between render-target changes. At chosen pass boundaries the forwarder
   flushes, locks the submission queue and records our own Vulkan commands against the pass's
   images (from `GetVulkanImageInfo`), then hands the images back in the layout DXVK expects.
   That is the injection point for new effects (ambient occlusion, better shadows filtering,
   DOF, ray-traced passes) that read the game's depth and color.
3. **Pass replacement.** For a pass identified by its render-target set and shader hashes
   (DXBC blob hash at `CreateVertexShader`/`CreatePixelShader`, which the forwarder already sees
   whole), the forwarder skips the game's draws and runs ours instead, writing the same
   outputs. Shader replacement packs (a DXBC hash mapped to new DXBC or SPIR-V) are the cheap
   first form of this and fit the mod system (`mod.ini` declares them, the report names
   overlaps).

What has to be built first for B: a pass inventory. `FFXII_D3D_RTLOG=1` (this lane) logs every
render-target and depth texture with its size, format, samples and guest caller; the next tool
logs one frame's pass sequence (render-target set, viewport, shader hashes, draw count) so passes
get stable names (shadow cascades, scene, the PPFX post chain, UI, movie).

### Stage C: own D3D11 translation for the subset the game uses

DXVK translates all of D3D11. FFXII uses a fixed, known subset: the 90 forwarded device and
context methods, DXBC up to SM5 with geometry shaders, deferred contexts only when the project
records frames. A project-owned translator for exactly that subset removes DXVK's generality
costs where the profile shows them, and lets the runtime see whole frames instead of a call
stream:
- Shaders: DXBC to SPIR-V with `dxbc-spirv` (the library DXVK itself uses at this revision,
  `subprojects/dxbc-spirv`), compiled once and cached on disk, keyed by blob hash.
- Commands: the forwarder records calls into the project's own frame graph (the frame recorder
  already captures them for interpolation), and a backend submits that graph to Vulkan with
  render passes, barriers and resource lifetimes it decides itself.
- Keep DXVK and system D3D11 selectable through `--renderer` the whole time; stage C replaces
  DXVK one feature at a time, and the frame-dump diff is the acceptance check for each step.

### Stage D: semantic renderer

Replace the game's render submission instead of translating it. The render thread's ring
(0x6106A0, command 0x60A410) and the packet builders on the game thread are the seam: a
replacement consumes the packets (meshes, materials, transforms, lights) and renders them with
its own pipeline. This is where improved models and textures, real ray tracing, new lighting
and total-conversion content stop being bound by the original pass structure. It needs the
packet formats documented first; stages B and C keep the game correct while that happens.

## 5. Resolution scaling independent of the game's buffers

The game sizes its render targets from GameSetting.ini (`Resolution`, `WindowSize`, MSAA,
quality options); today the parity runs use 800x600. Scaling has to work in both directions:
below the game's buffer size for very low-end PCs, and far above it (4K to 8K) on high-end ones,
with defaults picked from the user's system (owner, 2026-11-25).

Two independent controls, both in the forwarder/presenter, not in the game's settings:

1. **Internal render scale `s`** (0.25 to 4 and beyond, per pass class).
   - At `CreateTexture2D`, a render target or depth texture whose size matches the back buffer
     or a fixed fraction of it (1/2, 1/4, 1/8: the post chain's bloom and DOF buffers) is
     created at `s` times that size. The RT log gives the list per scene.
   - When such a target is bound, `RSSetViewports` and `RSSetScissorRects` are scaled by `s`.
   - Constants that hold the screen size or texel offsets are rescaled at upload. The buffer-
     upload hook finds them the same way `src/cbscan.cpp` found the view: the 8864-byte buffer's
     screen-space projection at 0x1FC0 (401.4 / -624.4 diagonal, -2048 offsets at 800x600) is
     one, and the 14 reflected post shaders name theirs (`analysis/frame-timing.md`).
   - Copies between scaled and unscaled resources (`CopyResource`, `CopySubresourceRegion`,
     staging readbacks the game does) are routed through a scaled blit.
   - Shadow maps scale on their own (`shadow_scale`), since shadow resolution and filtering are
     an owner goal by themselves.
2. **Output scale** (presenter): the swap chain is the window's real size (up to 7680x4320),
   independent of the game's back buffer. The final image is upscaled or downsampled there:
   a sharp bilinear or FSR1-style spatial pass first (no extra inputs needed), then temporal
   upscalers (DLSS/DLAA, FSR2+) once the renderer provides motion vectors and jitter. The game
   has no motion vectors; they come from the view (8864:0x1F80, 928:0x2D0, known) plus the
   skinning constants per draw, by a velocity pass in stage B/C, with the projection jittered
   at upload.

Scale range and its costs:
- Very low-end (integrated GPUs, lavapipe for CI): `s` = 0.5 at a 1280x720 output, shadows and
  the PPFX chain at their lowest, one swap-chain image in flight less. Measure frame time per
  pass with Vulkan timestamp queries in stage B, so settings drop the most expensive pass first.
- High-end: `s` = 1 at 3840x2160 or 7680x4320 output, or `s` = 2 at 4K output for supersampling.
  Memory is the limit to check: every screen-sized target scales by `s`^2 x output area. The RT
  log turns this into a number per scene before 8K is promised.
- Defaults: pick from VRAM, GPU class (vendor/device id, which the parity fix above keeps
  honest) and a short first-run timing of the heaviest pass.

## 6. What the 120 fps / interpolation path needs

- Native any-rate simulation (`--fps N`) already runs the game N times a second; the renderer's
  only job there is to not add a cap and to present with low, even latency. With DXVK the
  present path is DXVK's; with our own `IDXGIVkSwapChain` (stage B) we choose FIFO vs MAILBOX,
  wait on `VK_KHR_present_wait`, and drive frame pacing from the presenter instead of from
  guest Sleep loops.
- The interpolation path (`--interp`) records each frame on two D3D11 deferred contexts and
  blends constant-buffer uploads; it depends on D3D11 deferred-context rules (dynamic buffers
  must be DISCARD-mapped in each list, `deferred-context-dynamic-buffers` memory note) and on
  the 6-device setup the game creates (record the newest device). DXVK supports deferred
  contexts (checked: `CreateDeferredContext` succeeds), but the interp path on DXVK is not yet
  run; that is a check for the next lane step, not a design blocker.
- In the own renderer the recorder becomes native: the frame graph from stage C is the
  recording, an in-between frame is the same graph submitted again with interpolated view and
  bone constants (the blend already matches uploads by order), and the dynamic-buffer prefill
  disappears because we own buffer lifetimes. The presenter thread becomes a Vulkan present
  queue with timeline semaphores, so the game thread waits only for "frame taken", never for
  "frame shown" (`interp-presenter-wait-gotcha` memory note).
- The owner's direction is native frame rate over interpolation (2026-11-25); interpolation
  stays as a reference path, so stage C does not need to optimize it, only to keep it working.

## 7. Order of work

1. Done here: `--renderer vulkan`, Windows DXVK build, parity harness and first diff report.
2. Embed the DXVK DLLs in the exe (portable single file) and run `--interp` and `--fps 120` on
   DXVK once each. Done 2026-12-16 (one-exe folder, `Renderer = vulkan`, GameSetting
   FrameLimit=60, field from save 029, 20 s samples, another game instance running): FrameRate 120
   held about 112 fps at 58 ticks/s (c5474); `FFXII_D3D_RECORD=1 FFXII_D3D_INTERP=1` ran 60 game
   frames/s, paced at 8.36 ms half intervals with 1 late frame in 7,800, blended field frames
   correct (c5475). No FATAL in either.
3. Pass inventory tool (one frame's render-target sets, shader hashes, draw counts) and
   `FFXII_D3D_RTLOG` numbers for title, field, battle and a movie.
4. Own presenter through `IDXGIVkSwapChain`, with output scaling and a spatial upscaler.
5. Internal render scale on the screen-sized targets, checked against the frame-dump diff at
   `s` = 1 (must be identical) and visually at other scales.
6. Pass hooks and shader replacement packs; motion vectors and a temporal upscaler.
7. Stage C translation, one feature at a time, each checked against DXVK and D3D11 dumps.

## 8. Pass inventory, first field frame (2026-12-16, c5496)

`FFXII_D3D_PASSLOG=40,110` (SwARc 0066) logged the title screen and a field frame from save 029, at
800x600 low settings with a 16:9 picture letterboxed into the 800x450 area. Each line is one
render-target binding: `rt <count> <w>x<h>/<DXGI format> ds <depth> draws disp clears vs ps nps`.
Shader hashes are the first 8 bytes of the DXBC checksum, so they stay the same from run to run.
The title frame has 38 passes and 221 draws. The field frame has 98 passes and 913 draws:

| passes | targets | work | likely role |
|---|---|---|---|
| p00-p01 | 1536x512 RGBA8 + depth | clear, 83 draws | shadow atlas (cascades side by side) |
| p02-p03 | 800x450 | 1 draw each | depth or stencil prep |
| p04, p06 | 2 MRT 800x450 + depth | 92 + 428 draws | main scene (opaque), the bulk of the frame |
| p05 | 800x450 + depth | 29 draws | scene (another material class) |
| p07, p14 | depth only | 1 draw | depth copy/resolve |
| p08-p12 | 416x240 and 800x450 | 1 draw each | half-res AO (HDAO) and upsample |
| p13 | 2 MRT + depth | 64 draws | transparent and effects |
| p15-p19 | 800x450, 800x514 | 1 draw each | post copies (800x514 = 450 + 64-row strip) |
| p20-p45 | 8 MRT 800x450 RGBA16, then 480x270 down to 60x34 R11G11B10 | 1 draw each | PPFX HDR post chain and bloom pyramid |
| p46-p56 | 800x450 | 1-draw passes and two clears | tonemap, AA, composite |
| p57-p93 | 800x450 + depth, 150x60/200x60/960x60 | 1-47 draws | HUD: world-space labels and bars, each drawn into a small target and composited |
| p94-p97 | 800x450, then 800x600 back buffer | clear, 2 draws | final copy into the letterboxed back buffer |

Render scale (step 5) targets are the 800x450 scene, AO and post targets and the shadow atlas. The
HUD strips (150x60 and so on) and the back buffer stay at output size. Names are first guesses from
sizes and draw counts. Confirm them with `FFXII_DUMP_TARGETS` at the same time stamp.

Two more frames from the same build:

- **Battle stance** (c5497, save 029, flags 41, no foe engaged): 98 passes and 914 draws, the same
  structure as the field frame. A frame with a foe engaged and spell effects is not logged yet.
- **Opening movie** (c5498, 1024x768 window, 1024x576 picture): 25 passes and 36 draws. Each pass
  has 1-4 draws on 1024x576 targets, and the PPFX chain and bloom pyramid do not run. The
  3072x1024 shadow atlas is cleared but nothing is drawn into it.
- **Engaged battle, not reached yet (12-16):** `coverage-run/btpass.sh` (save 029, every member's
  first gambit Flare, foes pinned at 50,000 HP, pass log at chosen seconds) did not get a foe in
  range: Giza Plains 0x0FD entrance 0 (c6514, c6515; walking east ended at a cliff, flags 0) and the
  boss start grm_a04 0x13A at story 225 entrance 8 (c6516, c6517; battle menu shows "No Available
  Targets", as in the boss sweep). That dungeon frame in battle stance logged 109 passes and 974
  draws (c6517). Next try: a save that stands next to wildlife, or `dev.spawn` if one is added.
- **Engaged battle, logged (12-16):** Trial Mode stage 1 starts a fight with foes in range about
  25 s after the title (`coverage-run/trialpass.sh <run> <port>`, pass log at `PL` seconds; Load
  sits on the cursor, so one dpdown picks Trial Mode, then B on the save and through the load
  prompts). c6645 at 1024x768 logged two frames: 132 passes and 935 draws (the stage-start blur)
  and 98 passes and 1558 draws in the fight (foes engaged, combat log shown). The fight frame has the
  field structure with about 70% more draws; the extra passes are 150x60 HUD strips and 480x270,
  960x540 and 120x68 post targets. The other two requested times logged nothing (not looked into).
