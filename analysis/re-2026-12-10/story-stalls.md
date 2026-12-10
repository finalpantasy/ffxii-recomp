# story-stalls (static, 2026-12-10)
Sources: agent-bossmap/dis/<map>.txt, agent-ebpdis/story_ladder.tsv + story_gates.tsv, reports/story.md. Syscall meanings are NOT decoded, so any "waits in syscall X" is inference. Story = u16 at save+0x200.
REQ push order is (arg, entry, fn); REQWAIT/REQEW block on the named entry's fn.

## 0x0E7 dst_a05 (341 -> 343)
- Store 343 is entry 8 fn1 main @0x35c4, reached from L31 (story==341) with NO input test. Chain at 341: REQ entry 17 fn8 (showoff), set syscalls (0x8e,0xe,0x547,0x69,0x498,0x156,0xc3,0x10c,0xe8..0xee), REQ entries 23/24/25 fn7/5/5 (capture_release, all return at once) and REQWAIT them, syscall 0x148, REQ entry 17 fn9, REQALL 5, then store 343.
- Entry 8 init at 341 (L8 @0x3390) also REQs entry 9 fn3, which REQWAITs entries 21/22 fn5 (NPC walk: syscalls 0x1 move + 0x24 wait). Main only starts after init finishes.
- So nothing in script waits on a button. The stall (flags 139203 = message window up, 160 s) is a blocking syscall (0x148, or a 0x24 motion wait in entry 21/22 fn5) or a window that B does not close (try A/confirm, or hold).
- Recipe: let the scene start, then write u16 save+0x200 = 343 (0x157). This is exactly what the store does; main L37 then dispatches on 343 at the next load. Alternative: warp with story 343 to skip the scene (init L16: story>=343 takes the L13 path).

## 0x0F3 sav_b01 (120 -> 125 -> 130 -> 140 -> 160)
- 125: entry 42 fn5 talk_taiyo (obj 0x10002a) @0x3b072, gate w1:u8+0x110 == 0 (default 0). Same fn then REQs entry 12 fn1 (@0x3b11d), which stores 130 @0x3324f. So ONE talk gives 125 then 130. Entry 42 talk dispatches by story (<1210 branch).
- 140: entry 12 fn3, called by REQ from the touch fn2 of entries 25, 26, 27 (tutorial touch regions, flags 0xff0001; entry 18 init is armed for story 130..139). Needs the player to walk into one of those regions at story 130..139.
- 160: entry 12 fn4, called from entry 9 (@0x32616; entry 9 main gated 130..139).
- Why no scene on load: story 120 only arms entry 17 init (120..129); nothing fires until the talk.
- Recipe: story 120, load, walk to obj 0x10002a, talk (leave +0x110 = 0), advance text; then walk into region entries 25/26/27 for 140. Shortcut: write story directly (125/130/140), since the stores have no other side condition we found.

## 0x0F8 sav_c02 (140 -> 145)
- 145 store: entry 10 fn1 @0x25e88. Callers: entry 8 init (@0x25d58, story 120..159 gate @0x25c9f, picks a case by save u8+0xa66) and entry 25 fn8 "talk_taiyo" @0x290ad.
- Entry 25 fn8: CALL 0x14a returns a choice into actor var +0xc; compare with 0 (@0x29120). Choice 0 -> L32 path -> REQ entry 10 fn1 -> 145. Any other choice does not store.
- Entry 10 fn1 first REQEWs entry 25 fn10 and entry 11 fn4/fn5, so those must finish.
- Save loads in battle mode (flags 41): talk is blocked there. Recipe: leave battle mode (warp/re-enter or finish), talk to obj 0x100019 (entry 25), pick the FIRST option; or write story 145.

## 0x042 mic_b06 (323 -> 325 -> 330 -> 333)
- Entry 7 fn1 main: `if story <= 323` falls into straight-line code that writes 325 @0xb4a6, 330 @0xb4b2, 333 @0xb4be with only syscall waits (0x0 with arg 1, 0x288 float) between. No input, no other entry's signal. Story > 323 skips it (L14 path).
- First live run printed nothing (turn run produced no output), so no real negative. Recipe: save with story <= 323 (323 exactly), load, wait; expect 333 in a few seconds. If still 323, a syscall (0x147/0x40e) is blocking.

