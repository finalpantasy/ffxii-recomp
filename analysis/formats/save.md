# Save files

Findings from 2026-11-23 (Windows build, Steam saves and saves made by the recomp).

## File

`FFXII_<nnn>` in `My Games/FINAL FANTASY XII THE ZODIAC AGE/<id>/`. The file
is 12 bytes of header followed by RC4 ciphertext (CryptoAPI, see the
`RSA_SQEX_FFXII_TZA` notes in AGENTS.md). The game decrypts it in blocks of
1,000 bytes. The plaintext is one zlib stream (`78 da`) that inflates to
353,936 bytes (0x56690).

`RECOMP_CRYPT_DUMP=<dir>` (SwARc `advapi32_crypt.cpp`) writes the plaintext
of every CryptEncrypt/CryptDecrypt call to `<dir>/crypt-<n>-<enc|dec>-<len>.bin`.
Concatenate the blocks of one file and inflate them to get the image. Loading
from the title decrypts each save twice (once for the list, once to load).

## In memory

The inflated image is a copy of one guest block: VA 0x2164280, 0x56690 bytes,
so save offset `o` is VA `0x2164280 + o`.

- 0x2EF640 returns the block address; 28 functions call it.
- 0x2EF5F0 clears the block (memset, called at New Game).
- 0x2EF570 copies the whole block to 0x22676C0.
- 0x2EF4A0 copies 0x6000 bytes from 0x2166480 to 0x21B290C, the second
  character table below (both copies are in the save).

## Header and map record (2026-11-28)

From the 51 Steam saves (plaintext images from `RECOMP_CRYPT_DUMP`, inflated
with `tools/save_images.py`). Two save layouts exist: saves 000-010 and
180-199 inflate to 353,936 bytes, saves 011-030 to 321,168 (an older
playthrough; offsets past the header differ there).

| Offset | Type | Meaning |
|---|---|---|
| 0x08, 0x0C | u32 | unknown counters; one is probably gil (s000: 4,274 and 74,823) |
| 0x10 | u32 | play time in 1/60 s frames (s000: 3,566,000 = 16:30) |
| 0x44 | u32 | party size shown in the list (1-4) |
| 0x48 | u32 | level shown in the list (party leader) |
| 0x4C | u32 | current map id (copy of 0x1244) |
| 0x54 | u32 | slot number |
| 0x58 | u32 | 0x20050223, format version |
| 0x5C | u32 | 0x1538, size of the script-variable block at 0x200 |
| 0x200 | 0x1538 | script variables (0x2EF2B0 returns VA 0x2164480; the script VM reads bytes at +0x1000.., words at +0x1164..) |
| 0x200 | u16 | story progress, the first script variable. It steps in round values along a playthrough (160 ... 1,270 in saves 180-199 and 000-010; 145 ... 1,660 in saves 011-030), and both playthroughs pair the same value with the same map: 710 at 0x326, 920 at 0x228, 970 at 0x36C, 1,240 at 0x15E. Trial Mode save 027 holds 1,650 at map 0x493. |
| 0x1240 | u32 | entrance id inside the map |
| 0x1244 | u32 | map id (index into `ps2data/image/ff12/in/common/map_ref.bin`, 1,315 entries of 4 u16; the second u16 is the region) |
| 0x124C | u32 | previous map id |
| 0x125C | u32 | map id of the last save point (0x4E664 holds a third copy) |

0x584230 copies 0x1244-0x1254 to and from a backup at +0x80.

**Story values in the scripts.** In EBP bytecode `48 00 00` loads the story
variable, `4f <u16>` pushes a constant (`48 00 00 4f f6 04 0d` compares it
with 1,270 in `ene_a01`), and `4f <u16> 49 00 00` stores it.
`analysis/maps/story-writes.tsv` lists every stored value from 100 to 9,000
with the scripts that store it (from the 1,115 English `.ebp` files). The main
chain runs to about 7,250 (`evt_t0090`, after the `bhm_*` maps at 6,250-7,150);
the values above that, and many in between, come only from `msg_z0001`. The
Steam saves end at 1,660 (saves 011-030) and 1,270 (000-010). Map scripts
also hold u32 tables of story ranges (for example 1,205, 1,240, 1,246 in
`ene_a04`-`ene_a07`). A later-chapter checkpoint is then a save with the
story value from this list and the warp to a map of that script's region;
other script variables (party, items, side flags) stay as the base save had
them, so event checks that read them may differ from a real playthrough.

