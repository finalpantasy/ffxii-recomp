# Kimi: field, battle, and menu profiling

Date: 2026-12-08. Lane: `kimi-lane`.

## Method and evidence

`tools/hotprof` samples every busy thread, walks `.pdata`, and ranks the innermost lifted owner. Fresh field and party-menu captures used the lane LLD build with the three pre-existing overrides enabled, 60 seconds at a requested 180 Hz, depth 48, and top 30. Games were launched only through `ffxii-dev`, hidden, muted, 800x600 low settings, BelowNormal, port 7770, with watchdogs below 595 seconds and PID-only stops.

| Capture | Evidence | Busy samples on reported game thread | Sampling note |
|---|---|---:|---|
| Field, PID 64364 | Map `0x215`, field flags 0 | 843 | 5,204 ticks, 87 Hz achieved |
| Battle, existing perf-lane PID 76880 | `fight7.txt`, Inner Ward, 120 fps | 7,093 | 10,794 ticks, 180 Hz; machine load 100%, so use rankings not FPS |
| Party menu, PID 78432 | Screenshot shows “Assign members to the party”; flags `0x100203` | 206 | 5,454 ticks, 91 Hz achieved; tail rankings are noisy |

Two fresh Ozmone attempts sampled loading or a zone change with zero action-executor calls, and an Inner Ward attempt failed its field gate. They are rejected and not presented as battle profiles. The established perf-lane `prof-fight1` is used instead of claiming those attempts succeeded.

Representative fresh command:

```bash
H=A:/AI/ffxii-win/cargo-target-kimi/release/hotprof.exe
$H --exe A:/AI/ffxii-win/lanes/kimi-build/bin/ffxii_recomp.exe \
  --pid PID --secs 60 --hz 180 --depth 48 --top 30 --out A:/AI/ffxii-win/lanes/kimi-run/profile/field
```

Raw `.txt` and `.tsv` reports are under `kimi-run/profile/`; the battle source is the existing local `run/prof-fight1.txt`.

## Top 30 owner functions

Each cell is `function (share of that game thread's busy samples)`. Field omits the `(no lifted frame)` row and takes the next guest function. These are per-scenario owner rankings, not a claim that the same functions are hot in every scenario.

| Rank | Field | Battle | Party menu |
|---:|---|---|---|
| 1 | `0x5CD8B0` (34.64%) | `0x1E2AF0` (2.99%) | `0x863650` (7.28%) |
| 2 | `0x7989B0` (15.90%) | `0x5FD5F0` (2.59%) | `0x863800` (5.83%) |
| 3 | `0x5FD5F0` (1.66%) | `0x217150` (2.27%) | `0x35D050` (5.34%) |
| 4 | `0x60C020` (1.66%) | `0x418880` (1.83%) | `0x19C5D0` (2.91%) |
| 5 | `0x602A40` (1.42%) | `0x602A40` (1.65%) | `0x213E30` (2.91%) |
| 6 | `0x600C20` (1.19%) | `0x5F08E0` (1.59%) | `0x2145A0` (2.43%) |
| 7 | `0x60A010` (1.19%) | `0x2F4520` (1.58%) | `0x2D9C40` (2.43%) |
| 8 | `0x185100` (0.95%) | `0x1E25F0` (1.54%) | `0x1FDEC0` (1.94%) |
| 9 | `0x1945B0` (0.95%) | `0x60B980` (1.52%) | `0x60D4F0` (1.94%) |
| 10 | `0x372610` (0.95%) | `0x60A010` (1.45%) | `0x18B100` (1.46%) |
| 11 | `0x1E2AF0` (0.83%) | `0x5CD5E0` (1.24%) | `0x1A1470` (1.46%) |
| 12 | `0x1FAA10` (0.83%) | `0x185100` (1.18%) | `0x1E8070` (1.46%) |
| 13 | `0x53AB50` (0.83%) | `0x2F5550` (1.17%) | `0x1E9D20` (1.46%) |
| 14 | `0x5F08E0` (0.83%) | `0x60C020` (1.16%) | `0x1FB720` (1.46%) |
| 15 | `0x202FE0` (0.71%) | `0x1E5080` (1.09%) | `0x1FB990` (1.46%) |
| 16 | `0x46D380` (0.71%) | `0x1F8D10` (1.09%) | `0x2435C0` (1.46%) |
| 17 | `0x1AC720` (0.59%) | `0x602EA0` (1.06%) | `0x360080` (1.46%) |
| 18 | `0x3714A0` (0.59%) | `0x53AB50` (0.97%) | `0x36FD90` (1.46%) |
| 19 | `0x53DAF0` (0.59%) | `0x1854C0` (0.93%) | `0x5CD5E0` (1.46%) |
| 20 | `0x1D50D0` (0.47%) | `0x53DAF0` (0.90%) | `0x5CD840` (1.46%) |
| 21 | `0x1F8D10` (0.47%) | `0x1945B0` (0.85%) | `0x17D280` (0.97%) |
| 22 | `0x1FA3D0` (0.47%) | `0x46D380` (0.79%) | `0x17F9C0` (0.97%) |
| 23 | `0x40FF30` (0.47%) | `0x20E600` (0.69%) | `0x188730` (0.97%) |
| 24 | `0x418880` (0.47%) | `0x217060` (0.65%) | `0x18BC00` (0.97%) |
| 25 | `0x5CD5E0` (0.47%) | `0x5CD840` (0.62%) | `0x1B03D0` (0.97%) |
| 26 | `0x602EA0` (0.47%) | `0x5EB370` (0.61%) | `0x1B0CE0` (0.97%) |
| 27 | `0x1A1470` (0.36%) | `0x202FE0` (0.59%) | `0x1B1440` (0.97%) |
| 28 | `0x1E5080` (0.36%) | `0x1FA820` (0.58%) | `0x1CC600` (0.97%) |
| 29 | `0x2ED570` (0.36%) | `0x46D200` (0.56%) | `0x1E8580` (0.97%) |
| 30 | `0x41A470` (0.36%) | `0x1E4AE0` (0.54%) | `0x1FDD60` (0.97%) |

