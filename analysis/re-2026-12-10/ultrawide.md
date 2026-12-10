# Ultrawide: UI canvas, FMV, Resolution snap (static, 2026-12-10)

Static only (dis64/callers64/xref64 + raw .rdata reads; .rdata file off = VA - 0x121200, .data = VA - 0x121A00). No run.
cfg = display manager `*0x1F82D18` (0x180 bytes, ctor 0x1DC5C0, singleton getter 0x1DDAB0). S = settings `*0x1F82D20`.

## Constants block 0x8C5B30 (all float)
0x8C5B30 1/512, 0x8C5B34 1/128, 0x8C5B38 1.7777778 (16:9), 0x8C5B3C 29.97, 0x8C5B40 255, 0x8C5B44 448,
0x8C5B48 512, 0x8C5B4C 540, 0x8C5B50 960, 0x8C5B54 1024, 0x8C5B58 1080, 0x8C5B5C 1920. Refresh set: 0x8F8D80 30, 0x900A10 29, 0x900A14 59, 0x8F6D54 60.

## 3. Does 0x1DD420 snap Resolution to the mode list? YES (high confidence)
- 0x1DD420 (called from ctor 0x1DC63E and re-init 0x1DC7F3) enumerates DXGI modes (0x1C-byte DXGI_MODE_DESC) into a stack array, then:
  - drops every mode with Width < 1280 (0x500) or Height < 720 (0x2D0);
  - keeps only refresh `Num/Den` (integer div) in {59,60}; also {29,30} when `S[18]` FrameLimit != 1 (0x17D8F0 returns `[S+0x48]`). Compare at 0x1DD5FD-0x1DD61C. A monitor that exposes its ultrawide mode only at 100/120/144/165 Hz loses that mode;
  - dedups on WxH, sorts ascending (0x1DD65A-0x1DD74C), copies to `[cfg+0x28]`, count `[cfg+0x20]`;
  - picks `[cfg+0x24]` = index with the closest PIXEL AREA |w*h - setW*setH| to `S[1]` Resolution (0x1DD7F4-0x1DD85C). Aspect is not considered: an off-list 3840x1080 (4.15 MP) snaps to e.g. 2560x1600 (4.10 MP).
  - empty list: single fallback entry = setting WxH at 60 Hz (0x1DD754).
- 0x1DC730 then takes WxH from the list (`[cfg+0x28][cfg+0x24]`) when ScreenMode `[cfg+0x18]` != 0, else from the window list `[cfg+0x40][cfg+0x38]` built by 0x1DD8E0 (window list = mode list + WindowSize `S[11]`), and calls 0x1DDBA0(cfg,w,h), which WRITES BACK `S[1] = (w<<16)|h` through setter 0x1DF340 (0x1DDBE7) and tails into 0x1DDAC0 (sets the display size). So a `--set Resolution` absent from the filtered list is silently replaced (the setter hook in settings_runtime.cpp re-applies the override only if it intercepts that 0x1DF340 call; check).
- Hook: `SetEntryHook(0x1DD420)`: after orig, if the override WxH is not in `[cfg+0x28]`, grow the array (allocator 0x210EC0, free 0x210EB0), append {W,H,60,1,fmt from entry 0,...}, re-sort not needed, set `[cfg+0x24]` to it and `[cfg+0x30]=60`. Cheaper alternative: HLE `GetDisplayModeList` (dxgi.cpp:338) appends the requested WxH at 60/1 so the exact-area match wins (diff 0). Also widen refresh filter: patch 0x1DD5FD `test dil,dil; jne` to an unconditional `jmp 0x1DD64A` (keep every refresh) if 120/144-only modes must appear.
- Live check: `--set Resolution=3440x1440 --set ScreenMode=SM_BORDERLESS`; read `[cfg+0x20]`, list at `[cfg+0x28]`, `[cfg+0x24]`, `[cfg+0x10]/[cfg+0x14]` and `S[1]` after boot; expect 0x0D7005A0.

