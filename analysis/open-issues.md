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
| B7 | End credits cannot be watched to the end inside the 10-minute run limit | c4720: credits at ~31 fps, frame 6170 -> 15274, process cap hit at 596 s, 0 FATAL | Test limit, not a bug. Next: read total (qword mgr+0x20) and position (mgr+0x18) once to compute the remaining time; ask the owner before any run over 10 min |
| B3 | Map 0x032 rbn_z01: grey frame, flags stuck 139603 | c4731: still flat grey (agent-triage/c4731-0x032.png), ticks advance 12842->13032, 0 FATAL, 159 s of B taps | **Parked**: may be an intended event backdrop (z-maps are event maps) entered out of story order. Next: retail compare of the same warp (lane/retail, xinput proxy) before any trace |
| B4 | Map 0x26A mrm_g01: scene, flags 139203 never change | c4731: cutscene renders correctly (party on the seal, letterboxed; c4731-0x26A.png), ticks advance | Not a recomp bug as far as seen: scene waits on a story trigger after an out-of-order warp. Moved to coverage |
| B5 | alc_c01 0x2F4: event 129FFF03 repeats every B tap, story stuck 3250 | c4731: plain warp loads to the field (flags 400) in 15 s | Clean on plain warp; the repeat was with story 3250 set. Retest only with the story save |
| B6 | Ending path: slow phase at flags 339203 ate the 595 s cap; credits/title never reached | audit rows 45-48, 55 | Retest with B1 fix (339203 = movie state) |

## Coverage gaps (not known bugs)

Story triggers that are not on map load (touch/talk/called-by-name), boss wins, bestiary/chain counters, bazaar, hunts,
leader switch input, in-battle party swap: see coverage-audit.md rows marked open. Close them only after the bugs above.

## Parked

(none yet)
