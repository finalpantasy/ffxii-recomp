# ps-glyphs: how FFXII TZA (PC) picks button glyphs (static, 2026-12-10)

Static RE only, 22 min / 35 calls budget. Exe image base 0x120000, VAs below are image VAs.

## Findings

| # | Finding | VA / evidence | Confidence |
|---|---------|---------------|------------|
| 1 | Glyphs are 2D UI textures looked up by name, not per-platform files. Name table (char* array) at `.data 0x1e0c1xx..0x1e0c290`; `0x1e0c228 -> "buttonicon"` (0x915328), `0x1e0c288 -> "keyboard"` (0x9153d8). Neighbours: icons_c, cursol_4_p, s_font_c, extra_c... | xstr64 | high |
| 2 | `sub_2467a0` loads 5 UI textures through `0x24a4e0(name, 2)` into globals: `0x208eaa8` = buttonicon, `0x208eab8` = keyboard, `0x208ea98/0x208eaa0/0x208ea90` = others (1e0c218/1e0c268/1e0c220). Then builds a 7-slot sprite set `sub_249180(...,7,0xd6,3,1,cb=sub_246a10)` stored in `0x208ea88`. `sub_246a10` binds texture i to the set's offset table `[set+0]`=buttonicon ... `[set+0x10]`=keyboard via `sub_24a1d0`. | dis64 2467a0, 246a10 | high |
| 3 | So there are exactly two glyph sheets: **pad** (`buttonicon`) and **keyboard** (`keyboard`). There is no third Xbox-vs-PS sheet name in the exe: no strings "xbox", "ps4", "dualshock", "glyph", "_xb"(only a stray), "%s_ps". | xstr64 sweeps | high |
| 4 | The textures live in the PS2-style pack `PS2Data\image\FF12\myoshiok\<lang>\PackFiles\texpack_ys.bin` (one per language; exe strings 0xa06598 us, 0xaaac88 in). The VBF name table (header 0xb70a44 bytes) has no file whose name contains xbox/ps4/button/keyboard/steam; the only "ps4" names are map default textures (`shared/map/ff12_ps4_defaulttex*`). | strings on VBF header | high (names) / unknown (pixel content) |
| 5 | Whether the PC `buttonicon` sheet still contains PS shapes (e.g. a second half of the atlas used by the PS4 build) is **not determined** - needs extracting `texpack_ys.bin` from the VBF and viewing the `buttonicon` TM2/DDS. Most likely it holds only Xbox art (PS4 build would ship its own pack with the same name). | - | low |
| 6 | Pad vs keyboard switch variable: **not located** in budget. Candidates checked and rejected: `0x2064ad3` (`sub_229ea0` getter, 27 callers) is a game-mode byte (values 2/4, gates field/menu flow), not input; `0x2ea5379` is the Phyre "XInput/DirectInput device present" flag (set in `sub_797690`, cleared in `sub_799a80` from `sub_7a2140`). | dis64 | medium (rejections) |
| 7 | Device creation: `sub_797690` enumerates devices: if Steam Controller iface (`0x2ea9508`, ISteamController "SteamController005" opened in `sub_1f3ae0+0x1e8`) reports >0 controllers it creates a Steam Controller device (`sub_792b70`, size 0x458, log "Creating new Steam Controller"); otherwise XInput pads (`sub_792cb0`, 0x470, count `0x2ea9500` max 4). The device type is the virtual `[vtbl+8]` returning 2 for pads (`797711 cmp eax,2`). | dis64 797690 | high |

## Can the game switch to PS glyphs by itself?

- **XInput HLE: no.** XINPUT_CAPABILITIES has Type/SubType/Flags only (SwARc `xinput.cpp:189` returns SubType 1 GAMEPAD); no vendor/brand field exists, and the exe has no glyph-set branch keyed on SubType. Reporting a DS4 through XInput cannot change art.
- **Steam Controller stub: no.** The exe binds `SteamController005`, which predates `GetInputTypeForHandle` (added in ISteamController006). The game draws its own `buttonicon` atlas and has no strings/branches for action-origin glyphs, so even a PS4 origin from the stub would not reach the UI.
- Conclusion: there is no built-in PS glyph mode to trigger. Forcing PS glyphs is an **asset swap**, not a flag flip.

## Proposed patch (asset route, no code change)

1. Extract `buttonicon` (and check its layout/UVs) from `ps2data/image/ff12/myoshiok/<lang>/packfiles/texpack_ys.bin` in FFXII_TZA.vbf.
2. Repaint it with PlayStation shapes at identical cell positions (or source the PS4 build's `buttonicon` if it is the same size/format), repack.
3. Load route for the recomp: HLE file-open redirect for `texpack_ys.bin` (or intercept `0x24a4e0` when its name arg == `0x915328` "buttonicon" and return a texture built from a loose DDS). The interception point is `sub_2467a0+0x2d` (`call 0x24a4e0` with rcx=[0x1e0c228]).
4. Optional "glyph set" toggle: patch pointer `0x1e0c228` to a different name string (e.g. a new "buttonicon_ps") once a second texture exists in the pack - that is the exact table entry to flip.

## Live check

- Run with a modded pack/redirect; open the main menu and a tutorial prompt (tuto_win_c) with a pad: confirm PS glyphs drawn; press a keyboard key and confirm the `keyboard` sheet still appears (shows the pad/keyboard switch is untouched).
- To find the pad/keyboard switch variable for later: break on reads of `0x208ea88` set slot 0 vs slot 4 during a prompt draw (draw callers are in 0x242700..0x248000, e.g. `sub_2426f0`, `sub_242a80`, `sub_243030`, `sub_244070`), and diff a byte flag between pad and keyboard input.

## Not done
- Pad/keyboard switch variable (finding 6).
- Pixel content of `buttonicon` (finding 5).
