# Gambit menu reverse-engineering notes (static only)

Status: static disassembly of the retail 1.0.4.0 exe (image base 0x120000, absolute VAs). No live run was done. Confidence is marked per item. Companion docs: `analysis/formats/gambits.md`, `examples/luau-gambit-extra-sets`.

Layout used below: `base` = [0x2EBF190] (0x21B290C). Character record = base+8+char*0x1C8. Offsets written "record+" are from that record start (add 8 for base-relative; gambits.md's +0x90/+0xC0/+0xC2 are base-relative).

## 1. Switching between the 3 sets (confidence: high for the code, medium for the buttons)

- Gambits character page message handler: 0x5691E0-0x569F19. Pad update case near 0x56982B. It ORs pad repeat [0x2F97394] and new [0x2F97392] and tests bits.
- Bit 0x200 goes to 0x569AF1 (next set): `(idx+4)%3` (imul 0x55555556), written to `[base+0x7370+4*char]` at 0x569B20.
- Bit 0x100 goes to 0x5699F0 (previous set): `(idx+2)%3`, written at 0x569A1F. char = [rbx+0xF0].
- Both play sound 0x249C60(0x51) and slide the pages with 0x2468A0 (offsets 0x780 and 0xF00).
- Which physical buttons are bits 0x100/0x200 is NOT confirmed (very likely L1/R1 shoulder).
- Active set index: u32 at base+0x7370+4*char. Set blocks: base+0x5B10+(char*3+set)*0x34.
- The menu keeps three page objects, one per set, in the array at 0x2CA96E0 (set stored at page+0x35C). Role pointers: 0x2CA96F8 previous, 0x2CA9700 current, 0x2CA9708 next. Init case 0x5692A2 sets them (loop 0x5692D0-0x5692DE, mod-3 math 0x569324-0x569380).
- "Set N" display: 0x56C3A0 toggles 6 fixed sprites at +0x60[0..5] (0/1/2 shown against 3/4/5 by set). It is three fixed sprites, not a number.
- Every place that bakes in 3 (all must change for N sets):
  - 0x569324-0x569380, 0x569A07-0x569A1F, 0x569B08-0x569B20 (mod 3)
  - 0x5692D0-0x5692DE (3 page objects)
  - 0x56C3A0 (3 indicator sprites)
  - 0x326030 (sets index to 0, copies record+0x88..+0xBB into all 3 blocks; callers 0x23AF03, 0x328D04)
  - stride `(char*3+set)*0x34` in 0x327C40, 0x327DE0, 0x327F80, 0x3282D0 (and 0x9C per char); other readers of 0x7370: 0x567B09, 0x56824C, 0x56840C, 0x568493, 0x5685E8, 0x5688F9, 0x56895C, 0x5689B3, 0x568A4C, 0x56A176
  - the save block: blocks live inside the 353,936-byte save image, so more sets need either the save-state sidecar (`ffxii.save.get/set`) or relocation of the arrays.
- Close path: 0x3282D0 (called 0x569259) copies the page's 0x34 bytes into the active block and the record, then 0x328140 rebuilds the evaluator list.
- Verdict: a hook can cycle N sets without touching the save image by replacing the two handlers' target (0x569AF1/0x5699F0 logic), keeping the game's 3 blocks as a window onto a larger mod-owned table (swap block contents in/out around menu open/close and battle start). Changing the sprite indicator is optional (use a text row via the existing config-row text panel). Medium confidence; not tried.

## 2. Slot limits (confidence: high for 12 in data, low for the menu)

- A set block (0x34 bytes) is 12 slots of 4 bytes (condition u16, action u16) at +0x00..+0x2F plus an enabled mask u16 at +0x30 (bit i = slot i on).
- Record: slots at record+0x88, mask at +0xB8 (u16), count byte at +0xBA (base-relative +0xC2). Record+0xBA is the number of usable slots (licenses).
- 0x327CB0 (callers 0x239C00, 0x23AEF5, 0x328CAA) loads defaults from battle_pack section 8, caps at 12 (`and r8d,0xC`), stores the loaded count at +0xBA (0x327D84), fills the rest with 0xFFFFFFFF.
- Menu rows: the page object holds 32-byte slot rows from about +0x160 and a list widget at [rbx+0xD8]. Cursor row = `(word[0xF2]+word[0xF4])*byte[0xEC]+byte[0xEE]+byte[0xED]`. Whether the page scrolls past 12 rows is NOT confirmed; the data path (blocks, evaluator, 0x34 stride) is fixed at 12, so more rows need more than a menu change.

## 3. Shop, ownership and slot unlocks (confidence: medium-low, incomplete)

- Menu lists come from 0x31EB20 (request type dword [rcx]; jump table bytes 0x1ffba4+(type-1)).
  - Type 0x22 (0x31F982): ACTION list for a character. Page index [req+0x3c] against page count byte 0x208D300, entries per page 0x208D301, id u16 array pointer 0x208D308. Each id passes 0x322C50(type 0x14), "already learned" 0x306480(id, record, 1) and 0x327A10(id, char, 1). Output at req+8*n+0x50 (id u16) and +0x52 (error byte); max 0x200 rows.
  - Type 0x23 (0x31FA7C): CONDITION list. Page count 0x208D310, per page 0x208D311, id array pointer 0x208D318. Validated by 0x322C50(type 0xB), then the owned test 0x30B0E0 (false gives error 0xF "not owned"), then 0x327A10(id, char, 0).
  - Page tables are filled by 0x238059-0x2380A4 (actions) and 0x238919-0x238964 (conditions); accessors 0x327BB0/0x327BA0/0x327BD0/0x327BC0.
- 0x30B0E0(id): 0xFFFF counts as owned; ids above 0xE000 are not owned. Otherwise category = id>>12 indexes a 0x58-byte table at 0x1EEBCC0; if (id&0xFFF) < count at +0x3C and a function pointer at +0x50 exists, it calls it as `fn(id, 0)` and owned = result > 0. So ownership is a per-category callback, not one fixed bit array. The category for gambit ids and the callback body are NOT located yet; the nearby per-item flag word helpers are 0x309B40 (bit 2) and 0x311AF0 (bit 4) over [0x320A40()].
- Purchase path: NOT found. Likely the shop code that calls 0x30B0E0/0x306480; callers of 0x31C5D0 (0x274655, 0x27470E, 0x282807, 0x309E89, 0x328A35) were not read.
- Slot unlock (+0xBA): writers of record+0xBA in the 0x2xx-0x3xx code are only:
  - 0x327D84 (defaults load, 0x327CB0)
  - 0x328CF5 inside 0x328BD0 (character setup, argument 0-5): for a character with record byte [+5]==0 and index 0 or 5, `count = min(count+1, 12)`; this is the "+1 slot" step, but it is reached only through a path that has no direct callers (dispatcher or table call), so what triggers it is unknown
  - 0x3296B3 (copy from party-state struct field +0x1C2)
  Readers of record+0xBA: 0x273586 (compares against another count, returns 0/1/2/3), 0x3163A2 (averages over 9 members). The 0x284xxx hits are another struct. Which licenses raise it is NOT found; 0x31A260 and 0x30FED0 (called from 0x328BD0) are the next things to read.

## 4. Evaluator list (confidence: high)

- Storage: 0x2089378 + char*0x170. Byte [0] = entry count; 0x18-byte entries from +0x20. Capacity (0x170-0x20)/0x18 = 14. Every builder loops 12 slots, so 12 is the real limit today.
- Builders (only lea refs): 0x327DE0 (one char, active block; callers 0x23AF1D, 0x327DC5, 0x328D1E), 0x327F80 (all 40 chars, caller 0x233CAD), 0x328140 (from an arbitrary block, only caller 0x3282D0 at 0x32834A), 0x23AB64 in 0x23A570 (actor build; stores list pointer to actor+0x6E0 at 0x23AB9F).
- Readers: 0x305AB0 reads [actor+0x6E0] at 0x305C3E and calls evaluator 0x305CC0; the prior notes also list 0x3014C0 and 0x30F760. Other +0x6E0 hits (0x1CC461, 0x2D5F73, 0x2EE5E6, 0x2EF01E, 0x41C42B, 0x1F113F, 0x2FE08E) were not verified and may be unrelated structs.
- Entry fields: +0x20 condition/action ids, +0x24..+0x36 copies of section-7 gambit-table fields.
- Growing past 14 entries needs a new storage block and retargeting every reader above; up to 14 slots needs only the builder loop count (12 to 14) plus the slot data.

## Unknown / next steps
1. Physical buttons of pad bits 0x100/0x200 (one live pad tap).
2. Body of the gambit category callback behind 0x30B0E0 and the purchase code (read 0x31C5D0 callers).
3. What raises record+0xBA (read 0x31A260, 0x30FED0, the caller of 0x328BD0 via the dispatch census).
4. Whether the slot page scrolls (live run: set +0xBA to 12 and open the page).
Scratch disassembly lives outside the repo; no evidence logs from game runs exist for this note.
