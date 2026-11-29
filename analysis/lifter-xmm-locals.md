# XMM registers in locals (2026-11-26)

## What changed

The lifter kept general registers in locals already (`LIFT_ENTER`, `LIFT_SPILL`, `LIFT_RELOAD` in SwARc `x86/lifted.h`), but every XMM access went through `c.xmm[N]`. Guest memory stores go through a `uint8_t*`, which may alias `c`, so clang reloaded XMM values from `Ctx` after each store.

SwARc `tools/lifter_x86/emit.cpp`, `Emitter::CacheXmm`, rewrites each finished function:

- `c.xmm[N]` becomes the local `XN`, declared after `LIFT_ENTER` and loaded from `c.xmm[N]`.
- After every `LIFT_SPILL;` the used locals are stored back to `c.xmm[]`, and after every `LIFT_RELOAD;` they are loaded again, so calls, dispatch and HLE thunks see the same state as before.
- `VZEROALL` now writes all 16 `c.xmm[]` slots through the same text, and `fxsave`/`fxrstor` spill and reload around the helper.
- `SWARC_NO_XMM_LOCALS=1` at lift time turns the pass off.

A local whose address reaches an out-of-line function counts as escaped, and clang then keeps it in memory. The out-of-line SSE helpers in `x86/sse.h` were renamed `...Ool` (`Cmp`, `Comi`, `Rsqrt`, the conversions, `HorizOp`, `AddSub`, `Round`, `Dp`, `Rcp`, `Cvtdq2ps`) and the old names are now `always_inline` wrappers that pass copies (`RECOMP_SSE_DS`). The slow paths in `sse_quiet.h` take copies the same way. `Comi` gained an inline path for the lazy-flags case: a native compare of the low lanes.

## Compiler crash

MSYS2 clang 23's SLP vectorizer crashes (access violation in the slp-vectorizer pass) on many lifted functions once XMM values live in locals: f_007422F0, f_007AF740, f_007651F0, f_0075D4E0, f_007DFBB0, f_007D3CB0 and more. The project `CMakeLists.txt` builds every `gen_*.cpp` with `-fno-slp-vectorize`. Turning it off only for the files that crashed was not enough.

## Result

A/B at `--fps 120`, Inner Ward save, `fight7.txt`, 300 s each, same data, run back to back:

| exe | busiest thread | second thread | fps |
|---|---|---|---|
| before (`ffxii_recomp-pre-xmmlocals.exe`, 414 MB) | 71% | 63% | 119.9 at 60 ticks/s, one dip to 55 |
| XMM locals (465 MB) | 63% | 48% | 119.9 at 60 ticks/s, one dip to 49 |

Busy shares come from the thread sampler over 150-210 s. Machine load was 36-97% (new) and 36-88% (old) from other work, so the busy shares are the comparison; both runs hold the cap outside the dips, and neither logged a fatal. Logs: `win-xlnew.log`, `win-xlold.log`.

## Lazy test in a local, inline alignment check (2026-11-26, later)

`quiet::Lazy(c)` (lazy flags on and the default MXCSR) read `c.mxcsr` and `g_lazy_flags` on every SSE operation, and guest stores through `B` may alias both, so clang reloaded them each time. `CacheXmm` now also keeps the test in a local `bool LZ` and calls `Arith`, `Sqrt`, `MinMax` and `Comi` through new overloads that take it first (549,943 call sites, 5,046 functions). LZ is set at entry, after every `LIFT_RELOAD` and after every `Ldmxcsr`. That is enough because MXCSR changes only in LDMXCSR and in calls, and every call ends in `LIFT_RELOAD`, which the cached GPRs already depend on. The FFXII code has no LDMXCSR at all.

`sse::CheckAligned`, the #GP check before each aligned 16-byte move (89,475 sites), was an out-of-line call that only tests four bits; it took 1.1% of the busiest thread by itself. It is now inline, with the failure in the cold `CheckAlignedFail`.

Checks (2026-11-27): SwARc ctest 59 of 59; `lift_int64_test` 35,949 forms, 0 failed; `lift_sse64_test 300` 6,589 forms, 0 failed both native and with `RECOMP_SOFT_SSE=1` (the soft run now takes about 2 minutes, not 10).

