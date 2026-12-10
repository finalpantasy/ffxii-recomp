# Steam achievements (static, FFXII_TZA.exe, 2026-12-10)

Method: xstr64 "ACH_" -> 41 name strings at 905ee0..906270, each referenced by one record of 0x198 bytes in the manager array at 1dfe410 (name ptr at rec+8, unlocked byte at rec+0x190, shown flag rec+0x194). Record index = (recVA-1dfe410)/0x198. Unlock plumbing: sub_20ce60 (by index), sub_20cb50 (event table), both guarded by manager [mgr+0x18]; Steam calls are stubs, so only the local record byte and save bitmask change.

## Two trigger paths

1. Trophy slots (30, in-game "trophy" list). Slot k, k=0..29: counter spec at 0xd10460+8k (byte0 storage class 0/2/4, byte1 counter offset, byte2 compare type, dword4 default threshold), record index = dword at 0xd10550+4k. Evaluator sub_315e90 (types via jump table 1f6098), setter sub_316a50(slot, delta) from sub_254ee0 (gil gain/spend: slot 6 / 7), sub_312345, sub_56d370. When met: sets bit k of save byte array at save+0x3844 (+ (k>>3), bit k&7; 30 bits) and calls sub_8632b0(record) -> sub_20ce60. Overrides of thresholds come from game data via sub_3165c0 (table ptr 22c2550); the number in the Cond column is the in-exe default, often replaced by data.
2. Script events (7 entries). Script opcode handler sub_34c9a0 (vtable slot 1eefa80) pops a value and maps the current story id via sub_32f240, then sub_863240 -> sub_20cb50 matches (story-key, value) in table 906290 (12-byte rows: key, value, record). Table: (244,18)->31, (724,4)->32, (284,5)->34, (302,0)->35, (196,1)->36, (177,1)->37, (151,1)->38. The 7th row (Vayne) also sweeps records 31..37 (loop 20cc20, 0x3168..0x3c90). Record 0 and 33 have no table row: unlock via script opcode sub_352250 (pops record index, jmp sub_8632b0; callers not decoded) and by the Vayne sweep for 33. Also sub_316440 (caller 30575c) unlocks 0x13 (record 19) when save[+0x3845] bit5 is set.

Condition column: "stat >= N" = counter compare (type 0/2); N is default, data may override. Hunts/monsters: slot types 7 with arg 0..9 (monster-set bit index), check via sub_315420. Exact stat meaning of counters is inferred from record-name order (stat-offset decode not finished).

