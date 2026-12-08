# Kimi: lazy float-to-integer conversion fast path

Date: 2026-12-08. Lane: `kimi-lane`; isolated SwARc source: local `kimi-swarc` worktree.

## Change

`patches/swarc/0053-SSE-native-float-to-integer-conversions-under-lazy.patch` changes only `src/x86/sse.cpp`:

- `CvtToI32Ool` and `CvtToI64Ool` use host `cvt(t)ss2si` / `cvt(t)sd2si` under lazy flags.
- `CvtToDqOol` uses host `cvt(t)ps2dq` / `cvt(t)pd2dq` under lazy flags.
- Exact mode, `RECOMP_SOFT_SSE=1`, and non-default guest MXCSR retain SoftFloat.
- `RECOMP_SSE_CVT_SOFT=1` disables only these new paths for lazy-mode A/B checks.

Native SSE plus lazy flags imply nearest rounding, all exceptions masked, no DAZ/FTZ, and the default host MXCSR. The host gives the same rounding and integer-indefinite results. Lazy mode deliberately does not preserve sticky exception flags.

No header, emitter, generated source, or generated object changes are required. Existing 360 main generated objects were reused in the Windows checks. The older `lab/swarc-cvtint` inline scalar experiment was inspected but not cherry-picked; it required generated-code rebuilding and had not run the oracles.

## Correctness

The isolated WSL tree configured with its matching lane manifest and built the game-specific oracle binaries. Commands:

```bash
wsl -e bash -lc 'cd /mnt/a/AI/ffxii-win/lanes/kimi-wsl && ./lift_int64_test'
wsl -e bash -lc 'cd /mnt/a/AI/ffxii-win/lanes/kimi-wsl && ./lift_sse64_test 300'
wsl -e bash -lc 'cd /mnt/a/AI/ffxii-win/lanes/kimi-wsl && RECOMP_SOFT_SSE=1 ./lift_sse64_test 300'
wsl -e bash -lc 'cd /mnt/a/AI/ffxii-win/lanes/kimi-wsl && LIFT_TEST_LAZY=1 ./lift_sse64_test 300'
```

| Gate | Result |
|---|---|
| Integer | 35,949 forms, 10,780,669 checks, 0 failed |
| SSE plain | 6,589 forms, 1,960,881 checks, 0 failed |
| SSE soft | 6,589 forms, 1,960,881 checks, 0 failed |
| SSE lazy | 6,589 forms, 1,960,881 checks, 0 failed |

The original combined host task timed out after integer, plain, and soft had completed. Lazy was rerun alone and passed; no missing result is inferred from the timeout.

Windows `sse.cpp` also compiles with the project's normal flags. The patched C2 executable links with LLD against the unchanged generated objects. On 1,000 trials, `0x48AF70` has 1,000 compared and zero mismatches; `0x20F3E0` has 113 compared and zero mismatches, with 887 native-fault skips.

## Measurements

### Full lazy SSE oracle

Hyperfine, one run per binary, same 6,589 forms and 1,960,881 checks:

| Binary | Wall time |
|---|---:|
| Existing baseline `build/lifted/lift_sse64_test` | 115.995 s |
| Patched `kimi-wsl/lift_sse64_test` | 112.848 s |

Difference: **3.147 s, 2.71% faster**. This is a small single-run suite improvement, not game FPS evidence. Both outputs report zero failures.

### Isolated C2 A/B

The switch comparison uses the same patched executable, lazy mode, seed 1, 1,000 calls, and identical inputs. Three-run wall means are included, but the per-call cycle counter measures only the lifted call:

| Function | New native path cycles/call | `RECOMP_SSE_CVT_SOFT=1` cycles/call | Interpretation |
|---|---:|---:|---|
| `0x48AF70` | 15,217 | 15,254 | No meaningful difference |
| `0x20F3E0` | 56,784 | 50,213 | 13.1% slower on these random paths |

Wall means were 12.977 s native and 12.295 s soft-switch. The C2 inputs therefore do not demonstrate a win, and some comparable paths regress. They may not execute the target conversion sites; that is a coverage limitation, not an excuse to hide the slower result.

## Live validation limitation

Two attempts to launch the patched recomp for a real-field A/B used `ffxii-dev` on port 7770 with 300-second watchdogs. PIDs 55544 and 67524 exited before the dev port answered and before any log content was written. Both were already gone when stopped by their recorded PIDs. No gameplay, rendering, or FPS claim is made. The same executable's ordinary `--help` path and dynamic dependencies were checked successfully.

## Review guidance

Take the patch for its exact lazy-mode semantics and modest full-oracle improvement, with the C2 regression and absent live measurement visible. A follow-up should repeat the oracle timing for variance, profile real field/battle conversions when the launch harness works, and only then consider the more invasive inline variant that rebuilds generated objects.
