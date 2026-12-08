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

## Real-field A/B

Two initial attempts used an isolated SwARc base that predated the current working runtime. PIDs 55544 and 67524 exited before the dev port answered and before any log content was written. They produced no gameplay evidence.

For the successful comparison, a separate SwARc worktree mirrored the current shared working state and then applied patch `0053`. The same patched executable, save, and settings were used twice, changing only `RECOMP_SSE_CVT_SOFT=1` in the control. Both reached player position `(421.65,0,157.18)` and ran 60-second `hotprof` samples with no FATAL or Unimplemented line. Native PID 6084; soft-conversion control PID 55192.

Thread identities are confirmed by `f_006106A0` (render loop) and `f_0022A770` (field handler) on their inclusive stacks:

| Thread | Native CPU | Soft-conversion CPU | Difference |
|---|---:|---:|---:|
| Render | 29.3% of a core | 35.6% | **17.7% less** |
| Game | 24.4% of a core | 26.2% | **6.9% less** |

Conversion-leaf samples on the game thread also move as expected: `CvtToI32Ool` 2 native / 5 control; `softfloat_roundToI32` 0 / 8; `f32_to_i32` 0 / 4; `CvtToI64Ool` 0 / 2; `CvtToDqOol` 0 / 1. Small leaf counts are directional evidence, not precise per-function costs.

This supports a real-field CPU improvement. It is not an FPS measurement, and the mixed C2 paths remain relevant. No generated objects or shared SwARc files were changed.

## Battle A/B

Two further runs used the same current-state patched executable and the confirmed Inner Ward `fight2` route. Both executed action `0x96` (Attack) before a 60-second profile, had no FATAL or Unimplemented line, and changed only `RECOMP_SSE_CVT_SOFT=1` in the control. Native PID 65124; control PID 51664.

Thread identities are confirmed by `f_0022A770` (field/game handler) and `f_006106A0` (render loop):

| Thread | Native CPU | Soft-conversion CPU |
|---|---:|---:|
| Game | 24.3% of a core | 17.1% |
| Render | 29.9% of a core | 19.4% |

Unlike the field A/B, the native run uses more CPU on both threads. The control's SoftFloat leaf counts are again higher (`CvtToI32Ool`, `softfloat_roundToI32`, `f32_to_i32`, and `CvtToDqOol` appear), so the mode switch has the expected path effect.

However, the achieved sampler rates also differ sharply: 156 Hz native versus 114 Hz control, with the sampler using 25.5% versus 36.6% of a core. Machine contention therefore changed between captures. This battle result is inconclusive-to-unfavorable and does not establish a patch-caused regression or a general speedup. It cancels any simple claim that the field percentages apply to combat.

## Review guidance

The patch has exact lazy-mode semantics, a modest full-oracle improvement, and a favorable real-field A/B. Keep the mixed C2 and battle results visible. Repeat field and battle timing under equal low machine load before considering the more invasive inline variant that rebuilds generated objects.