## 1. 2D UI/HUD layout (medium-high confidence on canvas, medium on anchoring)
- Virtual canvas is 1920x1080, authored on the PS2 512x448 grid: 0x181630 maps PS2 (x,y) to canvas: `x' = (x - 0.5*(1920/w16)) /512 * (1920/w16) + 960` with w16 = 0x183280 (PS2 width at 16:9 = h*1.7778/w), `y' = (y-540)/448*1080 + 540`. Per-axis canvas getters 0x1D7110 (1920 or 512) and 0x1D70D0 (1080 or 448) switch on 0x1B1620() and `[0x1B1C00()+0x3A98]` (new-UI vs classic). Group of 1920/512/1080/448 users: 0x1D733A, 0x1D76A0, 0x1D7A77, 0x1D7DD0, 0x1D82D0, 0x18AA30, 0x182B40.
- Design aspect 0x1DD110 = constant 16:9. Display aspect 0x1DD120 = `[cfg+0x10]/[cfg+0x14]` only when `[cfg]==1` (0x5C5230 always 0), else 16:9.
- KEY: 0x17FFD0 `uiScaleX = 1.7778 / displayAspect` (21:9 3440x1440 -> 0.744; 32:9 -> 0.5; 16:9 -> 1). 28 call sites. It is used as an NDC x scale, i.e. the engine already squeezes UI into a CENTERED 16:9 column (pillarboxed HUD), not stretched and not edge-anchored:
  - 0x1B7D50+0x109: widget property "positionOffset" (string 0x8F8D60) gets `[widget+0x28] = uiScaleX`.
  - 0x1D8B20: full-screen quad builder, x = +-uiScaleX, y = +-1 -> the quad covers only the 16:9 centre. Used by 0x1D8BB0 <- 0x1D9080 (screen fade, alpha ramps to 255, from 0x17D6E0+0x139). At 21:9/32:9 fades and white/black-outs will NOT cover the side bars (expected visible bug).
  - 0x2B6B50 (callers 0x2B88ED, 0x2B8A87, 0x2B9876): clamps against uiScaleX with tunables in .data 0x1E0CE50=0.67, 0x1E0CE54=0.6, 0x1E0CE58=1, 0x1E0CE5C=21 (thresholds 1.0, 21*0.0625, 1/3); likely a menu/map panel width fit.
  - other sites: 0x191130, 0x2421CA, 0x29D380, 0x2A39CB, 0x2C7BB3, 0x2CCF97, 0x3745C0, 0x39CDC0, 0x39CF10, 0x449E04, 0x455E1A, 0x45B43C, 0x45ED2B, 0x462577, 0x505857, 0x5060C9, 0x52D920, 0x6CAC40 (not read).
- Change for 21:9/32:9: nothing for the HUD safe area (already centred 16:9 if `[cfg]==1`). Fix fades: `SetEntryHook(0x1D8B20)` -> after orig write `[rdx+0]=-1,[rdx+0x10]=1,[rdx+0x20]=-1,[rdx+0x30]=1` (x to full width). Optional edge-anchored HUD (party list right, minimap left): per-widget, needs live widget tree; out of scope.
- Live check: at 3440x1440 read `[cfg]` (must be 1, else the whole path is 16:9 and UI stretches); call/log 0x17FFD0 result (0.744); screenshot field HUD and a fade (map transition) for side-bar coverage.

## 2. FMV scaling (NOT FOUND, low confidence)
- Movie path: 0x1B82F0 -> 0x67A990/0x67A9B0/0x67A410/0x67ABF0/0x67A2F0 (webm decoder, D3D calls through import thunks 0x8C2220-0x8C2230). None of these call 0x17FFD0, 0x1D8B20 or touch the 1920/1080 constants in their first 0x300 bytes; the movie quad rect is not located.
- Hypothesis: the decoded frame is drawn through the same UI path (pillarboxed by uiScaleX) or as a raw full-screen quad (stretched). Decide live.
- Change if stretched: hook the movie draw (find via RSSetViewports/Draw log during FMV in d3d11.cpp:1755) and scale the quad x by 0x17FFD0's value; draw black by ClearView of the two side rects in the HLE (FpsOverlayDraw template, dxgi.cpp:572) while the movie object is active (`[obj+0x678]` decoder state non-null).
- Cutscene letterbox: the 3D is Hor+ (0x3CBB30), so in-engine cutscenes show extra width; no bar drawing code found. Proposal: HLE ClearView side rects outside the centred 16:9 (x0 = (W - H*16/9)/2) when scene-mode byte `[0x2064AD1]` is the event value (identify live), optional, user toggle.

## Proposed order
1. GetDisplayModeList append (HLE) or 0x1DD420 post-hook -> Resolution takes. 2. Live: confirm `[cfg]==1`, uiScaleX, HUD pillarbox. 3. 0x1D8B20 full-width fade. 4. FMV viewport log, then quad/bars.
