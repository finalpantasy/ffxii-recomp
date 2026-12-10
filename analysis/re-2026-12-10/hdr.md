# HDR output (HDR10 / scRGB): static assessment and design

Short answer: the game renders its scene into 8-bit R8G8B8A8_UNORM. The only float buffers belong to
YEBIS 2 (Silicon Studio post-effects middleware), which runs glare, DOF and exposure in FP16 and
R11G11B10 and then tonemaps back to 8 bits, applying gamma in the same pass. Real HDR range exists only
inside YEBIS (glare/bloom and anything its dynamic-range mode rebuilds), so HDR output means
re-tonemapping at the YEBIS tonemap pass plus inverse tonemapping of the 8-bit base. It does not mean
reading back a hidden float scene. Plan: present-time scRGB inverse tonemap first (M), then a split
scene/UI path that replaces the YEBIS tonemap shader (L).

Sources: retail exe (re64 tools), SwARc HLE `platforms/win32/src/win32/{dxgi,d3d11}.cpp`, and the existing
`D3D_RTLOG` runs `lanes/vulkan-run/dx1/win-dx1.log` and `vk2/win-vk2.log` (800x450 window). No new runs.

## 1. Internal color pipeline (evidence)

### Render-target inventory (D3D_RTLOG, dx1 run; fmt = DXGI_FORMAT number)

| Size | Fmt | Count | Creator (caller) | Reading |
|---|---|---|---|---|
| 800x450 | 28 R8G8B8A8_UNORM | 10 | 0x6200E8 (Phyre PTexture2D) | game scene / composite color RTs |
| 800x514 | 28 | 4 | 0x6200E8 | taller-than-screen buffer (PS2-style framebuffer area, guess) |
| 1920x108, 960x60, 360x60, 200x60, 150x60, 100x60, 50x60 | 28 | 1-2 each | 0x6200E8 | 2D/UI or text strips (guess) |
| 1536x512 | 28 + 44 (R24G8 depth) | 1 | 0x6200E8 | offscreen pass (shadow/reflection, guess) |
| 800x450, 800x600 | 44 R24G8_TYPELESS | 3 | 0x6200E8, 0x786661 | depth |
| 800x450 | 9 R16G16B16A16_TYPELESS | 5 | 0x787423 (YEBIS texture pool) | YEBIS full-res HDR work buffers |
| 400x225 | 9 | 3 | 0x787423 | YEBIS half-res (DOF) |
| 480x270, 240x135, 120x68, 60x34 | 26 R11G11B10_FLOAT | 25/3/4/3 | 0x787423 | YEBIS glare/bloom pyramid. 480x270 is 1920x1080/4, not window/4: sized from a fixed reference |
| 64x32 to 1x1 | 27 R8G8B8A8_TYPELESS | 7 | 0x787423 | YEBIS luminance reduction (auto exposure), encoded in 8 bits |

Conclusions:
- Every render target the game itself creates (caller 0x6200E8) is a typed R8G8B8A8_UNORM. A typed UNORM
  resource cannot take an _SRGB view, so no hardware sRGB conversion happens on the scene. The scene is
  lit, blended and stored as gamma-encoded 8-bit values clamped to [0,1] (PS2-derived content). No
  game-side FP16 or R11G11B10 scene buffer exists. All float targets come from YEBIS.
- YEBIS is linked in (`YEBIS_D3D11` license string 0xD86C00, `.?AVPfxShimD3D11@Yebis@@`). The class
  names (`CPostEffect`, `CRenderGlare`, `CTextureUtil`) are YEBIS 2 API names.
- YEBIS takes the game's 8-bit scene as an external source: `PFXINIT_RENDERSCENE_EXTERNAL` and
  `SetEffectSource` strings, checked in BeginPostEffectScene 0x70B780 and ApplyEffects 0x70BA00. It must
  rebuild HDR range from that 8-bit input, by one of:
  - an LDR remap mode (`PFXDR_LDR_REMAP_GLARE` / `PFXDR_LDR_REMAP_DOFGLARE`, string 0xD95930), or
  - an HDR-in-RGBA8 encoding (`fParam_HDRFormatFactor_LOGRGB` / `_RGBALUM` / `_REINHARDRGB`, set up in
    sub_72A320 at 0x72A6BF..0x72A6F1).
  The static pass did not determine which one this build uses (see section 5, check 3).
