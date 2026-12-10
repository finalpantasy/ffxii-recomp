# FMV frame rect + cutscene letterbox (static, 2026-12-10b)

Static only (dis64/callers64/xref64/xstr64 on FFXII_TZA.exe). No run. Follows static-1210/ultrawide.md section 2.

## Finding: the movie has no screen rect; it is a constant NDC fullscreen triangle

The movie frame is not drawn as a quad with a computed pixel rect. The movie system init writes a
fullscreen triangle in clip space (NDC) plus UVs, once, into two locked vertex streams. The visible
size therefore comes only from the viewport/render target at draw time, so on ultrawide it stretches.

Call chain:
- `0x1B7EE0` creates the movie manager, stores it in `[0x1F81218]`; player object at `mgr+0x678`
  (`0x67A350`/`0x67A480` open, decode; video w/h stored at `player+0x2E0`/`+0x2E4`; the decode target
  texture is made 1920x1080 at `0x67A551`/`0x67A558` -> `0x16DEC0`, `player+0x2A8`).
- `sub_1B7941` (movie system init): makes a 1920x1080 render target (`0x1B7967` edx=0x780, `0x1B797C`
  r8d=0x438 -> `0x60DD70`, object `[rsi+0x108]`), then `0x1B7C4D call 0x1B72B0`.
- `sub_1B72B0`: gets two geometry streams (`0x671B30` lock, `0x674610` commit), then writes:

| VA (instr) | imm VA | field | value |
|---|---|---|---|
| 0x1B7574 | 0x1B7576 | v0.x | -1.0 (0xBF800000) |
| 0x1B757A | 0x1B757D | v0.y | -1.0 |
| 0x1B7581 | 0x1B7584 | v0.z | 1.0 |
| 0x1B7588 | 0x1B758B | v1.x | 3.0 (0x40400000) |
| 0x1B758F | 0x1B7592 | v1.y | -1.0 |
| 0x1B7596 | 0x1B7599 | v1.z | 1.0 |
| 0x1B759D | 0x1B75A0 | v2.x | -1.0 |
| 0x1B75A4 | 0x1B75A7 | v2.y | 3.0 |
| 0x1B75AB | 0x1B75AE | v2.z | 1.0 |
| 0x1B75B2 / 0x1B75B5 | | uv0, uv1 | (0,0), (2,0) |
| 0x1B75BD / 0x1B75C1 | | uv2 | (0,2) |

Math: the standard oversized triangle (-1,-1),(3,-1),(-1,3) with UV (0,0),(2,0),(0,2) covers
NDC [-1,1]^2 with UV [0,1]^2; the area outside is clipped. Screen rect = full viewport.

Confidence: medium-high that this is the movie composite (it is inside the movie-system init that
also creates the 1920x1080 movie target). Could still be a shared blit; confirm live (see below).

## Proposed hook (pick A)

Target: centred 16:9 rect, `w16 = H*16/9`, `x0 = (W - w16)/2`, `s = w16/W` (s<1 on ultrawide).

A. HLE viewport (preferred, no binary patch). In the d3d11 HLE, when the movie is active
   (`[[0x1F81218]+0x678]` player state non-null / `player+0x4F4`==1 after open), for the draw that uses
   this 3-vertex stream (Draw(3,0) with the movie target bound as SRV), call RSSetViewports with
   `{x0, 0, w16, H}` and before it ClearView/ClearRenderTargetView the two side strips black.
   Works for every resolution and for resolution changes after init.

B. Patch the triangle x (only if A is impossible). Scaling x by s alone is wrong: the triangle
   (-s,-1),(3s,-1),(-s,3) still covers x in (s,3s) near the bottom, which samples u>1 (clamped edge
   smear on the right). A correct geometry-only version needs a quad (4 verts / 2 tris), which the
   stream size (3 verts) does not allow. So B needs both an x scale and a scissor rect; use A.

Note: the triangle is written once at init (`sub_1B7941`), so any VB rewrite must re-run on a
resolution change; another reason for A.

## Cutscene letterbox bars: not found

- xstr64 for "etterbox", "inema", "ideBar", "blackbar": no relevant strings.
- No bar-drawing code seen in the movie manager range 0x1B7400-0x1B8800.
- In-engine cutscenes are Hor+ (0x3CBB30 per static-1210), so they show extra width rather than bars.
  If the game draws bars, they are likely ordinary 2D sprite rects in the event/UI layer, not here.
- Proposal stays as in static-1210: HLE ClearView of the side strips outside the centred 16:9 while the
  event scene-mode byte `[0x2064AD1]` has the event value (identify live), behind a user toggle.

## Live checks needed (not done, static only)

1. During an FMV, log Draw calls with VertexCount 3 and the bound SRV; confirm one matches the
   movie target `[mgr+0x108]` (1920x1080) and that its VB holds the floats above.
2. Confirm the viewport at that draw is the full back buffer (expected cause of stretch).
3. Breakpoint `0x1B7574` once at boot/first movie to confirm `sub_1B72B0` runs for the movie path.
