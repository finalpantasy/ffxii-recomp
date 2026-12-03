# Comparing the recomp against retail (plan, 2026-11-29)

Sections 1-6 are the 11-29 plan; the dated sections at the end record what
has run since. It is the plan for checking gameplay parity
between `ffxii_recomp` and the retail Steam game (`FFXII_TZA.exe` 1.0.4.0, the
owner's own install at `E:/SteamLibrary/steamapps/common/FINAL FANTASY XII THE
ZODIAC AGE/x64`). Every retail run needs the owner's go-ahead first; section 6
lists the runs in the order to ask for them.

Short version: drive both games with the same keyboard script, keep retail
read-only (posted window messages in, `ReadProcessMemory` and save files out),
and compare game state and files first, pixels second. Battle damage cannot be
matched hit for hit in live play because the RNG runs every frame; it is
checked against retail machine code in the test harness instead (section 3,
C2).

## Ground rules

- Retail is launched by the Steam client, never directly and never with a
  `steam_appid.txt`. The exe, its DLLs and the VBF are not changed. No
  debugger is attached (the exe imports `IsDebuggerPresent`, and attaching
  would be close to anti-tamper territory anyway).
- Retail runs on the hidden EmberGhost desktop, muted, at BelowNormal, one
  heavy process at a time, killed by PID. Recomp and retail never run at the
  same time.
- The owner's real save folder
  (`Documents/My Games/FINAL FANTASY XII THE ZODIAC AGE/<steam id>/`) is
  backed up before the first retail run and restored after the last. It holds
  51 saves and `steam_autocloud.vdf`; `FFXII_000` there is the real autosave.
- Retail logs, captures and save copies stay under `A:/AI/ffxii-win/run/retail/`
  and out of git.

## 1. Running retail windowless and muted

### What was checked (static, 2026-11-29)

- Steam app id 595520 (`appmanifest_595520.acf`).
- The exe imports `steam_api64.dll` `SteamAPI_RestartAppIfNecessary` and
  `SteamAPI_Init`. Started outside Steam, it most likely asks Steam to start it
  again, and Steam would start it on the visible desktop. The PE has no
  protection section (`FEASIBILITY.md`), so Steam's launch is the only gate.
- The ghost launcher (`~/.claude/skills/ghost-godot/ghost_launch.py`) starts
  its child with `CreateProcessW(..., lpEnvironment=NULL, ...)`, so the child
  inherits the caller's environment, including the `SteamAppId`/`SteamGameId`
  variables Steam sets for a game it launches. It also puts the child in a job
  object with a memory cap and releases any cursor clip the game sets.
- The recomp already renders through the system `d3d11.dll` on EmberGhost
  (`win-boot2.log`), so a D3D11 swap chain on that desktop works. Retail uses
  the same API.

### Route: Steam launch options with the ghost launcher as wrapper

1. Owner sets the game's Steam launch options to
   `python -I C:/Users/<user>/.claude/skills/ghost-godot/ghost_launch.py %command%`
   (exact form to confirm; Steam on Windows passes `%command%` to a wrapper),
   and turns the Steam overlay off for this game.
2. A new `build/run/run-retail.sh <tag> <script> <secs>` writes the retail
   `GameSetting.ini` (same values as the recomp run's: 800x600 windowed,
   `FrameLimit` 30 or 60, MSAA off and the rest of the run file), sets
   `GHOST_PIDFILE`, starts `steam.exe -applaunch 595520`, waits for the pid
   file, sets BelowNormal, starts the input driver (section 2) and kills the
   game by PID at the time limit.
3. First check: the game window appears on EmberGhost and nothing appears on
   the owner's screen except Steam's own brief "launching" notice, which may
   still show.

Rejected routes:
- Starting `FFXII_TZA.exe` directly through the ghost launcher: the restart
  check would hand the launch back to Steam (visible desktop).
- `steam_appid.txt` in the game folder: it exists to skip the
  launch-through-Steam check, so it is out under the anti-tamper rule.
- Running a second Steam client on EmberGhost: only one Steam instance can run,
  so this would mean closing the owner's Steam.

### Muting

Audio is not per desktop: a game on EmberGhost is audible. Options, owner's
pick:
1. The wrapper mutes the game's audio session (`ISimpleAudioVolume::SetMute`)
   as soon as the session appears. The boot logos are probably silent, but
   this has to be verified on the first run with output on a device nobody
   listens to.
2. Windows "App volume and device preferences": set `FFXII_TZA.exe` output to
   an unused device (a monitor's HDMI audio, for example) or to 0. Windows
   keeps the choice per exe. This is a system setting; the owner sets it.

Option 2 is safer because it holds from the first sample. Option 1 is the
backup for any run where option 2 is missing.

### Save folder and account side effects

- Retail writes `GameSetting.ini` and autosaves into the real save folder, and
  Steam Cloud syncs both. Turn Steam Cloud off for this game during the
  retail runs (owner), back the folder up, restore it afterwards.
- Retail runs add playtime and can unlock achievements on the owner's account.
  Scenes chosen here are early or already-cleared ones, so new achievements
  are unlikely but possible.

## 2. Driving the same input in both

The recomp's scripted keyboard input reaches the game as `WM_KEYDOWN`/`WM_KEYUP`
messages (SwARc `user32_window.cpp`), and retail imports no
`GetAsyncKeyState`, `GetKeyState`, `GetKeyboardState` or raw-input functions.
So retail almost certainly reads the keyboard through its window procedure
too, and an outside process can post the same messages.

Plan:
- New tool `tools/retail_drive.py`: finds the game window with
  `EnumDesktopWindows` on EmberGhost, reads the same script format as
  `FFXII_TEST_INPUT` (keyboard lines only) and posts the keys with
  `PostMessageW`. Scan codes and repeat bits must match what SwARc sends.
- Closed-loop conditions (`wait talk`, `near`, `walkto`, `free`, `busy`,
  `advance`, `skipto`) read retail memory with `ReadProcessMemory` at
  `module base + (VA - 0x120000)`. The exe has a `.reloc` section, so the base
  is read at run time, never assumed. The condition table (VA, type, test)
  lives in one file that both the recomp's `RegisterTestCondition` code and the
  driver read, so the two cannot drift apart.
- `walkto` steers with the left stick in the recomp. The retail driver steers
  with WASD instead; use WASD in the recomp too for every comparison script, so
  both games get identical input.
- Timed lines count from the first presented frame in the recomp and from the
  window's appearance in retail. Timed lines only start a script; everything
  after that waits on a condition, because load times differ.

Not known until the first run: whether retail ignores keys while its window is
not the foreground window (it never is on EmberGhost). If it does, the
fallbacks are an XInput proxy DLL (`xinput9_1_0.dll` placed next to the exe,
serving scripted pad states; it adds a file but changes nothing in the game)
or the ViGEmBus virtual pad driver (a system driver install). Both are owner
decisions. The `xinput1_3.dll` already in the x64 folder is a Microsoft
redistributable (9.18.944.0, dated 2026-11-19); the exe imports
`XINPUT9_1_0.dll`, so it is unused. Leave it.

## 3. What to compare

Ranked by cost and how exact the answer is.

### A. Exact and cheap: no RNG involved

A1. **Save round trip.** Load save 009 (it loads at a Leviathan save crystal)
in both, open the crystal, save to a spare slot, quit. Decrypt both files:
load the retail-written file in the recomp with `RECOMP_CRYPT_DUMP` and run
`tools/save_images.py`. Diff the two 353,936-byte images. Expected
differences: playtime and any clock fields (`analysis/formats/save.md`).
Anything else is a parity bug in load, normalization or save code. This needs
no memory reading and no capture, so it should be the first comparison.

A2. **Derived stats after load.** After the same save loads, read both
40-record character tables (VA 0x2166480 and 0x21B290C, 0x1C8 bytes each) and
compare. The cached Attack, Defense, Magick Resist and evade bytes (+0x36 to
+0x3D) are computed by game code at load. Repeat on 3-4 saves from different
chapters.

A3. **Static screens.** Title screen, the Status screen per character and the
Equip screen, captured once the screen is still. With the same `GameSetting.ini`,
the same D3D11 runtime and the same DXBC shaders, these should match pixel for
pixel; any difference is worth reading.

### B. Scripted scenes, compared at markers

B1. **Save-load cutscene.** Save 030 loads straight into the refinery
cutscene (`load2.txt`). At each subtitle change, record the tick counter, the
event flags (0x2E0FA0) and the story value (save block +0x200), and capture a
frame. Compare the tick count at each marker and the end of the scene. A
difference in ticks is a timing parity bug; a difference in the captured frame
at the same marker points at render or animation code.

B2. **Closed-loop walk.** From the Inner Ward save, walk a fixed WASD route
(`gameplay-fortress.txt` style, rewritten as WASD). Sample the player position
once per tick count; compare positions as floats and arrival tick counts.

B3. **Frame rate.** Repeat B1 in the recomp at `--fps 120` and 165 and compare
tick counts and marker positions against retail at 60. Retail has no rate
above 60, so this is the only retail reference for the high-rate work.

### C. Battle

C1. **Live battles.** The RNG 0x3D8E50 is drawn 45-52 times a second even
outside battle (`analysis/parity-open-sites.md`), and posted input lands on a
slightly different frame in each run. So the same battle will not give the
same hits in both games. Live comparison is therefore statistical: the same
attacker hits the same enemy 30 or more times; compare minimum, maximum and
mean damage, and check that every value lies inside the formula's range.

C2. **Damage formula against retail machine code.** The lift test harness
already runs every instruction form of the exe natively and lifted
(`lift_int64`, `lift_sse64`). Extend it to whole pure functions: map the retail
image from the owner's install as data, call the damage, stat-recompute and
RNG-step functions natively with chosen inputs (attacker and target records,
RNG state), call the lifted versions with the same inputs, and compare outputs
and memory writes. This gives exact damage parity without lining up the RNG,
needs no Steam and no game run, and runs in seconds. First step: find the
damage function and its inputs by static reading.

C2 result (2026-11-29). `tests/c2_func_test.cpp`, target `ffxii_c2_test`
(Windows build only, not built by default: `ninja -C build ffxii_c2_test`).
It links the same lifted objects as `ffxii_recomp` and maps the retail exe by
hand twice: natively at 0x120000 and in a guest arena, the same bytes at the
same addresses. Each trial fills a heap (0x3100000) and the stack (0x3500000)
with random data in which most 8-byte words are heap pointers, runs the
function natively, then lifted from the same registers, and compares all 16
general registers, XMM0-15, MXCSR, DF and every page either side wrote (write
watch). `.bss` gets the same kind of fill once per run. A trial that faults
or runs over 200 ms natively is skipped; one that then faults, times out or
differs lifted is a mismatch. Every import slot points at an int3 page, so
trials that call an import (memcpy included) are skipped. `--seed S --trial K`
reruns one trial, `--exact-sse-flags` turns lazy SSE flags off, `--coverage`
single-steps the native runs and counts the instructions they executed, and
`--sabotage VA` flips one input byte on the lifted side to show that a
difference is caught.

```
ffxii_c2_test --exe <FFXII_TZA.exe> --trials 3200 [--exact-sse-flags] 3D8E50 2FEF30
3D8E50: 3200 compared, 0 mismatches, 0 skipped (native fault or timeout), ...
2FEF30: 2994 compared, 0 mismatches, 206 skipped (native fault or timeout), ...
PASSED
```

Both SSE modes give the same counts. `--sabotage 1EF93E8` (the RNG state)
gives 20 mismatches in 20 trials. In 1,000 trials the compared runs executed
144 distinct instructions in 3 functions for 0x3D8E50 (with 0x36D930), and
770 in 10 functions for 0x2FEF30.

- 0x3D8E50, the RNG step: xmm0, the state 0x1EF93E8 (the boot seed 4537.0f,
  small integers as floats, or random bits) and the enable flag 0x22D9138
  set per trial. 0x36D930 runs on both sides; no stub was needed.
- 0x2FEF30, the equipment and level stat recompute (`analysis/formats/save.md`):
  the record (+8), `out` and `equip` arguments, the party table walked by
  0x236820 (count 0x208E6A0, records from 0x208E688) and the seven data-table
  headers it reads (globals 0x2EBF040 to 0x2EBF150, entry size at +8, offset
  at +0xC from the base 0x1F83530) are set per trial. All 38 direct calls in
  its lifted body use the dead-flags path (patch 0041). It has no XMM values
  in locals, so patch 0040 is not exercised there.
- The damage function was not found. A static scan finds 220 direct calls to
  0x3D8E50 in 49 functions, all between 0x3D8190 and 0x54E040 (effects code,
  per C3); none is a damage formula. Battle damage probably draws from
  another RNG.

Sweep: 431 functions sampled at random from `functions.tsv` (100 trials
each) plus the 49 callers of 0x3D8E50 (300 each). 268 and 46 of them had
compared trials (10,162 and 2,004); 19 and 17 of those have XMM-clean call
sites in their lifted bodies (55 and 289 sites), so patch 0040 is exercised
there. No lifter bug was found. The differences seen, none of them a lifter
bug:

- 0x7EF790 (vector normalization): last-bit differences in the stored
  vectors and xmm1. It uses `rsqrtps`, which SwARc computes as the correctly
  rounded 1/sqrt(x) on every host, by design (`x86/sse.h`), so retail's
  hardware approximation differs. This is a real retail-vs-recomp difference
  in the last bits of such results; the per-instruction oracle skips these
  forms for the same reason.
- 0x3333D0 and 0x3E4240: AF at return, left undefined by a final `shl`. Flags
  are not preserved across a Win64 call, so only DF is compared; other flag
  differences are counted.
- 0x874C10, 0x86C000, 0x690110: gs-relative (TEB, TLS) reads. The native run
  reads this host thread's TEB, which the lifted side cannot share, so those
  trials are skipped as not comparable.

Not covered: code reached only through imports, TLS, or data that the random
fill does not reach (most trials of deep call trees fault natively and are
skipped).

Full sweep (2026-12-01): every non-thunk function in `functions.tsv` (34,368),
20 trials each, in chunks of 1,000 (logs in `A:/AI/ffxii-win/run/c2sweep/`).
33,037 functions ran, with 165,389 compared trials. **It found one lifter
bug.** In lazy SSE mode (the game's default), `sse::Comi` wrote ZF/PF/CF
through asm flag outputs (`"=@ccc"`). In large lifted functions MSYS2 clang
23 scheduled a flag-clobbering `xor` between the `ucomiss` and the branch,
so at 0x3F8156 (`comiss xmm0, [1.0]; jae`) the jump was always taken.
4.5e-37 compared as not below 1.0, and the function returned early. Exact
and soft SSE passed. SwARc patch 0043 computes the flags with plain C
comparisons, which clang lowers to the same `ucomiss` plus branch (checked
in the object code). After the fix, 0x3F8140 and 0x3AD830 match. The lifted
side of 0x26E350, 0x3208C0 and 0x32CF50 no longer stops on a #DE fault at
0x233086/0x2330A1, where a wrong branch had led to a divide. SSE oracles
pass in all three modes (6,589 forms, 0 failed). The game exe needs a
rebuild to pick the fix up; any lazy `comiss`/`ucomiss` branch could have
been affected.

The remaining differences are by design or are test limits:

- 0x16F080, 0x172580, 0x172680, 0x809458: CPUID feature probes and dispatch
  choices. The recomp reports its own CPU feature set, not the host's.
- 0x80893C: the CRT `__isa_available` setup. The XGETBV/feature result
  differs for the same reason.
- What the CPUID difference changes (static reading, 2026-12-03): the recomp
  reports an AMD family 16h CPU with SSE4.2 and no AVX (SwARc `Cpuid64`),
  while retail on the owner's CPU sees AVX2. 0x172580 (with 0x16F080 and
  0x172680, all called from one init at 0x16E136) picks function pointers for
  the movie codec's integer DSP: 0x2F974F8 on SSSE3 (claimed, so the same
  pick) and 0x2F974F0 on AVX2 (0x179320 SSE2 against 0x179360 AVX2, both an
  integer variance `sse - sum*sum >> 8`), so the result is the same either
  way. The CRT level `__isa_available` (0x1F44858) is 2 in the recomp (set at
  0x80959E from the SSE4.2 bit) and at least 2 in retail; all 14 readers test
  `isa >= 2` to choose the auto-vectorized loop, so both take the same loops.
  None of them reaches FMA or AVX code. No game path depends on the
  difference, so the CPUID answer stays fixed.
- 0x7EF630, 0x7EF790: `rsqrtps` (see above). SwARc patch 0045 now runs
  `rcpps`/`rsqrtps` and their scalar forms as the host instruction on x86-64
  hosts, so the result is what retail computes on the same CPU;
  `RECOMP_EXACT_RCP=1` keeps the correctly rounded result (the same on every
  host, which cross-machine determinism such as online co-op would need). Both
  functions then match: 0 mismatches in 80 compared trials.
- 0x36A850: two trials crash the test process during the native run, before
  the lifted side starts. This is a harness limit, not a lifted difference.
- The full rerun with patches 0043 and 0044 (all 33,367 listed functions,
  0x36A850 left out) showed only the CPUID/XGETBV functions above and one
  `rsqrtps` trial each in 0x7EF630 and 0x7EF790.
- 0x125850, 0x12595A (a SIMD pixel filter, likely the movie decoder): the
  lifted run was over 10x slower and hit the 2,000 ms limit. The integer SIMD
  helpers (`pmullw`, `paddsw`, `punpck*`, `pack*`, shifts, `pmulh*`) were
  per-lane loops that stay scalar under `-fno-slp-vectorize`. SwARc patch
  0044 runs them as SSE2 on x86-64 hosts. Both functions now finish and
  match, a rerun of sweep chunk `aa` shows only the CPUID differences, and
  the oracles pass in all three modes.

C3. Before C1, read how 0x3D8E50 is seeded (static). If it is seeded from the
clock at boot, C1 stays statistical. If battle damage draws from a separate
stream seeded at battle start, exact live comparison becomes possible and C1
should be redone that way.

C3 result (static, 2026-11-29). The effects RNG 0x3D8E50 (220
direct call sites, all in effects code 0x3D8190-0x54E040 per the C2 sweep, so
not the battle damage RNG, which is still to be found; LCG candidates with
0x41C64E6D sit in 0x317ED0-0x328370) is a shift register whose state is the float at 0x1EF93E8,
used while the flag 0x22D9138 is set. The init 0x259180 (called once from
0x22A0B0, which the startup code 0x17D4C0 calls) sets the state, and a twin at
0x22D92E0, to the constant 0x458DC800 (4537.0f), and sets the flag to 1. So the
seed is fixed, not taken from the clock. The only other writer is 0x44BAC0
(called from 0x2F4197): it reseeds the state from an int at +0x458 of the
record in r14, converted to float, and at 0x44C700 puts the saved state back.
The game's own MT19937 at 0x1F7F600 is seeded from `_time64` and `clock`
(0x15BCF0), but only 0x1946E0 draws from it (random sin/cos directions), so it
does not touch damage. The MT at 0x863BF0 uses the default seed 5489 and has
one caller.

A second RNG is a three-step LCG (x*0x41C64E6D+0x3039, 31-bit result) with
its state at 0x22C256C. Its only seeder 0x328D80 is called from 0x2342F0 with
a counter at 0x208E6B0 that 0x2342F0 increments on every call. It is drawn by
0x328370 (23 call sites, all in 0x234AF0-0x236xxx) and inline in 0x317ED0,
0x3183D0-0x318820 and 0x319530. This seed is not taken from the clock either.
Which RNG the damage formula uses is still open; a hook that counts calls to
0x328370 and 0x3D8E50 during one battle would settle it.

Consequence: the RNG position is the number of draws since boot, and draws run
every frame (45-52 a second on save 009), so two runs drift apart as soon as
their frame counts differ. C1 stays statistical. It can be made exact: at the
start of a battle, read retail's 0x1EF93E8 (ReadProcessMemory) and write the
same value into the recomp from a Luau hook. After that, both games draw the
same sequence as long as they draw the same number of times per frame, which
is the parity being checked.

### D. Timing

Compare tick counts, never wall time: load times depend on the disk and the
build. Useful: ticks from save load to field
control, cutscene length in ticks, and frame pacing at 30 and 60 fps (present
intervals). Boot time to the title is a sanity number only.

## 4. Capturing frames from retail

The recomp writes frames itself (`FFXII_DUMP_FRAMES`). For retail, in order:
1. `PrintWindow(hwnd, PW_RENDERFULLCONTENT)` from the driver, which runs on
   EmberGhost. It is not known whether this returns D3D11 content on a desktop
   that is never shown; check it once on the title screen.
2. Windows.Graphics.Capture on the window: same open question.
3. A `dxgi.dll` proxy next to the exe that copies the back buffer at present.
   This adds a file to the game folder and code to the retail process; owner
   decision. It is also the only way to capture a specific frame instead of
   whatever is on screen when the driver asks.

If only 1 or 2 work, use pixel comparison only on still screens (A3) and on
markers that hold for several frames (B1). State values remain the main
observable either way.

## 5. What is not possible

- Frame-exact replay of retail. Retail has no input recording, no frame step
  and no way to load our Luau mods or `FFXII_TEST_INPUT` scripts, and posted
  input arrives on whatever frame is current. Long stretches will diverge
  wherever the RNG matters (enemy AI, drops, damage, idle animations).
- Hooks, probes or Luau in retail. Retail is observed from outside only, plus
  the optional proxy DLLs above if the owner allows them.
- A retail reference above 60 fps.
- Running retail without the Steam client, from a modified exe, or with a
  debugger attached.
- Pixel comparison of moving gameplay. Frames are captured at different game
  moments in the two runs, so only still screens and held markers compare.
- Audio comparison while muted. A per-process WASAPI loopback capture might
  still record the game's output under option 1 of the muting section, but
  that is unverified and not part of this plan.
- Comparison against WSL/lavapipe runs. Use the Windows GPU build only.

## 6. Runs to ask the owner for, in order

Each line is one short run (about 2-3 minutes), sequential, nothing else heavy
running.
1. Retail boot to the title on EmberGhost through the Steam wrapper, output
   muted by the chosen option. Checks: window on EmberGhost, no sound, module
   base read, one `PrintWindow` capture, one posted Return press reaches the
   menu.
2. Retail: load save 009, save to a spare slot (A1). Recomp: the same.
   Diff the images.
3. Character tables and Status screens after load on 3-4 saves (A2, A3), both
   games.
4. Refinery cutscene markers (B1), both games, then the recomp at 120 and 165.

C2 needs no retail run and can start at any time.

## Open questions for the owner

1. Steam launch options for the wrapper, overlay off and Steam Cloud off for
   this game during the runs: may we, or will you set them? Recommend: you set
   them; they are account settings.
2. Muting: unused output device per app (option 2) or wrapper mute (option 1)?
   Recommend option 2.
3. Proxy DLLs next to the retail exe (XInput for input, DXGI for capture), only
   if posted keys or `PrintWindow` fail: allowed? Recommend: decide after run 1.

## First retail run (2026-11-29, owner approved everything)

Set up:
- Steam was shut down, `userdata/<account>/config/localconfig.vdf` got a
  `LaunchOptions` line for app 595520 pointing at
  `build/run/retail-wrap.cmd %command%` (forward slashes; backslashes in a vdf
  value need doubling and Steam cuts the value at the first bad escape) and
  `OverlayAppEnable 0`, then Steam was started again. Backup of the old file:
  `A:/AI/ffxii-win/run/retail/localconfig.vdf.bak`. Save folder backup:
  `A:/AI/ffxii-win/run/retail/save-backup/`.
- `build/run/retail-wrap.cmd` calls the ghost launcher; `build/run/mute_app.ps1
  <pid>` mutes every audio session of the game process (COM, no extra
  modules); `tools/retail_probe.py` lists the ghost desktop's windows, posts
  keys, captures and reads retail memory.
- A retail `GameSetting.ini` (the recomp run's values without DeviceID and
  LUID, `FrameLimit=60`) is now in the retail save folder.

Results:
- `steam.exe -applaunch 595520` starts retail through the wrapper. The game
  window (`PhyreFrameworkClass`, 548x437, not the 800x600 asked for) is on
  EmberGhost, the process ran at BelowNormal and the mute helper reported 52
  session mutes. Nothing appeared on the visible desktop in the run; the
  Steam "launching" notice was not checked. Killed by PID afterwards, no save
  files changed (`FFXII_000` still dated 2024-03-30).
- Retail loads at its preferred base 0x120000, so recomp guest VAs read
  directly with `ReadProcessMemory` (`retail_probe.py read <va> <len>`). The
  frame-limit flag at 0x1F82E38 read 1, so the 60 fps setting was applied.
- `PrintWindow` (flags 0, 1, 2, 3) returns a white client area with the title
  bar only, so it does not capture the D3D11 swap chain on the hidden desktop.
  Windows.Graphics.Capture is untried; the DXGI proxy is now the likely route.
- Posted `WM_KEYDOWN` Return, Space and Escape (with and without activation
  messages) did not visibly change anything: the save block stayed empty and
  the flags at 0x215F1C0 did not change. Either retail ignores input while its
  window is inactive, or it was not on a screen that reacts. This is unresolved
  because there is no screen to look at; a memory word that shows the title
  menu state would settle it (not found yet).
- 0x2E0FA0 is a function (flags are ORed from 0x215F1C0..0x215F200), not a
  data address.

Title menu input word (2026-11-30, recomp runs `tcur`, `tcur2`, `tcur3`, script
`build/run/input/titlecursor.txt`, guest `.data` snapshots at 40, 46, 52 and 60 s):
- The title menu ignores the keyboard arrows: with `key Down`/`key Up` the
  cursor stayed on Load Game in every dumped frame. The pad D-pad moves it
  (Load, Trial Mode, Credits, then three ups to New Game, seen in the frames).
- The dword at 0x1FD36B4 read 0, 1, 2, 5 with the D-pad (one count per
  accepted move: 1 + 1 + 3) and stayed 0 in both keyboard runs. It is the
  check for whether input reaches retail, which loads at the same VAs.
- No `.data` word holds the cursor index itself (no 1, 2, 3, 0 match), so the
  menu object is on the heap. The qword at 0x1FD36A0 (next to the counter)
  looks like a heap pointer, possibly to that object; not checked.
- Consequence for the retail key test: posting arrow keys could never have
  moved this menu, so it shows nothing about whether retail reads posted
  messages. Retail input needs the pad, which means the XInput proxy.

Retail pad input (2026-12-01): `tools/retail/xinput_proxy.c`, built as
`XINPUT9_1_0.dll` and placed next to `FFXII_TZA.exe`.
- Build: `clang -O2 -shared -o XINPUT9_1_0.dll tools/retail/xinput_proxy.c
  -static-libgcc -Wl,--kill-at -lole32 -loleaut32 -luuid -ldxguid -luser32`
  (MSYS2 UCRT64).
- Without `ffxii_pad.txt` next to it, every call goes to the system
  `xinput1_4.dll` and nothing else changes, so the owner's controller works.
  Remove the script after each run.
- With the script: pad 0 plays it (`<t> <button> <hold>`, `<t> lstick x y
  <hold>`, `<t> peek <va> <len>`, times from DLL load), and `ffxii_pad.log`
  logs each call, button change and peek. Peeks read guest VAs from inside
  the process, which replaces `retail_probe.py read`.
- The XInput DLL alone gave no polls. Retail builds its XInput pad object
  (vtable 0x1CB2678, constructor 0x792CB0, poll at slot 5 = 0x7A2140) only
  from its DirectInput `EnumDevices` callback 0x797690, and only when the
  WMI check 0x797AD0 (the DirectX SDK's IsXInputDevice) finds a
  Win32_PNPEntity DeviceID with `IG_` and the device's VID/PID. The proxy
  redirects the exe's import slots for `DirectInput8Create` (the game asks
  for IDirectInput8A, so the A `EnumDevices` is wrapped and lists one extra
  Xbox 360 pad), `CoCreateInstance` (WbemLocator only) and
  `CoSetProxyBlanket`; game code is unchanged. Retail then polls XInput
  about 60 times a second from about 4 s.
- Polled input was still dropped: after each poll, 0x7A2229 compares
  `GetForegroundWindow` with the game window (0x2EA5248) and skips the pad
  when they differ, which on the hidden desktop is always. Its
  `GetForegroundWindow` returns the game's own top-level window when the real
  foreground window belongs to another process.
- Mute: the proxy mutes this process's audio sessions on every active output
  device every 50 ms from DLL load (first session muted at 1.1 s), and the
  launcher's `mute_app.ps1` loop starts as soon as `game.pid` appears.
- Result (run 3, script `A:/AI/ffxii-win/run/retail/pad-titledown.txt`, log
  `pad-titledown.log`): Down every 4 s from 20 s to 88 s; 0x1FD36B4 went
  0 at 10 s, 1 at 22 s, and up by one per press to 0x12 (18 presses) at
  90 s. Retail accepted every press, the first one 20 s after DLL load, so it
  was on the title menu by then. The recomp needs about 40 s to the title.

A2, derived stats after load (2026-12-03): the owner's Steam save `FFXII_000`
(the only save in the retail folder) loaded in both. Retail took pad B every
4 s from 20 s and 288 peeks at 100 s and 130 s (`A:/AI/ffxii-win/run/retail/pad-a2.txt`,
log `pad-a2.log`); the recomp loaded it alone with `loadonly.txt` and its
memory was read at 120 s and 150 s. Both 40-record character tables
(0x2166480 and 0x21B290C, 18,240 bytes each) are byte-identical between retail
and the recomp, and each side read the same at both times.

Retail runs clip the owner's mouse (2026-12-03): while the retail run was up,
the owner's cursor was clipped (`ClipCursor`) to a 533x400 box at the top left
of his visible screen, about the size of the retail window, although the game
was started on the hidden desktop through `retail-wrap.cmd` and ghost_launch.
Another session released it. Do not start retail again until the owner says
so; any retail tool must first stop the game from clipping the cursor (for
example by redirecting `ClipCursor` in the XInput proxy) and be checked.

B3, refinery cutscene at 60 and 120 fps (recomp only, 2026-12-03): save 030
(the newest in `A:/AI/ffxii-win/run/data`) loaded with `cutmark.txt`, which
waits for the title flags (`wait flags 339f43`) and presses Return only while
they hold (`skipto ... notflags 339f43`, new conditions in `src/probe.cpp`), so
no press lands in the scene. Ticks between 2E0FA0 flag changes after the load
starts (`win-cutb60.log`, `win-cutc120.log`):

| step | 60 fps | 120 fps |
|---|---|---|
| 0x139203 -> 0x139b43 (load) | 79 | 173 |
| 0x139b43 -> 0x139203 | 243 | 392 |
| 0x139203 -> 0x1bb203 | 25 | 24 |
| 0x1bb203 -> 0x13b203 (the cutscene) | 6,894 | 6,924 |
| 0x13b203 -> 0x339203 (field load, control) | 316 | 1,072 |

The cutscene itself matches within 0.4%. The steps that load files differ, but
the 120 fps run ran at 3-12 fps there because the machine was loaded, and those
steps are bound by load speed. Rerun both at low machine load before treating
the load-step gap as a parity bug.


## Closed-loop queue on both sides (2026-12-03, lane `retail`)

Both games now play the same pad script, counted in XInput polls of pad 0
(one per frame) instead of seconds, and wait on guest memory instead of
fixed times:
- Retail: `tools/retail/xinput_proxy.c` reads `>` lines from `ffxii_pad.txt`
  (the old timed lines still work).
- Recomp: `tools/retail/queue.luau`, a Luau mod hooking the lifted import
  stub 0x861EA2 (XInputGetState; the pad poll 0x7A2140 calls it at 0x7A21C0
  with ecx = user, rdx = state). After the original it ORs the queue's
  buttons into `wButtons` (+4) and bumps `dwPacketNumber`. No rebuild: any
  existing exe with Luau mods runs it. The FFXII_TEST_INPUT script needs one
  pad line (`9999 pad a 0.1`) so the virtual pad is plugged in.
- `tools/retail/make_queue_mod.sh <queue> <mods dir>` wraps a queue file into
  that mod; `tools/retail/run_recomp.sh <tag> <queue> [secs]` runs the recomp
  through ghost_launch (hidden desktop, muted, BelowNormal, killed by PID)
  in `A:/AI/ffxii-win/lanes/retail-run`; `tools/retail/run_retail.sh <tag>
  <queue> [secs]` is the retail twin (refuses to start if FFXII_TZA is
  already running, launches only through Steam `-applaunch 595520` and the
  `retail-wrap` launch option, removes `ffxii_pad.txt` on every exit).
- Queue lines (same parser and same log lines on both sides):
  `> idle <polls>`, `> until <button> <va> <size> <op> <value> [hold 9]
  [gap 90] [max 60]` (press until the value holds; each step's first press
  waits 6 released polls so it never merges with the previous step's press),
  `> wait <va> <size> <op> <value> [timeout]`, `> peek <va> <len>` (any
  length, logged in 256-byte `peek <VA>: hex` lines), `> peekp <va> <off>
  <len>` (through a pointer), `> mark <name>` (starts a snapshot), `> stick
  <lx> <ly> <polls>`. Ops: eq, ne, ge, lt, inc. Values without `0x` are
  decimal.
- `tools/retail/peekdiff` (Go): `peekdiff <retail log> <recomp log>` prints the
  step results side by side and, per snapshot, the byte ranges that differ.
- An offline harness (a fake game that counts Down presses from poll 400)
  checked the proxy's queue before any game run; it found the merged-press
  bug fixed above.

Queues: `tools/retail/queues/title.txt` (18 Down then 5 Up on the title menu,
each step `until` 0x1FD36B4 reaches its count, snapshots of 0x1FD3680..+0x80
and of the object at [0x1FD36A0]) and `tools/retail/queues/load.txt` (B until
the story value 0x2164480 is set, then the whole save block and both
character tables at two times).

Recomp results (exe `ffxii_recomp-hostrcp.exe`, run data
`A:/AI/ffxii-win/lanes/retail-run/data`: the same 51 Steam saves as the retail
save folder, byte for byte, and the retail `GameSetting.ini` with
`FrameLimit=60`; other lanes kept the machine busy, so no timing is claimed):
- Title (`logs/rc-title2.log`): the first Down was taken on the 4th try, at
  poll 612; each of the other 22 steps took exactly one press, 15 polls
  apart, and the counter ended at 23 (0x17). The `.data` words around it
  changed from all zero to 0x1FD3680 = 1, 0x1FD3684 = 2, 0x1FD3688 = a heap
  pointer; 0x1FD36B0 stayed 4. The 256 bytes at [0x1FD36A0] did not change,
  so that object is not the menu.
- Load (`logs/rc-load1.log`): 4 B presses from the title loaded the save the
  Load list starts on: story 1270 (0x4F6), map 0x17C (ene_a02). Both
  character tables (0x2166480 and 0x21B290C, 40 x 0x1C8 bytes each) were
  identical at polls 1992 and 2592.

A2 cross-check: the recomp half of `load.txt` (51 saves in the folder, the
Load list starts on `FFXII_000`) agrees with the retail `pad-a2` dump at 130 s
in all 36,480 bytes of both tables (`peekdiff`, retail log copied to
`A:/AI/ffxii-win/lanes/retail-run/logs/rt-a2-otherchat.log`), the same result
as the A2 paragraph above, now through the closed-loop queue.

Owner input blocked in compare runs (2026-12-03, after the cursor clip): when
`ffxii_pad.txt` is present the proxy also redirects the exe's `ClipCursor`
(slot 0x8C28A8) and `SetCursorPos` (0x8C28B8) to no-ops that return TRUE, and
`SetWindowsHookExW` (0x8C2858) returns a dummy handle for `WH_KEYBOARD_LL` and
`WH_MOUSE_LL` (other hook types pass and are logged); `UnhookWindowsHookEx`
(0x8C2850) accepts the dummy. Static check: the exe calls them only through
those slots (`call [slot]` at 0x799564, 0x79959C, 0x79EDB6 for ClipCursor,
0x7A04B4 for SetCursorPos, 0x79926F and 0x7995E6 for the hooks, from the
generated code) and holds each name once, in its import table, so no
`GetProcAddress` path bypasses the redirect. `tools/retail/tests/
input_block_test.c` loads the proxy into a test exe with the same imports and
checks that the four slots point into the proxy before calling them; the real
clip rectangle and cursor position did not change. Not covered: a clip set by
another module in the process (Steam overlay is off; DXGI does not clip). The
built DLL (SHA-256 3e37ec16...aafb2) is in `A:/AI/ffxii-win/lanes/retail-run`;
`run_retail.sh` copies it into the game folder, where it stays (without
`ffxii_pad.txt` it passes everything to the system XInput).

### Retail run `tl1` (2026-12-03, one run, owner approved)

Queue `tools/retail/queues/title_load.txt`: the title half (first Down until
0x1FD36B4 moves, 17 more Downs, then 18 Ups, each until the counter reaches its
count) and then `load.txt` in the same launch. Retail started through Steam and
`retail-wrap` (ghost_launch, hidden desktop), muted by the proxy, PID 210000,
killed by PID after `q done` at 57 s of queue time.

Mouse safety:
- `tools/retail/clip_watch.c` (built as `clip_watch.exe` in the run folder)
  ran alongside: every 250 ms it compares `GetClipCursor` with the virtual
  screen (-2560,0 to 5120,1440) and would kill the game by PID and release the
  clip on any difference. Result: 286 polls over 76 s, never clipped (exit 0,
  `logs/rt-tl1-clipwatch.log`). A check after the run: unclipped.
- Proxy log: 10 `cursor:` lines in the first 1.7 s, the game's
  `ClipCursor(rect)` and `SetCursorPos(411, 328)` five times each, all blocked
  (the proxy logs the first five of each). No `hook:` line: the game did not
  call `SetWindowsHookExW` in this run.
- After the run: `ffxii_pad.txt` gone, no FFXII_TZA.exe running.

Comparison (`peekdiff logs/rt-tl1.log logs/rc-tl1.log`, recomp exe
`ffxii_recomp-hostrcp.exe`, same 51 saves and `GameSetting.ini`):
- Title input: **37 of 37 step results equal, at the same polls.** Both took
  the first Down on the 4th press at poll 612; every later step took one press,
  15 polls apart, up to counter 36 at poll 1137. The load took 2 B presses on
  both and set story 1270 (0x4F6), map 0x17C at poll 1371.
- Save block: at poll 2571 (`snap1`, 1,200 polls after the load) **all 353,936
  bytes of 0x2164280 are identical**, playtime included (it counts frames, and
  both sides ran the same polls). The only differences in that snapshot are two
  heap pointers at 0x1FD36A0 and 0x1FD36A8 (low dwords differ, expected).
- Character tables: retail `snap2` (poll 3171) against recomp `rc-load1`
  `snap2` (poll 2592, same save and same relative time): 36,488 bytes, 0 differ.
  The recomp `tl1` run did not reach its own `snap2`: after `snap1` its game
  ran only 382 more polls in 300 s (load1 ran 600 in about 10 s), with no
  fatal; cause not found (other lanes loaded the machine; the 354 KB peek
  runs inside the XInput hook on both runs).
- One open mismatch: at `title-end` (poll 1197) the recomp has 0x1FD3680 = 1,
  0x1FD3684 = 2 and a heap pointer at 0x1FD3688, while retail still has zeros
  there; at `title-first-accepted` (poll 612) both were zero. These words sit
  next to the title counter; what writes them is not known yet.

Correction (2026-12-03, later): the Load list does not start on `FFXII_000`.
Its cursor starts on the newest save, the refinery autosave (story 1270, map
0x17C), shown as an unnumbered row between 010 and 011; `tl1`, `load1` and the
A2 cross-check above all loaded that save. Each Up or Down moves one row and
adds 1 to 0x1FD36B4 (`tools/retail/queues/explore_list.txt`): 2 Ups load
`FFXII_009` (story 970, map 0x36C, Dreadnought Leviathan, Brig No. 1), 9 Downs
`FFXII_019` (story 1360, map 0x193).

### The 0x1FD3680 mismatch and the slowdown: both from the recomp's window mode

Neither needed a retail run. `tl1`'s recomp half ran without
`FFXII_BACKGROUND=1`; with it (`run_recomp.sh` sets it since 33826bc), the
recomp's `title-end` has zeros at 0x1FD3680..0x1FD368B like retail
(`logs/rc-probe1.log`), and the run kept about 50 polls a second through both
snapshots (poll 2700 at 130 s, `q done` at poll 3171), so the stall after
`snap1` is not the 354 KB peek either: `load1` and `probe1` ran the same peek
without slowing.

What the words are: 0x20FF10 unpacks a 64-bit settings word, [0x1FC35D0] (or
[0x1FC35C8] when byte 0x1FC3601 is 0), into 0x1FD3668..0x1FD3684; 0x1FD3680 is
bit 16 and 0x1FD3684 bits 17 and up, and 0x1FD3688 is a block 0x20EB60 and
0x20F250 fill. The words are written by 0x20F3E0, 0x20FCA0 and 0x210560
(callers 0x8651D9 and 0x862D79). A probe on all seven functions
(`tools/retail/probes/settings_probe.luau`) saw the word go 0x70000, 0x51001,
0x1001 during boot. `tl1`'s recomp values (1, 2, pointer) are the unpacking of
0x51001: the recomp without `FFXII_BACKGROUND` runs a different window and
input setup (SDL relative mouse for `ClipCursor`), which sets those bits. Which
caller set them in that mode was not traced, since that mode is no longer used
for compare runs.

New queue features for the runs below, the same on both sides
(`tests/queue_test.c` covers them on the proxy):
- `> stick <lx> <ly> <polls>` holds the left stick for that many polls.
- op `inc`: the value minus its value at the step's first poll is at least n,
  so a step can wait for "one more" without knowing the count.
- `QUEUE_EXTRA=<file.luau>` (recomp only) appends a probe after the queue
  (`tools/retail/probes/`: `clock`, `state`, `focus`, `settings_probe`,
  `cursor_scan`, `cursor_scan_f`).

Field and save-crystal facts used by A1 (`tools/retail/probes/state.luau`):
- After the load, a "Load complete." box waits for a press; one A clears it
  and the field loads.
- 0x2647D0 returns the talk target from 0x209A2C0 (0 = nothing in range);
  from the `FFXII_009` start, 20 polls of stick north put Vaan in range of the
  save crystal (0x100012).
- At the crystal: B opens "Save your current game? Yes/No" (Yes preselected),
  B shows "You will not be able to leave this area easily...", B opens the
  save list after "Checking save data...", with the cursor on 010. 21 Downs
  reach 031 ("Unused file."), B asks "Create new save data...? Yes/No" with No
  preselected, so Up, then B. The recomp wrote `FFXII_031` (9,485 bytes, the
  size of 009) and changed no other file (`logs/rc-a1rc2.log`).
- The save-list cursor and scroll are not in `.data` (byte, u32 and f32 scans
  of 0x1DF0000..0x2F98000 over three Downs found only press counters), so the
  queue counts Downs, each confirmed by 0x1FD36B4.

New queue features since (both sides, `tests/queue_test.c`):
- `> stick <lx> <ly> <polls> <va> <size> <op> <value>` holds the stick until
  the condition holds, at most `<polls>`; a timeout is a failure.
- `> check` stops the queue (`check failed, queue stopped`, then `q done`) if
  any `until` with max > 1 gave up or any `wait` or conditional `stick` timed
  out since the start. Put one before every step that writes a save.

### Retail runs r1-r3 (2026-12-03, the owner's three approved runs)

All three: Steam `retail-wrap` and ghost_launch on the hidden desktop, proxy
muting the process and blocking `ClipCursor`/`SetCursorPos` (10 `cursor:`
lines each, `SetCursorPos(411, 328)` and `ClipCursor(rect)`), `clip_watch.exe`
alongside (exit 0, "never clipped" in all three), `ffxii_pad.txt` removed, no
`FFXII_TZA.exe` left, the clip rect afterwards the whole virtual screen, and
the retail save folder byte-identical to its backup after each run (sha list
`retail-saves-backup-1203b.sha`).

| run | queue | result |
|---|---|---|
| r1 | `a2_009_a1.txt` (A2 on 009, then A1) | 009 loads; A1: the fixed 20-poll stick did not reach the crystal (`wait 209A2C0` timed out); the queue had no `check` yet and pressed on, but nothing was saved |
| r2 | same, conditional stick and `check` | 300 polls of stick north, talk target still 0; `check failed, queue stopped` before any save step |
| r3 | `a2_029_diag.txt` (A2 on 029, stick diagnostics) | all 25 steps equal to the recomp; see below |

A2 results (`peekdiff.exe <retail log> <recomp log>`):
- 009, r1 vs r2 (retail against itself): 3 bytes differ in the 353,936-byte
  save block: 0x2164290 and its copy 0x2170C68 (play time, frames) and
  0x21B2DD8 (second character table, record 2 +0x13C). These vary run to run
  in retail, so they are not recomp errors.
- 009, r1 vs recomp `q009_a1`: the same 3 bytes. r2 vs recomp `q009b`: those
  plus 0x216429B (1C retail, 18 recomp), a run whose queue and timing differed
  (18 polls later); not seen in `q009_a1`, so not chased further.
- 029, r3 vs recomp `q029d`: 25 of 25 steps equal, "loaded" equal, snap1
  differs only in play time (0x2164290, 0x2170C68) and 0x21B3168 (2 bytes,
  record 4 +0x13C, the same field as 009's). A2 passes on 009 and 029.

Why A1 failed in retail: the field camera turns by itself. r3 peeked the
camera world matrix 0x20975A0 at four points 2-3 s apart: retail's first row
was different every time (x component 0.24, -0.22, -0.87, 0.60), the recomp's
did not change until the stick moved the party. Stick movement is camera
relative, so in retail the party walked in changing directions and never got
in range of the crystal; the recomp, with the same queue, reached a talk
target (0x100014) during stick north. The mouse is the cause: 0x7A0410
recentres the cursor with `SetCursorPos` and stores the centre at +0x178,
and 0x7A247F turns the camera by `GetCursorPos` minus that position. With
`SetCursorPos` blocked, the real cursor's offset from the centre arrived as a
mouse delta. The proxy now also redirects `GetCursorPos` to a virtual cursor,
frozen at the first real reading and moved only by the game's own
`SetCursorPos` (`tests/input_block_test.c` checks it: (1,1) after
`SetCursorPos(1,1)`, (411,328) after `(411,328)`, real cursor and clip rect
unchanged). Not yet verified in retail: that needs a fourth run.

The recomp slowdown: in `q029d` the recomp fell from about 50 polls a second
to 1-5 once the field loaded (poll 1590 at 89 s, 2400 at 287 s), before the
snap1 peek, while total machine load was 100% from other apps. Retail ran the
same queue at 60 polls a second. Polls are not frames, and movement follows
game time, so a slow recomp shifts timing but not the A2 results.

Steam launch option: Steam was running when the runs ended, so the
`retail-wrap` `LaunchOptions` line for 595520 is still in
`localconfig.vdf`. Restore, with Steam closed: delete only that line (the
11-29 backup had no `LaunchOptions` for 595520);
`retail-run/restore-launch-option.sh` does exactly that and refuses while
Steam runs.

### Retail run r4: A1 passes with the virtual cursor (2026-12-03, run 4, owner approved)

Same setup as r1-r3, with the virtual-cursor proxy (5527af9, DLL SHA-256
`fc00fbb0872e2dc0...`) and `a2_009_a1.txt` (camera peeks added around the
stick). The clip watcher exited 0 ("never clipped", 364 polls); the proxy
logged `GetCursorPos frozen at (0, 0)` (the real call reads 0,0 on the hidden
desktop), then blocked `SetCursorPos(411, 328)` and `ClipCursor(rect)`.
Afterwards: no `FFXII_TZA.exe`, no `ffxii_pad.txt`.

The stick reached the crystal after 17 polls (talk target 0x100012, the
same as the recomp), every `check` passed, and the queue ran to `saved` and
`after-save` (`q done` at poll 4816, 85 s). Retail wrote `FFXII_031`
(9,485 bytes, like the recomp's) and changed no other file. The file was
copied to `retail-run/a1/rt-r4-FFXII_031` and removed from the save folder,
which then matched its backup sha list again. (Steam was running and may
already have uploaded `FFXII_031` to Steam Cloud when the game exited.)

Compare: each 031 was put alone in a fresh recomp data folder
(`retail-run/a1dec-rt`, `a1dec-rc`) and read with `RECOMP_CRYPT_DUMP`;
`tools/save_images.py` inflated each to a 353,936-byte image. The recomp file
is `rc-a1rc2-FFXII_031` (an earlier recomp run of the same route). 23 bytes
differ, all in fields that hold time or depend on it:

| image offset (VA) | bytes | what |
|---|---|---|
| +0x00, +0xE200 | 4 + 4 | checksum, both copies |
| +0x10, +0xC9E8 (0x2164290, 0x2170C68) | 2 + 2 | play time (retail 0x2E3253, recomp 0x2E31D9) |
| +0x26CC, +0x4EB58 (0x216694C, 0x21B2DD8) | 2 + 2 | character record 2 +0x13C, both tables; varies between retail runs (r1 vs r2) |
| +0x7CC8, +0x54154 (0x216BF48, 0x21B83D4) | 3 + 3 | unknown 24-bit value, both copies (0x4C48C apart); retail 0xA4EE47, recomp 0xADA55B |
| +0x1B (0x216429B) | 1 | flag byte: 3A retail, 38 recomp (bit 1) |

So the save round trip writes the same game state in both, apart from play
time and three time-like fields. The last two rows have not been seen to
vary between two retail runs (that would need a second retail save); the
+0x1B byte also differed between two recomp runs (1C in `q009_a1`, 18 in
`q009b`), so it changes during play.

The recomp decrypt runs ended by themselves after 38-70 s with exit 1, after
the dump was written; with two at once under 100% machine load neither got
past the title in 7 minutes, so run them one at a time.

Steam launch option restored (2026-12-03, owner asked to close Steam):
`steam.exe -shutdown` closed it (no game was running), but a new Steam
started within minutes both times, with Explorer as its parent, not from
this lane. Right after the second shutdown, `restore-launch-option.sh`
removed only the `retail-wrap` LaunchOptions line (backup
`localconfig.vdf.before-restore-20261203-142432`). The Steam that started
7 s later read the edited file and rewrote it without the line, so app 595520
is back to no LaunchOptions, as in the 11-29 backup. Retail compare runs now
need the option set again.
