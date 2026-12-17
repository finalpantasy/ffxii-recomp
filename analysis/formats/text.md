# Game text (event scripts, st2e tables, word tables)

Tool: `tools/ff12text.py` (standard library only). It turns the strings of one file into JSON and builds the file again from edited JSON.

```
python -I tools/ff12text.py dump <file> [-o out.json]
python -I tools/ff12text.py build <file> <in.json> -o <out>
python -I tools/ff12text.py verify <dir>
```

`dump` and `build` take EBP2 scripts, st2e tables, word tables and `battle_pack.bin`. `verify` rebuilds every such file under a folder and fails if a single byte differs.

## Where the text is

- Dialog and cutscene subtitles: `ps2data/plan_master/<lang>/event/<area>/<script>/<script>.ebp`. Of the 1,115 English (`us`) scripts, 829 have a text section, holding 17,327 strings in total.
- Menus, help, battle messages and names: st2e tables, word tables and `battle_pack.bin` in `ps2data/image/ff12/test_battle/us/binaryfile/` (below).
- Cutscenes also open `jsondata/cutscenes/<name>.json`. That file holds no subtitle text: a subtitle edited in the .ebp shows up in the cutscene.

## Character set

One byte per glyph. The table in `ff12text.py` comes from the refinery cutscene (`ene_a0200`). Its text section was rebuilt so that one subtitle showed every byte from 0x80 to 0xDF in order, and each glyph was read from the screen (run `win-text5`, 2026-11-22).

