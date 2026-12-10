# Treasure chest system, static decode (2026-12-10)
Sources: re64 dis/callers/xref on FFXII_TZA.exe, plus live notes in coverage-audit.md (c1040-c1041, c940, c900). No game run.

## Where definitions live
- Per-map, in the map script file (.ebp, e.g. sav_d01.ebp +0x280 for Giza Plains), not a global table. A script opcode handler passes a tagged pointer; 0x2650B0(ctx, operand) resolves it (top byte bits 24-26 = segment 0..5 via jump table at 0x265180, low 24 bits = offset in the ctx segment pointer at ctx+0x40/+0x48/...).
- Opcode handler 0x50FAF0 = "open chest" (record from 0x2650B0; calls roller 0x2FAFD0 at 0x50FB4A; result handlers 0x300B80 = item grant (0x3008A0 add-item), 0x3004B0 = gil).
- Two record kinds (both live in the map script data):
  - Gil/item chest, 0x18 bytes (this is the one with armlet logic).
  - Field pickup / random-spawn, small records: s16 x at +0 and s16 z at +2 (/ 0x8f8180 = scale), u8 flag-bit at +4, u8 spawn chance % at +5, u16 item A at +6, u16 item B at +8 (75% A / 25% B: roll <0x4B in 0x2F8218). Spawn loop 0x2FA7AA walks up to 0x20 records (table at [0x22BE948]).

## Chest record (0x18 bytes), field map from 0x2FAFD0 and 0x2FAED0
| off | meaning |
|---|---|
| +0x00 u8 | slot bit 0..31 (key into the spawn-state cache, below) |
| +0x04 s16, +0x06 s16 | position x, z (/ 0x8f8180) read by 0x2FAF60; +0x08 low 6 bits = Y/ground offset input; +0x08 bit 0x40 = "random gil 1..N" (see roll) |
| +0x09 u8 | opened flag index into the save flag bitfield (0xFF = none) |
| +0x0A u8 | spawn chance % (0x2FAED0) |
| +0x0B u8 | gil chance % |
| +0x0C / +0x0E u16 | normal item (roll <50 -> +0C, else +0E); 0xFFFF = empty |
| +0x10 / +0x12 u16 | Armlet item (roll <95 -> +10, else +12) |
| +0x14 / +0x16 u16 | gil amount normal / armlet; 0 = nothing |
(+0x08 byte: 0x40 flag only; live decode of Giza records agrees: +0B=30, +0C/+0E split at 50, +10/+12 split at 95, +14/+16=260 with 0x40.)

## Spawn chance (0x2FAED0, per chest on map load)
`flag = test_bit(rec[9])` via 0x32AA60. If already set (opened) -> no chest. Else `rand%100 < rec[0xA]` -> spawn, record decision in the 3-map ring cache (0x2FB430 with val 1); else cache 0 and no chest. RNG = 0x379CD0 -> 0x863BF0 (shared rand; chain code 0x3183D0 uses its own LCG at 0x22C256C, a=0x41C64E6D c=0x3039). Cache: table 0x2EC3E60, entries 12 bytes {map u32, spawnbits u32, seenbits u32}, count at +0x28, write idx at +0x24, 3 entries (ring), so decisions persist for the last 3 maps visited; a 4th map evicts the oldest and it re-rolls on re-entry.

## Opened bit (save)
Bit array base = 0x2164280 (save block, 0x2EF640) + 0x200 + 0x14B4 = 0x2165934; bit n = byte n>>3, mask 1<<(n&7), n<=0xFF (32 bytes, 0x2165934..0x2165953). Set: 0x32AD70(n,1) (called at the start of the roll in 0x2FAFD0 at 0x2FAFFD, and from 0x2F8253 for pickups); clear: same with 0; test: 0x32AA60. Script opcodes 0x353750 (set) / 0x353BD0 (clear) are direct jumps to 0x32AD70 (called via script tables, no direct callers). Because it is in the save block it is saved. No code was found that clears it on zone-out: respawn of the fixed chests only follows script clears; "re-armed on re-entry" seen live for Giza pickups is the random-spawn kind (flag bit cleared by the map script on load; spawner 0x2FA7AA re-rolls chance rec[5]). Not traced: which script clears them (needs the .ebp opcode stream).

## Content roll 0x2FAFD0(rec, ?, out) -> out{u32 mode, u16 val, u8 qty}
1. map = 0x3148F0(); set opened bit rec[9] (if != 0xFF); cache update 0x2FB430(0x2EC3E60, map, rec[0], 0).
2. `r = rand%100`. If `r < rec[0xB]` -> GIL: amount = rec[0x14], or rec[0x16] if Armlet; 0 -> mode 2 (empty). If rec[8]&0x40: amount = rand % amount + 1. out mode 1, val = amount.
3. Else ITEM: second `s = rand%100`. Armlet worn: s<95 ? rec[0x10] : rec[0x12]; otherwise s<50 ? rec[0xC] : rec[0xE]. 0xFFFF -> mode 2 (empty). out mode 0, val = item id, qty byte = 1.
4. Diamond Armlet check: leader actor = 0x3272A0() (null -> not worn), actor+0x698 -> p; require `(p[0x64]|p[0x3C]) & 0x80000003 == 0` (alive/active) and `(p[0x6B]&2) || (p[0x7B]&2)` (equipment-effect bit, set by Diamond Armlet 0x115E). Only the leader counts. Item roll thresholds: no armlet 50/50 split, armlet 95/5 split. Gil path ignores the 50/95 split.
5. Caller 0x50FAF0: mode 0 -> item grant (0x300B80), mode 1 -> gil (0x3004B0), mode 2 -> nothing.
Matches live c1040: 30% gil (1..260 random), items from the two normal items; with armlet items from armlet slots 0x3F/0x19.

## Chain vs chests (clarification of loot.md)
0x3183A0 clears the Loot Chain state (0x22C3158..0x22C3178), not chest data. 0x3183D0 advances it (called from 0x317FBC, in 0x317ED0 via 0x3122CD): compares counters 0x22C315C/0x22C3170 against a 3-entry threshold table and 3x11 chance table at image offset 0xBF07D4/0xBF06F8 (+0x120000; my raw table read mapped to ASCII, so the section mapping was not trusted: values not decoded). The chain affects foe drops, not the chest roll above.

## Recipe: verify one chest live
1. Warp a dungeon map with a known chest (c510: Garamsythe grm_a03 0x139, chest 100011 at (153.5, 42.2), flags 32104 closed).
2. Before: read the opened bit (flag idx = rec[9]) at 0x2165934 + (n>>3); `ffxii.hook(0x2FAFD0, ...)` as in agent-chest2/h.luau prints rec bytes (rcx), out mode/val (+4 u16). Dump the 0x18 rec: expect gil chance at +0B, items at +0C/+0E/+10/+12, gil at +14/+16.
3. Snapshot inventory + gil (`give <id> 0`), `talk 100011 open`, diff. Expect: mode 1 -> gil delta in [1, rec+14] (random if rec[8]&0x40), mode 0 -> item id in {rec+0C, rec+0E}.
4. Re-read the opened bit (set), re-talk refused. Zone out and back in; the bit stays set (chest absent) unless a script clears it. Repeat 20+ times on a fresh save per roll to check the 30% / 50 / 95 splits; Armlet via 0x115E on the leader switches to +10/+12.
5. Open: spawn chance rec[0xA] behavior across 4+ map visits (cache eviction) not yet measured.
