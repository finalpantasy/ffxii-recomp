# Modding data tools (ffxii-mod)

Six tools in `tools/ffxii-mod/src/tools/`. Each plugs into the tool registry (`catalog()` and `call()`). All tests are host-side. Tests that need the game archive skip when it is missing. No game run was done for any of them.

## mapview (`map_view`)
- Without `map`: lists maps. With `map`: everything placed on that map that we can read, which today is the treasure chests. The result has `found` (kinds read) and `not_found` (NPCs, enemies, spawn points and pickups, whose placement data is not decoded).
- `png: true` writes a top-down PNG with numbered chest markers (`size` sets the side length).
- Verified: a synthetic render and PNG write test; a real-map test when the archive exists.
- Not verified: marker positions against the in-game map.

## gambit_build (`gambit_conditions`, `gambit_build`)
- `gambit_conditions`: every condition grouped Foe, Ally, Self, with a plain description decoded from the condition id. With a save and character, each one is marked unlocked or not.
- `gambit_build`: takes up to 12 rules, as `"Ally: HP < 50% -> Cure"` or `{condition, action, on}`. Names match without regard to case and spacing. A number that does not exist falls back to the closest one, with a warning. It checks each pair, warns about conditions and actions the character has not unlocked (`strict` makes that an error), snapshots the save, writes through the same calls as `gambit_set`, then reads the set back. `dry_run` shows the result without writing.
- Verified: name matching, description decoding, dispatch, a real-data listing (archive needed).
- Not verified: a full write on a real save; unlock warnings for items.

## formulas (`formula_stages`, `formula_set`)
- Stages with a real hook: `exp` (0x2F8BB0) and `lp` (0x2F90C0), the same hooks the Balancer uses. `damage` (0x390F20, result at 0x2AEE014) comes from static analysis only (`analysis/re-2026-12-10/damage-formula.md`) and is marked so. Steal rate, poach, gil and item drops, hit chance and MP cost are listed as unknown and refused.
- `formula_set` validates the expression (only `base`, `min max floor ceil abs`, numbers and arithmetic), snapshots the mod, writes `formulas.json` and `formulas.luau`, adds the script to `mod.ini` without removing other scripts, and reads it back. An empty expression removes the stage. Results are rounded and clamped; a failing expression leaves the original value.
- Verified: expression validation, script text, set/remove round trip on a temp mod.
- Not verified: the generated Luau running in game, and the damage stage in game.

## saveedit (`save_get`, `save_set`, `save_undo`, `save_history`)
- Reads and edits gil, steps, play time, per-character level, HP, MP, EXP, LP, license ownership and item counts. Every set snapshots the save first, writes, re-opens and checks. Undo restores a snapshot. Out-of-range values and unconfirmed edits are refused.
- Verified: tests on a synthetic encoded save (`get_set_undo_history`, `refuses_unconfirmed_and_out_of_range`).
- Not verified: loading an edited real save in the game.

## drops (`drop_sim`)
- Simulates chest contents with the real odds for a map or chest (`attempts`, `seed`, `armlet`, `assume_spawned`) and compares measured rates with the exact odds. Enemy drops are refused because they are not decoded.
- Verified: odds add up, seeded repeatability, refusal of `enemy`; a real-map test when the archive exists.
- Not verified: against in-game chest results.

## sheets (`sheet_export`, `sheet_import`)
- Exports game data tables to CSV sheets and imports edited sheets back as mod patches (default mod `sheets`, `dry_run` available).
- Verified: export then import round trip (archive needed, skipped otherwise).
- Not verified: the imported patches in game.