- Tonemap and gamma: one YEBIS pass does both. The technique is `tech_TonemapHDR` (0xDA4598) and the
  shader name is `vs_2D_Tex2D4 ps_TonemapHDR_Dither_Exposure_Matrix_Gamma` (0xE202C8): exposure, then
  color matrix, then gamma, then dither. It is called through `CRenderGlare::TonemapToSurface` in
  `EndPostEffectScene_InternalProcess` (sub_6FB56E, error string at 0x6FB6F6) and
  `CTextureUtil::DrawRectGPU_TonemapHDR` (sub_73BD30). Gamma comes from `fParam_GammaCorrection`
  (0x72A723) and the per-scene config keys `mGammaValue` / `mUseLinearTonemap` / `mGlareLuminance` /
  `mGlareThreshold` / `EnableYebis` (parsers sub_1C3D50, sub_1C7993, sub_1C9431; `mUseLinearTonemap`
  becomes a bool at 0x1C9766). YEBIS refuses gamma correction in the LDR remap modes (0xD95930). So if
  this game uses LDR remap, the gamma pass is off and the output stays in the scene's own gamma encoding.
- After the tonemap the game draws, in 8 bits: an optional `BrightnessShader.fx` pass (the brightness
  setting), the UI, text, and FMV (`video.fx`, webm). Present is called from guest 0x6237D8.
- YEBIS setup: `CPostEffect::Initialize` is 0x6FF900, called from sub_6DAA70 at 0x6DAD2A (reached from
  sub_6CBD20). The CPostEffect object pointer is the global `[0x2EA0B70]`.
- Swap chain format: the logs read do not record it; `[dxgi] CreateSwapChain ... fmt` (dxgi.cpp:267)
  prints it on the next run. Expect 28 (R8G8B8A8_UNORM). DXGI_SWAP_EFFECT is also unrecorded.

Net: this is an SDR game with a float post-process island. The real >1.0 signal is the glare/bloom sum
plus whatever YEBIS rebuilds from the 8-bit scene. Expect "good AutoHDR plus real bloom highlights", not
reference HDR.

## 2. Output format choice

- scRGB (R16G16B16A16_FLOAT + `DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709`): recommended. Linear Rec.709,
  1.0 = 80 nits. Shader math is simple, no PQ or BT.2020 matrix is needed (the compositor converts), and
  it works under both hosts.
- HDR10 (R10G10B10A2_UNORM + `DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`): a second output mode for
  exclusive fullscreen or displays where scRGB composition costs time. Add a Rec.709-to-2020 matrix and a
  PQ encode at the end of the same shader. Cost +S.
- Host caveats:
  - Native d3d11 needs a flip-model swap chain (FLIP_DISCARD, BufferCount >= 2) and
    `IDXGISwapChain3::SetColorSpace1`.
  - DXVK (`[renderer]` selection in dxvk.cpp:127-152) exposes HDR color spaces only when `DXVK_HDR=1` is
    set and the Vulkan surface supports them. Set the variable before the DXVK dlls load and log
    `CheckColorSpaceSupport`.

## 3. Design

### Phase 1: present-time scRGB inverse tonemap (no scene/UI split)

The guest keeps an 8-bit RGBA back buffer. The HLE owns the real FP16 swap chain and converts at
Present. This is the AutoHDR model, done in-process with user controls.

Hook points (SwARc HLE):
1. `IDXGIFactory::CreateSwapChain` (dxgi.cpp:260):
   - Keep the guest's desc for the guest. Create the host chain with Format = R16G16B16A16_FLOAT,
     SwapEffect = FLIP_DISCARD, BufferCount = max(2, n), and no MSAA (the log line prints the guest's
     msaa).
   - QI `IDXGISwapChain3`, call `CheckColorSpaceSupport`, then `SetColorSpace1(G10_NONE_P709)`.
   - Create a guest-visible proxy `ID3D11Texture2D` in the guest's format and size.
   - If any of this fails, fall back to the current SDR path.
2. `IDXGISwapChain::GetBuffer` (dxgi.cpp:835): return the proxy, not host buffer 0. The guest then
   creates its RTV on the proxy through the unchanged `CreateRenderTargetView` (d3d11.cpp:1351), so
   typed-format RTV descs keep working.
3. `IDXGISwapChain::ResizeBuffers` (dxgi.cpp:869): resize the host chain (keep FP16) and recreate the
   proxy at the new size. The guest has released its RTV by then. Check that it actually does (live).
