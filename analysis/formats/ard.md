# Section files (`X.dir/section_NNN.*`) and slot-table containers

The FF12 External File Loader (a Nexus mod) lets a mod ship single sections of a container as
`<archive path>.dir/section_NNN.<ext>` (the Insurgent's Past does this for 87 containers). Its package is binary only,
so the rule below was read off the data: section files were matched against the original containers' slot tables
(`ffxii-dev classic build`, 87 of 87 sections matched and rebuilt, structure check passes). The game itself never
opens a `.dir` path (checked with `FFXII_MODS_LOG=1`); a runtime that wants these mods has to rebuild the whole
container, as `classic build` does.

## Rule

A container has a header table of u32 start offsets ("slots"). Section n has its slot at `base + 4n`; the section
runs from that offset to the next larger slot value (or the end of the file). A slot of 0 or 0xFFFFFFFF is empty.
Replacing section n: write the new bytes at the old start, pad with zeros to the container's alignment, move
everything behind it, and add the size change to every slot whose value is above the old start. Sections stay in
order; nothing is appended. A section can be replaced only where the original slot is non-empty.

| container | magic | slot table | section n | alignment | end of last section |
|---|---|---|---|---|---|
| `.ard` | `FF12AR03` | 0x08..0x30 | slot at 0x08 + 4n (n = 2..9 are the eight data sections; 0 is empty, 1 is the tail) | 0x10 | next larger slot, which is the tail slot at 0x0C |
| `.bin` pack with offset table (e.g. `mrppack_ys.bin`) | none | 0..u32@0 (first entry = table size) | slot at 4n, 0xFFFFFFFF unused | 0x40 | file end |
| `.ebp` (EBP2) | `EBP2` | 0x08..0x80 | slot at 0x10 + 4n (n = 2 is the text section) | power of two <= 0x40 dividing the old end | file end |

Examples (original `.ard` slots 0..7 at 0x10..0x2C): `section_004` is slot 2, the st2e table starting at 0x2780 in
`bds_a.ard`; `section_002` is slot 0 (st2e at 0x30), `section_003` is slot 1 (inner table), `section_007` slot 5,
`section_008` slot 6. Slots 3 and 4 (sections 5 and 6) are empty in every sampled `.ard`. Section 11 of
`mrppack_ys.bin` is the slot at 0x2C.

Observed sizes: the Past's `.ard` sections are 0x10-aligned, and the unchanged-size ones equal the original (so the
padding rule is consistent with them). Only one Past section changes size by more than the padding (`ztc_c` section 3,
12,192 to 12,512 bytes); its rebuilt file is 320 bytes larger and parses.

## Not confirmed

- The loader's "packed section" / "unpacked section one" strings suggest a packed variant of one section; none of the
  Past's section files is packed.
- Offsets stored inside sections (relative to the section) are not touched; in-game loads of rebuilt `.ard` files
  (`gol_a`) ran with no FATAL.

## Code

`tools/ffxii-dev/src/textfmt.rs`: `slot_layout`, `slot_range`, `slot_replace`, `slot_check`; used by `datadiff`
(batch mode writes the rebuilt containers under `files/`).
