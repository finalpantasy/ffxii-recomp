# FFXII TZA game data tables (static, 2026-12-10)

Method: existing notes (gambits.md, save.md, text.md, license.md, jobs.md, coverage-audit.md), the extracted
`battle_pack.bin` (lanes/modplat-run/extract/ps2data/image/ff12/test_battle/us/binaryfile/, 281,128 bytes) read
with od, and re64 disassembly of the exe. No game run. Confidence tags: [doc] from existing notes, [seen] read
from the bytes here, [guess] inferred, not proven.

## battle_pack.bin layout

u32 n = 71, then 72 u32 section offsets (section k offset = u32 at 4 + 4k). Sections 20-25, 43-56, 62-67 are empty (same
offset as the next). Most sections are st2e tables: `"st2e"`, u32 count (+4), u32 record size (+8), u32 0x20
(+0xC, record start), records from +0x20. A table may have a data block behind its records (section 13).
At runtime the loaded pack base is global 0x208E680 and the section table holds absolute pointers, so section 13 is
`u32 [base + 0x38]`. [doc]

| Sec | Count x size | Contents | Status |
|---|---|---|---|
| 7 | 256 x 0x20 | Gambit definitions (below) | parsed: gambits.py, ff12text.py units |
| 8 | 40 x 0x40 | Default gambit sets per character (12 condition u16, 8 bytes, 12 action u16, 8 bytes) | parsed in gambits.md; read by 0x327CB0 |
| 9 | 99 x 2 | u16 lists (0x030A, 0x030B ... = 0x300+n), likely name or menu order ids | [guess] unparsed |
| 11 | 5 x 4 | small u32 table | unparsed |
| 12 | 361 x 0x18 | **License table** (below) | read by game 0x323D10/0x323910; no tool parses it |
| 13 | 557 x 0x34, data block at header +0x18 (size 0x7144) | **Equipment**, then 0x18-byte elemental attribute records | parsed: luau-recompute-stats, ff12text units, text_formats_test (add/remove records) |
| 14 | 543 x 0x3C | **Ability / magick / technick records**, indexed by action id | partly used: gambit target check (+0xC), status mask (+0x18) |
| 15 | 32 x 0x28 | unknown (sprite/model-like, 0xFF-padded) | unparsed |
| 16 | 40 x 0x80 | **Party character base records** (name ids, base stats, links to section 8 via `link + 0x5000`) | not parsed; gambits.md only |
| 17 | 21 x 4 | u16 pairs (0x0BB8 + n, 0x2000 + n) | unparsed |
| 18 | 64 x 0x0C | item records (flags per item id 0-0x3F). The u16 at +8 is NOT a name index (c4611) | unparsed |
| 19 | 32 x 8 | unknown | unparsed |
| 26-42 | various | small st2e tables (26: 32x8, 27: 6x0x14, 28: 128x4, 29: 81x8, 30: 24x8, 31: 16x0xD, 32: 512x10 ...) | unparsed, unidentified |
| 57-60 | 128x36, 129x8, 226x44, 50x208 | 57 is text; 58-60 unknown data (60: 50 records of 208 bytes, [guess] enemy/shop-like) | unparsed |
| 61 | word table (u32 15 sub-tables) | All names: sub 0 magicks 0x3000+i (0-0x51) and items (0x52-0x91, id+0x52 for 0-0x2D only), 1 gear (id-0x1000), 3 abilities, 6 gambit names (0x3000+index), 11 loot, 12 places | parsed: ff12text.py, dev CLI |
| 68 | 120 x 8, 69: 49 x 8 | unknown | unparsed |
| 70 | magic `licd`, 1164 bytes | License board grid (below) | not parsed |

Text edits go through `ff12text.py dump/build` (see text.md, modding-quickstart.md); record edits through mod
`p <sec> r <i> <hex offset>` operations merged by the recomp's text/pack loader.

## Jobs and license boards