**Warp at load.** Writing the map id and entrance at 0x233C10 (right after
the load copy) loads the party into that map: save 009 (map 0x36C) came up
in the refinery with map 0x17C, entrance 7 (`win-warp1.log`). Entrance 0
works for the first map of a region. `examples/luau-warp` is that mod.

**Map ids (found 2026-11-29).** The exe holds the id-to-map table at VA
0x1EE23A0: one 24-byte entry per map id, pointers to the map's us-language
`.ebp`, `.mot` and `.fpk` paths under `plan_map/<region>/<map>/global/`, or
zeros for an unused id. Entry 0 is a test map; 709 ids up to 0x51F are used.
`tools/map_ids.py <exe>` prints the list. It matches every pair seen in game
(0x17B/0x17C ene_a01/ene_a02 refinery, 0x276 nac_a01, 0x36C rsn_y01).
`planmapname.bin` is indexed by place-name id, not map id, and `map_ref.bin`
and the region `.ard` files hold no map id.

## Character table

40 records of 0x1C8 bytes at save offset 0x2200 (VA 0x2166480), and a copy at
save offset 0x4E68C (VA 0x21B290C). Records 0-26 hold the party and guests,
27-39 larger stats (later or guest characters). Known field:

| Offset | Type | Meaning |
|---|---|---|
| +0x2C | u32 | Max HP |
| +0x30 | u16 | Max MP |
| +0x50 | u32 | Current HP |
| +0x54 | u16 | Current MP |
| +0x36 | u8 | Attack Power: weapon + off-hand attack (+0x1A in section 13), capped at 255 |
| +0x37 | u8 | Defense: head + body + accessory +0x18 |
| +0x38 | u8 | Magick Resist: head + body + accessory +0x19 |
| +0x3A | u8 | Weapon evade: weapon +0x1D |
| +0x3B | u8 | Shield evade: off-hand +0x18 |
| +0x3D | u8 | Evade: weapon +0x1D + off-hand +0x18 |
| +0x58 | u16 x5 | Equipped item ids: weapon, off-hand, head, body, accessory (0xFFFF empty) |
| +0x194 | u32 | EXP |
| +0x198 | u32 | LP |
| +0x19C | 46 bytes | License bits (368); bit 0 of +0x1AE is Light Armor 8 |
| +0x1CA | u8 | Level |

Evidence: a New Game started under a mod that sets every weapon's attack
(battle_pack section 13 +0x1A) to 250 saved 250 (255 for three records) here;
the same point saved without the mod has 14, 20, 16 and so on. Nothing else in
the records differs between those two saves except three counters (+0x10,
+0x2C, +0x50).

The menus do not read this byte: an old save loaded with the mod shows Attack
Power 250 on the Equip screen. Battles do. With no mod at all, `tools/hwwatch.py`
stopped the game at the load's copy into the block (write breakpoints on the
last record of each table) and wrote 250 into +0x36 of all 80 records before it
went on; Reks's first hit was 883, against 39-43 without the write
(`win-hwpoke1.log`). Writing the same bytes half a second after the copy
(`tools/poke.py`, `win-poke2.log`, `win-poke3.log`) changed nothing, so the
game builds its battle actors from this byte during the load itself. During the
first fight nothing read the Broadsword's attack in the loaded equipment table
(read watch, `win-wwatch1.log`).

So the save keeps each character's attack as computed when it was last set
(New Game here), battles use that copy, and a table mod reaches an old save's
battles only when something recomputes the byte. A mod can rewrite the byte at load. 0x233C10 is the first save-system function
that runs after the load copies the block in (a Luau probe hooked all 28
functions that call the block getter 0x2EF640 and logged the byte before and
after each; `examples/luau-cached-attack/loadprobe.luau`). A Luau hook on
0x233C10 that sets +0x36 of every record to 250 before calling the original
made Reks's first hit 949 on the old save, with no table mod
(`examples/luau-cached-attack/atk.luau`, `win-lhook2.log`).