A/B at `FFXII_FPS=120`, `fight7-x.txt` from `data-iw-nv`, thread sampler over 150-210 s, machine load sampled every 2 s:

| Run | Machine load (mean) | Game thread | Render thread | fps mean (whole run) |
|---|---|---|---|---|
| LZ, pair 1 (`win-lzNew.log`) | 49% | 65% | 68% | 115 |
| XMM locals, pair 1 (`win-lzOld.log`) | 61% | 76% | 54% | 83 |
| XMM locals, pair 2 (`win-lzOld3.log`) | 35% | 65% | 60% | 114 |
| LZ, pair 2 (`win-lzNew2.log`) | 35% | 53% | 58% | 109 |

Pair 2 ran at the same machine load and is the clean comparison: the game thread (top items f_001E2AF0, f_001E25F0) fell from 65% to 53% busy; the render thread, about two thirds driver and system DLL time, barely moved. On the game thread `sse::` helpers fell from 2.2% to 1.0% of samples and `CheckAligned` (0.8%) is gone. The fps means include load screens and dips, so they do not separate the builds. Pair 1's baseline ran under heavier load and fell well below the cap. The baseline exe once crashed at boot with exit 139 just after loading `nvapi64.dll` (`win-lzOld2-bootcrash.log`) and booted normally on the rerun; that exe predates this change.

## Inline conversions (2026-11-28)

`CvtFloat` (cvtss2sd, cvtsd2ss, cvtps2pd, cvtpd2ps), `CvtIntToF` (cvtsi2ss/sd from 32 or 64 bits) and `Cvtdq2ps` now take `LZ` and run as the host instruction in lazy mode, which already guarantees round to nearest, every exception masked, no DAZ or FTZ, and the default host MXCSR. Out of lazy mode they still call the `...Ool` helpers. int32 to double (`Cvtsi2sd`) is exact, so it is inline in every mode. Sites: 12,452 `CvtFloat`, 3,479 `CvtIntToF`, 6,958 `Cvtdq2ps`. Checks: ctest 59 of 59, `lift_int64_test` and `lift_sse64_test 300` (native and soft) 0 failed.

A/B at 120 fps (`win-cvtNew.log`, `win-cvtOld.log` against the LZ exe): the machine was busy with other work (69% and 77% mean load), so the numbers are rough. The game thread was 72% busy at 118 fps mean against 76% at 107 fps, about 14% less work per frame, and its `sse::` helper samples fell from 1.4% to 0.2%. The render thread was 70% against 63%, mostly driver time. The remaining out-of-line conversions are `CvtToI32` and `CvtToI64` (11,409 and 2,186 sites).

## Oracle with lazy flags on (2026-11-28)

`lift_sse64_test` never turned `g_lazy_flags` on, so until now the oracle compared only the exact SSE path, not the lazy paths `ffxii_recomp` runs by default (inline `Arith`, `Sqrt`, `MinMax`, `Comi` and the conversions under `LZ`). SwARc's x64 test driver now takes `LIFT_TEST_LAZY=1`, which turns lazy flags on for every trial whose MXCSR has the default control (about a quarter to a third of trials) and leaves the six sticky exception bits out of the MXCSR compare, because lazy mode does not keep them by design. The first run without that mask reported `ucomiss` forms failing only on the sticky invalid bit. With it: `LIFT_TEST_LAZY=1 lift_sse64_test 300` passes 6,589 forms, 0 failed. Run it next to the plain and `RECOMP_SOFT_SSE=1` runs for every SSE change.

## Compare flags from the host (2026-11-28)

In lazy mode `Comi` (comiss, ucomiss, comisd, ucomisd) now runs `ucomiss` or `ucomisd` on the host and writes ZF, PF and CF straight from the host flags through asm flag outputs (`=@ccz`, `=@ccp`, `=@ccc`), instead of returning a 0-3 code that the emitted code turned back into three flags with a second compare and NaN tests. COMIS and UCOMIS differ only in raising invalid on a quiet NaN, which lazy mode masks and does not record, so one host instruction serves both. Out of lazy mode the exact `ComiOol` path still runs. In a scratch test the common `if (!(cf||zf))` consumer went from about 14 host instructions to 4. The relift rewrote all 63,319 sites (38,203 comiss, 21,280 ucomiss, 3,741 comisd, 95 ucomisd).

