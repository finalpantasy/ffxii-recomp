# Config main page: how it is built and how to add rows

Static reading of retail 1.0.4.0 (image base 0x120000, absolute VAs). Nothing here was run
in game. The Graphics sub-page uses a different table (0x914710, see `config-menu-rows.md`).

## 1. Builder, row count and order

- The page data comes from records, not code. A pointer table at **0x1E0BF60** holds 45 (0x2D) qword
  pointers in writable `.data`. Each points to a 0xB0-byte record in 0x1E09F90-0x1E0B71F.
  Every reader indexes the table by a page/row id after a hard-coded `cmp id, 0x2d`
  (for example 0x23D635, 0x23DA29, 0x23E47A, 0x23F09F, 0x23F13F). Ids >= 0x2D get no record.
- Record layout: byte +0 = type (0 list, 2 option with choices, 5 dialog, 7/8/9/0xA/0xC/0xD
  other, 0x0B header or spacer, not selectable). Byte +1 = cursor-memory slot (passed to 0x2526F0).
  Word +2 = entry count. Entries are 6 bytes from +4: `[id u8, 0, label u16, help u16]`
  (label = 1000 + menu_command index, help = 3000 + help_menu index, 0xFFFF = none).
  So a record holds at most 28 entries. 0x23EFC0 and 0x23FBE0 read only the low byte of the count.
- 0x2405B0(page, idx) returns `rec + idx*6 + 4`.
- Chain: page handler/builder **0x23FBE0** memsets page+0xE0 for 0x3F0 bytes (42 slots of 0x18),
  then calls **0x23D4F0**(page, dl = id, r8 = variant). That stores page+0xC0 = id, +0xC1 = type,
  +0xC8 = record, then calls **0x23EFC0**, which builds the list widget. The count is record byte +2
  (via 0x2D48C0), the item callback is 0x23F8B0 (at list+0x120), and the first cursor skips type 0x0B rows.
- The root page has three variants, chosen in 0x23EFC0 by page+0xC2:
  - record 0 (@0x1E0B670): 27 entries, the full main page;
  - record 1 (@0x1E0B720): 23 entries, starting with ids 0x18/0x1A/0x19, probably the title-screen variant;
  - record 2 (@0x1E0B7D0): 24 entries, record 0 minus its last three rows 0x23-0x25.
  Row order is the entry order in the record. Main page order (record 0): 0x20 Graphics Settings,
  0x21 Controls, 0x1F hdr, 0x03 hdr, then 0x04, 0x05, 0x06, 0x08, 0x07 hdr, 0x09, 0x0A, 0x0B, 0x0C,
  0x0D, 0x0E (Speed Mode Multiplier, label 0x4EF, help 0xCFD), 0x0F hdr (SOUND), 0x10, 0x11,
  0x12, 0x13, 0x14, 0x15, 0x16 hdr, 0x17, 0x23 hdr, 0x24, 0x25.
- A row id is both the list-entry id and an index into the same table. When the row is opened,
  the row's own record supplies its choices. For example, record 0x0E (@0x1E0A0F0) is type 2
  with choices 0x3C (label 0x4F0) and 0x3D (label 0x4F2).

## 2. Per-row handlers (keyed by row id)

- get **0x2403F0**(ecx = id, rdx = int* out) and set **0x2407F0**(ecx = id, rdx = int*).
  Both switch on `id-4` with `cmp 0x22; ja default`, using jump tables (RVA dwords) at 0x240518
  (get) and 0x240968 (set). Unknown ids return 0 from get (0x240512) and do nothing in set (0x24095E).
- Handled ids are 4, 5, 6, 8-0x0E, 0x10, 0x11, 0x13-0x15, 0x1C-0x1E and 0x26.
  - 0x0E (Speed Mode) gets through 0x2DDDA0 (`([0x215E6E0]+4 >> 23) & 0xF`) and sets in case 0x2408B8 via 0x2DE250.
  - The config-word getters are 0x2DDC30-0x2DDE40 and the setters 0x2DE060-0x2DE2D0.
  - 0x1FD4A98 is the live speed-mode state (0x229E00/0x229E20/0x229ED0), not the stored setting.