| Rec | API name | Path | Slot | Trigger site (VA) | Condition (best static reading) | Save field |
|---|---|---|---|---|---|---|
| 0 | ACH_CHAMPION_IVALICE | script opcode by index | none | 352250 -> 8632b0 | story end (credits script unlock) | rec byte only (not in 3844 mask) |
| 1 | ACH_COUNT_FIGHT | slot 0 | 0 | 316a50/315e90 | battle count stat (cls2, ofs 0) >= data N | save+0x3844 bit0 |
| 2 | ACH_COUNT_MAGIC | slot 1 | 1 | same | spell-use count (cls2 ofs 2) | bit1 |
| 3 | ACH_COUNT_TECH | slot 2 | 2 | same | technick count (cls2 ofs 4) | bit2 |
| 4 | ACH_COUNT_STEAL | slot 3 | 3 | same | steal count (cls2 ofs 6) | bit3 |
| 5 | ACH_COUNT_KILL | slot 4 | 4 | same | kill count (cls2 ofs 8) | bit4 |
| 6 | ACH_COUNT_CHAIN | slot 18 | 18 | same | max chain (computed, type 0, data threshold) | bit18 |
| 7 | ACH_COUNT_STEP | slot 5 | 5 | same | step count (computed, data threshold) | bit5 |
| 8 | ACH_COUNT_GET_GIL | slot 6 | 6 | 254f02 (gil gain) | gil earned (cls4 ofs 0x14) | bit6 |
| 9 | ACH_COUNT_SCORE | slot 17 | 17 | same | score/points (cls4 ofs 0x1c) | bit17 |
| 10 | ACH_COUNT_USE_GIL | slot 7 | 7 | 254f02 (gil spend) | gil spent (cls4 ofs 0x18) | bit7 |
| 11 | ACH_COUNT_SELL_EVITEM | slot 14 | 14 | same | sold event items (cls2 ofs 0xc) | bit14 |
| 12 | ACH_LEVEL_AVERAGE | slot 8 | 8 | same | party average level (computed, data threshold) | bit8 |
| 13 | ACH_MASTER_LICENSE | slot 11 | 11 | same | licenses opened (cls4 ofs 0x10) | bit11 |
| 14 | ACH_COMPLETE_MONSTER | slot 16 | 16 | same | bestiary complete (type 6) | bit16 |
| 15 | ACH_MASTER_MAGIC | slot 9 | 9 | same | all spells learned (type 2 mask, default 0xc01f.. mask) | bit9 |
| 16 | ACH_MASTER_TECH | slot 10 | 10 | same | all technicks (type 2 mask) | bit10 |
| 17 | ACH_SPECIAL_HORIDASHI | slot 19 | 19 | same | type 1: value == 0xd07f (53375) | bit19 |
| 18 | ACH_COMPLETE_MAP | slot 15 | 15 | same | all maps (type 5) | bit15 |
| 19 | ACH_COMPLETE_YUGOU | slot 13 | 13 | same | type 3, 16 fusion/quickening-type entries (cls2 ofs 0xa, count 16) | bit13 (also sub_316440 forced unlock when save+0x3845 bit5) |
| 20 | ACH_SPECIAL_MONSTER06 | slot 25 | 25 | sub_315e90 type 7 arg 5 | special hunt monster #6 defeated | bit25 |
| 21 | ACH_SPECIAL_MONSTER04 | slot 23 | 23 | type 7 arg 3 | special monster #4 | bit23 |
| 22 | ACH_SPECIAL_MONSTER01 | slot 20 | 20 | type 7 arg 0 | special monster #1 | bit20 |
| 23 | ACH_SPECIAL_MONSTER05 | slot 24 | 24 | type 7 arg 4 | special monster #5 | bit24 |
| 24 | ACH_SPECIAL_MONSTER02 | slot 21 | 21 | type 7 arg 1 | special monster #2 | bit21 |
| 25 | ACH_SPECIAL_MONSTER03 | slot 22 | 22 | type 7 arg 2 | special monster #3 | bit22 |
| 26 | ACH_SPECIAL_MONSTER07 | slot 26 | 26 | type 7 arg 6 | special monster #7 | bit26 |
| 27 | ACH_SPECIAL_MONSTER08 | slot 27 | 27 | type 7 arg 7 | special monster #8 | bit27 |
| 28 | ACH_SPECIAL_MONSTER09 | slot 28 | 28 | type 7 arg 8 | special monster #9 | bit28 |
| 29 | ACH_SPECIAL_MONSTER10 | slot 29 | 29 | type 7 arg 9 | special monster #10 | bit29 |
| 30 | ACH_MASTER_SUMMON | slot 12 | 12 | same | all espers (type 2 mask) | bit12 |
| 31 | ACH_EVENT_FINISH_REX | script event | - | 34c9a0->20cb50 row (244,18) | story key 244 value 18 (finish Rex fight/quest) | rec byte; no 3844 bit |
| 32 | ACH_EVENT_FIRST_HUNT | script event | - | row (724,4) | story key 724 value 4 (first hunt) | rec byte |
| 33 | ACH_EVENT_RETURN_RABANASTRE | Vayne sweep | - | 20cc20 loop | granted by Vayne row sweep (no own row) | rec byte |
| 34 | ACH_EVENT_SAVE_ASHE | script event | - | row (284,5) | story key 284 value 5 | rec byte |
| 35 | ACH_EVENT_DEFEAT_VOSSLER | script event | - | row (302,0) | story key 302 value 0 | rec byte |
| 36 | ACH_EVENT_DEFEAT_JUDGE_BERGAN | script event | - | row (196,1) | story key 196 value 1 | rec byte |
| 37 | ACH_EVENT_DEFEAT_CID | script event | - | row (177,1) | story key 177 value 1 | rec byte |
| 38 | ACH_EVENT_DEFEAT_VAYNE | script event | - | row (151,1) | story key 151 value 1; also sweeps 31..37 | rec byte |
| 39 | ACH_TRIAL_MODE_50 | none found | - | no caller/table row | trial stage 50 (not in 30 slots or 7 rows; likely script opcode by index) | rec byte |
| 40 | ACH_TRIAL_MODE_100 | none found | - | same | trial stage 100 (same) | rec byte |

Unresolved: (a) per-slot numeric thresholds live in game data behind pointer 22c2550 (sub_3165c0); (b) callers of script opcode sub_352250 (records 0, 39, 40) and which story-var 32f240 returns; (c) exact counter names behind cls/ofs; (d) slot types 2/3/5/6 semantics inferred from names. Record 33 and 39/40 should be checked dynamically. Not executed; static only.
