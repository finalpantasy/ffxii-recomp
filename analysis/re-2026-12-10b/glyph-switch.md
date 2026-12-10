# glyph-switch (static, 2026-12-10, ~10 calls)

Result: there is no pad-vs-keyboard flag at the texture-pointer level.

- xref of 0x208eaa8 (buttonicon) and 0x208eab8 (keyboard): only sub_2467a0 (load, once, if null) and sub_246a10 (bind). No other reader.
- sub_2467a0 (sole caller sub_253837+0xa7) ALWAYS loads both sheets plus 3 others, builds ONE 7-slot / 0xd6-sprite set (0x208ea88). sub_246a10 (set callback) binds buttonicon to offset [set+0], keyboard to [set+0x10]. No condition in either function.
- So both sheets are resident together; the choice is made per sprite: the sprite index requested at draw time lands in a slot-0 (pad) or slot-4 (keyboard) sprite. The switch is therefore a caller-side condition choosing the sprite id (or a sprite-id remap table), not a texture swap.
- Draw users of the other sheet ptr 0x208ea90 are sub_2426f0/242a80/242f30/243030/243160/243f70/244070 (not glyph pad/keyboard).
- sub_2468a0 (24 callers) is a widget callback dispatcher (calls [obj] with a 0x11 event), not a glyph lookup: not the switch.
- Ruled out earlier: 0x2064ad3, 0x2ea5379. Device count 0x2ea9500 is only read in sub_797690 (device enumeration).

Next lead (not done): find the code mapping button id -> sprite id (read of the sprite-set data at 0x208ea88 is only via the engine sprite API sub_249180 handle, so trace callers of sub_245020 / sub_244f00 seen in menu code 0x29c850, and of sub_249180 sprite getters); then look for a byte read of "last input device" there. Live: break on sprite-draw with sprite id in keyboard range, diff bytes between pad and key input.