| Bytes | Glyphs |
|---|---|
| 0x02 | line break |
| 0x04 | space |
| 0x20-0x39 | A-Z |
| 0x3A-0x53 | a-z |
| 0x55, 0x5B | Á É |
| 0x6C-0x7E | à (0x6C) á (0x6D) ä (0x6F) è (0x72) é (0x73) ê (0x74) ì (0x76) í (0x77) î (0x78) ñ (0x7A) ó (0x7C) ö (0x7E) |
| 0x80-0x84 | ù ú û ü ß |
| 0x85-0x8E | 0-9 |
| 0x8F-0x9F | – « » (box) ¡ ¿ „ (box) ~ ` ! ? @ # $ % ^ |
| 0xA0-0xAF | & * / _ + - = , . ; : \ ' " ( ) |
| 0xB0-0xBF | [ ] < > { } \| (box x4) → (box x2) ² ³ |
| 0xC0-0xC6 | ⁴ ⁵ (box) ≤ ≥ … (box) |
| 0xC7-0xCF | ? ! / ( ) + = < > again (second set) |
| 0xD0-0xDF | % “ ” (box x6) × ∞ • (box x4) |

"(box)" is a byte the subtitle font has no glyph for. The accented letters at 0x55-0x7E were read off retail French, German, Spanish and Italian menu words (Compétences, Élevée, Waldläufer, Mönch, Protección, Rarità, Sì) on 2026-12-16 and drawn correctly by the menu font (c6638-c6641); the other bytes of 0x54-0x7F are unchecked.

In the JSON, a byte with no single-character mapping appears as `{XX}`. That covers 0xB4 and 0xB5 ("{" and "}", which are the escape characters) and the second set at 0xC7-0xCF. Control sequences appear as one group, for example `{0F 2F 81 80}`.

## Control sequences

- 0x0E plus 5 argument bytes.
- 0x0F, then a code byte, then argument bytes (0x80 and up). The argument count depends on the code; the tool uses the count most often seen in the English scripts (`_ARGS_0F`). Dialog lines usually start with `{0F 2F 81 80}{0F 21}{0F 27 81 80}`. `{0F 2E 80 80}` stands in for a number (for example a gil amount).
- 0x03 is probably a page break inside a dialog box (it appears between sentences).

The argument counts only change how bytes are grouped in the JSON. Encoding gives back the exact bytes either way.

## EBP2 layout

All integers are little-endian.

- 0x00: `EBP2`.
- 0x08-0x7F: u32 section offsets. The text section offset is at 0x18; 0 means the script has no text. Other slots seen in use: 0x30, 0x34, 0x40, 0x48. Sections start on 0x40 boundaries.
- Text section: a table of u32 entries (u16 offset from the section start, u16 attribute), one per string. The first entry's offset equals the table size, which gives the count. After the table come NUL-terminated strings. Entries may share an offset.

`build` writes the strings in the order of their old offsets and keeps shared offsets where the text is still equal. If the new text fits in the old section, the section keeps its old size. Otherwise the section is padded to the next 0x40 boundary, and every header slot that points past it is moved by the difference.

## st2e tables

Menu, help and battle message files in `ps2data/image/ff12/test_battle/us/binaryfile/` are st2e tables (27 files). The same header also holds data tables with no text (record arrays in `battle_pack.bin`).

- 0x00: `st2e`; 0x04 u32 count; 0x08 u32 record size (4 or 8); 0x0C u32 0x20 (header size); 0x10 u32 0; 0x14 u32 offset of the string section (0 in data tables).
- 0x20: count records of the record size (ids or attributes; copied as they are).
- String section: u32 1, u32 12 (offset of the table from the section), u32 size (section start to the end of the last string). The table is a u32 count, then count + 1 u32 offsets counted from the table start (the last is the end of the strings), then the strings. The file is zero-padded to a multiple of 4.
- A string is game bytes ending in 00, or `ex00` followed by UTF-16LE text ending in a 16-bit 0 (menu names such as "Directors"). The JSON writes the second form as `{ex00}` plus the plain characters.

Older notes called these "st2ef": in `battle_message.bin` the count is 0x66, which reads as "f".

## Word tables

`word.bin` and section 61 of `battle_pack.bin` hold item, ability and command names, such as "Magicks & Technicks". The layout is u32 n, then n + 1 u32 offsets of sub-tables (the last is the end). Each sub-table is a string table like the st2e one: count, count + 1 offsets from the sub-table start, entries. An entry is 00 00, the word, then more zero-separated fields (grammar data), padded with zeros so the next entry starts on 4 bytes. The JSON keeps each entry without its trailing zeros (inner zeros as `{00}`) and a `pad` count, so an unchanged entry rebuilds exactly. A longer entry is padded to 4 again.

Sub-tables of the English `word.bin` by their first entries (guessed from content): 0 magicks and statuses (545), 1 weapons, armor and items (544; English entries carry a plural suffix after {00}{09} and an article), 3 abilities (362), 4 battle commands (63: Attack, Items, Gambits, Magicks & Technicks), 5 (32), 6 gambit targets (284), 8 characters and enemies (629), 9 and 10 (128, 129), 11 key items (512), 12 loot and maps (512), 13 species (16), 14 bestiary (64). Section 57 of the pack is an st2e table of 128 "FFFF" placeholders.

## battle_pack.bin

u32 n (71), then n + 1 u32 section offsets. The header, every section and the file are padded to 8 bytes; the last offset is the end of the last section before that padding. Section 2 is a copy of `battle_message.bin`, section 57 is another st2e text table and section 61 is the word table. The other sections are data. The game opens `battle_pack.bin` and never `battle_message.bin` or `word.bin` (checked with `FFXII_MODS_LOG=1` through a battle), so battle text edits go into the pack. `build` rewrites the three text sections and moves the later sections.

## Verified

- `verify` over the 1,115 English scripts: 828 files with text, 17,327 strings, 0 failures. Every file rebuilt byte for byte.
- `verify` over the 29 English files of `test_battle/us/binaryfile` that hold text (27 st2e tables, `word.bin`, `battle_pack.bin`): 15,011 strings and entries, 0 failures.
- In game (Windows GPU build, headless, muted, Steam save on the refinery platform): a mod serving a rebuilt `ene_a0200.ebp` whose text section grew from 0x8840 to 0x8880 (later sections moved by 0x40). The edited subtitle showed, and the subtitles after it still played in order (`win-text4.log`). The character probe ran in `win-text5.log`.
- In game (Inner Ward save, `fight7.txt`): a rebuilt `battle_pack.bin` 72 bytes longer, with " (mod)" added to four command names in the word section and to five battle messages, showed "Attack (mod)", "Magicks & Technicks (mod)" and "Items (mod)" in the battle menu through the corridor fights and the boss fight, with no fatal (`win-st2c.log`, 99% machine load). The edited messages were not caught on a dumped frame.

## Runtime merging (C++)

`src/text_formats.cpp` ports the layout code of `ff12text.py` to C++ on raw bytes: `Units` splits a file into keyed strings and entries, and `RebuildRaw` lays the file out again. Text patches and the per-string merge are in `src/text_merge.cpp`, and `src/text_mods.cpp` takes the originals from the archive through `src/vbf_reader.cpp` (zlib). Usage is in `modding-quickstart.md`, "Text patches and merging". `text_formats_test` checks the character table, synthetic st2e files and the merge rules. With extracted files as arguments it also rebuilds each one unchanged and checks that replacing its first and last unit changes only those. Checks on 2026-11-22:

- All 857 text files of the English set (828 scripts, 29 tables, 1,244 files given) rebuilt byte for byte. Two-unit edits changed only those units.
- 400 random edits of 1 to 6 units, including longer text, line breaks and `{ex00}` strings: the C++ output matched `ff12text.py build` byte for byte every time.
- `text_formats_test --mods <dir> <vbf>` on the real archive with two mods: a whole `battle_pack.bin` copy (priority 5) and a patch (priority 10). It reported 11 changed units, one identical and one priority overlap. `ffxii_recomp --mods-list` printed the same report.
- In game with those two mods (Windows GPU build, Inner Ward save, `fight7.txt`, `win-merge1.log`): the game opened the merged `battle_pack.bin` (281,208 bytes) from memory, and the battle menu read "Attack (mod)" (both mods), "Magicks & Technicks (mod)" (the whole copy) and "Items (patch)" (the patch, which outranks the copy's "Items (mod)"). The run lasted 1,140 s with no fatal.

## Data records and field operations (C++)

`Units` also returns the fixed-size records of every st2e table as `r <i>` units (`p <k> r <i>` in the pack): count at 0x4, size at 0x8, records from 0x20 up to the string section or the end of the file. A table with a string section 0 at 0x14 is a data table; `Detect` accepts it. Records are rewritten in place, so a records-only change keeps the file's size and padding. Text replacements refuse record keys; records change through field operations in patch files (`modding-quickstart.md`, "Patches and merging"). `src/text_merge.cpp` merges records byte by byte, then applies `=?` lines, then relative operations from the lowest-ranked mod up.

Checks on 2026-11-22:

- All 90 files of `test_battle/us/binaryfile` (29 with text, 12,109 records in all) rebuilt byte for byte. Flipping the first byte of the first and last record of each file changed only those records.
- Synthetic merges in `text_formats_test`: two mods setting different bytes of one record both apply; the same byte goes to the higher rank; `+=`, `*=` and `-=` from three mods apply lowest rank first; `=?` drops after another mod's set; f32 and bit operations; integer results saturate; a missing record and a field past the record's end are reported and skipped.
- `--mods-list` on the real archive with two mods (attack ×8 on section 13 records 0-40, and +1 on record 1) reported 41 changed records and `p 13 r 1 0x1A: plusone, then strong (operation)`.
- In game with those two mods (Inner Ward save, `fight7.txt`, `win-stat1.log`, 600 s, no fatal): the game opened the merged `battle_pack.bin` (281,128 bytes) from memory. Damage in the corridor fights still read 20 to 41, so the change had no visible effect. Either Reks's weapon is not among records 0-40, 0x1A is not the attack the damage formula uses, or the game takes weapon stats from somewhere else in the prologue. The field meanings in section 13 are guesses until a run shows an effect. Second test (2026-11-23, `win-atk1.log`, Inner Ward save, `fight7.txt`): a patch setting u8 0x1A to 250 in all 557 records (merged pack served, no fatal) left Reks's damage at 43 on the first Imperial Swordsman, the same range as without the mod. Records 1-5 read price u16 0x12 = 390, 800, 1250, 1800, 2450 and u8 0x1A = 14, 20, 25, 30, 35, which looks like a sword series with attack at 0x1A, so the likelier explanation is that battle uses stats computed when equipment changes and kept with the character (and the save), not the table. Confirmed the same day: a New Game with the mod on (`newgame-fight.txt`, `win-newatk1.log`) autosaved a fresh Inner Ward save, and `fight7.txt` from that save with the mod hit the first Imperial Swordsman for 938 (`win-atk2.log`), against 43 from the old save. So u8 0x1A of section 13 is weapon attack. The menus read it live: an older Steam save (`FFXII_009`, Leviathan, Vaan with the Assassin's Dagger) loaded with the mod shows Attack Power 250 on the Equip screen without re-equipping (`eq7.txt`, `win-eq7.log`). The prologue battle, though, used the old value from the old save (43) and the new one after a New Game (938), so battle attack comes from a copy made at some point (New Game, at least) and kept in the save. When else that copy refreshes (equip change, area load, menu) is not settled: a run past an area change on the old Inner Ward save (`win-atk3.log`) reached no fight with damage numbers. The save does hold a cached attack per character (`save.md`, +0x36 of the character table), and battles use it: writing 250 there while the load copies the block in made the first hit 883 with no mod at all. Section 14 (543 records of 60 bytes) holds abilities (ids 0x0FA1 and up), not equipment.

## Record lists (C++, 2026-12-03)

`Tables` returns the record list of each data table (`""` or `p <k> `), and `SetRecords` writes a table with a different number of records. Section 13 of `battle_pack.bin` (equipment) has a data block behind its records, named by the header offset at 0x18 (section 27: 0x1C); `SetRecords` moves that block and every header offset (0x10, 0x18, 0x1C) that points past the records, keeping 4-byte alignment. A table with unexplained data behind the records is refused. No record table checked has a field usable as a unique id in every record (section 13 has none), so merging keys original records by their original number and added records by name (`src/text_merge.h`; usage in `modding-quickstart.md`, "Adding and removing records").

Checks:

- `text_formats_test` on the 29 English files of `test_battle/us/binaryfile`: all 33 record tables written back unchanged came out byte for byte, and appending one record and removing it again kept every other unit.
- Synthetic tables in `text_formats_test`: additions and removals from two mods, edits by name from a third, identical and differing additions, removal against change both ways, whole copies that add or remove records, and compatibility patches.
- `text_formats_test --mods` on the real archive with two mods adding two records to section 13, removing record 556 and adding one to section 27: 5 units changed, 0 problems, labels identical, operation and merged.

## Code sections, string removal and word padding (C++, 2026-12-16)

Added for whole-file overhauls rewritten as patches (most of their changed scripts differ only outside the text).

- EBP2 code sections: section k sits at header slot 0x10 + 4k (section 2 is the text). `e <k> <offset> = <hex>` edits bytes in place and merges byte by byte across mods, like records ("e k" in the report: identical, priority). `e <k> file <path>` replaces the whole section with a `.bin` beside the patch and may change its size: the section is padded to the alignment of its old end (power of two, at most 0x40) and later header slots move. The best-ranked file wins, its own `e` lines apply on top, and other mods' edits to that section are reported as needs-patch. A whole copy's changed sections count as section files. Scripts with no text (slot 0x18 = 0) take `e` lines too; there are 285 such English scripts.
- `remove <string key>` drops a string from an EBP2 text section, an st2e string table (its paired record goes with it, so later records name the next string) or a word sub-table. Removal against another mod's edit goes by rank and is reported as needs-patch either way; two removals are "identical".
- Word entries: trailing `{00}`s in edited text set the entry's padding (rounded up to 4). Text without them keeps the old padding, so earlier patches give the same bytes.

Checks: `text_formats_test` (synthetic scripts, tables and word tables for every case above); on the archive, all 1,324 `in/` `.bin`/`.ebp` files read, 896 text files rebuilt byte for byte, an empty merge returned every text and code-only file unchanged, and a same-byte `e 3` edit left every script unchanged.

## Not done

- Edits that add strings or entries (removal is done).
- Whether the game uses records added past a table's original count.
- The `in/` copies of a few tables (`menu01.bin`, `board_*.bin`) that the game also opens.
- Other languages: their folders (`in`, `fr` and the rest) have not been checked against this table.
- Meaning of the attribute half of each EBP2 entry, of 0x03, and of most 0x0F codes.

## Added strings and pack sections (2026-12-17)

- `add s <j> = text` (EBP2 scripts only) adds a string that becomes string `j` of the result. `j` counts after `remove s` lines are applied, so adds are given lowest first and a run at the end of the list is `add s N`, `add s N+1`, and so on. The new string shares the attribute half of the entry before it (entry 0 uses its own). It is laid out beside that string; the first table entry stays first. Two mods adding at the same index: the better-ranked one wins and the report says `needs-patch`; identical text is `identical`. Code that refers to strings by index has to move with the insert, so a mod that adds in the middle also ships its code section (`e 0 file ...`). Inside the code the key is `a <j>` (`EncodeUnits`, `RebuildStrings`, `EbpBuild`); `st2e` tables and pack sections refuse it.
- `datadiff` emits it: when a mod's text section is longer than the original, the strings are aligned (`align`, deletions only) and unmatched mod strings become `add s`; when shorter, unmatched original strings become `remove s`. Edits of matched strings stay `s i = text` with the original index.
- `e <k> file <name>` and `e <k> <offset> = <hex>` now also work on pack containers such as `battle_pack.bin` (section count, offsets, 8-byte alignment), for sections that are neither text nor records. `ffxii-dev datadiff` emits a section file for them (it had listed them as copies), and `text_formats` has `IsPack`, `PackSection`, `PackReplaceSection`. Section numbers may go up to 255.
- Checks: `text_formats_test` (added strings at the start, middle and end, past-the-end refusal, EBP-only, merge with removes, same-index conflict, parse errors, pack section edit and replace). The ClassicGame option of The Insurgents Past: rbn_a14 (five languages) now imports as one edit plus four adds (`s 1`, `add s 254-257`) and the battle_pack sections 010 and 039 (de, es, fr, it, us) as section files; verify reports no failures (exact 1,507, padding 73, units 37). Still reported as errors: bds_a01 section 2 (the original has no text section; five languages) and sections a mod adds beyond a container's count.
