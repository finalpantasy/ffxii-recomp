# Touch-region (walk-in trigger) geometry: where it lives and how to decode it (static, 2026-12-10)

Answer: the geometry is not in a separate region table or the map pack. Each region entry places itself with
syscall 0x25 (`CALLPOPA 0x25`) in its own fn1/main. The arguments are immediates (PUSHII) or entries of the EBP's own
float table (PUSHF idx). The earlier note "they live in map region data, not in EBP" (story-546-1338-callers.md) is wrong.

## Syscall 0x25 (set region shape)
- Push order, then `CALLPOPA 0x25`: `x, y, z, w, d, rot`. For example grm_a04 e13 fn1: `PUSHF #10; 13; 16; 3; 4; 0`.
- Handler: 0x3531E0 -> 0x352C00 (syscall table 0x1EED700 + id*32, handler at +0x20). It writes the shape at obj+0xB8:
  x y z f32 at +0/+4/+8, w d at +0x30/+0x34, +0x5D bit1 = position set, bit2 = size set. Source: agent-touch/notes.md.
- Hit test 0x25C830 -> 0x3DA5A0: horizontal footprint (distance minus extents) plus a vertical band. On entry it fires
  event 3 (touch). Events 4 and 5 are touchon and touchoff. The event-to-function map is at script base + entry raw[6].
- rot is a float in radians (fon_b01 uses 0.466, -0.442, -0.798). Not checked: whether w and d are half or full extents.
  grm_a04's 3 x 4 worked live when the player was sent to the center.
- If the guard before `CALLPOPA 0x25` fails, the region keeps (0,0,0) and is never placed (rwg_d01 e7 needs save +0xA19 == 1).

## Float table (PUSHF operand)
- Value = f32 at `S + hdr[0x24] + 4 + idx*4`. S is the script section offset (0x80 in every file checked). The u32 at
  `S + hdr[0x24]` is the count. This is the same layout as the int table (`S + hdr[0x20] + 4 + idx*4`). ebpdis prints
  PUSHF as a raw index and does not resolve it.
- Validation: grm_a04 (h24 from the dis header) float #10 = 233.5. That matches the live touch.lua reading
  (233.50, 13.00, 16.00) 3 x 4 for region e13.

## Decoded examples
Files: run/ebp/ps2data/plan_master/us/plan_map/<grp>/<map>/global/<map>.ebp

| map | entry (obj) | call site | x | y | z | w x d | rot | guard before the call |
|---|---|---|---|---|---|---|---|---|
| rsn_b01 0x22B | e13 (0x10000d) | fn1 @0x45fc9 | 64 | 0 | 152 | 8 x 6 | 0 | none in fn1. Armed by e4 init REQEW 1,13,1 at 920 <= story < 930 |
| rsn_b01 0x22B | e14 (0x10000e) | fn1 @0x46137 | 67.9 (f#6) | 0 | 220 | 44 x 84 | 0 | none in fn1. Armed by e4 init REQEW 1,14,1 at 990 <= story < 1000 |
| fon_b01 0x1E8 | e20 (0x100014) | main @0xa9c2 | 56.5516 (f#0x158) | 13.1193 | 455.3181 | 3 x 11 | 0.4663 | story <= 3070 (v121) |
| fon_b01 0x1E8 | e21 (0x100015) | main @0xb0db | 70.8138 (f#0x15f) | 0.5367 | 511.7790 | 3 x 5 | -0.4418 | same pattern (POPXNCJMP before it) |
| fon_b01 0x1E8 | e22 (0x100016) | main @0xb7f1 | 170.2373 (f#0x165) | 0.1324 | 530.0080 | 3 x 14 | -0.7977 | same pattern |

fon_b01 header: S=0x80, h24=0x1c24, float count 408. rsn_b01: S=0x80, h24=0x42d28.

## Live use (untested here)
- rsn_b01: S 920, warp 0x22B, `walkto 64 152` (e13 -> 930). S 990, warp 0x22B, `walkto 67.9 220` (e14 -> 1000).
- fon_b01: S 3070, warp 0x1E8, `tp 56.55 455.32` (e20). Any one of e20, e21 or e22 gives 3100.
- Confirm placement first with `agent-touch/touch.lua` (row R, entry N, chk = armed).

## Gaps
- No live check of the rsn and fon coordinates. Only grm_a04 is checked live.
- Not checked: the PUSHII-to-float conversion in handler 0x352C00 (y = 0 in rsn may be snapped or ignored), and whether w and d are half extents.
- Possible tooling step: make ebpdis print PUSHF values (float table at S+hdr[0x24]+4) and annotate `CALLPOPA 0x25` as region(x,y,z,w,d,rot). That would decode every map's regions in one pass.
