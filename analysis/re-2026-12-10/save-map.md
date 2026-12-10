# Save block map (static, 2026-12-10)

Block VA 0x2164280, 0x56690 bytes (353,936). Save offset `S` = VA - 0x2164280. Script variables (VM "save" space) start at S 0x200
(VA 0x2164480); written `v+X` below, so `v+X` = S 0x200+X = VA 0x2164480+X. Reports that say "save+0xA22" mean `v+0xA22`.
Live game base for the character/inventory area is copy B (`[0x2EBF190]` = block+0x4E68C = VA 0x21B290C).

Sources: formats/save.md (D), coverage-audit.md (A), reports loot/party/license/hunts (R), re-2026-12-10 chests.md / esper-wins.md (C/E),
exe disassembly with dis64/callers64/xref64 (X), tally of `[save:type+off]` annotations over all 709 `agent-bossmap/dis/*.txt` (M; 121,780 refs, 570 distinct offsets).

## 1. Top-level layout (exe-verified boundaries)

| S range | Size | Meaning | Source |
|---|---|---|---|
| 0x0000-0x0200 | 0x200 | Header: 0x08 gil u32, 0x0C steps, 0x10 play time (1/60 s), 0x44 party size, 0x48 leader level, 0x4C map id copy, 0x54 slot, 0x58 version 0x20050223, 0x5C = 0x1538 | D |
| 0x0200-0x1738 | 0x1538 | Script variable block (getter 0x2EF2B0 = block+0x200; 0x2EF2D0 copies 0x1538 bytes). Byte 0x1735 is written by 0x2EF370 | D, X |
| 0x2200-0x8200 | 0x6000 | Copy A of the "party/inventory" area; 0x2EF4A0 copies it to copy B (S 0x4E68C). Contains: 40 char records x 0x1C8 (S 0x2200-0x6800, 0x4600); inventory u16 array at S 0x6948 (VA 0x216ABC8; B copy 0x21B7054) | D, X |
| 0x8200-0xE200 | 0x6000 | "P" object (pointer stored at 0x20927C0 by 0x253970 = block+0x8200). Clan/hunt/menu-list data, see section 4 | X, R |
| 0xE200-0xE240 | 0x40 | Small header before the world area (written at 0x57E310/0x583D60) | X |
| 0xE240-0xE440 | 0x200 | Init from 4x0x80 table at VA 0x2099FF0 (0x25D8E0). Likely options/config defaults | X, guess |
| 0xE440-0x2E450 | 0x20010 | Struct zeroed then filled by 0x233440 (0x128 x 0x80 = 0x9400 bytes copied from `[0x208E698]`, a battle_pack section). Guess: monster/Bestiary state table (296 entries) | X, guess |
| 0x2E450-0x4E660 | 0x20210 | Rest of the 0x40420 world area (0xE240-0x4E660, memset 0 at New Game by 0x5844A0). Contents unseen | X |
| 0x4E660-0x4E68C | 0x2C | Copy of a small struct (0x2EF510); 0x4E664 = last save-point map id (third copy, set by 0x31462A) | D, X |
| 0x4E68C-0x5468C | 0x6000 | Copy B of 0x2200-0x8200 (live). Same internal offsets: char records +0x0, inventory +0x4748, sold-loot counters +0x57C8 (VA 0x21B80D4, 512 x u8, index loot id - 0x2000), bazaar recipe flags +0x59C8 (128 x u8, bit0 ever unlocked, bit1 in stock, bit2 seen; VA 0x21B82D4), party slots +0x5A48 (9 x u16 = 0x21B8354..) | R, D |
| 0x5468C-0x56690 | 0x2004 | Tail, never referenced in code found. Probably checksum/footer or padding | unknown |

Inference: copy A holds the same counters/flags at A = B - 0x4C48C (counters S 0x79C8, bazaar flags 0x7BC8, party slots 0x7C48); not verified live.

## 2. Header and engine fields in the variable block

| S | Type | Meaning | Source |
|---|---|---|---|
| 0x200 (v+0) | s16 | Story progress (read by 495 of 709 scripts) | D, M |
| 0x1240 | u32 | entrance id (D) | D |
| 0x1244 | u32 | map id | D |
| 0x1248 (v+0x1048) | s32 | "CALL 0x91" current entrance value used by warp-stone arrival test. Conflicts with D which puts entrance at 0x1240: reconcile live | R |
| 0x124C / 0x125C | u32 | previous map / last save-point map | D |
| 0x1200 (v+0x1000) | 0x20 | flag array 1 (VA 0x2165480); second array +0x20 (0x21654A0) | R (clan) |
| 0x1264 (v+0x1064) | ~200 u8 | per-monster kill/seen bytes (VA 0x21654E4..), saturated to 0xFF to satisfy clan rank A | R (clan) |
| 0x16B4-0x16D4 (v+0x14B4) | 32 B | chest-opened bit array, bit n = chest record +0x09 (VA 0x2165934); set/test/clear 0x32AD70/0x32AA60 | C |

