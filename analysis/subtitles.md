# Story-scene subtitles

Three main Config page rows make story-scene subtitles easier to read. All default to the original look, apply at once, are saved in `<exe dir>/ffxii_recomp.ini` and have a CLI flag that overrides the menu:

| Row | Choices | ini key | Flag |
| --- | --- | --- | --- |
| Subtitle Size | Original, Large (130%), Larger (150%) | `SubtitleSize` | `--subtitle-size 0\|1\|2` |
| Subtitle Background | Off, On (translucent dark box) | `SubtitleBackground` | `--subtitle-bg 0\|1` |
| Subtitle Outline | Original, Strong | `SubtitleOutline` | `--subtitle-outline 0\|1` |

The env switches `FFXII_SUBTITLE_SIZE`, `FFXII_SUBTITLE_BG` and `FFXII_SUBTITLE_OUTLINE` take the same values.

## What draws them

The game renders each subtitle line into a wide strip texture (960x60 at 1024x576) and composites it with one quad: pixel shader `4C43BCEB6B5D5EE2`, `DrawIndexed` 6, 48-byte vertices (clip xyzw, rgba, uv), low on screen (top edge below clip y -0.4). It sets a scissor rect equal to the original line block. `subtitles::Draw` in SwARc `platforms/win32/src/win32/d3d11.cpp` (patch 0084) changes only that draw, so field dialog boxes, menus and the HUD keep their own shaders and are untouched:

1. **Size.** The viewport is scaled about an anchor: the line center horizontally and the previous frame's lowest subtitle bottom vertically, so multi-line blocks grow upward. Width is clamped to 1.9 clip units.
2. **Box.** Once per frame, before the first line, a black quad at alpha 0.55 covers the previous frame's padded union of line rects.
3. **Outline.** An extra draw before the line samples the strip texture on a 16-tap ring (3 and 5 texels) plus a drop shadow, and writes a dark halo under the original text.
4. **Scissor.** The last scissor rects sent per context are recorded; the extra draws and the scaled line run with the scissor opened, then the game's rects are restored. Without this the scaled text was clipped.

The outline and box shaders are compiled at run time (ps_5_0) per device.

## Menu rows

The rows borrow main-page ids 0x18, 0x19 and 0x1A (`src/config_rows.cpp`). Retail has them only in list 1 and has no get/set cases for them. An entry hook on 0x2405B0 returns 0 for these ids when called from the confirm path (return address 0x240055), so confirming does nothing extra. If list 1 is ever shown, it will list both the retail entries and these rows. Help text uses indexes 3301, 3302 and 3307, assumed empty in retail.

## Test

`lanes/coverage-run/sub.sh` with `SECS=100 SHOTS=6 PRE=40 GAP=5` and save 000 plays a story scene with subtitles. `subD` (defaults) and `subF` (`FFXII_SUBTITLE_SIZE=2 FFXII_SUBTITLE_BG=1 FFXII_SUBTITLE_OUTLINE=1`) show the same line in `subD/s3.crop.png` and `subF/s4.crop.png`: larger, outlined text over a dark box, not clipped, no FATAL. Not yet checked in game: the Config rows themselves (display, live toggle, ini save) and a field dialog box with the options on. One run with the old build loaded no map through quick start (all frames black); later runs with the same settings loaded normally.