- Wrappers that the row widgets call (0x23D6B0, 0x23D890, 0x23DB40, 0x23DD10, 0x23E770, 0x23EBE0):
  - 0x240330 calls get, then applies a per-id invert or decrement (byte map 0x1203CC, table 0x1203B4);
  - 0x240750 applies the reverse (byte map 0x1207C0, table 0x1207A8), then jumps to set.
  - Ids above their range take the `ja` path unchanged.
- 0x2405F0 is an enabled check: ids 4-0x0A test 0x254DD0(0x1E-0x23), and every other id is enabled.
- 0x240050 inside 0x23FBE0: selecting an id in 0x17-0x25 takes a special jump that opens sub-pages
  such as 0x20/0x21. Other ids take the default option behavior.

## 3. Spare slots and cheapest way to append rows

- **No unused id is free for certain.**
  - Ids 0x27-0x2C (records 39-44, type 5, n = 0) look spare, but they are the confirmation-dialog
    pages. 0x23E020 switches on page+0xC0 = 0x27..0x2C (0x23E1A8-0x23E1F0, messages 0x891-0x89B
    at 0x23E310-0x23E387), and 0x29 calls 0x17E520 plus a reset chain.
  - Ids 0x1B (type 0x0C), 0x1C (type 8), 0x1D/0x1E (type 7) and 0x26 (type 8) are in no record's list.
    0x1C-0x1E and 0x26 have get/set cases (settings getters 0x17E260/0x17E420/0x17E430/0x17E210),
    so they are used from somewhere else.
  - **0x1B is the best candidate:** it is in no list and has no get/set case. Its use is not
    traced (0x23E099/0x23E5C2 pass 0x1B as a message code, not a page id).
  - New ids >= 0x2D would need every bound check changed, so that needs a relift.
- **Room in the main list:** record 0 has 27 of 28 entries, and its 4 tail bytes are zero.
  - One row fits in place: write the entry at +0xA6 and set the count to 28.
  - 2-4 rows: allocate a larger guest buffer (a copy of the record plus the new entries) and
    point table[0] (and table[2], which the root may use) at it. Every reader goes through the
    table, so nothing else holds the old address (high confidence for the readers seen; not a full xref).
  - The page object has 42 row slots at page+0xE0 (0x23EF80 search, 0x23FE18 loop
    `cmp edi, 0x2a`). It is unknown whether that caps total rows or only visible widgets.
    32 rows would stay under it either way.
- **Recipe, using entry hooks only:**
  1. Once, before the first Config open (startup, or an entry hook on 0x23FBE0 that runs the
     original afterward), rewrite the record of the borrowed id (for example 0x1B) as type 2:
     byte +1 = its own slot, count = n, entries `[choice id, 0, label, help]`. Choice ids must
     not collide with live ones; 0x2D-0x3F are used as choice ids, so check before picking.
  2. Append `[0x1B, 0, label, help]` to record 0 and record 2 (in place or repointed).
  3. Entry-hook 0x2403F0 and 0x2407F0: serve the borrowed ids, otherwise call the original.
     Store values in `ffxii_recomp.ini` as `fps_menu.cpp` does.
  4. No text handler should be needed if the value text comes from the row record's choice labels
     (as for 0x0E). Not confirmed.

## 4. Label and help strings

- The game has no free string slots of its own. Known ids already taken by recomp Graphics rows:
  labels 0x506, 0x507, 0x50C and help 0xCE8, 0xCE9, 0xD0B. Use the existing text-patch path
  (`patch/<archive path>.txt`) or a runtime string override to add or replace menu_command /
  help_menu entries. No menu_command.bin dump was checked for blank entries.

## 5. Confidence and live checks

| Finding | Confidence |
|---|---|
| Table 0x1E0BF60, record layout, 6-byte entries, 28-entry cap | High (all 45 records parse; accessors agree) |
| Builder chain 0x23FBE0 -> 0x23D4F0 -> 0x23EFC0 | High |
| get/set keyed by id, default cases harmless | High |
| 0x27-0x2C are dialog pages, not spare | High |
| Which variant (0/1/2) the field Config uses | Low; record 0 is likely |
| 0x1B is unused | Low-medium |
| Value text comes from choice labels | Medium |
| The 42-slot array does not cap a 28-32 row list | Low |

Live checks, all through the dev port (`FFXII_DEVPORT`, Luau hooks):

