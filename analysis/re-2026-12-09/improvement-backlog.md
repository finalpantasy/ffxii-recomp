# Improvement backlog: FFXII recomp vs. PC-port problems and community fixes

Date 2026-12-09. Public sources only (search snippets; Nexus, PCGamingWiki and DSOGaming pages returned HTTP 403, so mod internals come from search summaries, not the pages).
Evidence is mostly 2018-era Steam threads and anecdotes. "How common" is my estimate (1-5) from thread frequency, not a measured count. Rows marked (inference) have no player report behind them; they come from how D3D11 ports normally behave.

Score = impact x common x gap / effort. Gap: no=1, partly=0.5, yes=0. Effort: S=1, M=2, L=4.
Recomp baseline (README, settings.cpp): fps 60-240 at unchanged speed, `--set` overrides, settings Resolution/ScreenMode(window, borderless, fullscreen)/VSync/Double+TripleBuffer/FrameLimit/MSAA 2-16x/FXAA/SMAA/Anisotropic/Shadow/DepthofField/HDAO/Brightness/MouseSensity/Language/Monitor/DeviceID; VBF file overrides, data merging, Luau/WASM/DLL hooks; XInput and mouse/keyboard; Windows D3D11 only, Vulkan future.

| # | Issue / feature | Impact 1-5 | Common 1-5 | Handled? | Approach in our recomp | Effort | Score | Sources |
|---|---|---|---|---|---|---|---|---|
| 1 | VRR/G-Sync tearing support (allow-tearing flag, no-vsync with VRR) (inference) | 3 | 3 | no | Create swap chain with DXGI_FEATURE_PRESENT_ALLOW_TEARING and present with the flag when VSync=Off | S | 9.0 | [Special K FAQ](https://wiki.special-k.info/FAQ) (flip model context) |
| 2 | Ultrawide cutscenes and UI (21:9 / 32:9 stretch or bars) | 4 | 3 | no (unverified) | Test at 3440x1440; hook camera setup (aspect at 0x2AED570, 0x3CBB30) and UI/FMV viewport to pillarbox 16:9 UI, keep 3D wide | M | 6.0 | [Steam thread](https://steamcommunity.com/app/595520/discussions/0/2860219962101973352), [WCCFTech 21:9 claim](https://wccftech.com/final-fantasy-xii-pc/), [XII Hook](https://www.nexusmods.com/finalfantasy12/mods/70) |
| 3 | Wrong controller glyphs (Xbox prompts on PlayStation pads) | 3 | 4 | no | Ship an optional PS-glyph texture mod through file overrides; pick by detected pad | M | 6.0 | [Steam thread](https://steamcommunity.com/app/595520/discussions/0/1693785669869333127/) |
| 4 | Alt-tab, fullscreen and device-lost crashes or black screens | 4 | 3 | no (untested) | Handle DXGI_ERROR_DEVICE_REMOVED/RESET and mode switch on focus loss; default to borderless; add alt-tab test to coverage | M | 6.0 | [Steam thread](https://steamcommunity.com/app/595520/discussions/0/1700541698701118168), [Steam thread 2](https://steamcommunity.com/app/595520/discussions/0/1629665087684909979/?l=thai) |
| 5 | Fullscreen/resolution trouble at 4K, hand-editing GameSetting.ini | 3 | 3 | partly | `--set Resolution=` exists; add monitor-native default, DPI awareness, and persist from the in-game menu | S | 4.5 | [Steam thread](https://steamcommunity.com/app/595520/discussions/0/1700541698701118168) |
| 6 | FOV adjustment (gamma too) | 3 | 3 | no | Luau mod scaling the FOV written to the render camera object each frame; expose as a mod setting | M | 4.5 | [XII Hook (FOV, gamma)](https://www.nexusmods.com/finalfantasy12/mods/70) |
| 7 | Shadow quality and blur (only Low/Med/High presets) | 3 | 3 | no | Find shadow-map size constants and cascade split; patch via hook to allow 4K maps | M | 4.5 | [Steam AA/shadow thread](https://steamcommunity.com/app/595520/discussions/0/1696040635904304690), [DSOGaming](https://www.dsogaming.com/pc-performance-analyses/final-fantasy-xii-the-zodiac-age-pc-performance-analysis/) |
| 8 | Steam integration: achievements, cloud sync, overlay, Steam Input (inference) | 3 | 3 | no | Check what the exe calls in steam_api; shim the same calls to real Steamworks when the client runs | M | 4.5 | [SteamDB saves](https://steamdb.info/app/595520/ufs) |
| 9 | Cutscene speed above 60 fps (cutscenes twice as fast, voices normal) | 4 | 2 | partly | Game-speed audit exists (`dt-truncation-sites.md`); run each FMV and in-engine cutscene at 120/144 and compare duration with audio | S | 4.0 | [Steam 120 fps thread](https://steamcommunity.com/app/595520/discussions/0/1700541698689735024), [Kotaku](https://kotaku.com/final-fantasy-xii-runs-pretty-well-on-pc-1822672740) |
| 10 | Frame pacing: flip-model swap chain, waitable object, better limiter | 4 | 4 | partly | Own limiter and `--fps-overlay` exist; switch to FLIP_DISCARD, waitable swap chain, 1-frame latency; chart frame times | M | 4.0 | [Special K FAQ](https://wiki.special-k.info/FAQ), [Steam microstutter comment](https://steamcommunity.com/app/595520/discussions/0/2971775917805668231) |
| 11 | Run existing Nexus mods: External File Loader layout, Insurgent's Forge formula edits | 4 | 4 | partly | Accept EFL-style loose folder layout and file names as an alias for `mods/`; test Forge output files against the data merger | M | 4.0 | [External File Loader](https://www.nexusmods.com/finalfantasy12/mods/170) |
| 12 | Save safety: Steam saves not recognized, cloud overwrite | 4 | 2 | partly | Auto-backup the save folder before first write per session; sidecar already hashes vanilla saves; document path | S | 4.0 | [Reddit](https://reddit.birdcat.cafe/r/FinalFantasyXII/comments/1jzk26q/game_wont_recognize_save_files), [Steam thread](https://steamcommunity.com/app/595520/discussions/0/2269195350111499632) |
| 13 | FMV/cutscene stutter, slowdown, audio desync (VSync-off or GPU downclock) | 4 | 3 | partly | Reproduce with VSync off; the movie player likely pauses video to resync audio; pace FMV off the audio clock | M | 3.0 | [Steam thread](https://steamcommunity.com/app/595520/discussions/0/2971775917805668231), [Steam thread 2](https://steamcommunity.com/app/595520/discussions/0/1700541698691818531), [ProtonDB](https://www.protondb.com/app/595520) |
| 14 | Anti-aliasing quality and cost (MSAA 8x too heavy, FXAA soft) | 3 | 4 | partly | Settings exist; add a sharper post-AA (SMAA T2x or CAS) as a D3D11 post pass | M | 3.0 | [Steam AA thread](https://steamcommunity.com/app/595520/discussions/0/1696040635904304690) |
| 15 | Render scale / supersampling beyond window size | 2 | 3 | no | Render the scene target at scale x, downsample at present | M | 3.0 | [DSOGaming](https://www.dsogaming.com/pc-performance-analyses/final-fantasy-xii-the-zodiac-age-pc-performance-analysis/) |
| 16 | Audio crackle, choppy audio, device change | 3 | 2 | no (untested) | Check XAudio2 buffer size and device-change handling; test hot-unplug | M | 3.0 | [Steam thread](https://steamcommunity.com/app/595520/discussions/0/2971775917805668231) |
| 17 | Intel iGPU D3D11 crash on menu change | 3 | 2 | no (untested) | Run on an Intel adapter via `DeviceID`; look for unsupported format/UAV use | M | 3.0 | [Intel](https://www.intel.com/content/www/us/en/support/articles/000095861.html), [Intel forum](https://community.intel.com/t5/Graphics/Frequent-crashes-in-FFXII-PC-with-i7-1165g7/m-p/1294084) |
| 18 | Native DualSense/DS4 input without Steam Input (XInput only today) | 3 | 3 | partly | Add HID reader for DS4/DualSense mapped to the same pad bits; glyphs from row 3 | M | 2.3 | [Steam thread](https://steamcommunity.com/app/595520/discussions/0/1693785669869333127/) |
| 19 | HDAO (ambient occlusion) is the largest GPU cost | 3 | 3 | partly | Half-res option exists; profile pass cost and offer a cheaper AO (GTAO half-res) | M | 2.3 | [DSOGaming](https://www.dsogaming.com/pc-performance-analyses/final-fantasy-xii-the-zodiac-age-pc-performance-analysis/), [Steam thread](https://steamcommunity.com/app/595520/discussions/0/1696040635904304690) |
| 20 | Free camera and mouse-look | 2 | 2 | no | Luau camera hook over the render camera object; mouse delta to yaw/pitch | M | 2.0 | [XII Hook](https://www.nexusmods.com/finalfantasy12/mods/70) |
| 21 | Steam Deck / Proton (OLED white screen at launch, cutscene desync) | 3 | 4 | partly | Linux path runs headless on DXVK; needs a windowed Vulkan/D3D11 presenter and Deck controller layout; native Windows exe under Proton is the fallback to test | L | 1.5 | [ProtonDB](https://www.protondb.com/app/595520), [SteamDeckHQ](https://steamdeckhq.com/news/proton-experimental-fixes-final-fantasy-12/) |
| 22 | Load times | 2 | 3 | partly | Not measured on PC by any source; time VBF reads and area loads vs retail and cache the VBF index | M | 1.5 | [RPGSite comparison](https://www.rpgsite.net/feature/19887-final-fantasy-xii-zodiac-age-pc-vs-ps5-switch-2-xbox-ff12-best-version-today) |
| 23 | 4K / upscaled FMV pack (none found for XII) | 3 | 2 | partly | Movie files replaceable through VBF override; verify the player accepts other resolutions and codecs | M | 1.5 | [Nexus FFX HD FMV example](https://www.nexusmods.com/finalfantasyxx2hdremaster/mods/121/) |
| 24 | HDR output (Special K retrofit) | 2 | 2 | no | scRGB or HDR10 swap chain with inverse tonemap at the final pass | L | 1.0 | [Special K FAQ](https://wiki.special-k.info/FAQ) |
| 25 | Mouse and keyboard polish (rebinding, menu mouse) | 2 | 2 | partly | Mouse sensitivity setting exists; verify rebinding and F9 on-screen keyboard | M | 1.0 | [Magic Game World keys](https://www.magicgameworld.com/final-fantasy-xii-the-zodiac-age-pc-keyboard-controls/) |
| 26 | Frame rate above 60 (XII Hook / FPS unlocker) | 5 | 5 | yes | Done: 60-240 fps, no interpolation | - | 0 | [XII Hook](https://www.nexusmods.com/finalfantasy12/mods/70), [FPS-only 1.0.4.0 port](https://www.nexusmods.com/finalfantasy12/mods/502) |
| 27 | Speed mode x2/x4 stuck on 2x | 2 | 2 | yes | Measured in c83; table {1,2,4} at 0x908BA8 | - | 0 | [Kotaku](https://kotaku.com/final-fantasy-xii-runs-pretty-well-on-pc-1822672740) |
| 28 | Loose-file mods and AI texture packs | 4 | 3 | yes | VBF overrides with priorities and hot reload | - | 0 | [Reupscaled textures](https://www.nexusmods.com/finalfantasy12/mods/336) |
| 29 | Texture filtering (anisotropic up to 16x) | 2 | 3 | yes | `Anisotropic` setting | - | 0 | [DSOGaming](https://www.dsogaming.com/pc-performance-analyses/final-fantasy-xii-the-zodiac-age-pc-performance-analysis/) |
| 30 | VSync, double/triple buffer, 30/60 cap menu | 2 | 3 | yes | `VSync`, `DoubleBuffer`/`TripleBuffer`, `FrameLimit` | - | 0 | [WCCFTech](https://wccftech.com/final-fantasy-xii-pc/) |

## Top 10 (by score; ties broken by cost to verify)

1. VRR tearing flag (row 1): one swap-chain flag, score 9.
2. Ultrawide cutscenes and UI (row 2): biggest visible gap for the large 21:9 audience.
3. PlayStation glyphs (row 3): asset swap through the existing override system.
4. Alt-tab, fullscreen and device-lost handling (row 4): crash class, not yet in the coverage audit.
5. Resolution, DPI and monitor-native defaults (row 5): small, removes ini editing.
6. FOV slider (row 6): Luau mod on the render camera.
7. Shadow quality beyond High (row 7): hook the shadow-map constants.
8. Steam integration check (row 8): achievements, cloud, Steam Input; find the exe's steam_api calls first.
9. Cutscene speed above 60 fps (row 9): verification only, since the audit already covers game time.
10. Flip-model frame pacing (row 10): measure frame-time charts before and after.

Next cut: rows 11 (EFL/Insurgent's Forge compatibility) and 12 (save backups) score 4.0 as well.

## Caveats
- No source found for: an FFXII-specific ultrawide fix, a 4K FMV pack, Special K behavior on this game, PC load-time figures. Rows 2, 22, 23 rest on thin or indirect evidence.
- Steam forum, PCGamingWiki, Nexus and Reddit pages were read through search snippets only; thread-to-claim matches for the two cutscene threads (row 13) are approximate.
- Recomp "handled" column is from the README and settings list only; unverified items are marked untested, not assumed broken.
