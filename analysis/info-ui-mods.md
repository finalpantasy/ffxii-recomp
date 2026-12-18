# Information and UI mods

Hidden, muted runs of 2026-12-18 (800x600, Steam save 029 warped to Giza, map 0x0FD). Screenshots stay local.

## Mods

| Folder under `examples/` | Checked in game | Not checked, or missing |
|---|---|---|
| `luau-enemy-hint` | "Attack" and "Lunge" over the foe | A foe at the screen edge can put its label off the picture |
| `luau-damage-numbers` | numbers on hits (white) | CRIT, WEAK, heals and NO DAMAGE not seen. WEAK reads ctx+0x20 bit 4, a hypothesis. Resist, absorb and element immunity are not found |
| `luau-bestiary` | Libra filled level and HP; two defeats counted; F6 panel | Persistence over save and load; page turning |
| `luau-steal-odds` | item names and 48/10/3% over a foe; F12 reaches the script | "taken" marks; Thief's Cuffs odds; Poach (see below); odds are drawn over foes, not inside the battle menu |
| `luau-autosave-backups` | a dated copy of the loaded slot appeared | A copy after a game autosave |
| `luau-photo-mode` | F11 in and out, free camera, HUD and labels hidden, Warm and Dusk filters | Pad controls; other filters |
| `ui-texture-scaffold` | tinted copies of dumped single-mip sheets showed (minimap border) | Which hash is which icon sheet is not catalogued |

Retranslation: `ffxii-dev textpack init|check`. `init` wrote 4,067 strings for `battle_pack.bin`; a unit test covers `check`. A translated pack was not run in game.

## Poach

The loot table at `[actor+0xE60]` has two more pairs at +0x44/+0x46 that look like Poach items, but a kill with all licenses awarded nothing through `ctx+0x38`. The Poach award path is not known, so no Poach odds are shown.

## Game facts found

- `actor+0x714` (u16): the foe's queued or current action, a word sub-table 0 index. 0xFFFF is none; 0x4000 and up are idle and movement states.
- `actor+0xE0` (3 floats): the live position, for party and foes. `+0xF0` and, for party members, `+0x100` can lag. Actor 0 is not always the leader. `ffxii-dev`'s `foelist` still uses `+0xF0`.
- The OR of the u32 words 0x215F1C0-0x215F200: 0 in the field, 0x100203 in the main menu, 0x41 in the battle menu, bit 0x10000 in events.
- The game uses F1-F3 for speed, so these mods use F6 (bestiary), F11 (photo) and F12 (steal odds).

## New runtime API

`src/hud.cpp` holds what scripts draw; `src/mods_menu.cpp` draws it after present. `ffxii.hud`, `ffxii.input`, `ffxii.camera` and `ffxii.backups` are in `analysis/formats/modding-quickstart.md`. World labels hide in photo mode, the main menu and events.