4. `IDXGISwapChain::Present` (dxgi.cpp:764; every path that reaches a host Present: 715, 730, 814, 831):
   run the compose pass first.
   - Inputs: proxy SRV. Output: host back-buffer RTV.
   - Fullscreen triangle. Save and restore context state with
     `ID3D11DeviceContext1::SwapDeviceContextState` on a private `ID3DDeviceContextState`; this is
     simpler than saving state piece by piece.
   - Pixel shader: decode with pure gamma 2.2 (the PS2-era CRT target, which matches the original look
     better than the sRGB piecewise curve; make it an option); scale to paper white (`pw/80`, default
     200 nits = 2.5); expand above a knee on max(R,G,B), or on luminance with hue preserved (e.g. knee
     0.75, rolling up to `peak/80`); add a blue-noise dither before expansion against 8-bit banding.
   - The pixel shader is a precompiled DXBC blob embedded as a byte array; no runtime d3dcompiler use.
     This is the first shader plumbing in the HLE (FpsOverlayDraw only uses ClearView).
5. `FpsOverlayDraw` (dxgi.cpp:572) and the frame dumper (dxgi.cpp:460, its format check at 469-472
   accepts only 8-bit RGBA/BGRA): point both at the proxy. The overlay then stays SDR at paper white and
   dumps stay bit-comparable to SDR runs.
6. Settings (`--set` or env): `HDR=off|scrgb|hdr10`, `HDR_PEAK` (nits, default from
   `IDXGIOutput6::GetDesc1().MaxLuminance`), `HDR_PAPERWHITE` (default 200), `HDR_KNEE`,
   `HDR_GAMMA=2.2|srgb`.

Limitation: the UI, text and FMV are expanded together with the scene. Bright white UI elements hit the
knee and glow. Keep the knee high, or cap expansion for near-neutral pure-white pixels. Phase 2 removes
this problem.

### Phase 2: real re-tonemap at the YEBIS pass and UI at paper white

Goal: use the float data YEBIS already holds (glare sum, rebuilt scene range) instead of inverting 8-bit
output, and keep the UI at paper white.

1. Find the tonemap pass:
   - In `ID3D11Device::CreatePixelShader` (d3d11.cpp:1326), hash every DXBC blob; dxbc.cpp parses blobs.
     Log hash, size and the first resource names. Match the `ps_TonemapHDR_Dither_Exposure_Matrix_Gamma`
     blob: it reads the scene plus the glare result, and its YEBIS constant names are in the RDEF chunk.
     Save the hash in a table.
   - At `PSSetShader` and Draw (d3d11.cpp:559-560 dispatch), when the bound PS is that hash, the next draw
     is the tonemap.
2. HDR variant of the tonemap: replace the blob at CreatePixelShader with a hand-written equivalent that
   keeps YEBIS's constant-buffer layout (exposure, color matrix, vignette) and outputs to two targets:
   - SV_Target0: the original LDR result, unchanged, so later game passes stay identical;
   - SV_Target1: linear, unclamped scene+glare in scRGB, with the same exposure and matrix, gamma skipped,
     and an HDR-aware tonemap (e.g. a hue-preserving roll-off to `peak/80` above paper white).
   - At `OMSetRenderTargets` (d3d11.cpp:2020) for that draw, add a host-owned FP16 RTV in slot 1 (the
     HDR scene).
   - Fallback without the shader rewrite: run our own pass right after the tonemap draw. It reads the same
     SRVs (glare result and scene) bound for the tonemap and writes the HDR scene. This needs the
     tonemap's constant-buffer layout either way.
3. Snapshot S: copy the LDR tonemap output (target 0) right after the tonemap draw. If `BrightnessShader`
   runs as a fullscreen pass after it, take the snapshot after that pass, or fold brightness into the HDR
   path as paper-white gain.
4. Compose at Present (same pass as Phase 1, more inputs):
   - F = proxy (final LDR frame with UI), S = LDR scene snapshot, H = HDR scene.
   - `w = saturate(k * max3(abs(F - S)))`, with k around 32 to catch 1-2 LSB differences.
   - `out = lerp(H, decode(F) * pw/80, w)`.
   - UI, text, FMV and fades (anything drawn after the tonemap) fall back to SDR at paper white.
     Untouched pixels show the real HDR scene. Translucent UI gets SDR under it, which is acceptable.
   - Menus that hide the scene, the title screen and FMV fall back cleanly because F differs from S
     everywhere.
