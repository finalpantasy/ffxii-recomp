# Hunt report-back record (static, White Mousse, hunt id 133 = 0x85)

Answer: the gate byte (save u8 0xa48) is NOT changed by the report. It only has 3 refs in rbn_a19 (read x2 at 0x112c9/0x112dc, write 1 at 0x1149a on accept) and 2 writes in grm_e05 (0x1556, 0x1568, value 2 on kill). Report-back is a separate per-hunt status word, set by system call 0x2b3(huntId, status). Not clan points as a separate store; not a second bit in the gate byte.

## Status ladder via CALLPOPA 0x2b3(133, v) (hunt id 0x85 = 133)
- 30 (0x1e): accept. rbn_a19 @0x114a0, right after gate byte = 1 (0x114a0 follows POPV 0xa48=1 at 0x1149a).
- 50 (0x32): mark killed. grm_e05 @0x155c-0x1562, next to gate byte = 2 (0x1565-0x1568).
- 100 (0x64): init/reset. rbn_a19 @0xb9b6 and @0xba35 (map-entry fns, which also call 0x37c(133), 0x1d1(133,0), 0x1d2(133,1), 0x2bc(133,0)).
- 120 (0x78): REPORTED. rbn_a19 @0x011712 and @0x0117e9 (two report branches, split on STORY >= 0x604 = 1540). 0x2b3(133,120) is followed by calls 0x281/0x261/0x7b/0x83 (fanfare/UI), and v145 actor flag = 1. Reward flow (gil, items) sits in the lines just before (0x1169c-0x1170f; includes save array u8 0xa1b0 |= 0x40, and s32 0xc88 set from int #135=32943, which looks like the reward/gil or text id; unverified).

## Evidence for 120 = reported gate
Petitioner talk handler @0x01173c: pushes int #137 = 8716288 = 0x850000 (133<<16) OR 0x2b4(133) (get status), compares LESS-THAN int #136 = 8716408 = 0x850078 (133<<16 | 120). So status < 120 -> run report dialog -> 0x2b3(133,120). Status >= 120 skips it, so a second talk cannot repay. Same shape for hunt 0x35 (53) at 0xbb31-0xbb50 (0x1cf/0x1d0 are status predicates; there the code ANDs 0x1cf(53) with NOT 0x1d0(53) and compares status >= #98 = 3473458 = 0x350032 = (53<<16)|50, i.e. "killed, not yet reported").
Petitioner actor-state selector @0x112b7-0x11307 (hunt 133): 0x1d0(133) true -> state 5 (reported, done); else gate==2 -> state 4 (turn in); gate==1 -> state 3 (waiting); else 0x1cf(133) true -> state 2 (available); else state 1. So 0x1d0 = "reported/closed", 0x1cf = "board offered". The "3 of the gate byte" idea is wrong: states 1-5 are actor states (v146 actor:s8+0x3), derived from gate byte + the status calls, never stored in the save.

## Where it persists
Not in the gate byte. 0x1cf/0x1d0/0x2b3/0x2b4 are system functions (CALL table, not in map script), so the store is in native code. Best guess: a hunt-status table in game state, persisted in save (the board bill removal and Clan Primer "Complete" read it). Static map scripts cannot say the exact address. The unrelated save u8 array 0xa1b0 |= 0x40 in the same branch is a separate per-flag byte (candidate secondary bit; unverified).

## Dynamic check needed (not run)
Diff save bytes before/after report around 0x2164480+0xa48 and 0xa1b0, and call the 0x2b4 getter if the dev console can invoke script call 0x2b4(133): expect 50 after kill, 120 after report. Also diff for 0xa1b0 bit 0x40.
Other hunts: same pattern, hunt id differs (53 at 0xbb31 in rbn_a19 is a neighbouring hunt). To mass-verify, grep each petitioner map for `PUSHII <id>; CALLPOPA 0x2b3` with 120.

Sources: dis/rbn_a19.txt lines 67661-67700 (state selector), 68772-68780 (accept), 69003-69100 (report), 1940-2018 (init); dis/grm_e05.txt lines 610-660 (kill). maps.tsv: 0x133 = rbn_a19 (Westgate petitioner map).
