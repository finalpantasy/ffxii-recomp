# story-546-1338 callers (static, 2026-12-10)

Source: story-546-1338.md, the 31 rows whose trigger was "called by REQ, caller not resolved". Disassembly: agent-bossmap/dis/<map>.txt.
Static only. Nothing here was run live.

## How callers were found

- REQ / REQEW / REQSW take three pushes: `PUSHII prio; PUSHII entry; PUSHII func`. Checked against lus_a01: e6 fn1 `REQEW 2,7,4` calls e7 fn4 `sakiyomi_play`, and e5 init `REQ 1,6,2` calls e6 fn2, the 660 store.
- Every REQ site in each map was matched on (entry, func) to the store's function. Then the caller's own gate was read, and the caller's caller where the caller is a touch region that some other entry arms.
- `CALL 0x90`: lus init templates compare it to 933/934/936/358/365. Each map compares against its own id (lus_a02 tests 358 = 0x166), so 0x90 reads as the current map id. trial-clear.md has 0x91 = previous map. Confidence: medium.
- STORY is `save s16+0x0` (save+0x200). The other save vars below are given as script-relative offsets in the same block. Absolute address = save+0x200+off. That address is an inference.
- Talk/touch object ids follow the source table convention: object 0x100000 + entry.

## Table

| store | map | callee (entry fn @off) | caller | caller trigger | live recipe |
|---|---|---|---|---|---|
| 610 | lus_a01 0x165 | e6 fn1 @3521 | e10 fn2 touch @3a2c `REQ 1,6,1` | Touch region e10. It is armed by e5 init @342e `REQEW 1,10,1` (INCINITTAG) when 580 <= story < 610, at map load. | story 580..609 (e.g. 609); warp 0x165; walk into region of e10 (obj 0x10000a). |
| 645 | lus_g01 0x3A5 | e10 fn1 @430f | e12 fn2 touch @4899 `REQ 1,10,1` | Touch region e12. It is armed by e8 init @3d39 `REQEW 1,12,1` when 610 <= story < 645 (u8+0xa26 picks a variant). | story 610 (set by row above); warp 0x3A5; walk into region of e12 (obj 0x10000c). |
| 660 | lus_g01 0x3A5 | e10 fn1 @4596 | same call as the 645 row | The same e10 fn1 run first stores 645, then after the cutscene loops sets u8+0xa26 and stores 660. | Same recipe as 645. Watch save+0x200 for 645 then 660 in one event. |
| 660 | lus_a01 0x165 | e6 fn2 @35c1 | e5 fn0 init @3468 `REQ 1,6,2` | Map load, gated 645 <= story < 660. | story 645; warp 0x165; wait. |
| 660 | lus_a02 0x166 | e7 fn1 @2415 | e6 fn0 init @2053 `REQ 1,7,1` | Map load. Gates: 645 <= story < 670, current map != lus_g01 (933), and `(0x80000 OR CALL 0x2b4(8)) == 0x8003C`. The 0x2b4 check is unresolved. Callee gate: 645..659. | story 645; warp 0x166; wait. If nothing fires, the 0x2b4(8) bit check failed. |
| 660 | lus_a03 0x167 | e12 fn1 @48d6 | e11 fn0 init @455c `REQ 1,12,1` | Same template as lus_a02. | story 645; warp 0x167; wait. |
| 660 | lus_b01 0x16D | e11 fn1 @577b | e10 fn0 init @5401 `REQ 1,11,1` | Same template. | story 645; warp 0x16D; wait. |
| 660 | lus_g02 0x3A6 | e10 fn1 @4c13 | e9 fn0 init @44ed `REQ 1,10,1` | Same template. | story 645; warp 0x3A6; wait. |
| 660 | lus_g03 0x3A7 | e11 fn1 @462e | e10 fn0 init @3f08 `REQ 1,11,1` | Same template. | story 645; warp 0x3A7; wait. |
| 660 | lus_g04 0x3A8 | e6 fn1 @28cd | e5 fn0 init @21a7 `REQ 1,6,1` | Same template. | story 645; warp 0x3A8; wait. |
| 710 | byu_a04 0x326 | e7 fn2 @1199d | (a) e23 fn3 touch @13241 `REQ 1,7,2`; (b) e7 fn2 is the same address as e7 fn1 main, so it also runs at map load | Chain: e12 main stores 680 (story in 658..670 and != 550), then `REQEW 2,23,2` arms e23 ("set"). Touching e23 stores 710 itself and sets u8+0x6aa=5 and u8+0x6b1=5. Only then does it REQ e7 fn2. The @1199d store is the caught-by-guard fail branch (see byu note). | See byu note. |
| 710 | byu_b01 0x317 | e7 fn2 @1f0ed | none. fn2 aliases fn1 main (@1edca) | Map-load main loop, caught-by-guard fail branch | See byu note. |
| 710 | byu_a01 0x323 | e8 fn2 @2ed72 | none. fn2 = main @2ea4f | same | See byu note. |
| 710 | byu_a02 | e4 fn2 @2bd0e | none. fn2 = main @2b9eb | same | See byu note. |
| 710 | byu_a03 | e4 fn2 @2ecae | none. fn2 = main @2e98b | same | See byu note. |
| 710 | byu_a07 | e2 fn2 @1a3b4 | none. fn2 = main @1a091 | same | See byu note. |
| 710 | byu_a08 | e1 fn2 @3532f | none. fn2 = main @3500c | same | See byu note. |
| 710 | byu_a11 | e0 fn2 @157ba | none. fn2 = main @15497 | same (traced in full) | See byu note. |
| 710 | byu_a12 | e0 fn2 @c6da | none. fn2 = main @c3b7 | same | See byu note. |
| 710 | byu_a14 | e0 fn2 @ff2a | none. fn2 = main @fc07 | same | See byu note. |
| 710 | byu_a15 | e0 fn2 @13b5a | none. fn2 = main @13837 | same | See byu note. |
| 710 | byu_a16 | e0 fn2 @10a4a | none. fn2 = main @10727 | same | See byu note. |
| 710 | byu_a17 | e0 fn2 @1b87a | none. fn2 = main @1b557 | same | See byu note. |
| 710 | byu_a18 0x334 | e0 fn2 @198aa | none. fn2 = main @19587 | same | See byu note. |
| 890 | rsn_z01 0x367 | e2 fn1 @690 | e1 fn0 init @628 `REQ 1,2,1` | Map load, 830 <= story < 890 | story 830; warp 0x367; wait. |
| 920 | rsn_a01 0x228 | e7 fn1 @455ec | e6 fn0 init @4516e `REQ 1,7,1` | Map load, 890 <= story < 920 | story 890; warp 0x228; wait. |
| 930 | rsn_b01 0x22B | e5 fn1 @45534 | e13 fn2 touch @46121 `REQ 1,5,1` | Touch region e13. It is armed by e4 init @4545b `REQEW 1,13,1` when 920 <= story < 930. | story 920; warp 0x22B; walk into region of e13 (obj 0x10000d). |
| 970 | rsn_y01 0x36C | e7 fn1 @45612 | e13 fn1 talk @45b46 `REQ 1,7,1` | Talk to e13. Its init has a `story < 970` setup block. The talk body has no story gate before the REQ. | story 966..969; warp 0x36C; talk to obj 0x10000d. |
| 990 | rsn_d01 0x234 | e2 fn1 @4430b | e1 fn0 init @43fbd `REQ 1,2,1` | Map load, 970 <= story < 990 | story 970; warp 0x234; wait. |
| 1000 | rsn_b01 0x22B | e5 fn2 @4564d | e14 fn2 touch @462ad `REQ 1,5,2` | Touch region e14. It is armed by e4 init @4547a `REQEW 1,14,1` when 990 <= story < 1000. | story 990; warp 0x22B; walk into region of e14 (obj 0x10000e). |
| 1240 | wdl_a06 0x15E | e11 fn1 @5340 | e9 fn0 init @50f1 `REQ 1,11,1` | Map load. It runs in the STORY switch case at 1180: `<1180` goes elsewhere, `<=1180` reaches the block that does `REQEW 1,10,3` (INCINITTAG) and then this REQ. | story 1180; warp 0x15E; wait. |

