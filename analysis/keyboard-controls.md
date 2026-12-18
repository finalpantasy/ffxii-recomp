# Keyboard controls (2026-12-16)

## Key codes in keymap.ini

`keymap.ini` (next to the saves) has three sets, `[Keyboard1]`..`[Keyboard3]`, each mapping pad names (Circle, Cross, LX_P, Speed1, WalkMode ...) to a key code, 0 for none. The codes were decoded from the retail defaults, which only make sense one way (WASD move, arrows camera, numpad 8/4/6/2 as a second D-pad):

| Codes | Keys |
|---|---|
| 1, 2, 3 | mouse left, middle, right (set 3: Circle = 1, Cross = 3) |
| 28-53 | A-Z |
| 54-63 | 1-9, 0 |
| 64 | Esc |
| 65-76 | F1-F12 |
| 77-87 | Enter, Backspace, Tab, Space, - = [ ] \ ; ' |
| 88-90 | , . / |
| 91-94 | Left, Right, Up, Down |
| 95-100 | Home, End, Page Up, Page Down, Insert, Delete |
| 101-110 | Numpad 1-9, 0 |
| 111-116 | Numpad / * - + Enter . |
| 117-123 | Left Ctrl, Left Shift, Left Alt, Right Ctrl, Right Shift, Right Alt, ` |

124-129 are Caps Lock, Left Win, Num Lock, Scroll Lock, Pause and Print Screen. All of these are confirmed by the game's code-to-DirectInput-scan-code table at VA 0x1F3D0B0 (file offset 0x1E1C0B0, one byte per code: 28 -> 0x1E DIK_A, 91 -> 0xCB DIK_LEFT, 121 -> 0x36 DIK_RSHIFT ...).

## Validation

After reading `keymap.ini` (reader 0x198000 into the live table 0x1F80F90, 3 sets x 28 dwords, called from 0x1950BA), 0x196550 rejects the whole keymap when a nonzero code appears twice or a code is on the refused list at 0x1DF13E0: 2 (middle click), 81 -, 82 =, 84 ], 85 \, 88-90 , . /, 119 Left Alt, 122 Right Alt, 123 `, 125 Left Win, 130-152. 0x1965E0 then needs one fully bound set. A rejected keymap silently falls back to the retail defaults; a first layout with `\` as the main-menu key was dropped that way. 0x1965E0 only checks [Keyboard1] (three times). Since 2026-12-17 `KeymapProblem` applies the same rules on the host: a refused file is logged and the controls card opens with the reason and the keys the game actually uses.

## Recomp layout

`WriteDefaultKeymap` (`src/config_rows.cpp`, from `config_rows::Install` before the entry point) writes the recomp layout when `keymap.ini` is missing or still exactly the retail defaults; a changed keymap stays. Left hand: WASD move, Left Shift walk, Q/E camera turn, R/F tilt, Space confirm, C cancel, Tab main menu, G Square, 1/2 L1/R1, 3/4 L2/R2, Z/X L3/R3, M map, Esc pause, F1-F3 speed. Right hand: arrows D-pad, Enter confirm, Backspace cancel, Right Ctrl main menu, Right Shift Square, Page Up/Down L1/R1, Home/End L2/R2, numpad 8 4 6 2 D-pad. Mouse: left click confirm, right click cancel. Checked in game (`lanes/coverage-run/kk6`): the live table holds the new codes, Tab opened the main menu, Down moved its cursor, Backspace closed it. `FFXII_RETAIL_KEYS=1` keeps the retail keymap.

Retail defaults: move WASD, walk Left Shift, camera arrows, Circle Space/Enter/left click, Cross C/Backspace/right click, Triangle R, Square F, Select M/Numpad +/Z, Start Esc, D-pad IJKL/numpad 8 4 6 2/Q E (left and right), L1 1, L2 2, R1 3, R2 Left Ctrl, L3 Tab, R3 H/Numpad 0/X, Speed1-3 F1-F3.

## Controls card

F4 in the field shows or hides a card listing the bindings from `keymap.ini` (retail defaults when the file is missing); which of Circle and Cross confirms follows `DecideButton`. It opens by itself for 30 s the first time the field appears and then writes `ControlsCard = 0` to `ffxii_recomp.ini`. Code: `CardKeys`/`ControlsText` in `src/config_rows.cpp` (polled from the field camera hook 0x259820, like the F9/F10 field-of-view keys); SwARc patch 0074 draws it (`g_text_panel`: GDI text without antialiasing, each row's lit runs drawn as ClearView rectangles, centered). Checked at 1024x768: the card opens on the first field frame, F4 hides it and F4 shows it again (`lanes/coverage-run/kc2`).

## First-run display

With no `GameSetting.ini` the game writes one at boot from its own defaults (1280x720 window, FrameLimit 30) without calling the settings load 0x1DF350. `settings::Install` now writes a partial file first (`Resolution` and `WindowSize` at the primary display's current mode, `ScreenMode=SM_BORDERLESS`, `FrameLimit=60`); the game reads it, fills every missing key with its defaults and rewrites the whole file. Checked: a fresh data folder came up borderless at 3840x2160 and the rewritten file kept those values (`lanes/coverage-run/gs5`). `FFXII_NO_FIRST_RUN_DISPLAY=1` turns it off. `--borderless`, `--fullscreen`, `--windowed` and `--resolution WxH` are shorthands for `--set ScreenMode=...` and `--set Resolution=...`.
