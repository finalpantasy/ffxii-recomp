# Design: per-mod save state and stable resource ids

Status (2026-12-08): the sidecar container, the Luau get/set API and the runtime load/save integration work in game. A live round trip passed: a value set with `ffxii.save.set` was saved at a crystal into slot 001, written to `FFXII_001.mods`, and read back by `ffxii.save.get` in a fresh process after loading that slot ("Live round trip" below). Script migration events are implemented and host-tested. Stable resource-id placement is available with `--stable-ids` and covered by host tests; engine capacity and all save-side id references are still unknown.

## Constraints

- A vanilla save is one fixed guest block (VA 0x2164280, 353,936 bytes; an older
  layout is 321,168) behind zlib and RC4 (`save.md`). It has no space set aside
  for mods.
- Saves hold resource numbers, not names. The five equipped items at character
  record +0x58 are ids where table index = id - 0x1000 (battle_pack section 13).
- Merged record lists (`text.md`) number added records by the installed mod set,
  and a removal renumbers every later record.

So mod state does not go inside the vanilla block, and any record number that
ends up in a save has to stay fixed when the mod set changes.

## Save-state namespaces

### Storage

A sidecar next to each slot: `FFXII_nnn.mods`. The vanilla file stays byte for
byte what the original game would write, so the slot still loads in retail.

Contents: format version; SHA-256 of the vanilla save file it belongs to; the
mods active at save time (id, version, `save_version`); one section per mod id;
and the scoped stable resource IDs and absolute indices used by that save.
Version 2 stores the resource map and remains able to read version 1.

- **Binding.** A sidecar applies only when its hash matches the slot's file. If
  retail or a copy replaced the slot, rename the sidecar to `.mods.orphan` and
  start empty; never attach state to a different game.
- **Writing.** After the game closes the save file: write a temporary file,
  rename over the sidecar, keep the previous one as `.mods.bak`.
- **Absent mods.** A section whose mod is not installed is carried into the next
  save unchanged. Turning a mod off for one session must not erase its state.
- **Limits.** 1 MiB per mod, so a faulty script cannot fill the disk.

### API

The namespace is the mod id; a mod reads and writes only its own section.

- Luau: `ffxii.save.get(key)`, `ffxii.save.set(key, value)`; values are nil,
  boolean, number, string and tables of these.
- C ABI and WASM: one opaque byte blob per mod (`save_read`, `save_write`),
  appended to the API table so ABI version 1 modules keep working. Read with a
  null output pointer to query the size. Reads return the byte count and writes
  return 0; both return -1 on error. WASM checks module-memory ranges.
- Events: `ffxii.save.on_new_game(fn)`, `ffxii.save.on_load(fn)`, and
  `ffxii.save.on_save(fn)`. Load passes the mod's stored `save_version`; save
  runs before serialization, so writes in its callback are included. Register
  callbacks while a script loads, not from hooks or later dev-port chunks.
  Native mods register the same events through `api->on_new_game/on_load/on_save`;
  WebAssembly modules export `on_new_game()`, `on_load(i32)` and `on_save()`.
- `mod.ini`: `save_version = N`, and `save = required` for a mod whose saves are
  not usable without it. Loading such a save without the mod logs it and lists
  it in `mods-report.txt`.

### Seams to find

- Load: 0x233C10 is the first save function after the load copy (`save.md`).
- Save: SwARc `GameConfig::file_closed` reports the host path after a written file
  closes, and since SwARc patch 0054 also after `CopyFileW`, `MoveFile*` or
  `rename` finishes a file. `src/save_runtime.cpp` keeps only `FFXII_<nnn>`
  names, checks the `SAFH` header and size, and stores the sidecar.

## Stable resource ids

### Names

A resource id is a string that does not depend on load order:

- original records: `base:p13/12` (file section and original index);
- added records: the name on the `add` line. Two mods using one name mean the
  same record (that is how they merge), so authors should prefix names with their
  mod id (`add p 13 r mymod.sword = r 1`).

### Numbers

Keep a registry `resource-ids.ini` beside the mods folder: resource id to record
number, per archive path and table. Enable it with `--stable-ids` or
`FFXII_STABLE_IDS=1`; it is updated atomically and survives hot reloads.

1. A new name takes the lowest number never used in that table. Numbers are not
   reused.
2. The merge places each added record at its registered number. A gap left by a
   mod that is off holds an unused copy of its template.
3. Each sidecar stores the number-to-name pairs it was written with. Moving a
   save to another PC can then detect a mismatch.
4. Remapping numbers inside the vanilla block needs every field that holds one.
   Only equipment is known. Until the inventory and other holders are mapped,
   report a mismatch and do not rewrite.

### Known-field migration

At load, a changed saved mapping can rewrite the five equipment IDs in both
40-record character tables of the modern 353,936-byte save layout, and move the
packed inventory word between the corresponding item/gear/loot slots in both the
save copy and live inventory. Only IDs with both saved and current mappings are
touched; missing mappings and the older 321,168-byte layout are preserved and
reported, not guessed. Other fields remain unknown until they are mapped.

