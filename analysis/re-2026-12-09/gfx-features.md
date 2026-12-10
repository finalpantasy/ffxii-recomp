# Graphics improvement candidates: where they hook in, and how hard (static, 2026-12-09)

Method: read-only. HLE source in `lanes/coverage-swarc/platforms/win32/src/win32/` (d3d11.cpp, dxgi.cpp, dxvk.cpp), recomp side in `lanes/coverage/src/` (settings.cpp, settings_runtime.cpp, frame_rate.cpp, overrides.cpp, direct_hooks.cpp), retail exe through `text.dis`, xstr64, xref64, callers64 and a small PE byte reader. No game run, so every "live check" below is untested.
Guest VAs are image VAs (text.dis). `S` = settings struct at `*0x1F82D20`, field = index x 4 (settings.cpp:34-65 gives the index: Resolution 1, VSync 5, Anisotropic 6, Shadow 7, MSAA 8, PostAA 9, HDAO 10, WindowSize 11, FrameLimit 18).

## Hook mechanisms that already exist

- Guest-side: `recomp::SetEntryHook(va, fn, &orig)` (settings_runtime.cpp:88-93), native/Luau/WASM mods, direct guest memory writes (overrides.cpp `Wr`, `G(va)`).
- Settings override: `--set Name=Value` rewrites the setting in the setter 0x1DF340 and loader 0x1DF350 (settings_runtime.cpp:25-50). Resolution accepts any WxH 640..65535 (settings.cpp:80-89).
- HLE-side: every D3D11/DXGI call is a pass-through to a host object (hle-audit-gfx.md). Convenient seams: `CreateSamplerState` (d3d11.cpp:1371, macro at 1357-1365), `CreateTexture2D` (d3d11.cpp:768-791, already has the `D3D_RTLOG` inventory), `RSSetViewports` (d3d11.cpp:1755), `CreateSwapChain` (dxgi.cpp:260), `GetDisplayModeList` (dxgi.cpp:338), `Present` (dxgi.cpp:764-832), `ResizeBuffers` (dxgi.cpp:869), and `FpsOverlayDraw(swap)` (dxgi.cpp:572, draws on the back buffer just before Present: the template for a post pass; it uses ClearView only, so no shader plumbing exists yet).

---

## 1. Internal render resolution / supersampling / resolution scale