## 3. Script variables, by v+offset (all from M; region = map-name prefix of users)

Offsets only appear in 0x0-0xCF4; v+0xCF8..0x1538 (0x840 bytes) are touched only by engine code (section 2).

| v+ range | Type | Users (prefix, files) | Meaning (guess where marked) |
|---|---|---|---|
| 0x000 | s16 | 495 | story progress |
| 0x200-0x236 | u8 | nal_a01 (v+0x200..); dst_b01/b02 (0x216, 210 refs) | nal/dst local quest bytes. 0x226-0x22F: all 8 srb_* maps (Sandsea), 202 refs each. guess: Sandsea state |
| 0x302-0x324 | u8 | rrp_a02/a03 | Rabanastre region (rrp) local state |
| 0x402-0x431 | u8 | rbn_a* (Rabanastre), slm_*, rbn_a14 | 0x40A (973 refs, rbn_a01/a03), 0x416 (rbn_a02), 0x40E (rbn_a04/a12): Rabanastre side-quest state. Clan: rank u8 0x418 (S 0x618, VA 0x2164898), reward stage 0x41C (0x216489C), 0x408 (0x2164888), 0x42F (0x21648AF) |
| 0x480-0x4B4 | u8 | sav_* (Save rooms), rbn_a18/a19, vic_a01 (0x4A2) | per-room-group flags. guess: crystal/save-room events |
| 0x5A1-0x5B8 | u8 | asp_* | Aspic/Aerodrome state |
| 0x680-0x6C5 | u8 | dst_a*/b*/c* (0x686, 0x68B: 740-800 refs), byu_* (0x6AA, 0x6B1: 14 files x36 refs), rbn_b01/alc_e01/var_b01/nac_b01 (0x6D6, 480 refs) | Dalmasca/Bhujerba/other region quest state. 0x6D6: shared by 5 hub maps. guess: Bhujerba (byu) airship destinations |
| 0x6EF-0x74B | u8/s8/s32 | srb_* (0x6EF), dor_* (0x71B, 39 files x 128 refs), alc_b03 (0x728-0x734 s32), byu_a07/a15 (0x6FD) | 0x71B is a per-dungeon entrance/boss byte in all dor_* maps |
| 0x882-0x889, 0x8C2-0x8CC | s8/u8 | mrm_*, ztc_a02 | Mt. Bur/Zertinan local state |
| 0x900-0x910 | f32 x4 + s32 | 402-411 files | shared scratch used by actor scripts (floats + int), probably transient not save-worthy |
| 0x916-0x943 | u8/s8 | gil_* (0x923-0x92B, Giza/Gil), rbl_*/dgl (0x930), srb (0x93A), 0x940 s8 (562 files), 0x943 s8 (335 files) | 0x940/0x941/0x943: near-universal map flags (init-done). Others per-region |
| 0x954-0x9B8 | mixed | gil, rbl, mrm_d04 (0x96C/0x96D), 0x974/0x976 s16 (gil_*), 0x984-0x988 (30 files: sav_*, rbn_b01, byu_b01, rbn_a18 = hubs), 0x99F-0x9AE, 0x9A0/0x9AC (sav_*) | 0x96C=2/0x96D=1 = warp-stone state (mrm_b01/d04): mode and entrance. 0x985/0x988 hub maps' travel/crystal flags |
| 0x9C1-0x9F4 | u8 | mic_* (0x9C1-0x9D4), grm_*/tri (0x9DF-0x9E4, 28-31 files), dor_* (0x9F3, 55 files) | per-region state; 0x9C3-0x9D4 is an 18-byte table in 8 mic files |
| 0xA00-0xA41 | u8 | one byte per boss/esper/elite map | 0 = unseen, 1 = armed, 2 = won (E). Esper gates: Zalera 0xA1D, Ultima 0xA24, Cuchulainn 0xA1C, Adrammelech 0xA25, Exodus 0xA23, Zodiark 0xA1B; boss maps: 0xA19 rwg_d01 Belias, 0xA09 gil_a02, 0xA07 rwf_c01 (+0xA61), 0xA04 mic_* (9 files), 0xA22 mrm_g01 (0xEA2). 0x2EF390 tests S 0xC00+n == 1 (n = this byte index) |
| 0xA31-0xA33 | u8 | 80 files | generic triple (probably new-map/area-seen) |
| 0xA34-0xA6E | u8 | rbn_a14 (0xA66/67/68 = hunt flags -> VA 0x2164EE6..E8, 0xA17), many maps use 0xA40-0xA61 | Clan hunt / elite mark flags, 1 byte per hunt |
| 0xC88, 0xC8C | s32 | 192 files | script-global ints (alc_b03 passes to calls 0x47E/0x480), probably screen-fade/event args |
| 0xC90-0xCCA | u8 | lus_f02/f03 (0xC97), pla_a01 (0xCA8), rbl_* (0xCCA, 14 files) | per-region |
| 0xCF0 | s32 | 192 files | trial/tutorial or global script int (every map with ztc/tri etc.) |
| 0xCF4 | u16 | tri_* (100 files, 3700 refs) | Trial Mode progress: stage controller (tri_a01 fn1) stores the trial map id; compares against 0x483, 0x493, 0x4A3 (stage start maps). Value = highest/current trial map id. S 0xEF4, VA 0x2165174 |