- Twelve boards: the exe opens `PS2Data\image\FF12\test_battle\in\BinaryFile\board_1.bin` ... `board_12.bin`
  (strings at 0xA79E88-0xA84F88, pointer table at 0x1E19AC8) and a same-named set under `ch\BinaryFile\`
  (0xC55F48-0xC61318). These live in the VBF archive, not in battle_pack; they are not in the extracted tree, so
  their size and exact record layout are unverified here (extract them with vbf.py). [seen strings]
- Section 70 `licd` shows the likely board format: `"licd"`, u16 0x18, u16 0x18, then a 24 x 24 grid of u16 cells
  (1,152 bytes), each cell a license id or 0xFFFF for empty. Real ids seen: 0x1D, 0xCC, 0xCB, 0xC5, 0xC4, 0x06, 0xB3,
  0xB5 ... [seen; mapping of board_N.bin to this format is a guess]
- Per-character job state (party record, code offsets are record+8 as used by the dev CLI; add 8 for save-record
  offsets): +0x1C3 u8 job 1, +0x1C4 u8 job 2 (0xFF none), +0x1C5 u8 (follows last pick). Job id = board number - 1
  (checked 2026-12-17): 0 White Mage, 1 Uhlan, 2 Machinist, 3 Red Battlemage, 4 Knight, 5 Monk, 6 Time Battlemage,
  7 Foebreaker, 8 Archer, 9 Black Mage, 0xA Bushi, 0xB Shikari (0, 2, 4, 6, 8 and 0xA read in game; the rest follow
  the board files and the name strings). A "Second Board" license cell opens the job ring.

## License table (section 12)

361 records of 0x18 bytes; record index = license id = bit index in the character's license bits (368 bits). Fields
known from 0x323D10 / 0x323910 disassembly (header pointer in global 0x2EBF038: +8 u16 stride, +0xC data start)
and byte samples: [seen/doc]

| Offset | Size | Meaning |
|---|---|---|
| +0 | u16 | looks like 0x1800 + id (rec 20 = 0x1814, 60 = 0x183C, 360 = 0x1968) [seen]; role unknown (name/help id?) |
| +2 | u16 | 0x4284-0x4288, unknown flags [guess] |
| +4 | u8 | **LP cost** (cap 255). Rec 0-3 = 50, 75, 100, 125; rec 360 = 30 = Second Board. Compared to LP u32 at rec+0x190 |
| +5 | u8 | unknown (equals cost for some records) |
| +6 | u8 | **type**: 0 = plain, 1 = early-out, 2 = Quickening (ids 0-0x11, max 3 per character via 0x324020), 3 = Esper (ids 0x12-0x1E, needs Esper obtained, one holder) |
| +8 | u16 | effect reference: values below 0x1000 look like ability ids, 0x1000+ equipment ids (rec 60 = 0x1036), a few others (0x108, 0x80) [guess] |
| +0xA | u16 | second reference or 0xFFFF [guess] |
| +0xC..+0x17 | | 0xFF padding in all samples |

Learn routine: `0x323910(rec+8, id, learn 1/0, flags bit 0 = free)`; check `0x323D10` returns 0 ok, 1 already, 2 LP short,
3 Quickening/Esper held by another, 4 three Quickenings held, 5 Esper not obtained. It does not test board adjacency
and does not refuse low LP when called directly (the menu checks). LP cap 99,999. Ends with stat recompute 0x30FED0.
Gambit slot licenses ("Gambit Slot", 25 LP) are ordinary entries that raise the slot count at char +0xC2. [doc]

## Character record fields (rec+8 = code pointer; add 8 for save offsets, 40 x 0x1C8 bytes)

LP: u32 at code +0x190 (save +0x198). License bits: 46 bytes at code +0x194 (save +0x19C), id n = byte n>>3, bit n&7.
EXP u32 at save +0x194. Level save +0x1CA. Equipment ids u16 x5 at save +0x58 (weapon, off-hand, head, body,
accessory). Cached stats: save +0x36 attack, +0x37 defense, +0x38 magick resist, +0x3A weapon evade, +0x3B shield
evade, +0x3D evade; recompute with 0x30FED0(rec+8, 0). Mist charge level at code +0x20. [doc save.md, jobs.md]

## Gambits (section 7 and 8) [doc gambits.md]

Section 7, 256 x 0x20 (layout from The-Insurgents-Workshop `Gambits.cs`): icon, description and name ids, gil cost,
menu page and order, up to three cases. Case = condition u16 (high byte test, low byte argument; even code = true,
odd = false), target type u8 (1 foe, 2 ally, 4 self), parameter u16. Evaluator copies fields to 0x18-byte list entries
(0x327DE0): record +0x08..0x0C conditions, +0x0E flags, +0x10..0x12 target types, +0x18..0x1C parameters. Name =
word sub 6 index (0x3000 + gambit index). Action word in a slot = index into word sub-table 0 (Cure 0x00, Fire 0x12,
Flare 0x21, Ether 0x55, Attack 0x96, Steal 0xA9, Libra 0xB1). Section 8 default sets: slot words at +0x00/+0x18
region as in the dump above (condition 0x6000 + gambit index, action id, 0xFFFF empty). Character records hold 12 slots
at save +0x90 (0xC0 mask, 0xC2 unlocked slots); three sets per character at save 0x7D10 (0x34 bytes each).
Validity: 0x327A10 compares case target type against ability target byte (sec 14 +0xC): foe bit 0x8, ally 0x4,
self 0x1 or 0x4. Condition families: 0x0E/0x0F HP above/below %, 0x3F MP below, 0x06 status, 0x14/0x15 weak element,
0x16/0x17 vulnerable element, 0x2A/0x2B HP fixed, 0x3A foe count, 0x38 nearest visible. Elemental masks (stat +0x40
Weak, +0x41 Absorb, +0x42 Half, +0x43 Immune, +0x44 Potency).

## Abilities, magicks, technicks (section 14, 0x3C bytes, index = action id)

Magicks 0x00-0x51 (word sub 0 index same), technicks 0x9E-0xB5 (give id 0x4000 + id - 0x9E), Attack 0x96, Steal 0xA9. Samples
(hex bytes by offset) [seen]:

| Offset | Meaning |
|---|---|
| +0x00 | u16 = 0x0FA1 + action id (Cure 0xFA1, Fire 0xFB3) |
| +0x05 | u8 0x64 on magicks (accuracy/chance? [guess]) |
| +0x08 | u8 type/class (Fire/Fira/Firaga 7, Cure 4, Cura 1) [guess] |
| +0x0A | u8 grows within the Fire line (Fire 6, Fira 8, Firaga 10) and is the best candidate for MP cost; unverified, no doc names it |
| +0x0C | u8 target flags (documented): 0x8 foe, 0x4 ally, 0x1 self, 0x2 other; Cure 0x4C, Fire 0x8C, Steal 0x88, Libra 0x41 |
| +0x0D..0x0F | bytes 0x25/0x2D etc: power/formula refs [guess] |
| +0x10 | u8 varies per spell (0x14, 0x16, 0x17, 0x19 across Fire line): power/element-formula index [guess] |
| +0x13 | u8 element bit candidate (Fire 1, Fira 2, Firaga 4) [guess] |
| +0x18 | u32 status mask (bit order: 0 KO, 1-2 petrify/stone, 3 Stop, 7 Blind, 8 Poison, 9 Silence, 11 Oil, 15 Slow, 16 Disease, 18 Protect, 27 Berserk) [doc] |
| +0x30 | u16 echoing id (+0x34 = id+0xB3 on magicks) [guess] |

Element is also carried by the 5 equipment-attribute masks in section 13's data block (0x18 bytes: Absorb, Immune, Half,
Weak, Potency at +0x10..+0x14). Names: word sub 0/3, help text listhelp_ability.bin / help_action.bin. Nothing parses
sec 14 beyond the two bytes above; MP/power/element field meanings need a probe (write a field, cast, watch MP) or a
diff of Fire/Fira/Firaga against known values (Fire 6, Fira 18? from wiki) before shipping a documented schema.

## Equipment (section 13, 557 x 0x34, id 0x1000 + index)

Names: word sub 1 (id - 0x1000). Fields [doc save.md/text.md, confirmed in game unless noted]: +0x12 u16 price
(Broadsword 0x12 = in modding-quickstart), +0x1A u8 weapon attack (also from weapons off-hand sums), +0x18 defense (armor),
+0x19 magick resist (armor), +0x1D weapon evade, +0x18 shield evade for off-hand (same byte as armor defense, role depends
on slot), +0x1C..: not documented. Sample record 0 bytes: +0x18 0x0A, +0x19 0x1D, +0x1A 0x0C ... (record 0 is not a
weapon). Battles use cached copies in the character record, so changes need a new game or luau-recompute-stats.
Attribute block: 0x18-byte records (+0x10 Absorb, +0x11 Immune, +0x12 Half, +0x13 Weak, +0x14 Potency masks) pointed to by header +0x18.

## Parsed by recomp code today

- Section 13 +0x1A: luau-recompute-stats (recompute.luau reads PACK_PTR 0x208E680 + section table).
- Section 7, 61 (names), 8: gambits.py, ff12text.py, dev CLI gambit commands (0x327A10 validation).
- Section 18, 61: dev CLI item names (known bug: 0x2E-0x3C name offset; fix.diff not valid).
- Generic st2e record add/remove/edit for any `data table` section: native text/pack loader and text_formats_test.cpp
  (so every record in the sections above can already be modded as raw bytes; no named schema).
- Not parsed anywhere: sec 12 licenses, board_1..12.bin and sec 70 grid, sec 14 fields beyond +0xC and +0x18, sec 16
  party records, jobs table.

## Open items

1. Extract board_1..12.bin from the VBF and decode the cell size, the board-to-job map and whether "licd" in sec 70 is the same format.
2. Confirm sec 14 MP cost, power and element offsets by a diff probe in a live run (static bytes only suggest +0xA for MP).
3. Verify sec 12 type 1 meaning and the +0, +2, +5 fields; map record index to name through the word table (sub 3 or 0).
4. Section 16 party record fields (base HP/MP growth, starting job, gambit link) are untouched here.