- Current state: the game sizes every screen-sized render target from `S.Resolution` (packed `w<<16 | h`, field +4). `--set Resolution=3840x2160` already works as brute-force supersampling when the window/swap chain is smaller, subject to the open question below. No scale factor independent of the game's buffers exists. `vulkan-plan.md` section 5 specifies the design (scale RTs at CreateTexture2D, scale viewports/scissors, rescale screen-size constants, route copies through a blit) but nothing is built. `D3D_RTLOG=1` prints every RT/depth texture with size, format, samples and caller (d3d11.cpp:781-788); no run log of it is in the reports.
- Code locations: Resolution consumer 0x1DD420 (reads `S+4` at 0x1DD487, then enumerates host display modes through 0x6242C0); display config object at `*0x1F82D18` with width/height at +0x10/+0x14 (0x1DDAC0 stores them); aspect uses those (item 5). HLE: `GetDisplayModeList` dxgi.cpp:338 / `FindClosestMatchingMode` dxgi.cpp:346 decide which resolutions the game may pick.
- Sketch:
  - A (cheap, game-side): Resolution larger than the window. Needs a decoupled window size (S+0x2C `WindowSize`, used around 0x1DD997) and a stretch at present. Check live that 0x1DD420 does not snap an oversized Resolution to the monitor's mode list; if it does, append synthetic modes in `GetDisplayModeList` (HLE, dxgi.cpp:338).
  - B (real, HLE-side, per vulkan-plan 5.1): in `CreateTexture2D` scale RT/depth textures whose size equals the back buffer or 1/2, 1/4, 1/8 of it by `s`; in `RSSetViewports`/`RSSetScissorRects` scale when a scaled RT is bound; rescale screen-size constants at buffer upload (cbscan.cpp found the 8864-byte buffer's projection at 0x1FC0); route CopyResource/CopySubresourceRegion between scaled and unscaled resources through a blit; add the final downscale/upscale before `Present`.
- Risks: any shader constant or copy that assumes back-buffer size (post chain, HDAO, DOF, bloom, water reflection) breaks quietly; readbacks of the back buffer by the game; memory at s=2 (about 4x every screen RT). Perf scales with s^2.
- Effort: A = S (one setting, plus modes in HLE if snapped); B = L.
- Verify: A: `--set Resolution=2x` run, `[dxgi] CreateSwapChain` log line (dxgi.cpp:267) shows the size, shot compare at 1x and 2x downscaled. B: `D3D_RTLOG` before/after; at s=1 frame dump (`DUMP_FRAMES`) must be bit-identical; then shot compare and frame time with `FPS_OVERLAY`.

## 2. Anti-aliasing (MSAA count, post AA at present)

- Current state: the game already has the options: MSAA {Off, 2X, 4X, 8X, CSAA16x, CSAA16XQ, MSAA16x} (S+0x20, settings.cpp:26), PostAA {FXAA, SMAA_1x} (S+0x24, uses PhyreFXAA.fx / SMAA.fx shaders, strings at 0x8C6830 / 0x8C6868). Sample-count table at 0x900EE8 = {1, 2, 4, 8, 9, ...} read by 0x1DE570. The apply path is the options-menu code 0x1D4A3D (MSAA) and 0x1D4A8A (PostAA, writes a flag at `[0x193D50()+0x4A3]`) and the startup apply 0x1D5120 (0x1D51A1.. for both). All reachable through `--set MSAA=MSAA8X --set PostAA=SMAA_1x`. Not covered by vulkan-plan run data (MSAA untested there).
- What does not exist: a post-AA pass of ours (SMAA T2x, CAS sharpen) at Present; `improvement-backlog.md` row 14 lists it.
- Code locations: HLE `Present` dxgi.cpp:764 (non-paced path calls `FpsOverlayDraw(swap)` at dxgi.cpp:811 then `swap->Present` at 831). Forcing MSAA from `CreateTexture2D` (d3d11.cpp:768, `desc->SampleDesc`) is not viable: the game's shaders and resolve passes (`PTexture_MSAA`, 0x6201B5) are built for the setting it chose.
- Sketch: HLE-side post pass: before `swap->Present`, copy the back buffer to a texture, draw a fullscreen triangle with an embedded precompiled pixel shader (SMAA/FXAA/CAS), save and restore immediate-context state (the FPS overlay avoids this by using ClearView). Needs a shader blob compiled offline. Alternatively leave AA to the game and expose only MSAA 8X plus SMAA as a "high quality" preset.
- Risks: state clobber on the shared immediate context; paced/interp path (`PacingOn()`, dxgi.cpp:689-730) presents on another thread, so the pass must live in `PresenterLoop` too; HUD gets filtered (post AA at present blurs text).
- Effort: exposing existing options as presets = S (done via `--set`); own post AA = M.
- Verify: crop shots of a diagonal edge and text at 1x, with and without; frame time via `FPS_OVERLAY`.

## 3. Anisotropic filtering forced on samplers

- Current state: native setting `Anisotropic` {1,2,4,8,16} (S+0x18, float table `{1,2,4,8,16}` at 0x900ED0 read by 0x1DE540). The apply step writes the float into Phyre sampler objects at `[obj+0xC]` for a fixed list (0x18A840, 0x18AC50, 0x1BC9D0, 0x1BD940) unless bit 7 of `[obj+0x1C]` is set, then rebuilds the D3D11 state via 0x61D9C0, which turns it into `D3D11_SAMPLER_DESC` (0x61C080 chooses the Filter from min/mag/mip modes and the integer anisotropy; the CreateSamplerState call is at 0x61DB77). So 16x is already reachable with `--set Anisotropic=16` (README line 99), but only for samplers the game lists; other sampler objects keep their own filter.
- Code locations: HLE `CreateSamplerState` d3d11.cpp:1371 passes `D3D11_SAMPLER_DESC` untouched (guest layout is the host layout, `Ptr(Arg(c,1))`).
- Sketch (HLE-side, about 15 lines): replace the macro for this one call with a handler: copy the desc; if `ComparisonFunc == NEVER` (not a shadow sampler) and Filter is a linear-with-mips filter, set `Filter = D3D11_FILTER_ANISOTROPIC (0x55)` and `MaxAnisotropy = N` from an env or `--set`. Leave POINT and comparison filters alone. Log the distinct descs seen (`D3D_SAMPLOG=1`) first, since which samplers the game builds is unmeasured.
- Risks: UI and post samplers become anisotropic (harmless on screen-aligned quads); some content relies on trilinear softness; GPU cost small. Do not touch samplers with `MaxLOD == 0` (render-target sampling).
- Effort: S (HLE). A game-side alternative is also S: clear bit 7 of `[obj+0x1C]` on the skipped samplers.
- Verify: sampler log before/after; shot compare of a ground texture at a grazing angle at 1x versus 16x; frame time unchanged within noise.

## 4. Shadow map resolution

- Current state: `Shadow` {Low, Medium, High} = per-cascade size 512, 1024, 2048. The table is 3 pairs of dwords at 0x900F00 (`{512,512, 1024,1024, 2048,2048}`), read by `0x1DE5A0` (returns `w<<16 | h` for `S+0x1C mod 3`). Callers: startup apply 0x1D5120 (0x1D517A..0x1D519C), menu apply 0x1D49C1 (0x1D49FC..0x1D4A1E), shadow init 0x1F0570 (called from 0x186D21, stores `[shadow+0x844/0x848]`). The shadow object at `*(0x1F0850())` gets `0x1EF520(w, h)`: sets `[+0xAFE]=1` and `[+0xB00]=w, [+0xB04]=h`; the shadow update 0x1F0AD0 sees the flag, reallocates both cascade targets with 0x1EEE80 / 0x1EE040 at **3w x h** (an atlas of three cascades side by side: 6144x2048 at High) and copies the size to `+0x844/+0x848`. Texel-size constants read `+0x848` (0x1EFED1, 0x1EFF52), so they follow the size. Default before init is 0x400 (0x1EF35A, 0x1EF375).
- Sketch (guest-side, no HLE): patch the High entry of 0x900F00 to 4096 at startup (`Wr<uint32_t>(0x900F10, 4096); Wr<uint32_t>(0x900F14, 4096)`), or hook 0x1DE5A0 with `SetEntryHook` and return `(n<<16)|n` for a `--set ShadowSize=4096` knob. 4096 gives a 12288 x 4096 target: within the D3D11 limit of 16384 but large (about 200 MB with a 32-bit depth plus color target); 8192 would exceed the texture width limit (3x8192 = 24576), so it needs a cascade layout change, not just a constant.
- Risks: VRAM and fill cost (shadow passes scale 4x per doubling); any hard-coded 2048 elsewhere (none found on the 0x1EEE80/0x1EE040 path, not searched exhaustively); the `Shadow` field also feeds the menu label via 0x1CD6AC (index into a 3-entry label table), so a hook, not a new setting value, is the safe route.
- Effort: S (patch or hook); M if a cascade/atlas relayout for 8192 is wanted.
- Verify: `D3D_RTLOG=1` shows the new RT size at shadow init; shot compare of a character shadow edge at High versus 4096; frame time with `FPS_OVERLAY` in a crowded field.

## 5. Ultrawide aspect and FOV (gameplay, menus, cutscenes, FMV)

- Current state, aspect: the scene camera 0x3820C0 calls 0x229D20 (aspect). When the scene-mode byte `[0x2064AD1]` is 1..3 or 5 it goes to 0x182EE0 -> 0x1DD120, which returns `[cfg+0x10] / [cfg+0x14]` (display width/height, cfg = `*0x1F82D18`) when `[cfg]==1` and `0x5C5230()==0`, otherwise the constant at 0x8C5B38. All other modes return the constant at 0x908D54 (value 1.3333 = 4:3). The result goes to 0x2AED4E0/0x2AED540 and is the aspect argument (xmm2) of 0x3CBB30 (perspective builder, 6 call sites: 0x2F5892, 0x2F5A12, 0x382651, 0x3827BB, 0x3828A9, 0x4748B4). 0x3CBB30 sets `m[0][0] = scale / aspect` and `m[1][1] = scale`, where `scale = 0x229D60() * [params+0x10]`; so the vertical FOV is fixed and the horizontal one widens with aspect (Hor+). Gameplay 3D therefore follows an ultrawide Resolution if the Resolution takes. Unverified live (no 3440x1440 run in the reports; `improvement-backlog.md` row 2 is "no (unverified)").
- Unknown, needs a live look: what modes 1..3, 5 and the others are (field, battle, event, menu, map, title); 0x22A0B0 (+0xFD) writes `0x2064AD1`. The 2D UI layout (menus, HUD, dialogue) is not located: whether it anchors to 16:9, stretches or pillarboxes on a wider back buffer is the open question. FMV: movies are `%s%s.webm` (string 0x8F8D70, format call at 0x1B8009; player object decoder state at `[obj+0x678]`, driver 0x67ABF0 from 0x1B8400); the draw rect is not found yet.
- Current state, FOV: no setting. Vertical FOV source: `0x2AED568` (written through 0x1824E0 at 0x3825FA, multiplied by a half constant, tan'd by 0x861F1A, stored as cot at 0x2AED570 at 0x38263B).
- Sketch:
  - FOV: hook 0x3CBB30 (native/Luau mod): after the original, scale `out[1][1]` (`[rdi+0x14]`) and `out[0][0]` (`[rdi]`) by a zoom factor; limit to the call from 0x382651 (main scene camera) so the cutscene-specific builders at 0x2F5xxx and 0x4748B4 stay untouched, or scale `[0x2AED570]` right after 0x38263B. backlog row 6 proposes the same through Luau.
  - Ultrawide 3D: nothing to do if Resolution takes; if a mode forces 4:3 (0x908D54), wrap 0x229D20 to return the real aspect in more modes, only after the UI layout is understood.
  - UI and FMV pillarbox: log all viewports per scene at 3440x1440 from `RSSetViewports` (d3d11.cpp:1755); if the UI is stretched, add a game-side hook on the UI camera or an HLE viewport rewrite (clamp UI viewports to a centered 16:9 rect, keyed on viewport/scissor shape). Black bars for FMV: the same rewrite on the movie quad's draw.
- Risks: culling frustum and LOD are not aspect aware (edge pop at 21:9, 32:9); cutscene cameras authored for 16:9 reveal off-set geometry; post chain (bloom, DOF) viewport assumptions.
- Effort: FOV slider S-M; ultrawide 3D check S; UI and FMV pillarbox M (unknown until the viewport log exists); proper ultrawide cutscenes L.
- Verify: `--set Resolution=3440x1440 --set ScreenMode=SM_BORDERLESS`, shots in field, menu, battle, event, FMV; viewport log per scene; at 16:9 the FOV hook with factor 1 must give a bit-identical frame dump.

## 6. Draw distance / LOD bias

- Current state: no setting. LOD is Phyre `PLODGroup`/`PLODLevel` (class names at 0xD85180-0xD853F0, `0x6C4F70` constructor), driven by map data distances; the camera far plane is the second float of the camera params object `0x2AED560` (read by 0x3CBB30 as `[rcx+4]`); fog (`EnableFog`, `FogColor`, `PS2FogVec` at 0x1E4095/0x1F7790) hides distance cuts. Actor draw clip debug at 0x332440. The original game has fixed distances per map.
- Code locations: far plane 0x3CBB30 (`[rcx+4]`); PLOD selection near 0x6C4F70 and its consumers (not traced); texture LOD bias is the sampler's `MipLODBias` (item 8).
- Sketch: (a) far-plane scale at 0x3CBB30 only extends the clip, not the engine's own per-object culling and LOD switch, so by itself it changes little and costs depth precision; (b) real draw-distance work means finding the PLOD distance thresholds and per-actor/object cull distances (0x332440 neighborhood, the 0x426500-0x428E40 draw-clip routines) and scaling them: unmeasured, likely 5-20 sites; (c) HLE cannot help except `MipLODBias`.
- Risks: popping hidden by fog; map data has baked LOD and sectors loaded by distance (draw distance may be limited by streaming, not rendering); cost high on crowded maps.
- Effort: L (research plus per-map checks). Not recommended before items 1-5 and 8.
- Verify: shot pairs of a long vista (Dalmasca Westersand), draws per frame from the recorder (`D3D_RECORD`), frame time.

## 7. Uncapped cutscene frame rate (are in-engine cutscenes locked to 30?)

- Current state: the recomp runs the engine at any rate from 60 up with no interpolation (README line 31, frame-timing.md "Native 120 fps"): every frame runs an update and 30 Hz systems are rewritten to tick per 30 Hz step (`StepAt`, frame_rate.cpp:140-147; the 136 call sites of 0x1EDDA0/0x1EDE80/0x1EDEC0 are handled). The retail 30 fps limit is the `FrameLimit` setting (30/60, S+0x48; `0x1EDDC0(fps60)` sets the timing globals 0x1DFE0B4/B8/BC and flag 0x1F82E38). In-engine events share the mode-handler loop (0x22A580 switch), so they are not capped separately. The refinery cutscene was checked at 60 and 120 for duration only (retail-compare.md:526-541, "matches within 0.4%"), not smoothness. Unknown: whether event animation and the event camera are sampled at 30 Hz inside the engine (Phyre animation evaluates per update, so likely smooth, but the camera path 0x3820C0 and event scripts may step at 30 Hz); frame-timing.md records field idle animation changing on 63 of 63 consecutive frame pairs but has no cutscene number.
- FMV: `.webm`, 30 fps source; 0x67ABF0 takes a decoded frame on odd call counts and the recomp sets bit 0 from `StepAt` (frame_rate.cpp:794-802), so FMV shows R/2 frame updates a second and cannot exceed the source rate. Above-30 FMV needs interpolation or re-encoded movies; out of scope.
- Hook points if a cutscene is found stuck at 30: the scene camera 0x3820C0 (record the per-tick camera and blend per frame: the "Plan for interpolation" in frame-timing.md, still open), `0x184960` (update; sets flag 0x1DFE0C0), the mode byte 0x2064AD3 branch (frame_rate.cpp:1178).
- Risks: interpolation per scene type can mis-blend cuts (camera teleports at shot changes); audio is unaffected if only camera and bones are blended.
- Effort: verification S (consecutive-frame dump in a cutscene, count distinct pairs); fix if needed M-L.
- Verify: `DUMP_FRAMES` plus a consecutive-frame diff in the refinery cutscene at 120 fps, count distinct frame pairs per second for the camera and a character pose; compare with field idle (63/63 reference).

## 8. Texture quality / mip bias

- Current state: no setting. Textures come from the game's own packs; the only mip control is the sampler: Phyre `PSamplerState` has a LOD bias at `[obj+8]` (copied into the desc by 0x61DAFC) and a `setLodBias` script binding (0x5E79AC). Texture replacement already works through VBF overrides (README), so higher-res textures are a content problem, not a renderer one.
- Code locations: HLE `CreateSamplerState` d3d11.cpp:1371 (field `MipLODBias`); game: 0x61D9C0 builds the desc, 0x61DB77 creates the sampler.
- Sketch: in the same custom CreateSamplerState handler as item 3: for non-comparison, non-point samplers with `MaxLOD > 1` set `MipLODBias = -0.5` to `-1.0` via a knob (a negative bias sharpens, with aliasing; the usual partner of 16x anisotropic). Do not touch samplers at `MaxLOD == 0`.
- Risks: shimmer on high-frequency textures, crawl on alpha-tested foliage and hair.
- Effort: S (shares item 3's handler).
- Verify: same shot pairs as item 3 (distant ground and walls), sampler log, a short capture for shimmer.

---

## Value for effort ranking

1. Item 4 (shadow size 4096): S, guest-side patch of the table at 0x900F00 or a hook on 0x1DE5A0; large visible gain, no HLE work.
2. Items 3 + 8 (forced anisotropic and mip bias): S together, one custom handler for `CreateSamplerState` (d3d11.cpp:1371) behind env/`--set` knobs; log the sampler descs first.
3. Item 1A + 5 verification (Resolution above window as supersampling, plus a 3440x1440 run): S to test; the unknowns are whether 0x1DD420 snaps Resolution and where the UI/FMV layout anchors; the FOV hook (0x3CBB30, S-M) rides on the same run.
Later: own post AA at present (M), real render scale (L), cutscene smoothness check (S to measure), draw distance (L).

## Unknowns that block a more exact estimate (need one live session)

- Sampler descs the game creates (log), RT sizes per scene (`D3D_RTLOG`), viewports at 3440x1440 per scene, what scene-mode byte `0x2064AD1` values 1-3, 5 are, whether a Resolution larger than the window snaps in 0x1DD420.
