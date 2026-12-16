# render-scale: true internal render scale, MSAA override, post AA at present (static, 2026-12-10)

Static only (re64 bin tools on retail exe, HLE source read). No run. Builds on gfx-features.md sections 1-2.
Confidence: H = read in disassembly, M = inferred from strings + partial disassembly, L = guess.

## Findings

1. The scene/post chain is Square Enix's `CPostEffect` library (method strings at 0xD906D0..0xD92130). Global instance pointer `*0x2EA0B70` (H; 27+ refs, mostly 0x6DAA70..0x6DF3D0). Created in 0x6DAA70 (alloc 0x6FF5D0, store at 0x6DABB9) and initialized by `CPostEffect::Initialize` 0x6FF900 (call at 0x6DAD2A), which is reached from 0x6CBD20 (0x6CBE0A) with init flags `0x20001` and an init-param struct built by 0x6CBBC0 (defaults: +0x60/+0x70 = 0.25f, +0x6C = 8) plus a hard-coded `0x780` (1920) at param+0x48 (H for the values, L for their meaning; 1920 is likely a reference width for glare/blur sizing, check before scaling).
2. **The engine already has a native dynamic-resolution path**: `CPostEffect::SetRenderSceneViewportScale` 0x70D090 (H). Signature (Win64): `(this, float sx, float sy, float offX, float offY /*stack+0x28*/, bool b /*stack+0x30*/)`. Rejects calls between Begin/EndPostEffectScene (byte `[this]` != 0) and any non-zero offset (0x80004001). It forwards to the render buffer `[this+0x108]` method 0x75BD90, which loops the buffer's surfaces (count `+0x3C`, array `+0x48`) and calls `IGPUSurface::SetViewport` 0x721320 with `w*sx, h*sy` (surface width `+0x3C`, height `+0x40`; viewport stored at surface `+0x5C..+0x68`, clamped to the surface size). Optional second call 0x75CEB0 when the bool is set. C-API wrapper 0x6DD440 (`SetRenderSceneViewportScale(sx, sy, offX, offY)` on `*0x2EA0B70`, bool forced 0) has no direct callers: it sits in a wrapper block (0x6DD440, 0x6DD470, 0x6DD480.., which jmp to 0x711C80, 0x711CC0, 0x711DB0, 0x70D190) called through a pointer table or unused (M).
   - Consequence: scale <= 1.0 is native. Surfaces stay allocated at full size and the scene renders into the top-left sub-rect; the tonemap stage resamples it to the framebuffer. `CPostEffect::SetTonemapResampleFilter` 0x70B070 (called once from Initialize at 0x704BE1; string says `PFX_INITPARAM::m_eTonemapResampleFilter must be set at Initialize()`) picks that upscale filter (H for the call site, M for its role).
   - Scale > 1.0 is NOT native: 0x721320 clamps the viewport to the allocated surface size.
3. Render-target creation chokepoints: `IGPUDevice::CreateRenderTarget` 0x7261B0 (vtable only, no direct callers), which calls `IGPUSurface::CreateSurface` 0x786500 (callers 0x72631C, 0x7264D8, 0x726698; CreateTexture2D at 0x786688 path). Textures: `IGPUTexture::CreateTexture` 0x7872F0 (from 0x725C05). Back buffer: `IGPUDevice::InitializeDeviceBuffers` 0x723440 (GetD3DDeviceBackBuffer at 0x7236AF, SetRenderTarget 0x723616, SetDepthStencilSurface 0x723669) (H for addresses, M for which call makes the main scene buffer).
4. AA in the library: `SetMultisampleMode` 0x708110 and `SetTemporalAntialiasEnable` 0x70AB80 are both called only from inside Initialize (0x7051B7, 0x704617), so MSAA and TAA are fixed at init from the init param / settings (H). `SetAntialiasEnable` 0x70A1F0 has no direct callers (M: wrapper table). PFXINIT flags include `PFXINIT_ANTIALIAS`, `PFXINIT_ANTIALIAS_TEMPORAL` (history buffers `m_ppTemporalAntialias_History`): **a TAA path is compiled into the exe** (H that the code exists; unknown whether the shaders ship in the data). Also `DownsampledDepthBuffer` (0x656F20) and HDAO reduced buffers (`m_pAmbientOcclusion_*_Reduced`) are sized off the render buffer.
5. HLE: no `D3DCompile` export is implemented (d3dcompiler.cpp has only `ID3D11ShaderReflection`), so any HLE-side shader must be an embedded precompiled DXBC blob, or created on the host device directly through the real d3dcompiler in the host process (host side, not guest HLE).

## Design

### A. Render scale <= 1.0 (performance mode, 0.5x-1.0x): guest-side, small
- Hook: call `SetRenderSceneViewportScale(*0x2EA0B70, s, s, 0, 0, 0)` once per frame outside Begin/End, e.g. from a `SetEntryHook` on the per-frame begin (the function that calls `BeginPostEffectScene` 0x70B780; find with `callers64 70b780`). Or set once after Initialize returns at 0x6DAD2F; the scale is persistent state in the surfaces, but any `SetViewport` re-issued by the engine per frame would reset it, so per-frame is safer.
- Everything after the scene (UI, menus, FMV) draws to the framebuffer at window size, untouched. Screen-space constants (`ViewportWidthHeight`, `ViewportWidthHeightInv` at 0xD3EBF0/0xD3EC00 shader param names) are set by the library from the surface viewport, so they follow (M).
- Effort: S (1-2 days with a live check).

