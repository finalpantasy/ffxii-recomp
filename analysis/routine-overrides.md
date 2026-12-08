# Routine overrides and the profiling loop

Started 2026-12-03. The loop has three steps: profile a scripted run, replace the hottest lifted
functions with hand-written C++, then check each replacement against retail and the lifted body.

## Profiling: tools/hotprof

`tools/hotprof` is a Rust sampling profiler; build it with
`cargo build --release`, target dir `A:/AI/ffxii-win/cargo-target`. It replaces the
scratch `ripsample.py`, which was lost with an old scratchpad, so the two could not be
timed on the same capture.

- Each second it reads every thread's CPU time with `GetThreadTimes` and samples only the
  threads that used over 2% of a core. Suspending an idle BelowNormal thread on a loaded
  machine waits for that thread's next time slice: the first version sampled all ~90 threads
  and managed one tick every 4.6 s.
- It suspends the thread, reads its context and walks the host stack with its own x64
  unwinder (`src/unwind.rs`). The unwinder reads each module's `.pdata` once and names system
  addresses from the module export tables. It does not use dbghelp.
- Per thread it ranks:
  - `leaf`: the function executing.
  - `owner`: the innermost lifted `f_XXXXXXXX` on the stack, so runtime helpers and
    D3D calls count toward their game caller.
  - `incl`: every lifted function on the stack.
- Wait samples (`Nt*Wait*`, `Delay`, `Remove`) count as idle.

`tools/profile_run.sh <tag> <script> <delay> <secs> [run-secs] [ENV=..]` runs the recomp
through `build/run/run-win.sh` (hidden desktop, muted, BelowNormal) and samples it. It writes
`A:/AI/ffxii-win/run/prof-<tag>.txt` (demangled) and `.tsv`, with the machine load at the start
and end of sampling.

### First profile (2026-12-03, `prof-fight1`, `fight7.txt` from the Inner Ward save, `--fps 120`)

The machine was at 100% load from other sessions, so CPU % and fps from this run are not
valid. The rankings within each thread are what count.

- Sampling: 180 Hz, 10,794 ticks over 60 s, 31.6% of one core.
- Game thread: 60% of a core. The profile is flat: the top owner is `f_001E2AF0` at 3.0%, then
  `f_005FD5F0` 2.6% and `f_00217150` 2.3%. No single override there gains much.
- Render thread: 45% of a core.

| Owner | Share | What it is |
| --- | --- | --- |
| `f_00629E50` | 12.0% | mostly D3D calls (its own code is 1.5%) |
| `f_00628B40` | 9.6% | 7.0% its own code |
| `f_005CD650` | 5.2% | |
| `f_0062CB40` | 4.5% | |

Top leaves on the render thread:

| Leaf | Share |
| --- | --- |
| `recomp::com::LookupRaw` | 7.1% |
| `f_00628B40` | 7.0% |
| NVIDIA driver | 6.3% |
| `D3DKMTQueryResourceInfo` | 5.7% |
| `__dynamic_cast` | 3.0% |
| `hle::CallThunk` | 3.0% |

The SwARc COM forwarding layer (`LookupRaw` plus `__dynamic_cast` plus `CallThunk`) is about
13% of the render thread, more than any single lifted function.

## Overrides: src/overrides.cpp

Each override is installed with SwARc `SetEntryHook`. Every lifted function starts with an
entry-hook check (manifest `entry_hooks`), so this needs no relift: direct calls, indirect
calls and the dispatcher all reach the override. Install runs before native mods load, so mod
hooks on the same function wrap it.

Switches:
- `--no-overrides` (`FFXII_NO_OVERRIDES=1`) goes back to every lifted body.
- `FFXII_OVERRIDE_VERIFY=1` runs each override into a write record. Then the lifted body runs
  for real, and the override's recorded bytes, rax and rsp are compared with what the lifted
  body produced. That checks the override on live game data. Mismatches are logged, and a
  summary prints at every power-of-two call count from 1,024 up.

An override must match retail on everything a Win64 caller can observe:
- rax (or xmm0);
- the nonvolatile registers rbx, rbp, rsi, rdi, r12-r15 and xmm6-15;
- rsp after the `ret`;
- memory, except the callee's dead stack frame and home space.

`ffxii_c2_test --abi --overrides VA` checks exactly that against the retail machine code. Do
not override XMM-clean functions: a hook on one turns off the XMM-clean call fast path for the
whole game.

### 0x628B40: constant-buffer fill