Changing equipment recomputes the byte from the loaded battle_pack, in the second
table only. From the old Steam save, the Equip screen script
(`build/run/input/eq12.txt`; menu presses work at low frame rates since SwARc
a2a917d) equips Vaan's Dagger. Record 0 of the 0x21B290C table then changes at once:
weapon 0x1070 to 0x106E, and Attack 31 to 14 with no mod (`win-eq18.log`) or 31 to
250 with the attack-250 table mod (`win-eq19.log`). The record at 0x2166480 did not
change in either run. At boot, before any save loads, the
0x21B290C table already holds the New Game party computed from the loaded tables
(250 and 255 with the mod), and the load then overwrites it. So an old save
picks up a weapon table mod for each character the player re-equips, and a
load-time recompute (`examples/luau-recompute-stats`) covers the rest.

The Equip screen's recompute is 0x2FEF30, found with a write watch on record 0's
+0x36 (`hw-eq20.txt`: it writes 0, then 250); 0x30FED0 and 0x30A4E0 call it.
Its arguments are (record + 8, out, equip): it reads the five item ids at
+0x50 of its pointer (+0x58 here) and writes 0x24 bytes at +0x24 (+0x2C to
+0x4F here: max HP u32, MP u16, four level-scaled byte stats, then attack,
defense, magick resist and the evade bytes). With `out` set it writes there instead,
a preview that leaves the record alone; with `equip` set it reads the item ids
from there. Each item adds its table bytes by class (weapon +0x1A attack and +0x1D
evade, shield +0x18 evade and +0x19 magick evade, armor +0x18 defense and +0x19
magick resist), plus HP, MP and stat bonuses from the item's attribute record;
details of the base terms are not traced. Called from a mod on the first field
frame after a load (`examples/luau-game-recompute`), it set the old save's 40
records to 250 or 255 under the attack-250 mod (`win-grc5.log`). Called with the
record pointer itself (not + 8), or at 0x233C10 during the load, it zeroed the
stats and the game faulted reading guest 0x24 (`win-grc1.log` to `win-grc3.log`).
With no mod it changed 4 of the 40 records on that save (33 to 32, 19 to 14,
12 to 14 and 20 to 15; `win-grc6.log`), and calling 0x30FED0(record + 8, 0)
instead gave the same four (`win-grc7.log`). Two of them are a gun and a bow
user, so the saved byte includes something this path leaves out, probably the
ammunition's attack. The formula above matches the saved bytes, so
`examples/luau-recompute-stats` stays the one to use; the game-function version
is kept as a reference.

The cached byte is min(255, weapon +0x1A + off-hand +0x1A), from battle_pack
section 13. The record names the weapon at +0x58 and the off-hand at +0x5A (u16
item ids, 0xFFFF empty; table index = id - 0x1000). Ammunition in the off-hand
adds its own attack (1 for the early arrows and shot); shields add 0. The formula
matches all 80 records of the Inner Ward save, and in game a mod recomputing it
on vanilla data changed 0 values (`win-recomp4.log`).

The other equipment bytes above follow the same rule (sums of section 13 bytes
over the slots named, capped at 255; every record of the Inner Ward save
matches). Armor records keep Defense at +0x18 and Magick Resist at +0x19, and
shields keep evasion at +0x18. +0x32-0x35 and +0x30 do not come from equipment.
With all six stats recomputed, vanilla data changed 0 values (`win-stat1.log`).
A table mod setting body-armor Defense to 200 (73 records) changed 58 values,
and an A/B on the same input (`win-defA.log` without the table mod,
`win-defB.log` with it, HUD read off dumped frames) showed it working: without
the mod the first swordsman's hit took Reks from 133 to 122 HP; with it he
stayed at 133 through that fight and the 40 s after. Shield evade works the same way: a mod setting +0x18 of the 19
shields to 100 (Reks carries 0x10CA, evade 9) changed 12 cached values, and Reks
stayed at 133 HP for the whole 52 s window (`win-evaB.log`); the dumped frames show the swordsman's attacks on him ending in BLOCK and PARRY. Magick Resist is
not tested in battle, because the early fights have no spellcasting enemies.