## 0x122 rbn_a02 (1570 -> 1580) and 0x131 rbn_a17 (343 -> 350)
- Both are on-load main stores with exact-equality gates: 0x122 entry 6 main story==1570 -> 1580 @0x19218 (also actor var +2 test @0x1913c first); 0x131 entry 8 main story==343 -> 350 @0x12225 (NOT 341, the earlier run used the wrong value).
- Waits are REQWAIT on child fns only (0x122 @0x191c3/0x191ed, 0x131 @0x121d4); no input.
- Recipe: set story exactly 1570 / 343 and load; reruns 3009/3010 were the right test. If no store, the entry init story checks (>=341 for 0x131) differ: 0x131 entry 8 init is gated story>=341, 343 passes.

## 0x2FA ald_a01 (3200 -> 3220), talk entry 29 fn9 @0x16435
- Gate: story < 3220 and NOT >= 3250, plus actor flags save s8+0x71e and s8+0x71f both nonzero (the "!(==0)" terms). Talk object 0x10001D at (66.26, -3.00, 32.20); spawn is y 5.00 (other floor), `tp` snaps y to 5 so talk never targets it.
- Recipe: set s8+0x71e and s8+0x71f nonzero (or confirm they are set at 3200), walk the floor route to y -3 floor, talk. Fallback: write story 3220.

## 0x2E9 alc_f01 (3250 -> 3255), talks entries 27 (0x10001B) and 28 (0x10001C)
- Entry 27 fn9 @0x38fec: story < 3255 and w4:s8+0xc1 truthy. Entry 28 fn9 @0x3956a: same plus (save s8+0x73e == 0 or story<3255) and save u8+0x721 == 0. Either talk stores 3255.
- Objects are on the y -9 platform; spawn y -12 (tp snaps to -12). Need a real walk up to the platform; w4 var +0xc1 is a per-map work var set by the entry's own init/proximity (check it is nonzero when adjacent).
- Recipe: walk to (99.43, -9, 164.47) or (93.05, -9, 163.63), talk; fallback write 3255.

## 0x477 rbl_q01 (5300 -> 5370 touch)
- Entry 18 fn3 touchon @0xe131, gate story < 5370, region (109.5, 24, 204.1) 6x7, armed. Live c4354: `tp 109.5 204.1` fired it, story 5360 -> 5370 (scenes 12DFBF43/1BB203) then battle mode with "No Available Targets".
- Wait is not a script wait: the touch needs the player inside the region, which a battle-mode load blocks walking. Recipe: `tp 109.5 204.1` (as c4354 did) with story 5300 or 5360; the store is not conditioned on a foe. After it, the empty battle is a spawn issue, not a story wait: the boss is spawned by another entry (needs 0x599/0x59a start pair per notes.md), so expect 5370 but no fight.

## 0x36C rsn_y01 (960 -> 970)
- Store 970 in entry 7 fn1 @0x45612 (called by name). Only caller: entry 13 fn? @0x45b43, the talk region (obj 0x10000D at (129.24, -13, 255.50), 3.5x3.0). No story gate found in story_gates for the call.
- Save loads in battle mode (flags 41, no foes), talk blocked. Recipe: leave battle mode (warp 0x36C 0 / tp), stand in the region, `talk 10000d`; fallback write 970.

## 0x13F grm_b02 (250 -> 257 -> 260)
- 257 = entry 9 fn1 @0x3261, called from entry 13 touch fn2 (@0x3ae4) when story==250; 260 = entry 10 fn1 @0x3370, called from entry 14 touch fn2 (@0x3bba) when 257 <= story < 260.
- Entries 13/14 fn1 are REQEW-called from entry 8 init (no own event), so the regions are placed (position set) only by entry 8 init, and armed by bit +8 of the actor state. Live they stayed at (0,0,0) = entry 8 init did not reach the placement (battle-mode load at flags 41 skips it, or it waits on entry 8's own REQEW).
- Recipe: get out of battle mode and re-run entry 8 init (warp 0x13F 0 from outside), then verify regions have nonzero position, set armed bit, walk in (entry 13 first for 257, then entry 14 for 260). Fallback write 257 then 260.