Live migration test (`c2022/dev-7761.log`): the saved sidecar mapped
`stabletest.item` to 557 and the current registry to 558. Loading logged the
change and remapped Vaan's equipped item from 0x122D to 0x122E, retaining Attack
123. Both the save copy and the separately populated live inventory array move
their packed word to the new slot; a give query on 0x122E returned 1. An occupied
destination is not overwritten. The terminated item, gear and loot menu-order
lists migrate their matching IDs too. A separate run (`c2024/dev-7761.log`)
found 0x122E once and the old 0x122D zero times in the weapon list, with its
0xFFFF terminator intact. Other ID-bearing fields remain unmapped.

### Removal

The current `remove` line shrinks the list, and the report warns when later
records move. For a table the game indexes by number, the safer rule is to keep
the slot and retire it (unobtainable, not shifted). That needs per-table
knowledge of what refers to it (shops, loot, scripts). Decide per table as each
is mapped; until then `remove` suits only the last records of a table or tables
known to be walked as lists.

## Unknown, to check before building on added records

- Whether the game reads the count from each table's header everywhere, or has
  fixed counts and fixed-size buffers. The merged file loading does not show that
  an added record is usable.
- The capacity of every ID-bearing array beyond the known inventory and
  terminated menu lists; do not infer a capacity from one save's contents.
- Which names and descriptions an added item needs (name tables are separate).

## Order of work

1. Sidecar storage, host seam and Luau API (no resource ids needed).
2. Registry and fixed placement in the merge.
3. Map the save fields that hold ids, then remapping and retired slots.

## Live round trip (2026-12-08)

Run: `ffxii-dev` on port 7752, data `A:/AI/ffxii-win/run/data-lead-sidecar`
with Steam save 029 (Ozmone Plain, at the crystal) as slot 000, no mods folder.

1. Load slot 000: the log shows `[save] slot 0: 0 mod state(s)`.
2. `ffxii-dev lua` as mod `dev`: `ffxii.save.set("token", "lead-1208-7f3a")`
   and `ffxii.save.set("nested", {n = 42, ok = true})`.
3. Save at crystal 100014 into new slot 001. `FFXII_001` (9,984 bytes) and
   `FFXII_001.mods` (141 bytes, `FFXIIMOD`, section `dev`) are written.
4. Stop the process, remove slot 000, start a new process, load slot 001: the log
   shows `[save] slot 1: 1 mod state(s)`, and `ffxii.save.get` returns the token
   and `n=42 ok=true` without setting anything first.

Before patch 0054 the same save wrote `FFXII_001` but every close of slot 1 was
reported as a read, so no sidecar appeared. The game finishes the save file through
a copy or rename (the exe imports `CopyFileW` and `rename`), which reported nothing.

## Real archive validation (2026-12-09)

`ffxii_recomp --mods-list --stable-ids` merged a named addition into the owner's
real `battle_pack.bin` without starting the game. Section 13's 557 equipment
records made `stabletest.item` index 557, copied from original record 1, and the
registry stored the archive path, table, name, permanent index and template.
Host tests cover the same placement across changing mod sets. A hidden, muted
800x600 live run then loaded this mod from a level-99 Ozmone Plain checkpoint.
The game's give handler accepted item 0x122D (record 557) and returned count 1;
equipping it on Vaan and calling the game's 0x30FED0 stat recomputation changed
Attack from 46 to the added record's 123. It saved successfully to spare slot
002 at Rabanastre Eastgate; after a fresh process loaded that slot, Vaan still
held item 0x122D with Attack 123, and a zero-count give query confirmed inventory
count 1. The processes stayed up and the logs have no FATAL, Unimplemented or
access violation (`c2008/dev-7761.log`, `c2010/dev-7761.log`,
`c2012/dev-7761.log`). This proves one added equipment record is usable and
survives save/reload. Names, descriptions, shop placement and save-side
remapping for other record holders remain separate work.

After loading and re-saving that slot with `--stable-ids`, its version-2 sidecar
contained `stabletest` 1 and the mapping from `battle_pack.bin|p 13` plus
`stabletest.item` to absolute index 557. Its SHA-256 matched the new vanilla save.
The run remained clean (`c2014/dev-7761.log`). Loading logs any mapping whose
current index differs, or whose resource is absent; it does not rewrite unknown
save fields. New mappings are added at save time, while old mappings remain
available for future migration.

Cross-runtime callback verification (2026-12-09): the WebAssembly host test runs
all three event exports and checks their persisted writes. A trusted native test
DLL then registered the same callbacks in game; on_load received save_version 3,
on_save wrote `native-save` before a confirmed crystal save, and a fresh process
read 11 bytes with that value on load. No FATAL or Unimplemented appeared
(`c2026/dev-7761.log`, `c2028/dev-7761.log`). The test mod remains local test
data, not a shipped example.
