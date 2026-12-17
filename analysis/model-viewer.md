# In-engine model viewer (2026-12-17)

A way to review character models and textures inside the running game: an orbit camera around
a character or a world point, with the HUD hidden, set up in a sunlit desert by default.

## Use

```
ffxii-dev view open --data <copy of a save folder> [--res 2560x1440] [--map 0EC:0] [--mods DIR]
ffxii-dev view set yaw=180 pitch=8 dist=3 height=1
ffxii-dev view turntable --n 8 --out sheet.png     # labeled sheet of 8 views around the target
ffxii-dev view shot out.png                        # one clean frame at full size
ffxii-dev view target <actor hex>                  # actors near the player: `ffxii-dev npcs`
ffxii-dev view hud on | off ; view off             # back to the game's camera
ffxii-dev view solo Ashe                          # party of one (slot 0-5 or name); view party restores
ffxii-dev view reload                              # warp back into this map so edited files load again
```

- `open` writes viewer settings into the folder's GameSetting.ini (the given resolution, high
  quality, High shadows, self shadows, 16x anisotropy, 60 fps), starts the game with quick start
  at map 0EC entrance 0 (Dalmasca Westersand, daytime), waits for the field, turns the orbit
  camera on and hides the HUD.
- MCP: tool `game_view` (op open, on, off, state, set, target, hud, shot, turntable, solo, party, reload; args as the CLI). `shot` and `turntable` return the image, so an agent can review a model by eye.
- Dev port: `view <cmd>` (src/dev_server.cpp), run on the game thread.
- Yaw is in degrees around world up; 0 puts the camera on the target's -z side. At the default
  spot the party faces +z, so 180 looks at their faces. Pitch is above the horizon, dist and
  height in metres (the look-at point is the target plus `height`).
- `--mods DIR` points the run at a mods folder and turns on mods watch, so a changed mod
  rebuilds the index at once; `view reload` then warps back into the current map and entrance
  (about 1.4 s) with the viewer still on and the HUD still hidden.
- `solo` sets the battle party with `lineup` and keeps the original in the Luau global
  `VIEW_PARTY` for `party`. A story guest (such as the one in the default save) stays.

## How it works

- The field camera hands its camera block to 0x3829D0 every frame (rcx; 0x259820 also stores
  the pointer at 0x20972F0). The block (y up): view matrix at +0x20 (row vectors, translation
  row at +0x50 = -eye dot each axis), world matrix at +0x60 (rows right, up, back, eye at +0x90),
  look-at point at +0xA0. src/viewer.cpp writes a look-at camera there at the entry of 0x3829D0
  (engine hook, owner `viewer`, installed at the first `view on`). The HP markers follow it.
  Writing the block after 0x259820 returns is too late (the frame has already used it).
- HUD: SwARc 0082 skips draws with the 2D vertex shader FC8DBDDC3FA2F656 except its two
  scene-pass pixel shaders (28B080D010CF20D2, C21CA75265670369) while `recomp::hle::g_hide_ui`
  is 1 (`FFXII_D3D_HIDE_UI=1` from the start). Found with `FFXII_D3D_PASSLOG` at 2560x1440: every
  HUD pass after the tonemap and AA uses that vertex shader; the pixel-shader-only skip
  (A8E24818145574A7) left the HUD in place.

## Verified

Desert, 2560x1440 (run `lanes/coverage-run/gfxab/view`): `view open` reached the field with the
HUD hidden, and `view turntable --n 8` produced eight views around the leader at 45 degree
steps (faces at 180, backs at 0), no FATAL.
`view solo` left one party member plus the story guest; `view party` restored the lineup.
`view reload` warped back in 1.4 s with the viewer state kept, no FATAL (run `gfxab/view2`).
Texture edits show live (2026-12-17, SwARc 0083): with mods watch on (`view open` turns it on) every texture is hashed even while no replacement exists, and each mods-folder change makes loaded textures look their hash up again at their next bind. A texture mod copied into the mods folder during the run showed on the character about 8 s later with no warp (run `gfxab/view3`, before, live, after `view reload`; the test files invert alpha too, so the body drew see-through). `view reload` is for other edited files (models, scripts, data), which load when the map loads again. Edited files under the same name load again too (the loaded-file cache is dropped on each change).

## Open

- Turntable shots run with the game running (idle animation moves between views).