The battle render thread is led by `0x629E50` (11.95%), the already-overridden `0x628B40` (9.59%), `0x5CD650` (5.17%), and `0x62CB40` (4.45%). Runtime COM lookup, driver calls, and memory copies dominate its leaves. Field owner `0x5CD8B0` is mostly waiting: its own leaf share is only 1.42%, so replacing the whole guest body would target the wrong cost.

## Override decisions

- `0x1E2AF0`: rejected for a hand override. It is a 4,745-byte stateful renderer loop with many calls and object lifetime paths.
- `0x5FD5F0`: rejected despite its small body. It is XMM-clean; installing an entry hook would disable the XMM-clean call fast path globally.
- `0x5CD8B0`: rejected; its owner time is runtime wait/IPC cost, not the 49-byte guest body.
- Conversion helpers `CvtToI32`, `CvtToI64`, and `CvtToDq`: strongest future common-runtime optimization. The instruction audit attributes 12.10% of an older loaded battle game thread to conversion-related leaves. This needs lazy host instructions in SwARc with SoftFloat fallback, not another per-function hook.
- `0x217060`: prototyped, checked, and rejected on timings. The source was restored before commit; only the existing three overrides remain enabled.

## Rejected `0x217060` prototype

The prototype computed four lanes with the retail addition order `((y*b1 + x*b0) + z*b2) + w*b3`. It returned `rax = out` and preserved observable `xmm0 = w * matrix[3][2]`. It declined non-default MXCSR, NaN inputs/results, and every output/input overlap. The overlap guard was required: C2 found that partial overlap `out = matrix + 0x28` makes retail's early output stores change later matrix reads.

A dedicated C2 generator supplied valid, exact and partially aliased pointers, ordinary floats, zeros, infinities, NaNs, and directed alternate rounding modes. Commands used the owner's executable as static input to the existing in-process C2 harness; no retail process was launched.

```bash
C=A:/AI/ffxii-win/lanes/kimi-build/ffxii_c2_test.exe
X=path/to/FFXII_TZA.exe
$C --exe "$X" --trials 5000 --seed 1 --abi --overrides --coverage 217060
$C --exe "$X" --trials 5000 --seed 7 --abi --overrides 217060
$C --exe "$X" --trials 5000 --seed 7 --abi 217060
```

All three final-generator runs passed with 5,000 compared and zero mismatches. Seed-1 native coverage ran all 56 instructions. An independent static review found no remaining ABI or arithmetic unsoundness. An intermediate version without the overlap guard failed 2/5,000; that bug was fixed before timing.

C2 `--bench` measures thread cycles in the lifted call, with or without overrides, on identical inputs:

| Input set | Lifted cycles/call | Override cycles/call | Result |
|---|---:|---:|---|
| Full edge-case generator, 20,000 calls | 6,321 | 8,050 | 27% slower |
| Finite, separate game-like inputs, 20,000 calls | 6,853 | 10,351 | 51% slower |

Both timing runs also had zero mismatches. The edge-case hyperfine wall means were 127.825 s lifted and 123.669 s override, but each trial also executes the native oracle; that small wall difference does not measure the target call and is not claimed as a win. The cycle result is the relevant measurement.

The entry-hook/trampoline and vector-body costs exceed the lifted body in both tests. The prototype was therefore removed, not left disabled in source and not enabled in a game. No live-verify or FPS claim is made. This closes the candidate without adding a runtime regression.
