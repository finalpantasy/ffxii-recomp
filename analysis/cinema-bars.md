# Story-scene black bars

Config > Cinematic Black Bars (main page, borrowed id 0x1D, ini `CinemaBars`, `--no-letterbox` / `--letterbox`) hides the black bands that story scenes draw over the top 9 and bottom 92 lines of a 1024x576 frame. The default keeps the original look.

## What draws them

Two kinds of draws, both removed (SwARc patch 0076, `letterbox::Skip` in `platforms/win32/src/win32/d3d11.cpp`):

1. **UI strips.** The game's 2D UI pixel shader (DXBC checksum `A8E24818145574A7`, vertex shader `FC8DBDDC3FA2F656`, 48-byte vertices: clip position xyzw, then color rgba) draws opaque black full-width triangles that touch the top or bottom clip edge. A draw is dropped only when every triangle has rgb 0, w 1, |x| >= 1 at each vertex, and touches exactly one of y = 1 or y = -1. Full-screen fades (touching both edges) and other UI never match. Vertex data comes from the persistent guest copy recorded at `Unmap` and the slot-0 vertex buffer bound by `IASetVertexBuffers`.
2. **Scene-pass strips.** Shader `A247C1A2C9A7EB55` draws into the scene MRT pass with full-width viewports on the top or bottom edge, under half the target height. Removing only these leaves the bands black; removing only the UI strips leaves them too. Both are needed.

## Test

`lanes/coverage-run/lbx.sh` with `WAITFOR="load box closed" NOWARP=1 FFXII_QUICK_MAP=121` and a test mod that hooks 0x233C10 to write story 100 replays a Rabanastre scene. Column 256 of the 512x384 shots: bars off gives picture rows 48-335 (the 16:9 area inside the 4:3 window); bars on gives 53-289/320. Checked both ways on 2026-12-16, no fatal.

Debug switches left in: `FFXII_D3D_SKIP_PS=<hash>` drops every draw with that pixel shader; `FFXII_DUMP_ON_BARS=1` and `FFXII_PASSLOG_ON_BARS=1` start target dumps or a pass log once 300 bar draws have been skipped.
