# Third-party notices

## SwARc

This project uses SwARc, and `patches/` contains modifications and additions intended for it. Upstream: https://github.com/JTM-rootstorm/SwARc

SwARc is MIT-licensed. Its copyright and permission notice are reproduced in `licenses/SwARc-LICENSE`.

## Luau

Script mods run on Luau 0.745 (https://github.com/luau-lang/luau), built into the executable. Luau is MIT-licensed; its notice is in `licenses/Luau-LICENSE`, and the Lua 5.1 notice it carries is in `licenses/Luau-lua-LICENSE`.

## Wasmtime

WebAssembly mods run on Wasmtime 51.0.0 (https://github.com/bytecodealliance/wasmtime), linked statically from its release C API when `FFXII_WASMTIME_DIR` is set. Wasmtime is licensed under Apache-2.0 with the LLVM exception; the license is in `licenses/Wasmtime-LICENSE`.

## libvpx

Pre-rendered movies are decoded with libvpx 1.17.0 (https://chromium.googlesource.com/webm/libvpx), linked statically on Windows builds. libvpx is BSD-3-Clause licensed; its notice is in `licenses/libvpx-LICENSE` and its additional patent grant in `licenses/libvpx-PATENTS`.

## DXVK

`Renderer = vulkan` (Config menu, `ffxii_recomp.ini` or `--renderer vulkan`) runs the game's Direct3D 11 through DXVK (https://github.com/doitsujin/dxvk), built unmodified from the revision in `release/dependencies.json`. Windows builds configured with `FFXII_DXVK_WIN_DIR` carry its two DLLs inside the executable and write them to `<exe dir>/dxvk` the first time Vulkan is chosen. DXVK is zlib-licensed; its notice is in `licenses/DXVK-LICENSE`.

Other recompilers, modding tools, and game-specific projects cited in documentation are references only unless explicitly included. Their source and assets are not redistributed by this repository.

## Dear ImGui

The in-game Mods menu is drawn with Dear ImGui 1.91.9 (https://github.com/ocornut/imgui), MIT-licensed, vendored unmodified in `third_party/imgui` with its `LICENSE.txt`.
