# Level editing research: where per-map placements live

Scope: chests, field pickups, NPCs. Read-only research from the EBP2 map scripts (`ps2data/plan_master/<lang>/plan_map/<area>/<map>/global/<map>.ebp`) and the lifted exe. Maps checked: sav_d01 (Giza Plains), grm_a03 (dungeon), rbn_a01 (town). Extracted copies are outside the repo (`A:/AI/ffxii-win/modkit/lvl`). Offsets are file offsets unless marked "sec0" (section 0 starts at file 0x80 in all three maps, header slot 0x10). VAs are image VAs (base 0x120000). Unverified items are marked [guess].

## Answers in short

1. There is no chest table header (no count, no pointer). A chest record is referenced by a tagged pointer from script data and created by a script syscall. To find chests without pattern scanning, read the placement block start from the section-0 header (below) and walk 0x18-byte records, or follow the tagged pointers.
2. Chest and pickup positions are data records, not code immediates. NPC/actor positions are not decoded yet (open).
3. Smallest edit: one `e 0` line moving chest 0 of sav_d01 (below). Chest height is not stored.
4. Open questions at the end.

## Section 0 header (the script)

Section 0 starts at the offset in file slot 0x10 (0x80 here). Its 0x90-byte header is u32 words w0..w35 at file 0x80 + 4n.

| word | file off | meaning | sav_d01 | grm_a03 | rbn_a01 |
|---|---|---|---|---|---|
| w15 | 0xBC | file offset of "segment 3" base | 0x180 | 0x200 | 0xC0 |
| w16 | 0xC0 | size of segment 3's first block | 0x100 | 0x100 | 0x2C0 |
| w21 | 0xD4 | start of the placement block (= w15 + w16, true in all 3) | 0x280 | 0x300 | 0x380 |
| w27 | 0xEC | root table lookup used by 0x2641B0 | | | |

Script pointers are tagged u32: bits 24-26 of the top byte pick segment 0..5, the low 24 bits are the offset inside it. Resolver 0x2650B0 (jump table 0x265180). Segment 3 base = w15. Example: `0x03000100` = file 0x180 + 0x100 = 0x280.

Indexed tables: 0x2641B0(ctxIdx, idx) returns a counted table `u32 count; u32 tagged_ptr[count]`. ctx array at 0x2098E10, stride 0x288. In sav_d01 it is at file 0x1250: `01000000 60010003` (count 1, entry = segment 3 + 0x160 = file 0x2E0).

## Chest records (0x18 bytes)

Creation path: script syscall (function table VA 0x1EF2EE0) -> 0x355210 "create chest actor". Its argument is a tagged pointer at [r8+8], resolved by 0x2650B0; the record is read by 0x2FAF60. Spawn-chance check 0x2FAED0 and open handler 0x50FAF0 -> roller 0x2FAFD0 use the same record.

Layout (little endian):

| off | size | use |
|---|---|---|
| +0 | u8 | spawn slot bit (0..31 per map) |
| +4 | s16 | x raw (world = raw / 10; scale float at VA 0x8F8180 = 10.0) |
| +6 | s16 | z raw (world = raw / 10) |
| +8 | u8 | low 6 bits = facing, `-(b & 0x3F) / 60 * pi` (3 degree steps, constants 60.0 at 0x8F6D54 and pi at 0x1CEBC78); bit 0x40 = random gil 1..N |
| +9 | u8 | opened-flag index (0xFF = none) |
| +A | u8 | spawn % |
| +B | u8 | gil % |
| +C, +E | u16 | items |
| +10, +12 | u16 | armlet items |
| +14, +16 | u16 | gil |

Y: 0x2FAF60 returns y = 0. Height comes from the ground when the actor is placed (0x26AF80 position, 0x26B620/0x26A0D0) [guess: ground snap]. So there is no Y field to edit.

Correction to `analysis/re-2026-12-10/chests.md`: it calls the +8 byte a Y/ground offset input. The code reads it as facing (low 6 bits) plus the random-gil bit.

sav_d01 chest records (4, segment-3 offsets 0x100/0x118/0x130/0x148, file 0x280/0x298/0x2B0/0x2C8):

```
0x280: 00000000 0d02 9303 40 ff 50 1e 0600 0a00 3f00 1900 0401 0401
0x298: 01000000 b601 5f01 45 ff 50 1e 1300 0300 3f00 1900 0401 0401
0x2B0: 02000000 c804 0d02 4a ff 50 1e 0300 0200 3f00 1900 0401 0401
0x2C8: 03000000 e202 8903 4f ff 50 1e 0d00 0600 3f00 1a00 0401 0401
```

Chest 0: slot 0, x raw 0x020D = 525 (52.5), z raw 0x0393 = 915 (91.5), +8 = 0x40, flag 0xFF (none), 80% spawn, items 6 and 0xA, gil 260.

How they are found from the script: a pointer array at 0x12B4 (`00000001 | 03000100 03000118 03000130 03000148 | 01000003 ...`) and tagged `0x03000100` also appears in code at 0x10C3, 0x1F67, 0x2117, 0x2247, 0x2367, 0x2487, 0x25A7, 0x26C7. Whether the 0x12B4 array is an init list or a per-chest handle table is open [guess: init list].

