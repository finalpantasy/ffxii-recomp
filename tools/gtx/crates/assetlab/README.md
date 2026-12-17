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
`mod.ini`, ready for `--mods-dir`. `--edit invert` (textures only) inverts RGB so the change is
visible in game. With `--recomp EXE` it runs `EXE --mods-list` (which exits without starting the
game) and reports whether the recomp resolves the mod. The tool never launches the game.

## Converters

Registered in the adapter (`--game FILE.json`, key `assetlab.converters`); with no adapter only the
builtin texture converter is known.

- `{"ext": ".dds.phyre", "builtin": "phyre-tex"}`: PhyreEngine ARGB8/BC5 textures to PNG and back
  (code copied from `tools/ffxii-dev/src/phyre.rs`; VBF reader from `vbf.rs`).
- External: `{"ext", "name", "to": [argv], "to_ext", "from": [argv]}`. `{in}`, `{out}` and
  `{template}` are replaced; the child gets 120 s, output goes to a log file, and only that child
  is ever killed. `games/ffxii-assetlab.json` wires `tools/phyre-model` (`export` / `import`);
  `games/spira-assetlab.example.json` and `games/gaw-assetlab.example.json` show the shape for
  Spira (glTF/KTX2) and GAW (FF9 workbench), with placeholder commands.

What "identical" means for textures: the builtin path returns the template's bytes when the decoded
pixels match, so it proves decode and PNG I/O are lossless, not that the encoder reproduces the
file. The extra column `mip_chain_regenerates_exactly` is the stronger check (the original mip chain
equals a regeneration from mip 0, ARGB8 only). Models go through the real `import`, so identical
there means the importer rewrote every byte.

## Evidence (2026-12-17, real files of the owner's install, nothing in git)

Runs under `A:/AI/ffxii-win/lab-text/assetlab/`: `run-mixed2` (400 files spread over the whole
archive, 27 types), `run-phyre` (300 textures and models), `run-mixed` (first run, 300 files).

| run | files | identical | differs | unsupported | no converter |
|---|---:|---:|---:|---:|---:|
| run-phyre | 300 | 208 | 1 | 91 | 0 |
| run-mixed2 | 400 | 102 | 1 | 58 | 239 |

- `dds.phyre`: 282 sampled, 191 identical, 91 unsupported (58 DXT5 textures, 33 cubemaps with no
  `PTexture2D` marker). Mip chain regenerates exactly for 103 of 113 ARGB8 files.
- `dae.phyre` (models, phyre-model export then import): 17 of 18 identical. One differs:
  `srb0102.dae.phyre` comes back 21,504 bytes smaller (11,503,078 to 11,481,574, first difference at
  0x4d); a real importer gap to look at.
- 25 other types (txt, ebp, win.sab, mot, dat, efx, ca, ah, vpc, snd, cm, mpk, webm, ...): no
  converter in this tool yet (`ebp`/`txt` text has converters in `ffxii-dev textfmt` and the C++
  `text_formats`, not wired here).
- `replace-test` of one texture: `replace-mods/assetlab-roundtrip` is a valid mod; the recomp's
  `--mods-list` reports `mods: 1, files served: 1, conflicts: 0` (`replace-test.json`). The game
  was not run.
- Tests: `cargo test -p gtx-assetlab`, 10 pass (synthetic texture, glob, diff reasons, builtin and
  external converters incl. failure exit, folder coverage, replace-test).

Build: `CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-gtx-assetlab cargo build --release` in `tools/gtx`.
phyre-model must be built from this tree (an older binary lacks `import`).

## Proposed INDEX.md row

`| gtx assetlab | Round trip game assets (extract, convert to open format, convert back, compare bytes) and show coverage by file type; replace-test writes a test mod. Converters from adapter files (builtin Phyre textures, phyre-model glb, external commands for Spira/GAW). | tools/gtx/crates/assetlab |`
