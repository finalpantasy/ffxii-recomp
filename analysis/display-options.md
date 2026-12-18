# Display and presentation options

## Ultrawide (21:9, 32:9)

Already handled by `src/overrides.cpp` (hooks 0x1DD120 display aspect and 0x1D8B20 fade quad;
`FFXII_ASPECT=retail` turns both off). History: `open-issues.md`, "Ultrawide".

Checked 2026-12-17 in hidden windows from save 029:

| Window | Screen | Result |
|---|---|---|
| 2560x1080 | field | wider view (Hor+), nothing stretched, minimap and party list in the centred 16:9 column |
| 2560x1080 | party menu, world map | centred 16:9 with black side bars, not stretched |
| 3840x1080 | field | same as 21:9, correct proportions |

Movies are pillarboxed at 16:9 (checked 2026-12-15, `open-issues.md`).

Left as is, on purpose: HUD and menus stay in the 16:9 column. They are authored for 16:9.

Not verified: a real 21:9 or 32:9 monitor (this PC has a 16:9 one). The game's fullscreen
mode list keeps only 59/60 Hz modes (0x1DD420), so a mode listed only at a higher refresh rate
is not offered in fullscreen; borderless and windowed are not affected.