The loaded battle_pack's base is the global 0x208E680 (set by 0x2368D0, read in 45
places). Once loaded, its section table holds absolute addresses instead of
file offsets, so section 13 is `u32 [base + 0x38]`. It is already loaded when
0x233C10 runs. `examples/luau-recompute-stats` recomputes the byte there: with
the attack-250 table mod, Reks hit for 904 on the old save (`win-recomp3.log`),
where the table mod alone left his hits at 39-43.

## Live layout (dev powers, 2026-12-07)

Found on the running recomp with write watches and the game's own menus;
`tools/ffxii-dev` uses all of it (`cheat.luau`).

- In the live copy at VA 0x21B290C, records 0-5 are Vaan, Ashe, Fran,
  Balthier, Basch, Penelo (the game's order). Code passes record + 8; the
  offsets in the table above are from the record itself.
- Gil: u32 at save offset 0x08 (VA 0x2164288); +0x0C counts steps.
- 0x30C650(record + 8, level, 2) is the level-up loop (stat growth, cap 99,
  raise only); 0x2F8F20(level - 1) returns the EXP for a level;
  0x30FED0(record + 8, 0) recomputes stats from licenses and gear. The
  Status screen keeps its own copy and updates when it opens.
- License learn (retail disassembly, 2026-12-08): 0x323910(record + 8, id,
  learn 1 / unlearn 0, flags; bit 0 = no LP cost) returns 0 or -1. It asks
  0x323D10 first (1 = already learned, 3 = a Quickening or Esper another
  character holds, 4 = this character holds 3 Quickenings, 5 = Esper not
  obtained, 2 = LP short; no board adjacency test), takes the cost byte
  (entry + 4) from LP (record + 8 + 0x190, cap 99,999), sets the bit at
  +0x194, teaches the ability for Quickening ids 0-0x11 (0x300B80) and the
  Esper for 0x12-0x1E, then raises the Mist charge level byte at record + 8
  + 0x20 to min(3, 0x324020) (0x324020 counts bits 0-17, the Quickenings);
  it never lowers it. Ends with 0x30FED0(record + 8, 0x97).
- Inventory counts: u16 array at VA 0x21B7054 (save copy VA 0x216ABC8);
  low 10 bits owned (cap 99), high 6 bits equipped. Index: items 0x00-0x3F
  as is, gear 0x1000-0x11A3 at id - 0x1000 + 0x40, loot from 0x2000 at
  id - 0x2000 + 0x1E4.
- Menu order lists (u16 ids, 0xFFFF empty): items 0x216FD4C, weapons
  0x216FDCC, gambits 0x2170164, technicks 0x2170364, magicks 0x2170394,
  key items 0x2170436, loot 0x2170836. A raw count write adds no menu row;
  the give handlers below do (through 0x325F40).
- Give handlers: table at VA 0x1EEBCC0, stride 0x58, index id >> 12; +0x48
  the setter (id, n, mode 0 add / 1 set, 1, 0), +0x50 the getter.
  Categories 0-2 (counts) use 0x2FD150; 3, 4, 6, 8 and C (owned bits)
  0x2FD420.
- Names: battle_pack (pointer at 0x208E680) section 61. Sub-table 0 holds
  magicks 0x3000-0x3051 at index 0-0x51 and items 0x0000-0x003F at
  0x52-0x91; 1 gear (index id - 0x1000); 11 loot (index id - 0x2000);
  3 abilities; 12 places.
- Status (retail disassembly and live runs, 2026-12-08): u32 masks at
  record + 8 + 0x64 (current), + 0x3C (permanent, from gear) and + 0x38
  (immunity), in the bit order of the status mask at +0x18 of the ability
  records (battle_pack section 14): 0 KO, 1-2 Petrify and Stone (Gold
  Needle), 3 Stop, 4 (Prince's Kiss), 5 (Nu Khai Sand), 7 Blind, 8 Poison,
  9 Silence, 11 Oil, 15 Slow, 16 Disease (Serum, Cleanse), 18 Protect,
  27 Berserk. 0x30E360(record + 8, source record + 8, bit, timer, t2,
  flags, mode) changes one bit: mode 0/1/2 clears it in +0x64/+0x3C/+0x38,
  3/4/5 sets it (3 refuses an immune bit). Modes 0 and 3 store the timer
  as a u32 at + 0xBC + 4 * bit and t2 as a u16 at + 0x13C + 2 * bit; a
  negative value takes the default (0x387730, 0x3876D0). A timed status
  with timer 0 expires the next frame, so a plain write to +0x64 holds
  only for untimed ones such as Disease.
- Party leader (2026-12-08): byte at [0x2EBF190] + 0x5AA4 (VA 0x21B83B0,
  a character index; 0x22C8070 holds a copy), party slots as u16 at
  + 0x5A48 (9). 0x327850(index) sets it and runs the refresh 0x326500;
  0x3271D0 reads it. The field d-pad opens Select Leader. Mist bars:
  current count at record + 8 + 0x4E, charge level (max) at + 0x20.
- Battle party (2026-12-08): the 9 slots at + 0x5A48 are 4 active (3
  members and a guest, Larsa = 0xD here), then reserve, 0xFFFF empty. The
  party routines 0x3286E0, 0x3287A0 and 0x3288F0 copy the slots to scratch
  0x22C2580 (18 bytes), edit the copy and call 0x3261D0(0), which packs it
  (active first, then reserve) and spawns or removes the actors; the HUD
  follows at once. `ffxii-dev lineup 0,2,5` uses it.
- Action executor (2026-12-08): 0x385F60(id, user record, target record,
  ctx) computes an action into a zeroed 0x148-byte ctx; 0x3112F0(ctx, user,
  target, id, 0) then applies it (0x307419 and the chain bonus at 0x31124D
  call the pair). Party records are dev.rec(i) (0x21B2914 + i * 0x1C8),
  foes are heap records with byte + 5 = 1. User 0 is allowed (the chain
  bonus passes none). `ffxii-dev act <id> [user] [target]` runs any action
  id this way with its ctx in the .data page padding at 0x2F97600 (the
  section's VirtualSize ends at 0x2F97530, its page at 0x2F98000).
- Action ids (word sub-table 0): 0xC0-0xCF Esper attacks, 0xD0-0xE1 the 18
  Quickenings (3 each: Vaan D0-D2, Fran D3-D5, Balthier D6-D8, Basch
  D9-DB, Ashe DC-DE, Penelo DF-E1), 0xE2-0xF1 Concurrences (Inferno,
  Cataclysm, Torrent, Windburst, Luminescence E7, Ark Blast EA, Whiteout
  ED, Black Hole F1; the rest NOT USED), 0xF2-0xF4 Mist Charge, 0xF5 Chain
  Bonus, 0xF6-0x105 ammo and measure effects, 0x106-0x112 Espers,
  0x113 Dismiss, 0x116-0x1F0 foe skills; 545 entries.
- Battle menus remember each cursor (main menu, Mist submenu, Quickening
  list) and the main menu wraps, so scripts cannot reset them by pressing
  up; quick.sh reads the hand's row from a shot instead (tools/handrow).

## Tools

- `tools/memscan.py <pid> <hex>...`: find byte patterns in the running
  process (host addresses; the guest base on the Windows build is
  0x20000000000).
- `tools/poke.py <pid> <host addr> <stride> <count> <byte>`: wait until the
  first byte is non-zero, then overwrite one byte per record.
- `tools/hwwatch.py`: hardware breakpoints on up to four host addresses;
  `HWWATCH_POKE` writes bytes while the game is stopped at a hit.

All three use the Win32 debugging and memory APIs on a process you started.