SwARc ba794da. Checks (`build/run/comi-checks.log`): ctest 59 of 59; `lift_int64_test` 35,949 forms, 0 failed; `lift_sse64_test 300` 6,589 forms, 0 failed native, with `LIFT_TEST_LAZY=1` and with `RECOMP_SOFT_SSE=1`. The Windows exe with it is `A:/AI/ffxii-win/ffxii_recomp-comi.exe` (symbols in `nm-comi.txt`).

A/B at 120 fps against `ffxii_recomp-heap.exe`, run back to back on 2026-11-28 (`win-comiA.log`, `win-heapA.log`, `fight7-x.txt`, sampler over 150-210 s):

| Run | Machine load | fps (150-210 s) | Game thread busy, system DLL share | Game-code ms per frame | Render thread ms per frame |
|---|---|---|---|---|---|
| Comi | 53% | 119.7 | 55.0%, 48.6% | 2.36 | 1.76 |
| Heap | 64% | 118.9 | 59.3%, 41.6% | 2.91 | 1.95 |

Game-code time per frame is busy share times the non-system share, divided by fps. The game thread did about 19% less work per frame; the lower machine load in the Comi run accounts for part of the render-thread difference. No fatal in either run.

## Possible follow-ups

- `CvtToI32` and `CvtToI64` have no inline fast path yet.

## cvt(t)ss2si / cvt(t)sd2si inline: not landed (2026-11-28)

Running the float-to-int conversions (13,595 sites) as the host instruction under `LZ` passed ctest 63 of 63 and all four oracles, but at 120 fps the game thread's non-system time per frame was 1.96 and 2.04 ms against 1.87 and 1.90 ms for the parity build, and `sse::` helpers were 0% of samples in every run. The conversions were not a measurable cost, so the change stays off the SwARc branch.

## XMM-clean calls (2026-11-29, SwARc patch 0040)

A function is XMM-clean when neither it nor anything it can call reads or writes an XMM register or MXCSR; the lifter finds 8,630 in FFXII (an independent Python check over the lift text found the same set). A direct call to one skips the store of the caller's XMM locals to `c.xmm[]` and the reload after it. An entry hook can read and write `c.xmm` in any function, so `SetEntryHook` sets `g_xmm_clean_unsafe` when the hooked function is clean, and every such call site then does the full store and reload. `RECOMP_XMMCLEAN_OFF=1` sets the flag at start (A/B on one exe); `SWARC_NO_XMMCLEAN=1` at lift time emits the old code.

Checks: ctest 63 of 63; SSE oracle plain, `LIFT_TEST_LAZY=1` and `RECOMP_SOFT_SSE=1` and the int oracle, 0 failed. A/B at 120 fps on one exe (`fight7-x.txt`, sampler 150-210 s), on and off alternated, both at the cap, no fatal. Game-code time per frame of the two busiest threads:

| run | machine load | thread A | thread B |
|---|---|---|---|
| on 1 | 58% | 2.97 ms | 4.53 ms |
| off 1 | 64% | 3.22 ms | 5.46 ms |
| on 2 | 47% | 2.66 ms | 3.90 ms |
| off 2 | 50% | 2.66 ms | 4.24 ms |

In the closest-load pair, thread B fell 8% and thread A did not change; pair 1 differs more but at unequal load. A Luau hook on the clean function 0x1A9930 (241 million calls, which turns the fast path off) ran with no fatal at 119.2 fps (`win-xcHook.log`). The exe is 445 MB (440 MB before).

## Dead flags at calls (2026-11-29, SwARc patch 0041)

