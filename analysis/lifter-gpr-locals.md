# GPR locals and where the remaining lifter overhead is (lifter lane, 2026-12-03)

## GPR promotion already exists

The task was to keep general-purpose registers and lazy EFLAGS in function locals instead of `Ctx`. Lifted functions already do that: `LIFT_ENTER` (SwARc `x86/lifted.h`) copies all 16 GPRs and the unpacked flags into locals at entry, and `LIFT_SPILL`/`LIFT_RELOAD` write them back and reload them only around calls, dispatch, HLE thunks and returns. Patch 0041 already drops the flag pack and unpack at the 176,913 direct calls whose flags are dead. The one part not done is the partial spill at calls (store only what the callee reads, reload only what it writes; item 2 of `A:/AI/ffxii-win/lab/patches/hotfn-analysis.md`). Its reload half was measured on 2026-11-29 (`nvkeep.md`) and came out within run noise, because clang already keeps most callee-saved values in host registers across the call.

## Where the host instructions actually go

The two hot functions named in the task, compiled alone with the project flags and MSYS2 clang 23 (`-O2 -fno-strict-aliasing -fnon-call-exceptions -fno-slp-vectorize`), counting host instructions in the function body:

| function | guest insns | host insns | stack spills | stack reloads | `Ctx` spill sites |
|---|---|---|---|---|---|
| f_00217150 (game thread, matrix math) | 265 | 11,130 | 147 | 472 | 1 (the return) |
| f_00628B40 (render thread, float copy loop) | 487 | 1,763 | 111 | 228 | 3 |

So `Ctx` traffic is not the cost there. Two things are:

1. **Every lazy SSE operation inlined the whole not-lazy path.** The `lz` overloads of `sse::Arith`, `Sqrt` and `MinMax` (`x86/sse_quiet.h`) expand at each site into: test `LZ`, the bare host instruction, then the quiet path (MXCSR check, a thread-local counter, per-lane NaN/denormal/zero classification of both inputs and the result) and a call to `ArithSlow`. Lifted code runs lazy by default, so only the first three host instructions ever execute, but the other ~40 sit between them, push live values out of registers (472 reloads in f_00217150) and fill the instruction cache. The lift has 477,864 `Arith(LZ` sites, 8,742 `MinMax(LZ` and 18 `Sqrt(LZ`.
2. **4- and 8-byte `sse::Ld`/`St` split the XMM locals.** `Ld` built the value with `memcpy` of 4 or 8 bytes into a zeroed `uint8_t[16]`, and `St` copied 4 or 8 bytes out. Mixed with whole 16-byte uses, clang's SROA cut the local into byte slices and kept the 12-byte upper slice in stack memory: in the f_00628B40 copy loop every `movss` load wrote `movl $0, 48(%rsp); movq $0, 40(%rsp)` and every `movaps` copied 4+8+4 bytes through that stack slot. The lift has 346,210 4-byte and 15,915 8-byte `Ld` sites, 242,811 4-byte and 18,421 8-byte `St` sites.

## Change (SwARc lane branch `lane/lifter`, `patches/swarc/lane-lifter-01-sse-lean-lazy.patch`)

- `sse_quiet.h`: the not-lazy half of each `lz` overload is now one cold out-of-line call, `ArithNotLazy`, `SqrtNotLazy` or `MinMaxNotLazy` (`sse.cpp`), which runs the same quiet path and then the slow path. Operands go by copy, as for `ArithSlow`, so the locals do not escape. Results are the same in both modes; `--exact-sse-flags` runs now pay a call per SSE operation.
- `sse.h`: on x86-64 hosts `Ld` of 4, 8 or 16 bytes and `St` of 4 or 8 bytes go through one whole `__m128i` (`_mm_cvtsi32_si128`, `_mm_cvtsi64_si128`, `_mm_cvtsi128_si32/64`), so a lifted `Xmm` local is only ever accessed whole and stays in a host register. Same bytes read and written as before.
- Off switches at build time (both header-only, so no relift): `-DSWARC_SSE_INLINE_QUIET=1` restores the inline expansion, `-DSWARC_SSE_BYTE_LDST=1` the byte copies. The lifter output is unchanged, so there is no lift-time switch; the generated code in `generated/full` is used as is.

Effect on the same two functions: f_00217150 11,130 -> 2,666 host instructions (reloads 472 -> 192); f_00628B40 1,763 -> 1,342, and its inner loop has no stack traffic for the XMM values any more. Whole build: the lifted objects shrink from 380 to 190 MB, the exe from 429 to 244 MB (`.text` 386.8 -> 201.7 MB).

## Checks

