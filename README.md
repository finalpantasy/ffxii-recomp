<p align="center">
  <img src="docs/assets/banner.png" alt="FFXII Recomp: The Zodiac Age, statically recompiled to native code" width="100%">
</p>

<p align="center">
  <a href="https://github.com/finalpantasy/ffxii-recomp/actions/workflows/release-audit.yml"><img alt="release-audit" src="https://github.com/finalpantasy/ffxii-recomp/actions/workflows/release-audit.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-c99a45"></a>
  <img alt="Status: developer preview" src="https://img.shields.io/badge/status-developer%20preview-2e86d4">
  <img alt="Platform: Windows x64" src="https://img.shields.io/badge/platform-Windows%20x64-0b2257">
  <img alt="C++20" src="https://img.shields.io/badge/C%2B%2B-20-1b4fa3">
  <img alt="Mods: Luau, WASM, C ABI" src="https://img.shields.io/badge/mods-Luau%20%C2%B7%20WASM%20%C2%B7%20C%20ABI-5fd4ff">
</p>

<p align="center">
  <a href="https://github.com/finalpantasy/ffxii-recomp/releases/latest"><strong>Download developer preview</strong></a> ·
  <a href="#status">Status</a> ·
  <a href="#modding">Modding</a> ·
  <a href="#command-line-flags">Flags</a> ·
  <a href="#building">Building</a> ·
  <a href="https://finalpantasy.github.io/ffxii-recomp/">Website</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

# FFXII Recomp: native PC port of Final Fantasy XII: The Zodiac Age

A static recompilation of **Final Fantasy XII: The Zodiac Age** (Steam, Windows, version 1.0.4.0) into native C++, with an open modding platform built into the runtime. The game's x86-64 code is translated ahead of time by the [SwARc](https://github.com/JTM-rootstorm/SwARc) lifter. It is not an emulator and has no CPU JIT.

| | |
|---|---|
| **Native code** | Every function in the retail executable is lifted to C++ and compiled with clang. Each integer and SSE instruction form is checked against the real CPU. |
| **High frame rates** | 120, 144, 165, 240 fps or any rate from 60 up. The game updates every displayed frame at normal speed, with no interpolation. |
| **Open modding** | File overrides, text and data merging between mods, Luau scripts, WebAssembly modules and native DLLs, all with hooks on any game function. |
| **Self-contained** | One executable that links its runtime statically and imports only Windows system DLLs. |

![The recompiled game in the field: the party at a save crystal on a cliff](https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/ffxii-recomp-field.png)

![Four more areas loaded from Steam saves: desert, a temple, rain on the plains, and a sewer](https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/ffxii-recomp-areas.png)

*Captured from the recompiled Windows build at 800x600 test settings, loading the owner's Steam saves.*

You need your own copy of the game. This repository contains no game executable, assets, keys or generated game code.

## Status

