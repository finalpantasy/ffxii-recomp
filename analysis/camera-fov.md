# Camera field of view (research, 2026-12-16)

Goal: a Field of View option (wider for ultrawide, or by taste) with the HUD markers over
characters still in the right place. Not built yet; these are the live facts found with the
dev port (runs c6624-c6627, Medium save, field, 1024x768, hidden and muted).

## What draws the 3D scene
- The PhyreEngine camera object is `[0x1F7F598]` (getter 0x189120). Its view block starts at
  +0x690 (passed as r8 to the culling setup 0x1EF6D0): projection matrix at +0x6C8 (row 0 x
  scale 1.568, row 1 y scale 2.788 in the field), near +0x750 (0.1), far +0x754 (1000),
  aspect +0x758 (16:9), fov +0x760 (0.785398 = 45 degrees), zoom +0x764 (1.1547). y scale =
  cot(fov / 2) * zoom, x scale = y scale / aspect.
- The projection and fov are rewritten every frame (a poke lasts one frame). A static scan
  finds no plain store to +0x6C8 in a per-frame function, and the stores to +0x760
  (0x16E4A0, 0x175EF0, 0x236A60) are not called per frame, so the writer is probably a block
  copy, maybe on the render thread. `tools/hwwatch.py` got 0 hits even on reads at that
  address in this build, so it could not name the writer.
- 0x1EF560 builds the culling frustum from fov (+0x760); 0x3CBC40 is a separate (minimap or
  other) perspective helper and does not affect the scene.
- 0x17ED50 (called once per frame from 0x376470) copies the camera's projection into the
  global 0x1F7F550.

## Two ways tried
1. Scaling the camera's projection (x and y scale times k, fov to 2 atan(tan(fov/2)/k)) at the
   entry of 0x17ED50 widens the scene and culling stays right, but the HP bars over the
   characters stay where the old projection puts them: the HUD uses the game's own camera.
2. The game's camera table: the value 0.785398 sits in pairs at 0x2092A48 + n * 0x2E0 (and a
   few other addresses up to 0x2097A98), outside the save block. Setting all 62 of them to
   1.05 widened the scene AND moved the HP bars with the characters (c6627 tbl.png). The
   values persist (the game does not rewrite them every frame).

## Next step for an option
Find the reader that turns the table fov into the PhyreEngine camera fov (+0x760) and the HUD
projection, and scale there; or keep a per-frame shadow of the table entries (new game value
-> store base, write base * k). Then a Config row: the main page is full and the Graphics page
has no free slot, so it would extend an existing row (as Shadows and Post-Process AA do) or
borrow a title-only id (`analysis/config-menu-rows.md`). Check event cameras (they may write
their own fov) and the battle camera before shipping.