Every call used to pack all six arithmetic flags into `c.eflags` before the call and unpack them after, so the last flag-setting instruction before a call had to compute every flag. `tools/lifter_x86/flagsnp.cpp` finds the direct calls after which nothing reads the flags before writing them (including what the callee reads at entry), and those calls use `LIFT_SPILL_NF`/`LIFT_RELOAD_NF`, which leave out the pack and unpack. The strict default treats project wrappers, entry hooks and weak entries as flag readers, so rets, tail calls and indirect calls keep the full spill. In the FFXII lift 176,913 of 186,405 direct calls have dead flags. `SWARC_NO_FLAGSNP=1` at lift time turns it off. The opt-in switches from the draft (`SWARC_FLAGSNP_TRUST_WRAPPERS`, `SWARC_FLAGSNP_ASSUME_WEAK_NOREAD`, which would also cover rets and tails) stay off: neither can be proved from the binary.

ctest and the oracles lift single forms and never run this whole-program pass, so the test is the game. A/B at 120 fps against the patch-0040 exe, alternated, no fatal, game-code time per frame of the two busiest threads:

| run | machine load | thread A | thread B |
|---|---|---|---|
| flagsnp 1 | 36% | 2.31 ms | 2.78 ms |
| 0040 1 | 76% | 2.51 ms | 3.41 ms |
| flagsnp 2 | 52% | 2.64 ms | 3.68 ms |
| 0040 2 | 55% | 2.84 ms | 4.10 ms |

At nearly equal load (pair 2) thread A fell 7% and thread B 10%. The exe shrank from 445 to 410 MB. Exe: `A:/AI/ffxii-win/ffxii_recomp-fnp.exe`.

## Callee-saved registers kept across calls: not landed (2026-11-29)

After a direct call to a callee that saves and restores every callee-saved GPR it writes (checked per function, spread backwards over the call graph), the draft reloaded only rax, rcx, rdx, rsp and r8-r11. In interleaved A/B runs at 120 fps the busiest thread stayed at 62-63% and the second at 48-49% against the current exe, within run noise, with no fatal. Draft and numbers: `A:/AI/ffxii-win/lab/patches/nvkeep.md`.

## Profile after the ramp fix (2026-11-29)

`ffxii_recomp-ramp.exe`, 120 fps, `fight7-x.txt`, samples 150-210 s: the two busy threads are 62% and 47% busy, both at the cap with no fatal (`win-prof1.log`). By module, most samples are ntdll waits (58% and 55%); game code is 32% of the render thread's samples and 44% of the game thread's. Nothing stands out: the top entries are `CallThunk` 3.2%, f_00628B40 2.7% and `LookupRaw` 2.1% (render), and f_001E2AF0 2.8% (a 4.7 KB function with 79 calls and no hot loop), f_005FD5F0 1.6% and f_002F4520 1.5% (game). The next speed gain needs a broad lifter change, not a single hot spot.

## Final boss stretch (2026-11-29, machine at 58-79% load from other work)

Checkpoint bhm_c01 at story 6750 (save 029) runs into bhm_d01 and the final boss fight. No fatal at 60, 120 or 165 fps. At 60 fps the game keeps 59.7 ticks/s by presenting only 34-56 frames a second (`win-ck-bhm60p.log`; wrong, corrected below: that log's `[frame_rate]` lines show 59.9 fps at 59.9 ticks/s); at 120 fps that stretch fell to 43-61 fps and 43-60 ticks/s (`win-ck-bhm3.log`); at 165 to 36-59 fps and 26-43 ticks/s (`win-ck-bhm165.log`). Sampled at 60 fps (120-180 s), neither busy thread is saturated (52% and 46%): the game thread spends 47% of its samples in ntdll and the render thread 60%, with only 4.4% in the NVIDIA driver. The threads wait on each other or on presentation rather than compute. Top lifted code: f_00217150 2.4%, f_004ADD10 1.9% (game); `LookupRaw` 3.6%, f_00628B40 3.5% (render). The load from other work makes these numbers unreliable; repeat at low load before acting on them.

Where the waits are (same stretch, 60 fps, `win-ck-bhm60p.log` samples and the `FFXII_IMPORT_STATS=1` census in `win-ck-bhmimp.log`): the game thread's ntdll time is 35% `ZwWaitForMultipleObjects` and the render thread's 49% `ZwWaitForSingleObject`. The game imports no WaitForMultipleObjects, so the game thread's wait comes from the guest sync layer (SwARc `kernel32_sync.cpp`: one global mutex and condition variable, winpthreads on MinGW). Imports per second: Sleep 328,128 and QueryPerformanceCounter 326,216 (the frame limiter's spin), Enter/LeaveCriticalSection 13,338, WaitForSingleObject 1,548, UpdateSubresource 56,000, OMSetBlendState 15,686, DrawIndexed 20,000, Map/Unmap 3,646. About 26 guest waits per frame. Open question: whether the shared condition variable (every signal wakes every waiter) adds wake latency to the game-to-render handoff. Next check: time each guest wait in the HLE at low machine load; do not change the sync layer before that.