- SwARc ctest in WSL (`A:/AI/ffxii-win/lanes/lifter-wsl`, `ninja -k 0`; only the Windows-only `recomp_d3d11`/`recomp_dxgi` objects fail to build there, as before): 60 of 60, plus the two FFXII oracle tests below (62 in that tree).
- `lift_int64_test`: 35,949 forms, 0 failed. `lift_sse64_test 300`: 6,589 forms, 0 failed plain, with `RECOMP_SOFT_SSE=1` and with `LIFT_TEST_LAZY=1`.
- `ffxii_c2_test --trials 300` against retail machine code on 14 SSE-heavy and hot functions (0x4F7070, 0x4C8320, 0x4EF940, 0x4B1190, 0x217150, 0x628B40, 0x1E2AF0, 0x1E25F0, 0x2F5550, 0x2F4520, 0x5FD5F0, 0x7EF790, 0x3D8E50, 0x4ADD10): 795 compared trials, 0 mismatches, both with lazy flags and with `--exact-sse-flags` (which runs the new out-of-line path). The tool prints FAILED only because 0x4F7070, 0x4EF940, 0x4B1190 and 0x4ADD10 had no trial that ran natively with random inputs (0 compared).
- In game: `fight7-x.txt` at 120 fps from the Inner Ward save, 300 s, no fatal (`A:/AI/ffxii-win/lanes/lifter-run/win-sseNew1.log`).

## Timing

The machine was at 100% CPU from other lanes' builds and game runs for the whole session, so frame rates and sampler shares are not valid. The in-game pair taken at that load (`win-sseNew1.log` with the new exe, `win-sseBase1.log` with `A:/AI/ffxii-win/ffxii_recomp-hostrcp.exe`) ran 28.5 and 15.7 fps with 422 and 59 sampler rounds; the numbers are not comparable and are not used.

Instead, `ffxii_c2_test --bench` (new option, `tests/c2_func_test.cpp`) times only the lifted call with `QueryThreadCycleTime`, which counts the thread's own cycles and not the time other processes hold the core. Inputs are identical for both builds (seed 1, 2,000 trials, only trials that ran natively and compared are counted). Each lifted call follows the native run of the same function and a guest-memory reset, so these are cold-cache calls, where code size matters most.

- new: `A:/AI/ffxii-win/lanes/lifter-build/ffxii_c2_test.exe` (this patch).
- base: `A:/AI/ffxii-win/lanes/lifter-build-base/ffxii_c2_test.exe`, the same lane source with both off switches for the runtime, linked with the main tree's generated objects (built from SwARc 863d8e6 headers, the code the off switches restore; a full lane rebuild of the 360 generated files would have taken hours at this load).
- Three alternated rounds (new, base, new, base, ...), BelowNormal, machine load 100% in every round. Logs: `A:/AI/ffxii-win/lanes/lifter-build/bench/` (`bench.log`, `new-N.txt`, `base-N.txt`). Round new-1 stopped after 0x7EF790 without an error (killed from outside); a separate rerun of the missing functions (`new-1b.txt`) completed with PASSED and is not in the means.

Mean cycles per lifted call, 3 rounds each (2 for 0x217150 and 0x628B40 in the new build):

| function | compared calls | base | new | change |
|---|---|---|---|---|
| 0x1E25F0 | 25 | 35,686 | 15,468 | -57% |
| 0x1E2AF0 | 113 | 29,526 | 17,568 | -40% |
| 0x7EF790 | 491 | 47,995 | 31,627 | -34% |
| 0x217150 | 230 | 21,488 | 15,706 | -27% |
| 0x2F4520 | 884 | 16,586 | 13,172 | -21% |
| 0x4C8320 | 374 | 20,016 | 16,983 | -15% |
| 0x3D8E50 | 2,000 | 19,953 | 17,978 | -10% |
| 0x2F5550 | 75 | 18,709 | 17,290 | -8% |
| 0x5FD5F0 | 965 | 9,708 | 9,065 | -7% |
| 0x628B40 | 214 | 16,261 | 16,340 | 0% |

Round-to-round spread is about 5-10%, so every change of 15% or more is outside it. 0x628B40 does not move in a cold call; its gain (no stack traffic in the copy loop) needs a warm loop to show. All six runs: 0 mismatches against retail.

Not measured: per-thread game-code ms per frame in game, which needs a machine below about 60% load. Command for the next quiet window: `A:/AI/ffxii-win/lanes/lifter-run/ab.sh sseNew2 A:/AI/ffxii-win/lanes/lifter-build/bin/ffxii_recomp.exe`, then the same with `A:/AI/ffxii-win/ffxii_recomp-hostrcp.exe`, and `tools/gamems.sh <tag>` on each.

## Dead flags at rets and tail calls

The lifter already has this (patch 0041, `FlagsNp::DeadRet`, `DeadTail`, `DeadDispatchTail`), but the default lift reaches 0 rets and 0 tail calls (`lift_report.txt`: "flagsnp sites: calls 353826, ... rets 0, tail calls 0"). Two conservative assumptions keep it off: project wrappers and weak entries (address-immediate and data-pointer candidates) are assumed to read flags, and a single live indirect site then closes the resume gate for every ret. With `SWARC_FLAGSNP_TRUST_WRAPPERS=1 SWARC_FLAGSNP_ASSUME_WEAK_NOREAD=1` the earlier lab lift reached 40,705 rets, 14,573 tail calls and 694 dispatch tails (`A:/AI/ffxii-win/lab/patches/flagsnp.md`). Turning those on needs a relift, a full rebuild and a runtime check of setjmp/longjmp and EH paths; not done in this lane. Flag writes overwritten later in the same block need no lifter work: flags are unpacked locals, and clang already deletes dead stores to them; only the pack at a spill keeps them alive.