## 4. P object (S 0x8200-0xE200) known fields

| S | Meaning | Source |
|---|---|---|
| 0xB444/0xB445 (P+0x3244/45) | bit bytes tested at 0x2534A3 / 0x253B15 (and-masks 1). Guess: clan/hunt flag bytes | X |
| 0xBA44 (VA 0x216FCC4) | u32, 30 bits: clan "B" count (popcount at 0x316670) | R |
| 0xBA48 (VA 0x216FCC8) / 0xBA4C | unknown, 0xBA4C (0x216FCCC) = noisy counter | R |
| 0xBA68 (VA 0x216FCE8) | u32 clan points (rank thresholds 700, 8000, 20000 ... 1,000,000) | R |
| 0xBACC (VA 0x216FD4C) onward | menu-order lists (u16 ids): items 0x216FD4C, weapons 0x216FDCC, gambits 0x2170164, technicks 0x2170364, magicks 0x2170394, key items 0x2170436, loot 0x2170836 | D |
| 0xC9B8, 0xC9E8 (P+0x47B8/0x47E8, VA 0x2170C68) | referenced by 0x252EAB..0x2542BA; 0xC9E8 changes with no fight (noise). guess: clan/hunt timers | X, R |

## 5. Not in the save block (checked)

- Bestiary pairs at 0x2162780 and 0x21620C0 are a 32-entry x 0x120 channel pool at 0x2161DA0, outside 0x2164280 (A). The real Bestiary kill counts are still unlocated.
- xref64 over 0x2164280-0x21BA910: only 2 rip refs (0x2EF5F0 clear, 0x2EF650 loader). 483 `disp` hits are noise (0x21B8FC0/FD0/FF0 struct tables). All real access goes through the getters 0x2EF640 (40 sites), 0x2EF2B0, 0x2EF620 and the stored pointers 0x2EBF190 (B), 0x20927C0 (P), 0x2092758.

## 6. Largest unknown regions (and guess)

1. S 0x2E450-0x4E660, 0x20210 bytes (131,600): in the "world" area. Guess: more of the Bestiary/monster table or per-map persistent state (explored map bits, 1315 maps). Highest-value next probe: watch writes with dev.msnap diff during a kill and a map exploration.
2. S 0xE440-0x2E450, 0x20010 (131,088): struct built from a 296 x 0x80 battle_pack table at [0x208E698]. Guess: Bestiary (monster discovered/defeat counts, 296 foes) and/or hunt data.
3. S 0x5468C-0x56690, 0x2004: tail (footer or Trial Mode data). Unreferenced.
4. S 0x6800-0x8200 less inventory/counters: partially mapped through B's offsets (+0x4600..+0x6000); gaps between +0x4748 inventory and +0x57C8 counters hold other item/ownership arrays (equipment owned bits, key items).
5. v+0xCF8..0x1538 (0x840): only touched by engine; chest bits 32 B and flag arrays known; rest likely VM temp/save-point backups (0x584230 backs up 0x1244-0x1254 at +0x80).
6. S 0xE240-0xE440 (0x200) defaults table (guess: option/config values) and S 0xE200-0xE240 header: unknown fields.

Not done: no live check of any guess, and no chest-per-map or warp-stone-per-map table found beyond v+0x96C/0x96D (stone mode) and the 32-byte chest bitfield (opened chests are global bit indexes, not per-map arrays).
