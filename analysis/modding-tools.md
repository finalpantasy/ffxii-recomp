# Modding tools (ffxii-mod)

Each tool is a set of ops in `tools/ffxii-mod/src/tools/<name>.rs`. All output is a normal mod folder. None of this was run in game. Tests use fixture mod folders in a temp dir; tests that need the game archive skip without it.

## Board tools (boardx.rs)
Ops: `board_fill`, `board_mirror`, `board_shift`, `board_validate`, `board_export`, `board_import`. They edit a mod's license-board data as patch lines, snapshot first and read back after writing. Verified: 5 unit tests (fill rect and path, mirror twice restores, shift refuses edges, validate, export/import). Not verified: any effect in game; the board layout assumptions come from the archive format notes only.

## Conflicts (conflicts.rs)
Ops: `mods_conflicts`, `mods_patch_new`. Shows which mods are on and why not (requires cascade, declared conflicts, patch mods whose targets are off), who wins each file, and each overlap per mod pair (identical, priority, operation, needs-patch) with a suggested fix. `mods_patch_new` creates a compatibility patch mod skeleton. Mirrors `src/mod_index.cpp` rules. Verified: 3 unit tests. Not verified: agreement with the C++ index on every edge case (no side-by-side run).

## Package (package.rs)
Ops: `mod_package`, `mod_package_check`. Zips a mod for sharing with its own zip writer, writes a readme, leaves out local `settings.ini`, and refuses mods holding whole game files (`files/`) unless `allow_files` and `acknowledge` are given. Verified: unit tests including zip read-back and the refusal. Not verified: opening the zip in third-party tools, Nexus acceptance.

## Translate (translate.rs)
Ops: `tr_export`, `tr_import`, `tr_status`. Exports strings as TSV (file, key, source, translation) from a mod's patch lines or from the archive, imports translations as patch lines for a language after checking each string encodes, and reports coverage. Verified: 3 unit tests plus an archive round trip that skips without the archive. Not verified: in-game display of imported text.

## Helper (helper.rs)
Op: `help`. Rule-based and offline: turns a goal into an ordered list of op calls using only ops in the catalog. Verified: 3 unit tests (recipe order, word fallback, every named op exists). Not verified: the MCP prompt/resource side in `faces.rs`, which was not touched; it would need a prompt handler that calls `help`.

## Rebase (rebase.rs)
Ops: `mod_rebase`, `mod_base_record`. `mod_base_record` writes `<mod>/base.txt` with the archive hash and the original text of each string and field the mod changes. `mod_rebase` compares that record with the current archive and sorts each patch line into kept, rebased or needs-attention (commented in the patch), writes a new version folder (or in place with a backup under `_backups`), and verifies by read-back. Has its own SHA-256 (checked against known vectors). Verified: 6 unit tests with a fake archive. Not verified: against two real game versions.
