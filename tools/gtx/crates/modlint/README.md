# gtx modlint

Static checks on one mod folder or a whole mods root. JSON on stdout, exit 0 pass, 1 errors found, 2 bad usage or nothing to check.

```
gtx modlint PATH [--game games/ffxii.json] [--ruleset ffxii|spira|gaw] [--archive-list FILE] [--strict]
```

Errors are findings (exit 1). Warnings are listed in `summary.warnings` and fail only with `--strict`. A single mod folder skips cross-mod checks (`summary.info.cross_mod_checked` says which).

## Rule sets

| Set | Manifest | Source of the rules |
|---|---|---|
| `ffxii` | `mod.ini`, `files/`, `patch/` | Ported from `src/mod_index.cpp` (`ParseModIni`, `ParseSetting`, `CompareVersions`, order edges) and `src/text_merge.cpp` (`ParsePatch`, field, add, remove and section line grammar) |
| `spira` | `plugin.json` | Read off the four plugins in `spira/core/data/editor/plugins` (capabilities, settings, prefabs, action ops) |
| `gaw` | `mod.json` | Provisional: no real GAW mod folder exists to read, so only id/name/version, declared `files`, self-references |

With no `--ruleset`, the manifest found picks the set; the adapter file can pin one with `modlint.ruleset`.

### ffxii checks

- mod.ini: the engine's own errors (bad priority, enabled, requires, save, kind, setting, unknown key, paths that leave the folder); warnings for repeated scalar keys, no id/name/version, odd id characters.
- Declared `scripts`, `wasm`, `native` files missing (error) or with the wrong extension (warn).
- Settings: duplicate keys, choice/slider/toggle default outside its own range, `settings.ini` keys that are not declared.
- Relations (whole root only): duplicate ids, `requires` naming a missing mod or a version above the installed one, requires+conflicts on the same id, `load_after`/`load_before`/`patches`/`conflicts` naming unknown ids (warn; the engine ignores them), self references, requires cycles (warn), order cycles (error; the engine drops those lines).
- Patch files: every line parsed with the engine's grammar; unknown record names (not added by any mod's `add`), section numbers above 27, `e N file X` where X is missing, `.txt`-less files nothing refers to.
- Cross-mod: `add s N` index collisions, same record added twice, same string or `=` field set to different values (warn, needs a patch mod), same replacement file at equal priority (warn).
- Optional facts from the adapter (`modlint.tables`, `modlint.strings`, `--archive-list`): record numbers past the table, field offsets past the record, string numbers past the file, patches aimed at paths not in the archive. `games/ffxii.json` carries the battle_pack section 13 table (557 records of 52 bytes).

Adding a game: write an adapter file with `modlint.ruleset` and optional tables; new rule sets are a function in `src/other.rs`.

## Evidence

Real runs on 2026-12-17 (outputs in `A:/AI/ffxii-win/lanes/gtx-modlint/`, not committed), all with `--game games/ffxii.json`:

| Folder | Result |
|---|---|
| `A:/AI/ffxii-win/lanes/hookmods` | 1 mod, 0 findings (`hookmods.json`) |
| `A:/AI/ffxii-win/lanes/scenarios/nexus-mods` | 106 patch files, 0 errors, 0 warnings (`nexus-mods.json`) |
| `A:/AI/ffxii-win/lanes/modplat-run/mods-two` | 3 patch files, 0 errors (`mods-two.json`) |
| repo `examples/` | 1 error: `wasmsample` declares `count.wasm`, which `build.sh` produces and is not committed |
| Spira editor plugins | 4 plugins, 0 findings (`--ruleset spira`) |

The first runs found two false positives that were fixed before these results: a patch record added by another mod (`alpha` adds `alphasword`, `beta` edits it) and `.bin` section files named by an `e N file` line.

`cargo test -p gtx-modlint`: 19 tests on synthetic mods (ini rules, cycles, relations, settings, patch grammar, missing records and sections, `add s` collisions, archive list, Spira, GAW, exit codes).

## Proposed INDEX.md row

| modlint | `gtx modlint PATH [--game FILE] [--ruleset ffxii\|spira\|gaw] [--strict]` | Static lint of a mod folder or mods root: mod.ini fields, requires/conflicts/order cycles and missing ids, patch lines aimed at missing records, `add s` collisions, missing declared files, setting declarations; rule sets per game adapter | `tools/gtx/crates/modlint` |
