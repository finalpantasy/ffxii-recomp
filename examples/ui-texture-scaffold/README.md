# Replacing UI textures (icons, map borders, window frames)

No game art ships here. You make the replacements from your own copy.

1. Run the game once with `FFXII_TEX_DUMP=<empty folder>` and open the menus and the map you want to change.
2. The folder gets one `<hash>.dds` per texture uploaded, plus `index.tsv` with sizes and formats.
   UI sheets are the flat, uncompressed or BC7 ones; open them in an image editor to find yours.
3. Redraw or upscale the sheet. Any size works; keep the same layout, since the game keeps its texture coordinates.
4. Save it as `textures/<hash>.dds` (or `<hash>_note.dds`) in a copy of this folder under `mods/`.
5. Start the game. `FFXII_TEX_LOG=1` logs each replacement; the Mods menu (F5) turns the mod on and off.

Dumped textures are game data: keep them on your machine and publish only art you drew.