## byu note (14 rows of 710)

- Every listed byu callee is `fn2 ".....J.n"`, and fn2 has the same address as that entry's `fn1 main`. The "unresolved REQ" is the map's own main loop, which runs on map load. byu_a04 e23 touch also REQs it again.
- Loop (traced in byu_a11 e0): `while save u8+0x6aa == 5`, wait for a detection condition: `w1 u8+0x25 != 1`, `CALL 0x14d() != 0`, `CALL 0x15(0x8000)` true, and `w4 s16+0x5a != 1`. Then it plays a cutscene. If `u8+0x6b1 >= 100`, it stores STORY=710 and 6aa=30, then calls `0x8d(820, 0, 1)`, which warps to byu_a18 (0x334) entrance 0. Otherwise (L7) it runs a retry path.
- 6aa=5 and STORY=710 are set together by byu_a04 e23 touch, so this store rewrites 710 over 710. A value-change watch on save+0x200 will miss it; use a write watch.
- 6b1 starts at 5 and other code decrements it (`v - 1`, and a reset to 0). The `>= 100` test on a u8 most likely trips after it underflows (0 - 1 = 255). That is an inference.
- Live recipe: set story 710, save u8+0x6aa = 5, u8+0x6b1 = 0xFF (inferred absolute address save+0x8aa / save+0x8b1). Warp to any listed byu map and let a guard spot the party. Expect a write of 710 and then a warp to 0x334.
- A natural route: story 658..669, warp 0x326 (byu_a04), and wait for the 680 store. Walk into the e23 region (obj 0x100017) to get 710 plus 6aa=5. Then get caught while 6b1 is exhausted.

## Chains back to a player action

- Lhusu (lus): story 580..609, load lus_a01, touch e10 -> 610. Load lus_g01 (armed at 610..644), touch e12 -> 645 ... 660 in one event. Loading any of lus_a01/a02/a03/b01/g02/g03/g04 at 645..659 runs that map's init REQ -> 660.
- Bhujerba (byu): load byu_a04 at 658..669 -> 680. Touch e23 -> 710, stealth armed. In any byu map, get caught with the counter exhausted -> 710 rewrite and a warp to byu_a18.
- rsn: z01 load (830..889) -> 890. a01 load (890..919) -> 920. b01 load arms e13 (920..929), touch -> 930. y01 talk e13 -> 970. d01 load (970..989) -> 990. b01 load arms e14 (990..999), touch -> 1000.
- wdl_a06: load at story 1180 -> 1240.

## Open

- The meaning of `CALL 0x2b4(8)` (lus template bit check) is unresolved. So is detection call `0x15(0x8000)`.
- No touch-region coordinates: they live in map region data, not in EBP.
- Static only. No row was confirmed live.