This fills one constant buffer from a descriptor table on the render thread. Each 16-byte
entry gives a u16 source offset, a u32 destination offset, a u32 size and a type byte:

- type '0': transposes size/48 matrices from 4x3 to 3x4.
- type '1': transposes size/64 4x4 matrices.
- any other type: memcpy.

A matrix whose first dword is 0xFFFFFFFF ends its entry. The floats move as bits, so the
override uses integer copies. rax follows the retail register flow exactly. It returns al = 1,
and the upper bits come from the last `mul`, memcpy or unrolled-loop counter.

Checks:
- C2 `--abi --overrides`: 344 compared, 0 mismatches, for seed 1 and seed 7. Random inputs
  only reach the early exits (56 retail instructions), so C2 alone does not cover the copy
  paths.
- C2 with a built input (`SetupCbFill` in `tests/c2_func_test.cpp`): a valid object,
  descriptor and 1-8 entries of types '0' and '1', with end marks, destination offsets past
  the limit and a few plain copies. The plain copies call the memcpy import, so those trials
  are skipped natively; the in-game verify mode covers that path. Results:
  - lifted body: 1,538 compared, 0 mismatches, 476 distinct retail instructions run;
  - override, `--abi --int-return --overrides`: seed 1 1,538 and seed 7 3,889 compared, 0
    mismatches.

  `--int-return` leaves xmm0 out of the `--abi` compare. A Win64 function that returns an
  integer leaves xmm0 as scratch, and retail leaves its last loaded float there.
- In-game verify run (`FFXII_OVERRIDE_VERIFY=1`, `fight7.txt` at `--fps 120`, 300 s,
  `win-ovverify.log`): 4,194,304 calls, 0 mismatches, no fatal.
- A/B profile (`prof-abon` with the override, `prof-aboff` with `--no-overrides`; same
  script, 60 s from 200 s, copied save folders): no fatal in either. The machine was at 100%
  load from other work and the game ran 9-15 fps, so only the render thread's shares count,
  and the sample counts are small:

  | Render-thread leaf | Lifted (`aboff`) | Override (`abon`) |
  | --- | --- | --- |
  | 0x628B40 own code | 5.8% (40 samples) | 2.8% (24) |
  | `memmove` (all callers) | 3.8% | 5.1% |
  | Sum | 9.5% | 7.9% |

  The override halves the function's own code. Part of the time moves into `memmove`, which
  the override calls for plain copies where the lifted body inlines them. Measure the
  per-frame render-thread time again at low machine load before counting this as a gain.

### 0x217150: 4x4 matrix product

This is the second-busiest game-thread function in the fight profile (3.0% of the thread).
It is straight-line scalar SSE:

`out[i][j] = ((a[i][0]*b[0][j] + a[i][1]*b[1][j]) + a[i][2]*b[2][j]) + a[i][3]*b[3][j]`

Here out is rcx, b is rdx and a is r8. Retail reads every input before its first store, so
out may alias a or b.

The override computes each row four lanes at a time with the same products and the same
addition order. With no NaN input, IEEE rounding gives the same bits whatever the operand
order, so the results match. Two cases go to the lifted body instead:
- a NaN input, because retail's operand order decides which NaN payload survives;
- a guest MXCSR other than the default with lazy flags (`sse::quiet::Lazy`).

`overrides.cpp` turns off FP contraction, so `-march` with FMA cannot fuse the products.
Like retail, the override leaves xmm0 = row 3 of out, rax = rsp at entry and r11 = rax - 8.

C2 (`SetupMat4`: valid and sometimes aliased pointers, with zeros, infinities and occasional
NaNs):
- lifted body: 5,000 compared, 0 mismatches;
- override, `--abi --overrides` with xmm0 compared: seed 1 and seed 7, 5,000 each, 0
  mismatches.

In-game verify run with both overrides (`win-ovverify2.log`, `fight7.txt` at `--fps 120`,
300 s): 1,048,576 calls each, 0 mismatches, no fatal. That build's summary line did not yet
count the calls passed to the lifted body (NaN input or a non-default MXCSR).

### 0x1E25F0: 8-sphere outcode AND (perf lane)

This function returns the AND of the box outcodes of 8 spheres, 2.9% of the game thread.
The perf lane wrote it (lane/perf 7c85c10); it sits in slot 2. Per sphere (x, y, z, r) the
bits are:

| Bit | Test |
| --- | --- |
| 1 | x - r > 0 |
| 2 | y - r > 0 |
| 4 | z - r > 0 |
| 8 | x + r < 0 |
| 0x10 | y + r < 0 |
| 0x20 | z + r < 0 |