1. Hook 0x23D4F0 and log dl, r8 and the record pointer when Config opens from the field and from the title.
2. Hook 0x23D4F0, 0x2403F0 and 0x2407F0 for id 0x1B across title, field Config and controls,
   to confirm it never appears.
3. Add one row in place (count 28) and check that it shows, the cursor reaches it, the choice
   labels render, and cycling calls the set hook with the right value.
4. Repoint table[0] to a 31-entry copy and check scrolling to the end and returning to the page.

## Live result, 2026-12-16 (c5480, field Config, dev-port Luau hooks)
Opening Config from the field and scrolling 14 rows down called 0x23D4F0 once per row with
dl = 0, 4, 5, 6, 8-0x15, 0x24, 0x25 (r8 = 0 each time). The getter 0x2403F0 was polled every
frame for 4-6 and 8-0x15 only; the setter 0x2407F0 was not called (no value changed). Id 0x1B
appeared in neither, which supports it as the borrowed id. Still open: rows below the scroll
point, the title-screen variant, and checks 3-4 (adding a row).

## Row added: Frame Interpolation (2026-12-16)
Check 3 passed, first as a dev-port Luau prototype (c5488), then in `src/config_rows.cpp` (c5489).
`PatchMainRecords()` runs once from `Install()`. It turns record 0x1B into a type-2 option row with two
choices, `[0x3F, Off 1058]` and `[0x3F, On 1057]`, the same choice id and labels row 0x1C uses. It then
inserts `[0x1B, label 1240, help 3306]` after Speed Mode Multiplier (0x0E) in records 0 and 2. Record 0
then holds 28 of its 28 entries. If the records do not match the retail layout, nothing changes and the
log says the row was not added. Entry hooks on get 0x2403F0 and set 0x2407F0 serve id 0x1B and pass every
other id to the original. The wrappers 0x240330 and 0x240750 leave id 0x1B unchanged: their byte map
gives case 5, which does nothing.

The menu string s 240 and the help string s 306 are empty in retail and are replaced at runtime. The row
shows in the SYSTEM section, the cursor reaches it, the Off and On labels render, and setting it writes
`Interpolation = 1` to `ffxii_recomp.ini`. Leaving the page and opening it again works.

At the next start `ApplyIni()` turns on `FFXII_D3D_RECORD` and `FFXII_D3D_INTERP`, the same switches as
`--interp`, but only when the frame rate is 60 or less. c5490 at 60 fps paced blended frames at a half
interval of 8.37 ms, with 1-2 late frames per 600, and the field drew correctly. c5491, with `FrameRate = 120`,
logged that the setting was skipped and ran at a native 119.9 fps. Neither run logged a FATAL.

Record 0 is now full. A further row needs check 4 (repoint `table[0]` to a larger copy) or a second
borrowed id. The title-screen variant (record 1) is unchanged.

## Second row: Field of View (2026-12-16)
Records 1 (in place, 23 to 25) and 2 also get both rows. Id 0x1C (type 8 record, get/set cases, in no list) is the second borrowed id. Its record becomes a
type-2 row with four choices (`[0x3F, label 1235-1238, help 3319]`), inserted after Frame
Interpolation. Record 0 is moved to a larger copy on the guest process heap (check 4: table[0]
repointed, 29 rows), and record 2 grows in place to 26. Because the wrappers 0x240330 and 0x240750
apply byte-map case 2 to id 0x1C, the row is served by entry hooks on those wrappers. Verified
in c6630: the row renders with its labels, the cursor reaches it and wraps past the 29th row, and
steps apply at once. Details in `camera-fov.md`.

## Third row: Shadow Sharpness (2026-12-16)
Id 0x26 (type 8 record, get/set case 0x17E210, in no list) is the third borrowed id, handled
like 0x1C: its record becomes a type-2 row with three choices (`[0x3F, label 1232-1234, help
3322]`), label 1242, inserted after Field of View, and it is served at the wrappers 0x240330 and
0x240750. Record 0 (heap copy) now holds 30 entries, record 1 26 and record 2 27; records 1 and 2
grow in place only from 25 entries or fewer. The labels and help (`s 232`-`s 234`, `s 242`,
`s 322`) are empty in retail `menu_command.bin` and `help_menu.bin`. Verified in c6709: the row
renders under Field of View with its help line, stepping it to Sharp and Sharpest logs each
change, and `ShadowSharpness = 2` is written to `ffxii_recomp.ini`. Effect and shots in
`config-menu-rows.md`, "Where shadow softness comes from, and Shadow Sharpness".