### B. Render scale > 1.0 (supersampling, 1.0x-2.0x): combine native path with larger allocation
- Option B1 (recommended): allocate big, render at 1/s of it. Set `Resolution = window * smax` (existing `--set Resolution=WxH`, gfx-features 1A) so every scene surface is allocated at `smax` size, then use A's viewport scale `s/smax` to pick any effective scale in between. Downsample to the window happens in the game's tonemap resample if the framebuffer is window-sized, or at present (below) if the swap chain follows Resolution. Open risk: whether 0x1DD420 snaps Resolution to display modes (if yes, add synthetic modes in HLE `GetDisplayModeList`, dxgi.cpp:338).
- Option B2 (HLE-only, from vulkan-plan 5.1): scale in `CreateTexture2D` (d3d11.cpp:768) every RT/DS whose size is the back buffer or 1/2..1/8 of it, scale `RSSetViewports`/`RSSetScissorRects` (d3d11.cpp:1755/1758) when a scaled RT is bound (`OMSetRenderTargets` d3d11.cpp:2020 tracks this), and rescale screen-size constants in cbuffer uploads. Much more fragile than B1 because the engine's own `ViewportWidthHeight` constants and the 1920 reference in the init param would disagree with what the HLE allocated. Effort L.
- Must stay at window size: the swap chain back buffer, anything drawn after `EndPostEffectScene_PostProcess` (HUD, menus, text, FMV via Bink). In B1 the HUD is drawn by the game at Resolution size, so at s>1 the HUD is drawn large and then downsampled (fine, slight softening of text); keep the downsample filter sharp.
- Downsample at present (needed in B1 when the swap chain is Resolution-sized but the window is smaller): in HLE `Present` (dxgi.cpp, both paths: lines ~813/818 non-paced and 713/728 in `PresenterLoop`), next to `FpsOverlayDraw`: create a window-sized host swap chain, sample the game's back buffer with a fullscreen-triangle pixel shader (bilinear for integer 2x = box average; Lanczos-2 or Catmull-Rom for non-integer), save/restore immediate-context state (or use a deferred context / a second host device context to avoid clobber). Effort M.

### C. MSAA override
- The setting path already exists (`--set MSAA=MSAA8X`, S+0x20; sample table 0x900EE8; apply 0x1D4A3D/0x1D51A1). The library takes it at Initialize through `SetMultisampleMode` 0x708110 only, so a change needs a re-init (menu path already does this) (M).
- Forcing a sample count in HLE `CreateTexture2D` is not viable (resolve pass `PTexture_MSAA` 0x6201B5 and shaders expect the chosen mode). Effort S (expose existing option + preset), no new code.

### D. SMAA/FXAA/CAS at present
- Game already has FXAA/SMAA_1x (PostAA S+0x24) applied inside its chain before UI, which is the right place. Our own pass at present would also filter the HUD; only worth it for CAS sharpening after a < 1.0 render scale (A), or for TAA-less SMAA T2x (not possible at present: needs velocity/jitter).
- Injection point: same as the B1 downsample pass (dxgi.cpp Present, both paced and non-paced paths). Needs precompiled DXBC blobs (no D3DCompile HLE). Effort M (shared plumbing with B1 downsample; SMAA needs 3 passes + area/search LUT textures, add 1-2 days over FXAA/CAS).
- Separately worth one probe: the dormant `PFXINIT_ANTIALIAS_TEMPORAL` path (0x70AB80). If its shaders ship in the data, setting the TAA flag in the init flags at 0x6CBE02 (`0x20001`) could give in-chain TAA, which also makes A's sub-1.0 scale look much better. Unknown bit; L confidence, S effort to probe.

## Effort summary
| Item | Effort | Confidence |
|---|---|---|
| A: native viewport scale 0.5-1.0 via 0x70D090 | S | H (mechanism), M (per-frame hook point) |
| B1: Resolution = window*smax + A + present downsample | S-M | M (snap behavior unknown) |
| B2: HLE-only RT/viewport/cbuffer scaling | L | M |
| C: MSAA override (existing setting) | S | H |
| D: own CAS/FXAA/SMAA at present | M | H (seam), M (state save) |
| TAA flag probe | S | L |

## Live checks (untested)
1. A: `SetEntryHook` on 0x70B780 (BeginPostEffectScene) that first calls 0x70D090 with s=0.5; expect `D3D_RTLOG` RT sizes unchanged, `RSSetViewports` log showing half-size viewports on scene RTs, HUD sharp, scene soft; frame time down with `FPS_OVERLAY`. At s=1.0 `DUMP_FRAMES` must be bit-identical to no hook.
2. Confirm which bit of the init flags (0x20001 at 0x6CBE02) is PFXINIT_ANTIALIAS / _TEMPORAL by reading the flag tests in 0x6FF900 around 0x704617 and 0x7051B7 (static, 10 min).
3. B1: `--set Resolution=<2x window>`, check `[dxgi] CreateSwapChain` size and whether 0x1DD420 keeps it.
4. Read param+0x48 (0x780) use in 0x6FF900 before scaling above 1920 wide.

