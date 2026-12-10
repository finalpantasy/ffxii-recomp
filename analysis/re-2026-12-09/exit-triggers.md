# Map exit triggers (static, 2026-12-09, agent-exittrig)

Verdict: exits are floor-triangle attributes in the map collision mesh, not script regions. The script object only
registers itself in a 16-slot table; the engine raises event 12 on `table[slot]` when the leader's current floor
triangle carries that slot. A dev trigger that needs no coordinates is in `agent-exittrig/trigger.lua`.

## Call chain (guest VAs = image VAs)
1. Exit entry init (`fn0`): `PUSHII 12; CALLPOPA 0x2a` -> handler 0x355540 -> 0x26B4A0: `obj+0x1C |= 1<<12` (enable event 12).
   `PUSHII N; CALLPOPA 0x11e` -> handler 0x350FB0 -> 0x26AD90: `qword[0x209A210 + 8*N] = obj` (N clamped 0..15).
   (Handler = qword at 0x1EED700 + id*32 + 0x20.) The slot N is NOT the entry number: dst_a01 entry 1 = slot 3,
   entry 2 = slot 1. Per-map list: `agent-exittrig/slots.tsv` (121 rows, 44 maps).
2. Each move step: 0x380C40 (floor follow) -> if the move vector is non-zero, 0x2327D0 finds the floor triangle
   (index at floor+0x52), then 0x3808A0 reads `attr = tri+0xC`, passes it through the override filter 0x232020,
   and stores `(attr>>3)&0xF` at floor+0x58 (= word +0x88 of the 0x130-byte mover record at [actor+0xC0]+0x138,
   pool 0x2B4E4C0, alloc 0x3DA8A0; the floor sub-struct is at record+0x30, init 0x380B80).
   Also `(attr>>13)&0x1F` -> +0x56 (material), bit 12 -> +0x60 bit 2.
3. Per frame 0x25B600 (called from 0x25DED0): leader = 0x3588B0(0x3590D0()); needs 0x3B7730()!=0, mover not
   flagged (+0x14F bit0), actor+9 bit0, actor+8 bit1, 0x265680()!=0. slot = s16 [[actor+0xC0]+0x138]+0x88;
   obj = qword 0x209A210[slot]; fn = obj word +0xE0 override, else event table entry 12 (script base +
   [rec+0x18], `+0x1A`); calls 0x3DBB60(obj, 6, fn, 0, 0) unless obj+0x18 == 1. That runs `fn1 mapjump`, whose tail
   is `CALLPOPA 0x8d` -> 0x355350 -> 0x314440 (map change).
4. Slot table cleared at 0x2695A0 / 0x266D10 / 0x26CEE3 (map load).

## Data format (collision mesh)
- Map pack: u32 n at pack+0x10, then n u32 `(type<<24)|(off/16)`, offsets relative to pack+0x10 (parser
  0x2F6AB0, jump table 0x2F72F8, 34 types). Type 0x18 = leader floor mesh -> D+0x40 (global 0x209A678 via 0x26E500(0));
  type 0x0C = second mesh -> D+0xA8 (0x209A680).
- Mesh block (parser 0x232380): u32 n, n u32 `(type<<24)|(off/16)` relative to block start. Type 0 grid header,
  3 triangles (32 B: f32 normal x,y,z; u32 attr; s16 v0,v1,v2 at +0x10/+0x12/+0x14; rest adjacency), 5 vertices
  (16 B: f32 x,y,z,w), 1/2/4 grid lists. Height on a tri: 0x231890.
- Exit trigger tris: `(attr>>3)&0xF != 0`. Exit point for a walker = any point inside such a triangle; the tool
  prints the area-weighted centroid, bbox and the largest trigger triangle's centroid per slot.
- Runtime override 0x232020: pairs (u32 mask, u32 value) at 0x209A3E0 + 8*i; i = material (0..31) then
  i = 0x40 + original slot. `attr = (attr & ~mask) | (value & mask)` for both. Map load zeroes the masks (0x26E992).

## Coordinates: pending
`agent-exittrig/vbfx` (Rust: VBF reader + mesh scan) is written but its `turn run` build (job #586) was still queued
when this agent stopped. When built:
`agent-exittrig/target/release/vbfx.exe "<steam>/FFXII_TZA.vbf" col ene_a01 dst_a01 ... > col.tsv` scans every
ps2data file whose path contains the map name for mesh blocks and prints slot, centroid, bbox. Join on (map, slot)
with `agent-exittrig/exit-coords.tsv` (x y z columns are `-` until then). Unverified: which archive file holds the
pack and whether it is further compressed inside; the scan is heuristic (n 3..8, types 0..5 with rising offsets).

## Dev trigger without coordinates (agent-exittrig/trigger.lua)
`$D lua "EXIT_SLOT=3"; $D lua -f agent-exittrig/trigger.lua`, then move the leader one step (`walkto` 1 unit away).
It sets the slot-0 override pair (0x209A5E0 mask 0x78, 0x209A5E4 value slot<<3), so every ordinary floor
triangle reports the chosen slot; 0x25B600 then fires event 12 on the registered object and the mapjump fn runs
(its own story/save guards still apply). Expect map id at 0x2164280+0x1244 = target. Not run live (static brief).
To undo without a map change, write 0 to 0x209A5E0.