5. Frames where the tonemap pass does not run (YEBIS off via `EnableYebis`, PS2-path scenes, menus):
   no H that frame, so use the Phase 1 inverse tonemap.
6. Scale: the tonemap output size follows `S.Resolution`. Allocate H and S at the size of the tonemap RT,
   taken from its RTV, and recreate them when it changes.

## 4. Risks

- Base signal is 8-bit and gamma-encoded. Highlight expansion bands, and dither only hides part of it.
  Where the scene clipped at 1.0, the detail is lost; only the glare adds real range.
- The YEBIS dynamic-range mode is unknown. With LDR_REMAP, the "HDR" scene range is synthetic (a
  threshold remap), so Phase 2 gains less over Phase 1 than the float buffers suggest.
- Shader replacement depends on hash and constant-buffer layout. Tie it to the exe version
  (`target-1.0.4.0.json`); if the hash is missing, fall back to Phase 1.
- Several YEBIS instances or a 2nd-screen tonemap (`YEBIS DOF Info (2ndScreen)` string 0x8FF078) can
  match the hash twice per frame. Take the full-screen one only (match by RTV size).
- Swap-chain swap: guest code that reads back the back buffer (screenshots, CopyResource from buffer 0)
  must hit the proxy. GetBuffer is the only path the HLE controls, so log any other access.
- Flip model on native d3d11: it is incompatible with the DISCARD effect and with some
  SetFullscreenState patterns, and it rejects an MSAA back buffer. Test exclusive fullscreen,
  borderless and windowed, and Alt+Tab.
- DXVK: needs `DXVK_HDR=1` and an HDR-capable Vulkan surface. Without them `CheckColorSpaceSupport`
  fails, so fall back to SDR.
- The Present pacing paths (dxgi.cpp:700-830) duplicate Present; each one needs the compose pass. Cost
  is about one fullscreen FP16 draw per frame (under 0.2 ms at 4K on modern GPUs).
- Frame dumps and shot-compare must keep reading the 8-bit proxy, otherwise golden images change.
- Look: the game's brightness/gamma option (`BrightnessShader`, `mGammaValue`) and HDR paper white
  interact. Pick one control (paper white) and set the in-game brightness to default in HDR mode.

## 5. Live checks needed before building (cheapest first)

1. One run with `D3D_RTLOG=1` at 1920x1080: record the `[dxgi] CreateSwapChain` line (fmt, effect,
   buffers, msaa) and the RT inventory at the target resolution (confirm the 480x270 glare size is fixed).
2. Log the RTV formats that `CreateRenderTargetView` makes on the back buffer and on the fmt-9 YEBIS
   buffers (expect fmt 10 R16G16B16A16_FLOAT views).
3. Read the YEBIS init params at 0x6DAD2A (args in rdx/r8/r9 and stack +0x20/+0x28) and the
   dynamic-range-mode field. Alternatively hash and disassemble the tonemap shader blob to see whether it
   decodes LOGRGB, RGBALUM, REINHARD or a remap.
4. A per-frame draw log around the tonemap PS hash: what draws after it (Brightness, UI, video) and into
   which RT.
5. On an HDR display: verify Phase 1 with `IDXGIOutput6::GetDesc1` and a test pattern (paper white patch
   = configured nits). Verify Phase 2 with a shot of a sunlit field showing glare above paper white, and
   with a menu-open shot whose UI is at paper white.

## 6. Effort

| Step | Size | Notes |
|---|---|---|
| Live checks 1-4 | S (half a day) | logging only; partly exists (`D3D_RTLOG`, CreateSwapChain line) |
| Phase 1 scRGB proxy + inverse tonemap | M (2-3 days) | first HLE shader plumbing (embedded DXBC, context-state swap), proxy back buffer, resize, settings |
| HDR10 output mode | S | PQ + BT.2020 matrix in the same shader, R10G10B10A2 chain |
| Phase 2 tonemap hash + HDR shader + UI delta compose | L (1-2 weeks) | shader identification, rewrite of the YEBIS tonemap with its CB layout, MRT injection, snapshot ordering, tuning |
| Calibration UI (peak/paper white/knee in the FPS menu) | S | `fps_menu.cpp` exists in the recomp src |

Recommendation: do the live checks first, then Phase 1 (most of the visible gain, low risk, no game
knowledge needed). Do Phase 2 only if check 3 shows YEBIS keeps real scene range (an HDR encoding
rather than LDR remap) or if the glare highlights in Phase 1 look clipped.