## Built and verified (design A)

- `src/render_scale.cpp`: entry hook on BeginPostEffectScene (0x70B780). Each frame, before the original runs, it calls `SetRenderSceneViewportScale` (0x70D090) on the object at 0x2EA0B70 with sx = sy = scale, offsets 0. Begin is where the in-scene flag is set, so the call is always outside the Begin/End pair.
- Switches: `--render-scale S` (0.5 to 1.0, otherwise exit 2), `RenderScale = S` in `ffxii_recomp.ini`, env `FFXII_RENDER_SCALE`. At 1.0 or unset no hook is installed.
- Verified headless, muted, 800x600 low settings, from a save into the field: at 0.5 the log shows `first call 0.50 -> 00000000` and no FATAL; the scene is visibly softer while the HUD and minimap stay sharp. The 1.0 run installs no hook and has no FATAL. The PNG at 0.5 is smaller (760 KB against 914 KB), consistent with less scene detail.
- Not measured: frame time at 0.5 against 1.0 (machine shared with other runs); no GPU counters.

## B1 built: supersampling 1.0-2.0 (2026-12-16)

Answer to the open risk: yes, 0x1DD420 follows the window. With `Resolution=1600*1200` in the ini and ScreenMode windowed, the game rewrote Resolution to the 800x600 window size, so `--set Resolution` alone cannot supersample.

Mechanism (simpler than a virtual backbuffer): the guest sees windows and screens k times larger than the host SDL windows.
- SwARc patch 0064 (`user32_window.cpp`): `RECOMP_SUPERSAMPLE=k` (1..4) multiplies guest pixels in `ToPoints`, so the host window keeps the base size while the guest window, client rect and swap chain are k times larger. The system DXGI presents the swap chain scaled down to the host window; the existing `MapToClient`/`FitRect` mouse and present fitting handle the size mismatch. The patch also drops duplicate `OpenDesktopA/CloseDesktop/SwitchDesktop` registrations from `user32_input.cpp` (they live in `user32_desktop.cpp`, which the series did not carry, and made boot fatal).
- `src/settings_runtime.cpp`: after the settings load, Resolution and WindowSize (packed w<<16|h) are multiplied by k once per distinct value (the game reloads the same struct, so the last written value is remembered, otherwise it compounds).
- `src/render_scale.cpp`: `--render-scale S` or ini `RenderScale = S` with 1 < S <= 2 sets `RECOMP_SUPERSAMPLE` before the entry point; 0.5-1.0 is still design A (viewport scale, live). Supersampling applies at the next start because the swap chain is created at boot.

Verified (hidden, muted, 800x600 base, field after loading a save): 1.0, 1.5 and 2.0 reach the field with no FATAL; shots are 800x600, 1200x900 and 1600x1200 (the guest back buffer) and edges/foliage get visibly smoother and sharper stepwise; HUD and menu are correct and full size. Frame time not measured (machine not quiet). Cost is GPU fill: 2.0 renders 4x the pixels.


## Config row (Graphics Settings > Render Scale)

Choices 50, 75, 100, 125, 150, 200%, saved as `RenderScale = S` in `<exe dir>/ffxii_recomp.ini` (`--render-scale` overrides). At or below 100% the scale applies at once (the per-frame 0x70D090 call reads `g_scale` and runs only when it changed); above 100% only the label and ini change and it applies at the next start (supersampling is fixed when the swap chain is created). The help line says so.

Approach: repurposed the retired Display Buffer row (settings index 0x11, message 0x11c) instead of adding a row, because a new row needs the page row table of handler 0x1D1660, which is not located, and a relift. Parts:
- `src/render_scale.cpp`: entry hook on the settings setter 0x1DF340. For index 0x11 it forces the stored value to 0 (double buffer, as before) and, when the return address at `[rsp]` is 0x1D4923 (the row's own call), steps the choice (`bl` is the direction). The hook is installed even at 1.0.
- `src/fps_menu.cpp` and `mods.cpp`: `menu_command.bin` string 303 "Display Buffer" becomes "Render Scale", string 304 "Double Buffer" is widened and rewritten in guest memory to the current choice (as the Frame Rate Limit row does for 308); `help_menu.bin` string 344 is replaced.
- Cost: the Triple Buffer choice is gone (a settings file or preset value of 1 is coerced to 0), and other languages show the English label.

Verified (hidden, muted, 800x600 base, loaded save): row shows "Render Scale 100%" with its help line; two steps left read 75% then 50% and wrote `RenderScale = 0.5`; a start with 0.5 in the ini renders the scene visibly soft with crisp HUD; a start with 1.5 logs `supersampling x1.50` and produces a larger frame; no FATAL. Not exercised: stepping the row above 100% in game.
