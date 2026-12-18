# gtx assetlab

Round-trip checker for game assets. For a glob of files from a VBF archive (or a plain folder) it
extracts each file, converts it to an open format, converts it back with the original as template,
and compares bytes. Every file gets one status: `identical`, `differs` (with a reason),
`unsupported` (a converter exists but not for this variant) or `no_converter`. The coverage table
groups by file type (everything after the first dot of the name), so the gaps show.

```
gtx assetlab coverage --vbf FFXII_TZA.vbf --glob '*.{dds,dae}.phyre' --max 300 --game games/ffxii-assetlab.json --out DIR
gtx assetlab replace-test --vbf FFXII_TZA.vbf --path ARCHIVE_PATH --mods-out DIR [--id NAME] [--edit invert] [--recomp EXE [--game-dir DIR]]
```

`--max N` thins the match list evenly (a sample across the sorted names). Output goes to `--out`
(default `A:/AI/ffxii-win/lab-text/assetlab/coverage-<time>`): `report.json` (summary and every
file), `coverage.md`; per-file work folders are kept only for files that did not come back
identical (or with `--keep`). Exit 0 when nothing differs, 1 when something does, 2 for bad usage.
`unsupported` and `no_converter` are gaps, not failures.

`replace-test` writes the converted-back file to `<mods-out>/<id>/files/<archive path>` with a
`mod.ini`, ready for `--mods-dir`. `--edit invert` (2D textures only) inverts RGB so the change is
visible in game. With `--recomp EXE` it runs `EXE --mods-list` (which exits without starting the
game) and reports whether the recomp resolves the mod. The tool never launches the game.

## Converters

Registered in the adapter (`--game FILE.json`, key `assetlab.converters`); with no adapter the
builtins below are used.

| builtin | files | open form |
|---|---|---|
| `phyre-tex` | `.dds.phyre` | PNG for ARGB8, BC5 and DXT5; DDS (DX10, R16G16B16A16_FLOAT) for RGBA16F cube maps |
| `ff12-text` | `.ebp`, `.bin` | JSON: EBP2 script text, st2e tables, word tables, packs such as `battle_pack.bin` |
| `plain-text` | `.txt`, `.json` | UTF-8 text (BOM and UTF-16 byte order kept) |

- `phyre-tex` is copied from `tools/ffxii-dev/src/phyre.rs` (plus DXT5 and `cubemap.rs`), the VBF
  reader from `vbf.rs`, and `textfmt.rs` is a copy of `tools/ffxii-dev/src/textfmt.rs`. Changes to
  the originals must be copied over by hand.
- External: `{"ext", "name", "to": [argv], "to_ext", "from": [argv]}`. `{in}`, `{out}` and
  `{template}` are replaced; the child gets 120 s, output goes to a log file, and only that child
  is ever killed. `games/ffxii-assetlab.json` wires `tools/phyre-model` (`export` / `import`);
  `games/spira-assetlab.example.json` and `games/gaw-assetlab.example.json` show the shape for
  Spira (glTF/KTX2) and GAW (FF9 workbench), with placeholder commands.

What "identical" proves differs by type:

- 2D textures: the builtin returns the template's bytes when the decoded pixels match, so it proves
  decode and PNG I/O are lossless, not that the encoder reproduces the file. The column
  `mip_chain_regenerates_exactly` is the stronger check (ARGB8 only).
- Cube maps: the pixel bytes are copied into the DDS and back. Six faces each with their mip chain
  is also the DDS order (checked on three files: each face's box-filtered mip 0 matches the data
  where mip 1 would be, mean error 0.0001 to 0.012, against 0.08 to 0.42 for a mip-major layout).
- Text: every string is encoded again from the JSON text and the file is rebuilt
  (`strings_decoded_as_text` counts strings that did not need a hex fallback). Data records stay
  hex. A file with no strings is `unsupported`.
- Plain text: a decode and re-encode of the same characters; a weak check by nature.
- Models go through the real `import`, so identical means the importer rewrote every byte.