A NaN compares unordered, which sets no bit either way. The pointers come in rcx, rdx, r8,
r9 and the stack arguments.

C2 (`SetupCull8`):
- lifted body: 5,000 compared, 0 mismatches, 349 retail instructions;
- override, `--abi --int-return --overrides`: seeds 1 and 7, 5,000 each, 0 mismatches.

In-game checks:
- Verify run with all three overrides (`win-ovverify3.log`): 0x628B40 4,194,304 calls,
  0x217150 4,194,304, 0x1E25F0 1,048,576, all 0 mismatches, no fatal. 0x217150 passed
  1,926 calls to the lifted body: the game does pass NaN matrices.
- Plain 120 fps run with all three (`win-ov120.log`, 300 s): no fatal. The frame rate (3-7
  fps) is not valid, because a full native build was using every core at the same time.

## Native build gate (2026-12-03)

The `-march=native` tree (`A:/AI/ffxii-win/build-native`, `FFXII_HOST_ARCH=native`) passed
these checks after the relift for the parity hooks:

- Oracles in WSL (`lab/oracle-native.sh`, trees `build/lifted` and `build/lifted-native`):
  int64 35,949 forms and SSE 6,589 forms in plain, `RECOMP_SOFT_SSE=1` and `LIFT_TEST_LAZY=1`
  modes, 0 failed in both trees.
- C2 on the native exe, seeds 1 and 7: the three overrides (`--abi --overrides`, with
  `--int-return` for 0x628B40 and 0x1E25F0) and the lifted hot functions 0x217150, 0x1E2AF0,
  0x5FD5F0, 0x62CB40 and 0x629E50, 0 mismatches. 0x5CD650 faults on every random input, so C2
  compares none of its trials; the generic build shows the same.
- `fight7.txt` at `--fps 120`, 300 s, no fatal: native (`win-relift-native2.log`,
  `win-native-fpc.log`) and generic (`win-relift-generic.log`, `win-generic2.log`) both hold
  about 119 fps, with short dips while other work loaded the machine.

The native build also compiles with `-ffp-contract=off` (`CMakeLists.txt`): with FMA available
clang otherwise fuses `a*b+c` in plain C++ float code (x87 emulation, CRT math, pacing), which
changes rounding against retail and the generic build. Both builds sit at the 120 fps cap, so
a native-versus-generic speed difference needs a per-thread profile at low machine load; it is
not measured yet. The `[frame_rate]` report lines are often spliced into the game's own
console output, so count them with `grep -o`, not a line-start match.

Side-by-side A/B (both builds at once, `fight7.txt` at `--fps 120`, 300 s, machine at 100%
from other work, `prof-ab-native.txt`, `prof-ab-generic.txt`): neither reached the cap. Mean
fps over the run was 40.1 native and 41.1 generic, with the same swings (1 to 107 fps) in both.
At this contention the builds cannot be told apart; repeat on a quiet machine.

## Inline strncmp (2026-12-07)

The import census found `ucrtbase.dll!strncmp` at 362,466 calls/s during boot.
It is called directly through slot 0x8C2FF8, not a jump stub. `crt 008C2FF8 strncmp`
now emits `std::strncmp` at 24 call sites, normalizing the result to -1/0/1 like the
HLE handler and preserving the other registers. Discovery covers the CRT string
API set as well as vcruntime/math/UCRT; three discovery regression tests pass.

The WSL lifter and native build pass. A 120 s hidden, muted, low-settings Inner Ward
load produced import reports with no strncmp entry, while field probes continued and
no FATAL, Unimplemented or audit failure appeared (`win-kimi-strncmp.log`). This is
call-elimination evidence, not a measured frame-rate improvement.

## Direct CRT memory imports (2026-12-07)

Leaf profiling of `prof-ab-generic.tsv` still found memcmp at 6.1% of busy samples
and memmove at 1.6% after the stub-only inlining. The manifest now also covers the
four direct slots: memcmp 0x8C2A00, memmove 0x8C2A40, memset 0x8C2A60 and memcpy
0x8C2A68. They reuse the existing exact CRT emission; no lifter change was needed.

Relift and native build pass. The same 90 s hidden, muted, low-settings Inner Ward
load reports no memcmp, memmove, memcpy, memset or strncmp HLE calls, while the rest
of the import census stays active. No FATAL, Unimplemented or audit failure appears
in `win-kimi-crt-direct.log`. No frame-rate improvement is claimed.
