# Trial Mode stage clear / advance (static, 2026-12-10)

Source: `lanes/coverage-run/agent-bossmap/dis/tri_b03.txt` (every tri_* map carries the same controller; tri_a01 has the
same `0x5` wait at 0x00cbd0). Exe handlers via syscall table row `0x1EED700+N*32+0x20`.

## Correction to the brief: groups are 10 stages, 100 stages total
Main computes stage number v11 (`actor:u8+0x3`, tri_b03.txt:3226..3784): 0x483-0x487 = 1-5, 0x48B-0x48F = 6-10,
0x493-0x497 = 11-15, 0x49B-0x49F = 16-20, 0x4A3.. = 21, 0x4AB.. = 26, ..., 0x51B-0x51F = 96-100 (maps tri_a..tri_t,
8-id stride per 5 stages). Group-start (special-cased) maps are every 10 stages: 0x483, 0x493, 0x4A3, 0x4B3, 0x4C3,
0x4D3, 0x4E3, 0x4F3, 0x503, 0x513 (tri_b03.txt:1007 init list, :21 event fn). High confidence.

## Who spawns the foes
Entries 10..15 (ids 0x9e,0xa7,0xb0,0xb9,0xc2,0xcb; flags 0xff0007 = monster placement), tri_b03.txt:5961-6800.
`init` 0x3055/0x3016(#1 monster)/0x3004/0x3056; `entry00` sets battle params (0x3001..0x3019, 0x3002 pos #3,
0x3000 #4 #5); `spawn00` (@0xdb72) loops 1 frame at a time: `if 0x305f()==-1 { v3=0x304b(); if v3>=0 {0x305c(v3,-1);
0xac(v3)} }` else HP/state tests then attacks party slot 0. So foes only engage once 0x304b finds a target (sight/aggro
range); nothing in the script pulls them toward the party. This is why stages 6+ idle until the party walks in. High.

## What marks a stage cleared, and what advances
Stage controller = entry 3 (id 0x63) fn1 main @0xb0b3. After the HUD setup (stage digits via 0x17e/0x183):
```
00cc2d  CALLPOPA 0x3ca            ; handler 0x349b60 -> 0x405270: [ [0x2b62d88] ]+0xc8 |= 1  (start trial timer/HUD)
00cc30  PUSHP v6 [w4:s16+0x6]
00cc33  CALLPOPA 0x5              ; BLOCKS until the engine sets w4 s16 +0x6  (tri_b03.txt:4185)
        if map != 0x51F: 0xe; 0x587; 0x573; 0x3cb (handler 0x349f80 -> 0x404e10, stop timer); wait 30; 0x3d2(0)
          victory poses 0x57f(1,4..7), fanfare 0x1db(0,43), banner 0x229/22a/22b(86), 0xe2 timed text
          rewards 0x480(#25..#33 item ids 0x9123..0x912B,1) per map (gated by map lists)
          v9 = 0x4f6(v2=save s32+0x910)+1, +3 at each 5-stage gap  -> next map id
          v10 = per-map entrance (table @0xd753..0xd8d3)
          0x8d(v9, v10, 1)               ; MAP JUMP to next stage (tri_b03.txt ~5752)
        else (0x51F, stage 100): ... 0x8d(0x47B, 0, 1)   ; ending
```
v6 is never written by any tri_b03 script entry (only the one PUSHP), so the clear signal is the engine writing the
w4 work word +0x6 (the "all trial foes defeated" semaphore). Syscall 0x5 is the generic wait-on-variable (alc_a01
uses it as `v61=1 ... PUSHP v61; 0x5`). The live clear flags 1019F9/139BFB are the victory scene that follows. The
clear marker = w4 s16 +0x6 becoming non-zero: medium-high (exact engine writer not found; w4 host base not resolved).

## Why 0x493 / 0x4A3 stall
main @0xb167 (tri_b03.txt:1330-1560): `if !0x5be()` (0x5be -> dword [0x209ac10], set only at 0x582e98) and
`map==0x493`: if save u16+0xCF4 (v1) < 0x493 -> first-arrival path: v1=0x493; 0x158(5); two 2D sprites 0x82
(960,540 centre); 0x129(0/1); 0x2c0(0,2); 0x12(0/1); 0x11(0,1); wait 30; I0 = 0x91() (previous map id,
[ctx+0x1048], 0x90 is [ctx+0x1044]); then since map>=0x483: `0x3af(5)` (handler 0x356500 -> 0x30f4b0(-1, 0x10))
= opens the 10-stage checkpoint menu (Trial save prompt). That menu waits for pad input (confirm/cancel), which a
warp test never sends: the stall. Same block for 0x4A3 (@0xb389..) and every group start. If v1 >= map the script
skips to L24 (@0xb2e5): fade-in, music, no menu. High for the branch, medium for "0x3af(5) = save prompt".

## Exact memory writes
1. Skip the group-start menu: before warping to group map M, write u16 `0x2165174` (= save 0x2164480 + 0xCF4) = M
   (e.g. 0x04A3). The script then takes the "already reached" path. Or, if already stuck: press confirm then cancel
   (B, then A/back) to close the checkpoint menu.
2. Mark a stage cleared: write s16 = 1 to the entry-3 w4 work word +0x6 of the running map script (the PUSHP v6
   target). Host address unresolved statically: find it live by reading the pointer pushed at script PC 0xcc30
   (EBP interpreter 0x25E570, PUSHP opcode 0x4b handler) or scan the w4 block for the s16 that flips 0->1 when a
   stage clears normally (stage 1, 0x483, clears on gambits in ~60 s).
3. Fallback that needs no clear flag: chain `warp <next> <entrance>` per the v9/v10 tables, with write 1 for group
   starts. Next map = map+1, or +4 after xx87/xx8F/xx97... (0x487->0x48B, 0x48F->0x493).

## One live check
Warp to 0x4A3 after writing u16 0x2165174 = 0x04A3: expect field flags 0 within ~10 s (no 12F39BC3 scene). Then on
0x483, log the PUSHP operand address at PC 0xcc30 and poke s16 1 there: expect flags 1019F9 and auto-jump to 0x484.