## Coverage (2026-12-17, real files of the owner's install, nothing in git)

Runs under `A:/AI/ffxii-win/lab-text/assetlab/`. Same sample sizes before (`run-phyre`,
`run-mixed2`) and after (`run-phyre-v2`, `run-mixed2-v2`). "Before" and "after" are identical
counts out of the files sampled.

| run | type | files | before | after | left over |
|---|---|---:|---:|---:|---|
| phyre (300) | `dds.phyre` | 282 | 191 | 282 | |
| phyre (300) | `dae.phyre` | 18 | 17 | 18 | |
| mixed (400) | `dds.phyre` | 151 | 93 | 151 | |
| mixed (400) | `dae.phyre` | 10 | 9 | 10 | |
| mixed (400) | `txt` | 44 | 0 | 44 | |
| mixed (400) | `ebp` | 43 | 0 | 35 | 8 scripts with no text |
| mixed (400) | `json` | 4 | 0 | 4 | |
| mixed (400) | `bin` | 4 | 0 | 2 | 2 hold no strings |
| mixed (400) | 22 other types | 144 | 0 | 0 | no converter |

Totals: phyre 208 to 300 of 300; mixed 102 to 246 of 400; no `differs` in either.

Text only:

- `run-text-v2` (`*.{ebp,bin}`, 600 files): 404 identical, 0 differs, 13,316 of 13,316 strings
  readable. Unsupported: 135 EBP2 scripts whose text slot is 0, 61 `bin` files without strings
  (other binary formats, and data or empty st2e tables).
- `run-tables-v2`: US `battle_pack.bin`, `word.bin`, `menu_command.bin`, `help_menu.bin` and
  `battle_message.bin` are all identical (8,832 of 8,832 strings).

### `srb0102.dae.phyre` (was 21,504 bytes short): fixed in `tools/phyre-model`

16 of its segments have four UV blocks with 63 entries for 21 vertices (three streams each). The
importer wrote one entry per vertex, cutting 64 blocks by 42 entries of 8 bytes (21,504). Such
blocks now keep their bytes and count, and a vertex-count change on a segment that has one is
refused. The exporter also let those blocks replace the segment's real UV block, so these 16
segments had no `TEXCOORD_0` in the glb (617 of 633 primitives, now 633). What the 63-entry blocks
mean is not known; they are not exposed for editing.

## Not converted yet

Whole-archive file counts (89,414 files), largest first:

`win.sab` 4,477, `mot` 4,392, `efx` 3,288, `ca` 3,164, `dat` 2,948, `ah` 2,564, `snd` 2,304,
`vpc` 1,809, `vpcjp` 1,809, `cm` 1,066, `mpk` 550, `tm2` 447, `efb` 410, `ard` 332, `nmb` 332,
`seb` 248, `orb.sab` 132, `mrp` 116, `win.mab` 116, `ta` 45, `mh` 43, `webm` 40, `adm` 39,
`ker` 34, `cl2` 20, `as7` 18, `csv` 17, `sav` 16, then 9 types with 14 or fewer.

`webm` is already an open format, and `csv`, `lst`, `h` are probably plain text (not checked).
The audio banks (`win.sab`, `win.mab`, `orb.sab`) and `mot` are the largest groups to study next;
the tool has no layout for any of them.

## Build and test

In `tools/gtx`: `CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-gtx-assetconv cargo build --release`,
and `cargo test --release -p gtx-assetlab` (16 tests, synthetic data only). Build `phyre-model`
from this tree into the same target directory, which is where the adapter looks.

`replace-test` of one texture (first run) wrote a valid mod: the recomp's `--mods-list` reported
`mods: 1, files served: 1, conflicts: 0`. The game was not run.

## Proposed INDEX.md row

`| gtx assetlab | Round trip game assets (extract, convert to open format, convert back, compare bytes) and show coverage by file type; replace-test writes a test mod. Builtins for Phyre textures and FFXII text; external converters (phyre-model glb, Spira/GAW) from adapter files. | tools/gtx/crates/assetlab |`
