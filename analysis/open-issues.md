# Open issues (living list for agents)

Start here. One row per issue; newest status wins. When you fix one, move it to Fixed with the commit and run id.
When you stall, write what you tried and the next lead, set it to Parked, and move on.
Evidence detail lives in `analysis/coverage-audit.md` (79 rows marked open on 2026-12-15, most are test-coverage gaps, not bugs).

Runs: `A:/AI/ffxii-win/lanes/coverage-run` (`cheat/start2.sh`, `agent-*/`). Game runs stay BelowNormal and windowless
(`ffxii-dev launch` does both). Process cap 595 s. Build the Windows exe from the MSYS2 shell
(`A:/msys64/usr/bin/bash.exe -lc ...`); Git Bash picks up llvm-mingw clang and the link fails (`unknown argument --no-as-needed`, `-liconv`).

## Bugs (wrong behavior in the recomp)

| id | issue | evidence | status / next |
|----|-------|----------|---------------|
| B1 | Pre-rendered movies at 0.1-0.85 fps (guest libvpx too slow) | credits 0.1-0.7 fps (reports/story.md 193) | **Fixed** 94bf5d1/bfa5a2e: host libvpx, bit-exact (c4701), ending movie 30 fps (c4713), credits ~31 fps (c4720). `FFXII_VP8_HOST=0` = old path |
| B2 | Map 0x29A dgl_f01: black frame in movie state 339603 at 107 s | audit "Map timeout triage 0x29A" | **Fixed by B1** (c4730): movie plays, then the Dalmasca cutscene renders with subtitles (agent-triage/c4730-0x29A.png); flags 1BB203 <-> 12DFFAC3 = subtitle lines advancing, not a loop. Scene is longer than 416 s of B taps |
| B7 | End credits cannot be watched to the end inside the 10-minute run limit | c4720: credits at ~31 fps, frame 6170 -> 15274, process cap hit at 596 s, 0 FATAL | **Verified** 12-15 (owner allowed a longer run; `coverage-run/agent-end2/end6.sh`, c4797): earlier movies skipped, credits on map 0xD played unskipped from t=257 s to the movie's own end at t=789 s (frame 15690, end flag 1, about 29.5 frames/s for the 523 s movie), then the post-credits map 0x112 as in c4754; 0 FATAL |
| B3 | Map 0x032 rbn_z01: grey frame, flags stuck 139603 | c4731: still flat grey (agent-triage/c4731-0x032.png), ticks advance 12842->13032, 0 FATAL, 159 s of B taps | **Closed, not a bug** (12-15): the map's only script (`coverage-run/agent-bossmap/dis/rbn_z01.txt`, entry 0 main) plays a transition when story <= 290, stores 301 and jumps to map 0x30; above 290 it does nothing, so a late-story warp sits on an empty grey scene. c4795 (story 290): story 301 -> 303, map 0x30, field (flags 400); c4796 (story 3210): grey, flags 139603; 0 FATAL in both. No retail compare needed |
| B4 | Map 0x26A mrm_g01: scene, flags 139203 never change | c4731: cutscene renders correctly (party on the seal, letterboxed; c4731-0x26A.png), ticks advance | Not a recomp bug as far as seen: scene waits on a story trigger after an out-of-order warp. Moved to coverage |
| B5 | alc_c01 0x2F4: event 129FFF03 repeats every B tap, story stuck 3250 | c4731: plain warp loads to the field (flags 400) in 15 s | **Closed, not a bug** (12-15, coverage-audit row 366): the 3250 -> 3260 store is in entry 7, an NPC's own script, so it needs a talk with that NPC; each B tap started and finished an ordinary talk with a nearby NPC (flags back to 400 every time) |
| B6 | Ending path: slow phase at flags 339203 ate the 595 s cap; credits/title never reached | audit rows 45-48, 55 | **Fixed by B1, verified c4753** (`coverage-run/agent-end2/end4.sh`, data-end7150): post-boss cutscene, pre-boss movie, the final boss fight (won with `dev.pinfoes(1)` plus `ffxii-dev act e3 4 foe`; the party's own gambits there only Libra/Steal/Cura), then movies of 42879, 379382 and 300303 units, map 0xD with the staff credits (523521 units, flags 339F43), then the closing card. Each movie was skipped after 20 s with dword [mgr+4]=5. 0 FATAL. After the closing card (c4754, `end5.sh`, 5 s skips): map 0xD, then map 0x112 plays a movie and runs its events (flags change, no stall) until the process cap, 0 FATAL. This also clears the old note that the story-7000 chain ended black in naf_a01 |
| B8 | A crash or full disk during a save could lose the slot (CopyFile wrote the target in place; the game deletes the slot when the copy fails) | static review 12-10 (`coverage-run/reports/static-1210/save-safety.patch`) | **Fixed** SwARc 0058: `.tmp` + fsync + one rename, previous slot kept as `.bak`. The game commits a manual save twice in about 1 s, so the `.bak` is not refreshed when the target is under 10 s old. Verified c4745: `.bak` = the slot before saving, new slot decodes (map 0x132), 0 FATAL |
| B9 | Steam `GetSteamID` wrote its return value to the wrong place; ContextInit slot off | static review 12-10 | **Fixed** SwARc 0055; 0056 adds stats callbacks and an achievements file. Save folder still `.../0` (c4745) |
| B10 | Missing imports: xinput1_3 not a known DLL, `XInputGetStateEx`, desktop entry points | static review 12-10 | **Fixed** SwARc 0057 (registry part already in 0051) |
| B11 | Patches 0049-0052 and 0054 had no mail header, so the README's `git am` stopped at 0049 | `git am` on a fresh 9170ecc | **Fixed** 12-15: regenerated; all 58 apply with `git am` and the result matched the tree built and syntax-checked |

| B12 | Every guest thread commits its 256 MB host stack up front on Windows (winpthreads passes the size to CreateThread as a commit size). c4750 game: 6.9 GB commit, 0.6 GB working set; the 12-08 `pthread_create failed` FATAL (c104, two games at once) hit the commit limit | `coverage-run/reports/static-1210/fatal-crashes.md` c104 | **Fixed** SwARc 0059 (`platform::StartThread`: `_beginthreadex` with `STACK_SIZE_PARAM_IS_A_RESERVATION`). c4751 in the field: 2.2 GB commit, 1.4 GB working set, 0 FATAL |
| B13 | Movies paced by frame-call count: any stretch below the frame cap leaves the picture behind the wall-clock audio for the rest of the movie (static audit `coverage-run/reports/static-1210/audio-audit.md` #1) | c4790: opening movie at 60 fps with 20 ms added to every movie-player call: 23.8 movie frames/s, so the picture fell about 8 s behind in 40 s | **Fixed** (`src/frame_rate.cpp`, hook 0x67AC19 at every rate): also take a decoded frame while the shown count is 2 or more behind 30/s of wall time since the first frame. c4789: 30.02/s with the same load; c4785 no load 31.1/s for the first 40 s while it caught up from the start, then 30; 0 FATAL. `FFXII_MOVIE_CLOCK=0` = retail. Audit #2-#4 fixed too, see B14 |
| B14 | WASAPI pump open-loop against the device clock: the SDL queue drifted between empty (crackle) and 250 ms (late audio); ring 80 ms; pump at normal priority (audio-audit.md #2-#4) | static audit | **Fixed** SwARc 0060: queue steered to 20-40 ms (two periods below 20, none above 40, no silence padding), ring 4 periods, pump at high priority, latency reported 30 ms. c4791 (disk driver, `RECOMP_TRACE_AUDIO=1`): queue 18-49 ms, 0 dry ticks after start, ring 40 ms; recording 85.4 s with 71 loud seconds, the same as the old pump (c4792; longest silence 3.9 s vs 3.7 s, both in the content); opening movie still 30.0 frames/s; 0 FATAL. Not tested: a real device over 30 min, device change (audit #7) |
| B15 | Guest thread priorities are ignored (SwARc `kernel32_sync.cpp` SetThreadPriority returns 1 and does nothing), so the game's AudioSampleThread runs at normal priority (audio-audit.md #6) | static | **Fixed** SwARc 0061, which lands the coverage lane's sync2 work (mailbox 20261209-234500, A/B in `coverage-run/agent-sync2/ab.md`, stress test 2.4M/2.4M, 0/300 wake-all failures): priorities honored within +/-2 on Windows, SRW waits, spinning critical sections, and a lost-wakeup fix in WakeAllConditionVariable. Every lane run this session (c4750-c4793) already used this code; c4793 with the series files: opening movie 30.2/s, 0 FATAL. Other hosts only record priorities (srw.h falls back to the standard library; kernel32_sync.cpp passes a Linux syntax check). Other files that differ between `lanes/coverage-swarc` and the series are older in the lane (advapi32.cpp, kernel32_file.cpp, ucrt_stdio.cpp, sse.cpp, runtime.h comment, no user32_desktop.cpp), except com.cpp/com.h (Kimi's pending patches): nothing else to land, but lane exes lack those series features |
| B16 | Rare boot hang: frames keep presenting (black) but the game never opens its first VBF file; the log stops after `[sead][info]seadlay coordinate right-hand!` | 2 of about 25 dev-port launches on 12-15 (c4812, c4841; both `cheat/start2.sh`, right after the previous run on another port was stopped; c4812 still black at 485 s). Not reproduced in 25 straight launches: `coverage-run/agent-heap/bootloop.sh` (same port, 5 s gap, c4850-c4855), `bootloop2.sh` (new port, no gap, c4860-c4864, c4880-c4885) and `bootret.sh` (one Return at boot frames 300-1200, as start2.sh does, c4890-c4895). Both hangs followed a run of 7-8 minutes that ended in a stop; the short loops do not. A direct test (c4900 ran 7 min and was stopped, c4901 launched at once on a new port) booted normally | **Open.** Next: run `bootloop2.sh` (it runs `hotprof` on the first hung process and writes `agent-heap/hang-<run>`) until one hangs, then read which thread waits on what. A healthy boot logs `[mods] ... menu_command.bin` within about 45 s |
| B17 | Release build from the patch series registered `OpenDesktopA`, `CloseDesktop` and `SwitchDesktop` twice (patch 0057 in `user32_input.cpp` and the later `user32_desktop.cpp`); duplicate HLE registration is fatal at boot. Lane exes did not show it because their SwARc trees differed from the series | supersampling agent, clean `git am` of 0001-0063 (2026-12-16) | **Fixed** SwARc 0064 removes the 0057 copies; `git am` of 64 patches gives tree 5b3cb92 (matches `release/dependencies.json`). Lesson: test-boot an exe built from the clean series after every patch landing, not only lane exes |
| B18 | Render Scale took over the Config row of Display Buffer (Double/Triple), so Triple Buffer cannot be chosen in the menu and a saved Triple loads as Double. Other languages show the English label | render-scale menu work 2026-12-16 (`analysis/re-2026-12-10/render-scale.md`) | **Fixed 2026-12-16 (branch cfgrows).** Render Scale has its own row and Display Buffer is original again; new rows come from `src/config_rows.cpp` (`analysis/config-menu-rows.md`). Other languages still show English labels for the new rows |
| B19 | The Renderer row reuses Config slot 4, the Display Adapter row (greyed on single-GPU PCs), so adapter choice is gone from the menu; dual-GPU laptops cannot pick the GPU there | config rows work 2026-12-16 (`analysis/config-menu-rows.md`) | **Fixed** (12-16): on PCs with more than one GPU the Renderer row lists each API on each GPU and writes the game's DeviceID/LUID settings (`analysis/config-menu-rows.md`, "GPU choice"). All 24 slots are in use, so the rows share slot 4. Not verified on a real two-GPU PC |
| B20 | Renderer = vulkan saved from the Config menu (or the ini) with no DXVK DLLs beside the exe made the next boot fatal | config rows test 2026-12-16 | **Fixed.** `src/config_rows.cpp` checks for `dxvk_d3d11.dll`/`dxvk_dxgi.dll` (FFXII_DXVK_DIR, `<exe>/dxvk`, exe dir) and falls back to d3d11 with a log line; an explicit `--renderer vulkan` still fails loudly. Verified: run c5461 boots to the field. The row keeps showing Vulkan, the saved choice. Also verified there: the FPS Overlay row switches the overlay off live |

Waiting on kimi (owns the files): `coverage-run/reports/static-1210/` com-lifetime, map-nooverwrite and texture-override patches touch com.cpp/d3d11.cpp and are not in the series. **Landed 2026-12-15 as SwARc patches 0062 (com-lifetime + map-nooverwrite) and 0063 (texture-override with the fix below), tree 45dcb88; series files match the tested lane exe.** Lane test 2026-12-15: com-lifetime and map-nooverwrite apply cleanly; texture-override needs `patch -F3` and, on top of map-nooverwrite, its `DxvkMapping{...}` at the non-discard map site must pass `false` for the new `persistent` field before `RowPitch` (narrowing error otherwise). With that, the lane exe boots to the title on d3d11 and vulkan and loads a save into the field on vulkan (flags 0x41), 0 FATAL (`win-kimi3-d3d/vk/field.log`). Texture overrides at the title on d3d11: `FFXII_TEX_DUMP` wrote 155 DDS files; loading them unchanged through `FFXII_TEX_LOAD` replaced 154 textures with the frame stats unchanged (25.8% lit), and loading byte-inverted copies replaced 153 and changed the frame (59.0% lit), 0 FATAL (`win-kimi3-texdump/texload/texinv.log`). In the field (save load, d3d11): 370 dumped, 368 inverted copies replaced, field frame mean RGB 35/33/24 -> 78/74/58, both runs in the field, 0 FATAL (`win-kimi3-fdump/finv.log`).

## Coverage gaps (not known bugs)

Story triggers that are not on map load (touch/talk/called-by-name), boss wins, bestiary/chain counters, bazaar, hunts,
leader switch input, in-battle party swap: see coverage-audit.md rows marked open. Close them only after the bugs above.

## Parked

(none yet)

### Parked: memory grows at each area load (working set never drops)

Static report: `coverage-run/reports/static-1210/memory-audit.md` (issue 1 blamed the guest heap never returning pages).
Tried 12-15: on every guest-heap free of 256 KiB or more, `MEM_RESET` the pages the free makes wholly free (`GuestHeap::Free`).
A/B soak, same build, two games side by side (`coverage-run/agent-heap/soak.sh`, warps 213 -> 122 -> 213 -> 0FD -> 122):
c4760 (reset on) 1.38 -> 2.81 GB working set, c4761 (`RECOMP_HEAP_NO_RESET=1`) 1.54 -> 2.81 GB, equal at every step; 0 FATAL. Reverted.
So the growth is not large heap blocks being freed. Next lead: instrument before fixing: log guest `VirtualAlloc`/`VirtualFree`
sizes, heap segment count, small-chunk count and host D3D11 resource bytes at each area load, and see which one tracks the
+700 MB first-visit step. The patch is kept in the scratchpad only; it is easy to redo from this description.
Measured 12-15 (c4762, `agent-heap/memsplit.exe <pid>`, guest arena 0x20000000000 + 128 GiB vs the rest): the growth is all inside
the guest arena: commit 1047 -> 2223 MB and resident 760 -> 1940 MB over the warps, while host-side memory stays flat (1.6-1.9 GB
commit, 0.55-0.65 GB resident). Resident tracks commit, and a repeat visit adds little (213 again: +32 MB). So the game itself
keeps more live data per new area (a cache), not a recomp leak. Lower priority; a retail working-set reading of the same warps
would settle it.

### Ultrawide (21:9 / 32:9): live facts, 12-15 (c4763, `coverage-run/agent-heap/uw.sh`, `--settings keep`)

Static plan: `coverage-run/reports/static-1210/ultrawide.md`. With Resolution=2560*1080 and ScreenMode=SM_BORDERLESS:
the display manager (`*0x1F82D18`) runs mode 2 at the desktop size 3840x2160 and writes that back to the Resolution
setting (S+4 = 0x0F000870); the mode list has 21 entries (1280x720 .. 4096x2160, only 59/60 Hz modes, no 21:9 mode on this
16:9 monitor), index 15. `[cfg+0] = 0`, so display aspect is always 16:9 and the UI uses uiScaleX = 1.
Consequences on a 21:9 desktop (not testable here; this PC has a 16:9 4K monitor): borderless renders 3440x1440 with a
16:9 UI stretched across it; fullscreen only offers 21:9 modes the monitor lists at 59/60 Hz.
Next: hook 0x1DD120 (display aspect) to return w/h of the back buffer, then fix the fade quad 0x1D8B20 (static note) and
check FMV; verify on a 21:9 desktop or a 21:9 window (`ScreenMode=SM_WINDOW`, `WindowSize=2560*1080`).
21:9 window check, 12-16 (c5478, WindowSize=1720*720 windowed, `--settings keep`, field from save 029): `[cfg]` = 1,
mode 1720x720. The 3D view is Hor+ (wider, not stretched) and the HUD (minimap, party list) stays an unstretched,
centred 16:9 column. A warp's fade to black and white fade-in both covered the full width (frames 0.25 s apart), so
the 0x1D8B20 centre-only quad does not show on map changes. Still unchecked: FMV and cutscene framing at 21:9.
Fix 12-15 (`src/overrides.cpp`, entry hook 0x1DD120; `FFXII_ASPECT=retail` turns it off): the display aspect is width/height of
the current mode in every screen mode, not only windowed. Checked: 21:9 window uiScaleX 0.75 (same as retail's windowed path,
c4765), 4K borderless 1.0 (c4766), 0 FATAL. The case it changes (borderless/fullscreen on a 21:9 or 16:10 screen) needs such a
screen to verify.
Fade fix 12-15 (entry hook 0x1D8B20, same switch): the screen-fade quad spans the full width (x = +-1) instead of
+-uiScaleX. Checked by calling 0x1D8B20 from a Luau hook in a 21:9 window: x = +-1.000 with the fix, +-0.750 with
`FFXII_ASPECT=retail`, y = +-1 in both, 0 FATAL (c4769/c4770). FMV check 12-15 (c4779/c4780, `coverage-run/agent-heap/mv.sh`, New Game opening movie in a 2560x1080 window, frame
columns measured, not viewed): the movie covers columns 320-2239, a centred 1920-wide 16:9 picture with black side bars,
with and without the fix. No movie change needed.