Wait timing (2026-11-29, `FFXII_WAIT_STATS=1`, SwARc patch 0042, `win-ck-bhmwait.log`, same checkpoint at 60 fps, 54% machine load, no fatal): per guest call site of WaitForSingleObject/WaitForMultipleObjects the report gives waits, blocked time and the wake latency from the last signal to the waiter running. The busiest game-side wait is the event wrapper 0x5CD8B0 (return 0x5CD8BD) on thread 324: 60 waits a second, blocked 352 ms per second. The other threads with 60 or about 100 waits a second (return 0x863682, 0x8636CC, 0x7B6EB0, 0x7DD670) are blocked 95-99% of the time, so they are idle workers. Mean wake latency is 84-131 us at every site, so the shared condition variable adds at most about 6-8 ms per second across all waiters, under 1 ms per frame for the game thread; max spikes were 1.6-2.4 ms in the last report (10-30 ms in the earlier one, under load). The guest sync layer is not what holds this stretch below 60 fps; the 0x5CD8B0 wait is the game's own frame handoff. Left as is.

Correction and rerun (2026-11-29, `FFXII_SPEEDLOG=1`, `[frame_rate]` lines every 10 s, no fatal in any run): at 60 fps the stretch holds 59.9 fps and 59.9 ticks/s (`win-ck-bhm60p.log`; VSync off gives the same, `win-ck-bhmnovs.log`), so the "34-56 fps" above was a misreading. At 120 fps (60% machine load) it presents 72-106 fps and holds 58-60 ticks/s (`win-ck-bhm120s.log`). At 165 fps (45% load) it presents 65-126 fps and slows to 46-60 ticks/s (`win-ck-bhm165s.log`); the earlier 165 run at higher load gave 38-59 fps and 28-43 ticks/s. So this stretch is bound by frame cost at roughly 75-90 frame bodies a second on this machine under load: game speed holds at 120 and slows at 165, the documented slowdown below target (see the open catch-up question in `frame-timing.md`, "240 fps run").

Correction (2026-11-29, later): the runs `win-ck-bhmwait.log`, `win-ck-bhmnovs.log`, `win-ck-bhm120s.log` and `win-ck-bhm165s.log` never reached the boss stretch. Their map argument `30E` lacked `0x`, Luau rejected the checkpoint script ("Malformed number"), and save 029 loaded as saved, in map 0x215. So the wait timing, the VSync-off check and the 120/165 numbers above describe that area, not bhm_c01; the wake-latency result is a property of the sync layer and stands. Only `win-ck-bhm60p.log` and `win-ck-bhmimp.log` ran the boss checkpoint: 59.9 fps at 59.9 ticks/s at 60 fps. `checkpoint-sweep.sh` now adds `0x` to a bare map id and prints a warning when the hook did not run.

COM lookup index (2026-11-29, draft not landed): about half of the As-cache misses in the boss stretch went through the locked map, because the lock-free index had one slot per hash and the game publishes about 2,500 COM objects a second. 8-way buckets removed all of them, but an interleaved A/B at 120 fps showed no frame-rate gain at 37-65% machine load (103.3/103.0 and 106.1/98.2 fps, old/new). Patch and numbers: `A:/AI/ffxii-win/lab/patches/com8way.patch` and `.md`.
