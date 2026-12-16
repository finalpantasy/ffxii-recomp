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

3. Only the render camera slots: eight slots at 0x2097300 + i * 0x110 (fov pair at +0x28 and
   +0x2C, cot at +0x30; 0x25A2C0 copies a 0xD0-byte camera into slot + 0x20) and the single
   camera at 0x2097B80 (fov pair at +0x08/+0x0C). Writing 1.05 to those 18 values alone widened
   the scene with the HP bars still over the characters (c6628). The slot is chosen per frame by
   0x259820 (it stores the current slot pointer at 0x20972F0 and calls 0x3829D0).

## The option (2026-12-16)
`src/config_rows.cpp` implements way 3. An entry hook on 0x259820 shadows the 18 values before
and after the original: a value other than the one last written is the game's new angle, which
becomes the base, and 2 * atan(k * tan(base / 2)) is written back (k scales the view's width and
height). k = 1 writes the bases back, so the change applies and reverts live. The cot at +0x30 is
left alone; the scene and the HUD follow the fov values.

- Config main page row **Field of View** (borrowed id 0x1C, after Frame Interpolation): 100%,
  115%, 130%, 150%. A fifth choice runs off the right edge of the page. Saved as `FieldOfView`
  in `ffxii_recomp.ini`; `--fov K` (0.5 to 2) overrides it. Id 0x1C had a get/set case and a
  record of type 8 but sat in no list. The wrappers 0x240330/0x240750, the only callers of get
  and set, would invert its value (byte map case 2), so the row is served at the wrappers.
- Record 0 had room for one more row only, so `PatchMainRecords()` copies it to a 184-byte block
  on the guest process heap and points table[0] at the copy; record 2 grows in place. The cursor
  passes the bottom of the 29-row page and wraps to the top (c6630).
- Verified (c6630, field, 1024x768): 130% from the ini widened the view with the HP bars over
  the characters; stepping the row (then five choices) to 120%, 110% and 100% applied at once, 100% matched the default
  frame, and the ini was rewritten. No FATAL.
- At 150% (four-choice build, 800x600): the field with the battle menu open on map 0xFD (c6631;
  the foes were pinned out of reach, so no foe markers were checked), a dungeon floor on map 0x45B
  (c6632) and an event message screen with its event camera on map 0x121, story 100 (c6634) all
  drew correctly, with the party's HP bars over the characters. No FATAL in any run.
- Trial Mode (c6642, stage 1, an engaged fight): the row is on the Trial Mode Config page too
  (record 0); switching to 150% mid-fight applied at once and the fight drew correctly with the
  HP bars in place. Record 1 (23 rows, starting with ids 0x18, 0x1A, 0x19) also gets both rows;
  it is not the title screen (which has no Config) and was not seen in game. A warp into a late
  story stage (c6643, 150%) played a pre-rendered movie, which the option does not touch.
- In-engine cutscenes (c6646 map 0x2BF story 105, c6647 map 0x121 story 100, both 150%, B tapped
  through the dialog): event cameras with subtitles drew correctly and wider, no set gaps seen in the
  frames checked, event flags ran 12DF9603 to 139603 to 400 (back in the field), 0 FATAL.
- The wider view draws more of each set; event cameras framed for the original angle may show
  set edges at 150%. 100% stays exactly the original.

## Hotkeys and pad chord (2026-12-16)
The field of view can be changed while playing, in 5% steps from 50% to 200%:

- Keyboard: **F9** narrower, **F10** wider (held: repeats after 400 ms, then every 90 ms).
- Pad: hold **Back/Select** and press **D-pad Up** (wider), **Down** (narrower) or **Left** (back
  to 100%). While Back is held, Back and the D-pad are hidden from the game; a Back press with no
  D-pad press reaches the game for 120 ms after release, so a plain Back tap still opens the map.

Each step is written to `FieldOfView` in `ffxii_recomp.ini`, so the Config row shows the nearest
choice and the value survives a restart. The pad chord uses SwARc 0070
(`recomp::hle::g_pad_buttons_filter`, applied to fresh XInput reads). Verified c6675 (Sunlit Path,
1024x768): F10 twice gave 1.05 and 1.1, Back+Up twice 1.15 and 1.2 with a visibly wider view and no
menu opened, a lone Back opened the map as in retail, Back+Left reset to 1.0, 0 FATAL.
