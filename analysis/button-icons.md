# Button icons: Xbox, PlayStation, Nintendo (2026-12-17)

Config > Button Icons (main page, id 0x2E), ini `ButtonIcons = xbox|playstation|nintendo`,
`--button-icons SET` (`FFXII_BUTTON_ICONS`). Code: `src/button_icons.cpp`.

## The sheet
- Texture 0 of `ps2data/image/ff12/myoshiok/<lang>/packfiles/texpack_ys.bin`: TIM2 at file 0x40,
  eXt sprite table from 0xC0 (8 bytes per sprite: u16 x, u16 y, u8 w, u16 h << 4, u8 byte 7),
  512x256 8-bit indices at 0x200, 16 palettes of 256 colors at 0x20200 (CSM1 order).
- The game uploads the indices as an R8 texture with a UAV binding (bind 0x88), which is why the
  hash-keyed texture override (SwARc 0063) never saw it.
- It keeps the file in memory (`[0x208F598]` = file + 0x40) and reads the sprite table each time it
  draws a prompt: rewriting entries changes the picture at once. Pixel edits after the upload do not.
- A sprite is squeezed into the fixed box of the picture it replaces, so replacements keep about
  the Xbox picture's shape.
- Byte 7 of an entry does nothing visible (a sweep of 0-15 on the triangle changed nothing).
- The PC game draws with palette 15 (made for the Xbox pictures). The PS4 pictures in the same sheet
  were made for palette 0 and come out in the wrong colors on PC (red triangle, green cross), so the
  code moves every PS4 piece to the palette-15 index of the nearest color.

## Sprites
| Ids | Pictures |
|---|---|
| 0-3 | PS square, circle, cross, triangle |
| 4, 20, 21, 22, 23 | "+", digits 1 and 2, small L and R |
| 10-13 | Xbox A, B, X, Y |
| 14-17 | LB, RB, LT, RT |
| 18, 19 | BACK, START |
| 24, 25 | LS, RS |
| 28, 29 | OPTIONS, TOUCH PAD |
| 31, 32 | L3, R3 |
| 33, 34 | PS L and R boxes (room on the right for a digit) |

## Built pictures
Built at file read (hook 0x215110) into sheet space no sprite uses (x 304-511 y 130-255,
x 362-511 y 90-127, x 416-511 y 0-39; checked to be zero first): L1/R1 (box + "1"), L2/R2 and the
Switch ZL/ZR (a box in the LT shape, letters stacked), Switch L/R, "-", and TOUCH PAD, OPTIONS,
L3, R3 padded to the Xbox shapes. Boxes are nine-sliced from the PS4 L box; "Z" and "-" are drawn
in the sheet's glyph style.

## Sets
- PlayStation: A B X Y -> cross circle square triangle; LB RB LT RT -> L1 R1 L2 R2;
  BACK START -> TOUCH PAD OPTIONS; LS RS -> L3 R3.
- Nintendo (labels printed in the same places): B A Y X, L R ZL ZR, "-" "+", LS RS.

Test screen: main menu > Licenses > a board ("Toggle Board" and "Toggle Zoom" prompts).
Not done: higher-resolution button art (needs a larger texture through the D3D create path).

## Safety (2026-12-17)

- Switching writes only to the sheet buffer the read hook checked (`g_sheet`); a pointer left after the game frees the file is not written through.
- When the built pictures could not be placed (another mod filled their space), every set shows the Xbox pictures, because the PlayStation pieces were never moved to palette 15.