Developer preview for Windows x64. Use the portable executable from [Releases](https://github.com/finalpantasy/ffxii-recomp/releases/latest), or build from source below. You must supply your own Steam installation; the download contains no game content.

What has been exercised on the owner's Steam copy:

- New Game, Steam-save loading, manual saves and autosaves; field play, dialogue, cutscenes and menus.
- Combat across every named battle action, including magicks, technicks, items, Quickenings, Espers and all weapon categories.
- Equipment, both Zodiac job boards, licenses, gambits, party management, shops, bazaar unlocks, hunts and Trial Mode.
- Save-crystal and gate-crystal travel, airship routes, chocobo rental, treasure and foe loot.
- **60 fps** through heavy multi-enemy fights, with native **120/144/165/240 fps** support at unchanged game speed. The game updates every displayed frame while retaining 60 simulation ticks per second; this is not frame interpolation. Use `--fps N` or Config > Graphics Settings > Frame Rate Limit.
- Audio, keyboard, mouse and XInput controls. Windows uses the system D3D11 driver; the Linux/WSL development path runs headless through DXVK.

The [coverage audit](analysis/coverage-audit.md) records the scenarios and evidence. This is not yet a claim of full-playthrough completeness: some maps and story scenes remain under triage. Vulkan and the first-run in-game builder are still future work.

## Performance work

Most of the CPU time saved so far came from these lifter and runtime changes:

- SSE math runs as host instructions instead of a soft-float emulator. Exact MXCSR behavior is kept wherever the game can observe it (`--exact-sse-flags` restores full sticky-flag tracking).
- XMM registers live in function locals instead of a context struct.
- `memcpy`, `memset`, `sqrtf` and other CRT calls are inlined at the call site.
- A per-thread cache for COM interface lookups, and a size-class guest heap.

Each step is checked against an instruction-level oracle: every integer and SSE instruction form in the game executable (35,949 and 6,589 forms) runs natively and lifted, and the results must match. The measurements and their logs are in `analysis/`.

## Modding

Mods live in `mods/` beside the executable, one folder per mod with a `mod.ini`. Start with [analysis/formats/modding-quickstart.md](analysis/formats/modding-quickstart.md).

- **File replacement:** loose files override entries in the game's VBF archive, with priorities, `requires`, `conflicts` and hot reload (`--mods-watch`).
- **Text and data merging:** patch single strings or single record fields (`=`, `+=`, `*=`, set-if-original). Several mods that change the same file are merged field by field instead of one winning. `--mods-list` prints every overlap and how it was resolved.
- **Luau scripts** (native code generation) and **WebAssembly modules** (Wasmtime) can hook, wrap or replace any lifted function, read and write game memory, and call game functions. The sandbox blocks access to the host (files outside the mod, the network, processes), never to the game.
- **Persistent mod state:** `ffxii.save.get(key)` and `ffxii.save.set(key, value)` store typed, namespaced values in a sidecar bound to the vanilla save by SHA-256. The original save remains retail-compatible; stale sidecars are quarantined, previous versions are backed up, and absent mods' data is preserved. This has passed an in-game save/process-restart/load round trip. See [per-mod save namespaces](analysis/formats/mod-save-namespaces.md).
- **Native modules:** trusted DLLs through a versioned C ABI ([include/ffxii_mod.h](include/ffxii_mod.h)) with C++ helpers ([include/ffxii_mod.hpp](include/ffxii_mod.hpp)).
- Examples are in [examples/](examples/): stat recomputation, gambit changes, and C, C++, Luau and WASM samples. `--mod-lab` opens a local page that times the same hook in each language.

Format notes: [VBF archive](analysis/formats/vbf.md), [game text](analysis/formats/text.md), [saves](analysis/formats/save.md), [gambits](analysis/formats/gambits.md), [hook points](analysis/hook-points.md), [frame timing](analysis/frame-timing.md).

## Command-line flags

| Flag | Effect |
|---|---|
| `--game-dir PATH`, `--exe PATH` | Game installation and executable |
| `--fps N` | Frame rate, 60 or higher (needs `FrameLimit=60` in the game settings) |
| `--set Name=Value` | Override a game setting; repeatable, last wins. Enum labels or zero-based indices, `Resolution=WIDTHxHEIGHT`, and signed integers are supported |
| `--settings-list` | Print all setting names and accepted values, then exit without launching the game |
| `--fps-overlay` | Show presented fps and the slowest frame |
| `--interp`, `--interp-no-pace`, `--interp-t T` | Interpolated in-between frames (experimental) |
| `--mods-dir PATH`, `--mods-disable a,b`, `--mods-log`, `--mods-watch` | Mod folder, disabled mods, file-open log, hot reload |
| `--stable-ids` | Keep permanent indices for named record additions in `resource-ids.ini` |
| `--mods-list` | Print the resolved mod report and exit (exit code 1 on errors) |
| `--no-native-mods`, `--luau-interp`, `--wasm-time-limit MS` | Mod runtime controls |
| `--mod-lab`, `--mod-lab-run` | Hook-cost benchmark page, or its JSON output |
| `--exact-sse-flags` | Keep exact MXCSR exception flags (slower) |

For example: `--set Anisotropic=16 --set Shadow=High --set DepthofField=Off --set Resolution=3840x2160`. These are session overrides, not changes to your saved settings. Advanced integer fields include brightness, mouse sensitivity, monitor and window position. Hardware-device fields are also exposed for testing; changing `DeviceID` or the LUID fields can select an invalid adapter.

## Building

You need the Steam `FFXII_TZA.exe` 1.0.4.0 with SHA-256 `73461d0896204b1c259c52f61aef4efbc95a2ffc388cadb36493d5d1d89721f8`. Other versions will not lift correctly.

1. **SwARc with this project's patches.** Clone SwARc next to this repository as `../ref/SwARc`, check out upstream commit `9170ecc`, and apply the series: `git am ../../final-fantasy-xii/patches/swarc/*.patch`. You can point `SWARC_DIR` at another location.
2. **Lift (Linux or WSL2).** Build SwARc's `recomp_lift`, then run `FFXII_EXE=/path/to/FFXII_TZA.exe tools/lift_ffxii.sh`. It reads the function maps in `analysis/maps/` and writes about 580 MB of C++ to `generated/full/`, which stays out of git.
3. **Build the runtime (Windows).** In MSYS2 UCRT64 with clang, run `cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DRECOMP_LLVM_ROOT=<msys64>/ucrt64`, then `ninja -C build ffxii_recomp`. A full build of the generated code takes 45 to 60 minutes. The exe links its runtime statically and imports only system DLLs. For WebAssembly mods, add `-DFFXII_WASMTIME_DIR=<unpacked Wasmtime 51 mingw C API>`.
4. Run `ffxii_recomp.exe --game-dir "<Steam>/steamapps/common/FINAL FANTASY XII THE ZODIAC AGE"`.

## Repository layout

- `src/`: runtime, frame-rate hooks, mod loader, Luau and WASM runtimes, text and data merging.
- `include/`: mod ABI headers.
- `analysis/`: verified target facts, function and jump-table maps, format and timing notes.
- `tools/`: PE inspector, lift driver, VBF and text tools, memory scanner, hook generators.
- `patches/swarc/`: the SwARc changes this project needs, as a `git am` series.
- [FEASIBILITY.md](FEASIBILITY.md): target inspection and recompilation feasibility.
- [AGENTS.md](AGENTS.md): design decisions, constraints and a detailed progress log.

## Contributing

Bug reports, test results from your own copy, and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first: it covers the build, the checks each change needs, and what must never be committed. Report security problems as described in [SECURITY.md](SECURITY.md).

## Legal

Bring your own legally obtained copy of the game. Do not commit or distribute the game executable, assets, generated code or saves. This is an independent fan project, not affiliated with or endorsed by Square Enix. Final Fantasy is a trademark of Square Enix Holdings Co., Ltd. The logo is original artwork made for this project.

## License

MIT for project-authored code. Third-party components keep their own licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [licenses/](licenses/).