grm_a03: 4 records at 0x2E0/0x2F8/0x310/0x328 (slots 4..7), not at w21 = 0x300: the block starts earlier than w21 or w21 is the end of a preceding table here. Treat w21 as a hint, not a header [guess]. Record 0: x 156, z 224, +8 = 0x54, flag 0xFF, spawn 0x4B, gil % 0x1E. After the chests, at 0x340: `01000000 0c000000 18000000` then zeros, an empty pickup table.

rbn_a01 (town): the block at 0x380 is `0100 0101 0102 0103 0104 0105 0106 0000 0764 08...`, no chest records.

## Field pickup table (counted)

Spawner 0x2FA740/0x2FA7AA runs at map load. The table comes from 0x2641B0(0,0) and is cached at [0x22BE948]. Layout: `u32 count; u32 offsets[count]` (offsets from the table base); the spawner uses min(count, 0x20) entries and ORs one bit per spawned entry into a u32 mask.

sav_d01: table at 0x2E0 (`01000000 0c000000 18000000`), record at 0x2EC. Pickup record:

| off | size | use |
|---|---|---|
| +0 | s16 | x raw (/10) |
| +2 | s16 | z raw (/10) |
| +4 | u8 | flag bit (0xFF = none) |
| +5 | u8 | spawn % |
| +6 | u16 | item A |
| +8 | u16 | item B |

Example `7902 eb03 ff 64 0101 0101`. After a spawn it calls 0x2FB560(index, z/10, x/10) (argument order z then x).

## Limits for adding

- Slot bits: chests and pickups share the spawn-slot bitmask, a u32, so 32 per map at most. The slot cache is a ring at 0x2EC3E60 (3 maps, 12 bytes each). sav_d01 uses 0..3 for chests, grm_a03 uses 4..7 [guess: slot ids are partitioned by hand per map].
- Opened flags: bit array in the save block at 0x2164280 + 0x200 + 0x14B4 = 0x2165934; index byte 0..0xFE (0xFF = none), so 255 flags across the whole game. Re-using an index shares open state with another chest.
- Pickups: count word plus offsets, and the spawner stops at 0x20 entries.
- Adding a chest needs three things: a new 0x18 record (a size-changing `e 0 file` section replace, or spare bytes), a tagged pointer to it, and a script call to syscall 0x355210 that passes the pointer. The script is bytecode, so the call must be added to code or the pointer array. Not tried. Moving the existing records or changing their loot is a same-size edit and needs none of this.

## NPCs and actors (not settled)

Not found in the chest block. The block after the pickup table at sav_d01 0x300 starts `05000000` then floats (e.g. 0x42998728 = 76.76) and looks like actor or NPC placement [guess]; it is not decoded. Per-map gamedata files (`*.mpk`, `*.col`, `*.ard`, see `analysis/formats/ard.md`) were not opened in this pass, so NPC placement may live there instead [guess]. Next step: find the callee that creates a talk actor (ids 0x1000NN) and read where it takes x, z from, the same way 0x355210 was traced.

## Smallest real edit (Q3)

Move Giza Plains chest 0 by +5.0 world units in x (raw 525 -> 575 = 0x023F, little endian `3F 02`). The x field is at file 0x284, which is sec0 offset 0x204 (0x284 - 0x80). The `e` line takes a section-relative offset (`analysis/formats/text.md`, "EBP2 code sections"; same-size, merged byte by byte):

```
e 0 0x204 = 3f02
```

Patch file path: `<mod>/patch/ps2data/plan_master/<lang>/plan_map/sav_d/sav_d01/global/sav_d01.ebp.txt` (one per language you ship; the quickstart's text-patch rule). Not run in game.

Live check (needs the game; not done here): start with the dev port, load a save, enter Giza Plains (map 0x0FD), run `ffxii-dev talkables` and read the chest object's x/z (expect 52.5 -> 57.5, z 91.5). If the object list shows z as -91.5 (the coverage audit lists pickups at e.g. (52.5, -91.5)), z is negated in world space. Use `ffxii-dev tp 57.5 -91.5` (1.5-unit hops, destination must be walkable) to stand next to it. Opened-flag 0xFF means it re-arms on every entry, so the edit shows without save state. Map data is read when the area loads, so re-enter the map after changing the patch (or use `--mods-watch`).

## Open questions

1. z sign: raw z is +915 but coverage-audit lists the pickup at z -91.5. Likely a world-z negation [guess]; read via `talkables`.
2. grm_a03 chest 100011 listed at (153.5, 42.2) for map 0x139 matches no raw/10 value in grm_a03. Different map, or an actor transform [guess].
3. NPC placement format (above), and whether `.mpk/.col/.ard` carry any placement.
4. Is the 0x12B4 pointer array a required init list for chests, and where is the syscall call in the bytecode for chest 0 (code near 0x10C3)?
5. Does w21 mark the first chest record or is it a coincidence (matched in sav_d01 and rbn_a01 only; grm_a03 chests start 0x20 before it)?
6. Do the actor Y values come from a ground ray cast? Check what 0x26B620 does when the x/z moves onto uneven ground.
