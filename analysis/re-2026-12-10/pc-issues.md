# PC port issues vs recomp (static, 2026-12-10)

Limits: PCGamingWiki returned HTTP 403 and search found no FFXII-specific wiki page; issue list is taken from the existing backlog (which itself used search snippets) plus a static grep of the recomp. Player counts are estimates (impact x audience), not measured. Backlog: A:/AI/ffxii-win/lanes/coverage/analysis/re-2026-12-09/improvement-backlog.md

Recomp evidence: src/frame_rate.cpp, src/fps_menu.cpp (60-240 fps), src/settings.cpp (VSync/FrameLimit/Resolution/ScreenMode), src/save_remap.cpp (save id remap only), src/luau_mods.cpp + overrides.cpp (mod/VBF hooks). No aspect/FOV/glyph/HDR/tearing code found in src/ (grep: aspect|wide|fov only matches the fps label code). SwARc user32_window.cpp:437-439,1707,1748 synthesizes WM_ACTIVATE/KILLFOCUS (focus loss is emulated); no DEVICE_REMOVED handling in d3d11.cpp/dxgi.cpp.

| Issue | Status | Source | Fix site |
|---|---|---|---|
| 60 fps cap (gameplay and cutscenes) | Fixed | frame_rate.cpp, backlog row 26; [XII Hook](https://www.nexusmods.com/finalfantasy12/mods/70) | done |
| Speed-mode toggle, VSync/buffering menu | Fixed | backlog rows 27, 30 | done |
| Loose-file/texture mods | Fixed | overrides.cpp, row 28 | done |
| Cutscene/FMV speed, stutter, audio desync >60 fps | Partial (opening WebM decodes 30.0 frames/s at both 60 and 120 fps with `FFXII_VP8_STATS=1`, c5484/c5485; A/V sync by eye and 144+ fps unmeasured) | rows 9, 13; [Steam](https://steamcommunity.com/app/595520/discussions/0/1700541698689735024), [Steam](https://steamcommunity.com/app/595520/discussions/0/2971775917805668231) | binkw32.cpp (SwARc): pace video off audio clock; test each FMV at 120/144 |
| Frame-pacing/microstutter | Partial (own limiter, bitblt swap) | row 10; [Special K FAQ](https://wiki.special-k.info/FAQ) | dxgi.cpp/d3d11.cpp: FLIP_DISCARD + waitable swap chain |
| Save location / Steam saves not recognized, cloud overwrite | Partial (remap tool only, no backup) | row 12; [Steam](https://steamcommunity.com/app/595520/discussions/0/2269195350111499632), [SteamDB](https://steamdb.info/app/595520/ufs) | save_remap.cpp neighbor: backup folder before first write; kernel32_file.cpp path |
| Resolution/4K needs ini edit | Partial (--set exists) | row 5; [Steam](https://steamcommunity.com/app/595520/discussions/0/1700541698701118168) | settings.cpp: monitor-native default, DPI awareness |
| Alt-tab/fullscreen/device-lost crash or black screen | Partial (2026-12-16: Config Screen Mode Windowed -> Borderless -> Windowed switched live with the "Change screen mode?" confirm on D3D11 (c5476) and Vulkan (c5477): borderless took the monitor's 3840x2160, the field drew afterwards, no FATAL. Not tested: exclusive Full-Screen Mode, focus loss and device removal, because test runs use a hidden desktop with FFXII_BACKGROUND=1 and exclusive mode could change the real monitor's mode) | row 4; same Steam thread | d3d11.cpp/dxgi.cpp Present: handle DEVICE_REMOVED/RESET; user32_window.cpp focus path |
| Ultrawide (stretch, no 21:9 cutscene/UI handling) | Not fixed | row 2; [Steam](https://steamcommunity.com/app/595520/discussions/0/2860219962101973352) | camera aspect (0x2AED570, 0x3CBB30) via native_mods/luau; pillarbox UI+FMV |
| Wrong controller glyphs (Xbox on PS pads) | Not fixed | row 3; [Steam](https://steamcommunity.com/app/595520/discussions/0/1693785669869333127/) | overrides.cpp texture swap keyed on detected pad |
| FOV/gamma | Not fixed | row 6; XII Hook above | luau_mods.cpp render-camera scale |
| Audio crackle/device change | Not fixed (untested) | row 16 | dsound.cpp/mmdevapi.cpp buffer size, device-change |
| VRR/tearing | Not fixed | row 1 | dxgi.cpp ALLOW_TEARING |
| Native DS4/DualSense (XInput only) | Partial | row 18 | new HID reader beside xinput |
| Mouse/keyboard polish | Partial (sensitivity setting) | row 25 | settings.cpp + input hooks |
| HDR | Not fixed | row 24; Special K FAQ | final pass, scRGB swap chain |
| Shader-compile stutter | Unknown, not in backlog; D3D9->D3D11 translation (d3d9.cpp, dxbc.cpp) may compile at first use | none | precompile/cache pipelines at load; measure first-use frame times |

## Open issues ranked by estimated players affected
1. Alt-tab/fullscreen/device-lost (every windowed-switching player; crash class)
2. Frame pacing/microstutter and FMV desync (anyone above 60 fps or VSync off)
3. Save location/Steam save recognition (every new or migrating player, data-loss risk)
4. Ultrawide (21:9/32:9 owners, large vocal share)
5. Controller glyphs (PlayStation/Switch pad users; Deck users)
Later: FOV, resolution defaults, audio, VRR, DS4 native, shader stutter (verify), HDR, mouse polish.
