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
  <a href="#features">Features</a> ·
  <a href="#modding-change-anything">Modding</a> ·
  <a href="#roadmap">Roadmap</a> ·
  <a href="#help-wanted">Help wanted</a> ·
  <a href="#building">Building</a> ·
  <a href="https://finalpantasy.github.io/ffxii-recomp/">Website</a>
</p>

# FFXII Recomp: native PC port of Final Fantasy XII: The Zodiac Age

A static recompilation of **Final Fantasy XII: The Zodiac Age** (Steam, Windows, version 1.0.4.0) into native C++, with an open modding platform built into the runtime. **The whole game is translated:** every function in the retail executable is lifted ahead of time to C++ by the [SwARc](https://github.com/JTM-rootstorm/SwARc) lifter and compiled with clang. It is not an emulator and has no CPU JIT.

The goal is an open engine for FFXII: the original campaign is the default content, and every part of it (maps, enemies, abilities, loot, combat rules, menus, text, rendering, audio) should be replaceable by mods.

| | |
|---|---|
| **Whole game translated** | 35,183 functions mapped and lifted; no unimplemented instruction in any known function. Every integer and SSE instruction form the game uses is checked against the real CPU. |
| **Plays start to end** | All 138 story stages ran with no crash or freeze in an automated sweep; combat, menus, saves, travel and Trial Mode tested on a real Steam copy. |
| **High frame rates** | 60, 90, 120, 144, 165, 240 fps or any rate from 60 up, with the game updating every displayed frame at normal speed. No interpolation needed. |
| **Open modding** | File overrides, text and data merging between mods, Luau scripts, WebAssembly modules and native DLLs, all with hooks on any game function. |
| **No game code inside** | One portable executable with the engine, the translator and a compiler. It builds the game from your own copy on your PC, once, and imports only Windows system DLLs. |

![The party in the Dalmasca Westersand at 2560x1440, HUD hidden](https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/v4-hero.jpg)

![Four field areas at 2560x1440 with high settings](https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/v4-areas.jpg)

<table>
<tr>
<td width="50%"><img src="https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/v4-launcher-display.png" alt="The launcher's Display tab: screen mode, resolution, frame rate, field of view and story-scene bars"></td>
<td width="50%"><img src="https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/v4-launcher-graphics.png" alt="The launcher's Graphics tab: presets, renderer, render scale, sharpening, shadows, anti-aliasing and depth of field"></td>
</tr>
<tr>
<td><img src="https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/v4-launcher-mods.png" alt="The launcher's Mods tab: installed mods with load order, on/off switches and details"></td>
<td><img src="https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/ffxii-recomp-graphics-settings.png" alt="The game's own Config > Graphics Settings page with the new FPS Overlay, Render Scale, Renderer and Frame Rate Limit rows"></td>
</tr>
</table>

*Captured from the recompiled Windows build (v0.4.0) on the owner's Steam copy and saves. The launcher shows the key art from your own Steam library; nothing from the game is shipped.*

You need your own copy of the game. Neither this repository nor the download contains any part of it: no game executable, assets, keys or translated game code. Your PC makes the translated code from your copy, and it stays on your PC.

## Quick start

1. Download the ZIP from [Releases](https://github.com/finalpantasy/ffxii-recomp/releases/latest) and unpack it anywhere.
2. Double-click `ffxii_recomp.exe`. The launcher finds your Steam copy by itself; if it does not, pick the game folder.
3. Press **Build**. The program translates your copy of the game and compiles it, once. It usually takes 10 to 40 minutes, depending on your processor. You can stop and carry on later. It needs 1.5 GB of free disk space while it works and leaves one file, `ffxii_code.dll`, beside the exe.
4. Press **Play**. From now on the game starts at once.

`ffxii_code.dll` is made from your copy of the game: keep it to yourself. A new version of the program may need to build it again.

Windows may show "Windows protected your PC" because the exe is not signed: choose **More info**, then **Run anyway**.

From a command line: `ffxii_recomp.exe --play` starts at once with the saved settings, `--game-dir "<Steam>/steamapps/common/FINAL FANTASY XII THE ZODIAC AGE"` names the folder, and `--quick` loads your newest save straight into the field (`--quick --map 1BF:2` drops that save into another map: hex map id, entrance number).

The first start opens borderless at your desktop's resolution at 60 fps; after that the game keeps whatever you pick in Config. On the first start your Steam saves are copied into `data/` beside the exe; the originals are never changed. Saves stay compatible with the original game.

### It does not start?

- You need the Steam version, 1.0.4.0, with unmodified files. In Steam: right-click the game, Properties, Installed Files, **Verify integrity of game files**. The program tells you if the version does not match.
- You need 64-bit Windows 10 or 11, a graphics card with Direct3D 11, and about 3 GB of free memory.
- The build stops with an error? Close other programs to free memory and press **Build** again; it carries on where it stopped. `--jobs 2` makes it use less memory.
- Unpack the ZIP first; do not run the exe from inside it or from a write-protected folder such as `Program Files`.
- Still stuck? [Open an issue](https://github.com/finalpantasy/ffxii-recomp/issues/new/choose) and attach `ffxii_recomp.log`, which is written beside the exe.

### Keyboard

Left hand on WASD, right hand on the arrows. Press **F4** in the field for a card that lists every key (it also opens once by itself the first time).

| Action | Left hand | Right hand |
|---|---|---|
| Move (hold Left Shift to walk) | W A S D | |
| Camera turn / tilt | Q E / R F, or the mouse | |
| Menu cursor (D-pad) | | Arrow keys |
| Confirm, talk, open the battle menu | Space | Enter, or left click |
| Cancel, back | C | Backspace, or right click |
| Main menu (Triangle) | Tab | Right Ctrl |
| Square | G | Right Shift |
| L1 / R1 (switch character in menus) | 1 / 2 | Page Up / Page Down |
| L2 / R2 | 3 / 4 | Home / End |
| L3 / R3 | Z / X | |
| Map (Select) / pause (Start) | M / Esc | |
| Game speed modes | F1, F2, F3 | |
| Field of view | | F9 narrower, F10 wider |

The game's prompts name pad buttons; the card shows which key each one is. Keys can be changed in `keymap.ini` next to the saves; a keymap you changed is kept, and one still on the original game's defaults gets this layout (`FFXII_RETAIL_KEYS=1` keeps the original).

## Features

**Engine**
- Native any-rate frame pacing: the game matches your monitor by default, or pick a rate from 30 to 240 (`--fps N|screen`, or Config > Graphics Settings > Frame Rate Limit). The simulation keeps 60 ticks a second, so game speed, timers and animation match the original. On a PC that cannot keep up, the rate drops instead of the game running in slow motion.
- Optional frame interpolation for 60 fps and below (Config > Frame Interpolation).
- D3D11 (system driver, the reference) or Vulkan through a built-in DXVK, switchable in Config > Graphics Settings > Renderer. Multi-GPU PCs list each GPU.
- Lifter and runtime optimizations: host SSE instead of soft-float, XMM registers in locals, inlined CRT calls, dead-flag elimination, a size-class guest heap and hand-written overrides for the hottest routines.

**Graphics options, all in the game's own Config menu** (each also has a command-line flag)
- Render Scale 0.5x to 2.0x (supersampling above 1.0).
- Field of View 100% to 150%, also changeable while playing (F9/F10, or Back + D-pad).
- Shadows: two new levels, Lowest and Ultra (double the High resolution), and Shadow Sharpness (Soft, Original, Sharp, Hard).
- Post-Process AA: FXAA, SMAA or temporal (TAA, with real motion of every character), each with an optional sharpening pass.
- FPS Overlay.
- Depth of Field: Off, Story scenes only, Subtle (a third of the blur) or On.
- Cinematic Black Bars: turn off the bars over story scenes.
- Character Shading: Off, On or Maximum. Physically based highlights on the cast from the game's own specular maps; texture mods can add roughness/metal and height maps for parallax. No measurable cost.
- Subtitles: three sizes, an optional translucent background box and a stronger outline.
- Every quality ladder runs from Minimum to Maximum, so low-end PCs can go below the original and high-end ones above it.

**Launcher and menus**
- A launcher in the same exe (pictured above): display, graphics presets and every detail, controls, and a mod manager that turns mods on and off, reorders them, installs from a zip or folder and edits each mod's settings.
- An in-game Mods menu (F5, or pad Back + Y): turn mods on and off, change their settings and switch play profiles while playing.
- Play profiles: Vanilla (cosmetic mods only), Modded, Classic, or your own.
- Keyboard layout that makes sense (WASD, arrows, Enter, Backspace) with a controls card on F4.

**Fixes and player support**
- A double-clicked exe writes `ffxii_recomp.log` beside itself, checks that your game is the supported Steam version and says so plainly if not, and shows a message instead of vanishing if the game crashes.
- **Save a report** in the launcher (or `--report`) writes your log, settings, mods and PC specs to one text file for a bug report. Your user name, PC name and user folder are removed, and nothing is sent.
- The first start copies your Steam saves into `data/` beside the exe; the originals stay untouched.
- Borderless at your desktop resolution on first start.
- Flip-model swap chain with tearing support in windowed mode.
- 5.1 movie audio channel routing corrected.
- Quick start (`--quick`, `--map`).
- Every game setting can be overridden from the command line (`--set Name=Value`).

**Developer and modding tools** (Rust, each with a CLI and an MCP server for AI agents)
- `tools/ffxii-dev`: drives a running game: Luau with persistent globals, memory read and write, party HP, teleports and warps, pad and key input, screenshots, pause and frame step.
- Model viewer (`ffxii-dev view`): an orbit camera around any character in a sunlit field with the HUD hidden; turntable sheets, a party of one, and texture edits that show live. The area pictures above were taken with it.
- `tools/ffxii-mod`: writes ordinary mod folders for you: item and equipment fields, shop stock, and a seeded treasure randomizer that checks you cannot get locked out.
- Hook-point catalog: 44,000 named places where mods can hook, searchable with `ffxii-dev hooks search`, plus a live list of every installed hook and its owner.
- `tools/hotprof`: a sampling profiler that ranks lifted functions by thread.
- `tools/storyrun`: warps through every story stage and reports crashes and freezes.
- Format tools for the VBF archive, game text, saves and gambits.
- A relift of changed game code takes about a minute instead of an hour.

## Modding: change anything

The aim is that nothing in the game is fixed. Mods live in `mods/` beside the executable, one folder per mod with a `mod.ini`. Start with the [modding quickstart](analysis/formats/modding-quickstart.md).

| What you want to change | How |
|---|---|
| Any file in the game (models, textures, maps, music, movies, scripts) | Put a loose file at its archive path in your mod's `files/` folder. Priorities, `requires`, `conflicts`, hot reload with `--mods-watch`. |
| Textures, at any size or format | Drop DDS files named by texture hash in your mod's `textures/` folder (`<hash>.dds` or `<hash>_<name>.dds`; BC1-BC7 or RGBA, own mips). Run once with `FFXII_TEX_DUMP=<dir>` to get each texture's hash; the higher-ranked mod wins a hash. |
| Text: dialogue, menus, help, item and enemy names | Patch single strings with `patch/<file>.txt` (`key = text`). Several mods editing the same file merge string by string. |
| Game data: weapons, armor, stats, abilities, loot tables | Patch single record fields (`=`, `+=`, `*=`, set-if-original). Overlaps merge field by field; `--mods-list` reports each one. |
| Game logic: damage formulas, AI, battle rules, events, menus | Hook, wrap or replace any lifted function from a Luau script, a WebAssembly module or a native DLL. Read and write all game memory through named globals and typed structs, and call game functions. |
| Graphics settings and engine options | `ffxii.settings.get/set` from scripts, or `--set` from the command line. |
| Per-mod save data | `ffxii.save.get/set` stores namespaced values in a sidecar bound to each save by SHA-256; the save itself stays retail-compatible. |

- **Luau scripts** run with native code generation and a sandbox that fences off only the host (files outside the mod, the network, processes), never the game.
- **WebAssembly modules** run in Wasmtime with a time limit per hook call, so a broken mod is stopped and logged instead of freezing the game.
- **Native modules** are trusted DLLs on a versioned C ABI ([include/ffxii_mod.h](include/ffxii_mod.h)) with C++ helpers ([include/ffxii_mod.hpp](include/ffxii_mod.hpp)).
- Examples in [examples/](examples/): stat recomputation, gambit changes, Gambits Plus (longer gambit lists and extra gambit banks bought with gil), Gambits Ultra (up to 60 slots for each character, edited on one screen), field of view, warps, and C, C++, Luau and WASM samples. `--mod-lab` opens a local page that times the same hook in each language.

Format notes: [VBF archive](analysis/formats/vbf.md), [game text](analysis/formats/text.md), [saves](analysis/formats/save.md), [gambits](analysis/formats/gambits.md), [hook points](analysis/hook-points.md), [frame timing](analysis/frame-timing.md).

## Roadmap

**Done**
- One exe that holds no game code: it builds the game from your own copy on the first start, then plays.
- Target inspection, x64-to-C++ lifter, native Windows runtime.
- Playable, save-safe game with the original graphics; automated story sweep and coverage audit.
- Any frame rate at unchanged game speed.
- Modding foundation: file overrides, text and data merging, Luau, WebAssembly, native modules, per-mod saves, hot reload, mod reports.
- Graphics options in the game's menu: render scale, field of view, shadow levels and softness, sharpening, interpolation, renderer choice.
- Story scenes without the black cinematic bars (Config > Cinematic Black Bars, on by default as in the original).
- Character Shading (Config, `--char-pbr`): physically based highlights on the cast, with optional roughness and parallax maps from texture mods.
- Play profiles: Vanilla (cosmetic mods only), Modded, Classic, or your own, from the Mods menu or `--profile`.
- Launcher with a mod manager, and an in-game Mods menu.
- Most options apply while you play, with no restart.
- Water Shader Maximum: clearer shallows, sun glints, light patterns and shore foam.
- Render effects (experimental): ambient occlusion, fog, clouds, light shafts and water reflections.
- 5.1 and 7.1 sound, a headphones mode and a night mode.
- Subtitle size, background box and outline.
- HD texture folders per mod, with live reload while the game runs.
- Player support: log file, game version check, crash message, Steam save import.
- Fixes for bugs in the original game: Evade shows the real chance, the HP bar only empties at 0 HP, and text typos (Config > Bug Fixes, off for the original behavior).
- Model viewer, mod-writing toolkit with a lock-out-safe randomizer, and a catalog of every hook point.

**In progress**
- Controller button art: our own HD Xbox, PlayStation and Nintendo icon sets, chosen in Config, the launcher or the Mods menu, with the original look kept as a choice.
- Mod Studio: a desktop editor for gambits, equipment, shops, the license board, treasure placement, the randomizer and game balance, with layers so several mods merge cleanly.

  ![Mod Studio, in progress: the live game, chest placement, gambits, the simple view, the license board and the equipment optimizer](https://github.com/finalpantasy/ffxii-recomp/releases/download/screenshots/v4-studio.jpg)

- Performance: register promotion in the lifter and more hand-tuned overrides, so low-end PCs hold 60 fps and high-end ones hold 240.
- Vulkan: today it runs through DXVK; next is a native Vulkan renderer with D3D11 kept as the reference.

**Planned** (the graphics order is in [analysis/next-gen-graphics-plan.md](analysis/next-gen-graphics-plan.md))
- Volumetric clouds and new skies beyond today's cloud layer.
- Physically based world shading, roughness and height maps for the world.
- Motion vectors, then DLSS/DLAA, FSR and XeSS upscaling.
- Ray-traced shadows, ambient occlusion and reflections, then a path-traced photo mode.
- Classic mode: the original PS2 rules and look in one switch.
- HD and UI fonts, text colors and outlines across the whole UI.
- Native Vulkan renderer with replaceable render passes.
- Replaceable audio engine with Windows Spatial Sound.
- Open content formats and a total-conversion layer: new maps, enemies, abilities and game modes without the campaign's rules.
- Linux and Steam Deck builds.
- Ports of popular existing mods, rewritten on the new mod API.
- Much later: online co-op.

## Help wanted

- **Testing on your own copy:** different GPUs, monitors and refresh rates, controllers, languages. Report crashes with the log and how you got there.
- **Reverse engineering:** name more functions and structures (battle, AI, event scripts, effects) in `src/guest_globals.h` and `src/guest_types.h`, and document formats in `analysis/formats/`.
- **Modding API:** typed wrappers for game systems, more examples, and mod ports.
- **Rendering:** the native Vulkan backend, upscalers, new post effects.
- **Audio:** the replacement mixer and surround output.
- **Performance:** profile with `tools/hotprof` and propose lifter or override changes; every change must pass the instruction oracles.
- **Linux port:** the runtime builds and runs headless in WSL today; a real desktop build needs window, input and audio work.

Read [CONTRIBUTING.md](CONTRIBUTING.md) first: it covers the build, the checks each change needs, and what must never be committed.

## Command-line flags

| Flag | Effect |
|---|---|
| `--game-dir PATH`, `--exe PATH` | Game installation and executable |
| `--build`, `--build-dir PATH`, `--jobs N` | Build the game without the launcher; where the built game code goes; how many parts to compile at once |
| `--quick`, `--map HEX[:ENT]` | Skip boot, title and Load screen into the newest save; optionally into another map |
| `--borderless`, `--fullscreen`, `--windowed`, `--resolution WxH` | Screen mode and resolution (override the Config choice) |
| `--fps N` | Frame rate, a whole number from 60 to 1000 (overrides the Config choice) |
| `--renderer d3d11\|vulkan`, `--dxvk-dir PATH` | Renderer and an external DXVK folder |
| `--render-scale S` | 3D scene at 0.5 to 2.0 of the screen size |
| `--fov K` | Field of view, 1 is the original |
| `--shadow-scale K`, `--shadow-sharpness 0-3` | Shadow map size and edge softness |
| `--sharpen S` | Sharpening strength, 0 to 1 |
| `--taa on\|off` | Temporal anti-aliasing |
| `--launcher` | Show the launcher (otherwise shown at start unless turned off; hold Shift to force it) |
| `--dof off\|story\|subtle\|on` | Depth of field mode |
| `--no-letterbox`, `--letterbox` | Story scenes without or with the black bars |
| `--retail-fixes on\|off` | Fixes for bugs of the original game, as Config > Bug Fixes |
| `--char-pbr off\|on\|high`, `--char-pbr-strength S`, `--char-pbr-parallax K` | Character shading, highlight strength, parallax depth |
| `--subtitle-size 0-2`, `--subtitle-bg 0\|1`, `--subtitle-outline 0\|1` | Subtitle size, background box and outline |
| `--profile vanilla\|modded\|classic\|NAME` | Play profile (which mods are on) |
| `--play`, `--version` | Start at once without the launcher; print the version |
| `--fps-overlay` | Show fps, the slowest frame and game ticks per second |
| `--interp`, `--interp-no-pace`, `--interp-t T` | Interpolated in-between frames |
| `--set Name=Value`, `--settings-list` | Override any game setting; list them all |
| `--mods-dir PATH`, `--mods-disable a,b`, `--mods-log`, `--mods-watch` | Mod folder, disabled mods, file-open log, hot reload |
| `--mods-list` | Print the resolved mod report and exit (exit code 1 on errors) |
| `--stable-ids` | Keep permanent indices for named record additions |
| `--no-native-mods`, `--luau-interp`, `--wasm-time-limit MS` | Mod runtime controls |
| `--mod-lab`, `--mod-lab-run` | Hook-cost benchmark page, or its JSON output |
| `--exact-sse-flags` | Keep exact MXCSR exception flags (slower) |

Example: `--set Anisotropic=16 --set Shadow=High --set Resolution=3840x2160`. These are session overrides, not changes to your saved settings.

## Building

You need the Steam `FFXII_TZA.exe` 1.0.4.0 with SHA-256 `73461d0896204b1c259c52f61aef4efbc95a2ffc388cadb36493d5d1d89721f8`. Other versions will not lift correctly.

1. **SwARc with this project's patches.** Clone SwARc next to this repository as `../ref/SwARc`, check out upstream commit `9170ecc`, and apply the series: `git am ../../final-fantasy-xii/patches/swarc/*.patch`. You can point `SWARC_DIR` at another location.
2. **Build the program (Windows).** In MSYS2 UCRT64 with clang, run `cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DRECOMP_LLVM_ROOT=<msys64>/ucrt64`, then `ninja -C build ffxii_recomp`. This compiles no game code. MSYS2's `clang`, `clang-libs`, `lld` and `llvm` packages must be installed: the program links them in. For WebAssembly mods add `-DFFXII_WASMTIME_DIR=<Wasmtime 51 mingw C API>`; to carry DXVK inside the exe add `-DFFXII_DXVK_WIN_DIR=<DXVK Windows DLLs>`.
3. Run `ffxii_recomp.exe --build --game-dir "<Steam>/steamapps/common/FINAL FANTASY XII THE ZODIAC AGE"` once, then start it without `--build`.
4. **Working on game code (optional).** `tools/relift.sh` translates into `generated/full/` and compiles only what changed into `bin/ffxii_code.dll`, about a minute per manifest change.

## Repository layout

- `src/`: runtime, frame-rate hooks, config rows, mod loader, Luau and WASM runtimes, text and data merging.
- `include/`: mod ABI headers.
- `analysis/`: verified target facts, function and jump-table maps, format, timing and coverage notes.
- `tools/`: PE inspector, lift driver, dev CLI and MCP server, profiler, VBF and text tools.
- `patches/swarc/`: the SwARc changes this project needs, as a `git am` series.
- [FEASIBILITY.md](FEASIBILITY.md): target inspection and recompilation feasibility.
- [AGENTS.md](AGENTS.md): design decisions, constraints and a detailed progress log.

## Legal

Bring your own legally obtained copy of the game. Do not commit or distribute the game executable, assets, generated code or saves. This is an independent fan project, not affiliated with or endorsed by Square Enix. Final Fantasy is a trademark of Square Enix Holdings Co., Ltd. The logo is original artwork made for this project. Report security problems as described in [SECURITY.md](SECURITY.md).

## License

MIT for project-authored code. Third-party components keep their own licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [licenses/](licenses/).
