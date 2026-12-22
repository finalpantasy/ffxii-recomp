# Temporal anti-aliasing and upscaling

Code: SwARc `platforms/win32/src/win32/motion.cpp`, `motion.h`, `motion_hlsl.h`. Off by default.

## Temporal anti-aliasing (2026-12-22)

Config > Graphics Settings > Post-Process Anti-Aliasing: "TAA" and "TAA + Sharpen"; launcher Graphics >
Edge smoothing; `--taa on|off`; ini `TemporalAA`. It switches at once. It does nothing while frame
interpolation records frames on deferred contexts.

- **Place:** `motion::Resolve`, before the first YEBIS draw (pixel shader `526C11076835A665`), after our own
  effects and before tone mapping, SMAA and the HUD.
- **Jitter:** the viewport of draws made with the game's camera moves by less than a pixel (Halton 2,3; 16 steps),
  so no constants change and the HUD stays put.
- **Motion of skinned and moving meshes:** a stream-output twin of the bound shader writes clip positions to a
  buffer; the resolve draws this frame's and last frame's together.
- **Motion of the camera:** the scene constants are camera-relative and hold no position. The eye's step is the
  median over static meshes of WorldView * WorldInverse (`FindEye`, `OriginFromEye`).
- **Uncovered places:** each pixel also stores the depth it should have had in the previous frame. Where that
  frame had something nearer, history is dropped. Without this a fast orbit left a striped halo beside characters.
- **Out-of-date history** is clipped to the mean and spread of the 3x3 neighbourhood in YCoCg.
- History starts over on a camera cut (eye step over 2 units, or a turn over about 26 degrees).

Error of the previous frame against this one (x1000), with motion and without: orbit 8.2 / 54.0, running
8.5-9.0 / 47-49 (map 0x0EC, 1280x720). Drops: none.

Test scripts: `parked/motion-vectors/taa.sh` (off against TAA, standing and in an orbit) in the lane folder.
Debug keys in the `FFXII_FX_CONTROL` file: `mv`, `mv_view` 1-5, `mv_jitter`, `mv_check`.

Known limits: wind-blown plants, particles and transparent surfaces have camera motion only. In a very fast turn
the picture is slightly softer and a thin fringe can show beside characters.

## Upscaling: not built

What FSR 2 needs is now there (colour, depth, motion, jitter, reset on a cut). Missing: drawing the 3D picture at a
lower size while everything after the resolve stays at full size. Today's Render Scale does its upscale inside YEBIS.
Open: whether the scene draws into the top-left part of full-size targets at scale 0.5 (`FFXII_D3D_PASSLOG`).

- **FSR 2.2.1** (MIT): needs AMD's shader source and a D3D11 backend of our own.
- **XeSS** on D3D11 runs on Intel Arc only.
- **DLSS:** the NGX headers and link library cannot go into an open repository. A runtime-only route is not found yet.

The exe's own temporal switch in YEBIS (0x70AB80) uses camera motion only and is not used.