Soft choice (SwARc 0073, 2026-12-16): the row now has four choices in the order Soft, Original,
Sharp, Hard (labels `s 231`-`s 234`; `s 231` is empty in retail `menu_command.bin`, checked with
`tools/ff12text.py dump`). Four entries do not fit the old type-8 record, so the row gets its own
record on the process heap and the table slot for id 0x26 is repointed. The saved value keeps 0
Original, 1 Sharp, 2 Hard (was Sharpest) and adds 3 Soft; the wrappers map menu index to value
(Soft is index 0). "Sharpest" was clipped in the fourth column, so it is now Hard. Verified in
c6730: Soft selected from the menu, logged `shadow sharpness 3`, `ShadowSharpness = 3` saved.

## Fourth and fifth rows: Cinematic Black Bars and Character Shading (2026-12-16)
Black Bars borrows id 0x1D and Character Shading id 0x1E (type 7 record, settings getter 0x17E430, in no list). Both become heap type-2 records with Off/On choices (1058/1057) and are served at the wrappers 0x240330 and 0x240750, as 0x1C is. Character Shading uses label `s 239` and help `s 300`. With five rows, all three lists (0, 1, 2) are copied to the process heap with room for 40 entries (4 + 6*40 bytes) and repointed in the table at 0x1E0BF60, instead of growing records 1 and 2 in place. The row sets the SwARc `charpbr::g_setting_on` global and saves `CharacterPBR` in `ffxii_recomp.ini`; `CharacterPBRStrength` (0-4) sets the strength. `--char-pbr off|on` and `--char-pbr-strength S` override both (env `FFXII_CHAR_PBR`, `FFXII_CHAR_PBR_STRENGTH`).

## Ninth row: Bug Fixes, the first id past the retail 45 (2026-12-17)
Every id 0-0x2C is taken, so Bug Fixes is id 0x2D. The menu code bounds every read of table
0x1E0BF60 with `cmp id, 0x2d` (30 sites, 0x23D514-0x2405B0); with the retail bound the row's label
showed but not its choices. The manifest's `patch <VA> <bytes>` directive (SwARc 0085) lifts those
compares as `cmp id, 0x2e`; slot 0x2D (0x1E0C0C8) is zero padding that nothing else references.
More rows can take 0x2E the same way only if the next slot is free: 0x1E0C0D0 is a used variable,
so the table must move first. Sharing a header's id does not work: headers pick their picture by id
(0x23F8B0), so a borrowed SOUND id turned that header into BATTLE.
Help lines beyond the table's size come from the heap only for keys in the `order` list of
`PatchHelp` (`src/fps_menu.cpp`); a missing key there made the rebuild fail and drop every custom
help line, so add each new help key to it. Verified in game: Off logs `[retail-fixes] off`, saves
`RetailFixes = 0`, and the next start keeps it; `FFXII_RETAIL_FIXES=1` (`--retail-fixes on`) overrides.

## Tenth row: Button Icons, id 0x2E, and the table move (2026-12-17)
Slot 0x2E of the retail table would be 0x1E0C0D0, a live variable, so the manifest moves the table
to 0x2F97800, the unused page tail after .data (.data ends at 0x2F97530, .pdata starts at
0x2F98000), and `MoveMainTable` in `src/config_rows.cpp` copies the 45 retail entries there before
the rows are patched. The menu code reaches the table in two ways, and both are patched: 9 `lea r,
[rip+table]` plus two element leas and a `mov rax, [table+8]`, and 12 image-base-relative loads
`mov r, [base + id*8 + 0x1CEBF60]` (RVA, base 0x120000; the RVA becomes 0x2E77800). The first
build patched only the rip-relative ones: the cursor walked the new lists while the rows were drawn
from the old ones, so none of the added rows showed. The 30 bounds are now `cmp id, 0x2f`.
Labels: row `s 219`, choices `s 216`-`s 218` (empty in retail `menu_command.bin`); help `s 294`
(empty in `help_menu.bin`, in the `PatchHelp` order list). Verified in game: the row shows after Bug
Fixes, a press switches the button pictures at once and saves `ButtonIcons = nintendo`.
