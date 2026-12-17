# gtx oracle-fuzz

Seeded runner around the C2 harness (`ffxii_c2_test`, `tests/c2_func_test.cpp`, `analysis/retail-compare.md`
"C2" and "Full sweep"). The harness maps the owner's `FFXII_TZA.exe` as data, runs one function natively and
lifted on the same random inputs, and compares registers, XMM, MXCSR, DF and every written page. No game process
is started. The harness C++ is **unchanged**: its `--seed S --trial K` already reruns one trial.

```
gtx oracle-fuzz run    --game games/ffxii-oracle-fuzz.json (--vas 3D8E50,2FEF30 | --kind entry[,replace] | --all)
                       [--sample N] [--trials 200] [--seed 1] [--seed-count 1] [--chunk 20] [--budget-secs 600]
                       [--corpus DIR] [--max-store 5] [--known FILE] [--exact-sse-flags] [--extra "--abi --int-return"]
gtx oracle-fuzz replay --corpus DIR [--id ID | --va VA] | --va VA --seed S --trial K   [--no-update]
gtx oracle-fuzz corpus --corpus DIR
```

- Functions: a VA list, or rows of `analysis/maps/hookpoints.tsv` whose kind column holds every token of `--kind`
  (`--all` = `entry`); `--sample N` picks N by seeded shuffle. VAs that are not lifted entries are reported `not-lifted`.
- Runs go in chunks of `--chunk` functions, one harness process at a time, BelowNormal, no window. The whole run stops
  at `--budget-secs` (hard cap 600); the harness child is the only process ever killed. If a process dies without a
  result, its functions are rerun one by one, and a function that still dies is a `crash`.
- Corpus: one `<VA>-s<seed>-t<trial>.json` per failing trial (function, seed, trial, difference text, rcx, whether it
  is known, last replay verdict). At most `--max-store` per function per run. `replay` reruns the stored trials and
  writes `fixed`, `still-fails` or `not-run` back.
- Known differences: `known-differences.txt` (built in; `--known FILE` replaces it): CPUID/XGETBV functions, `rsqrtps`
  functions, one harness crash (0x36A850). A known mismatch is stored with `known: true` and does not fail the run.
- Output: JSON with per-function counts (compared, mismatches, skipped, flag differences) and a status
  (`pass`, `mismatch`, `uncompared`, `not-lifted`, `crash`, `not-run`). Exit 0 pass, 1 if any mismatch or crash is not
  known (or a stored unknown failure still fails on replay), 2 bad usage. A mismatch already in the corpus but not in the
  known file still fails the run: the known file is the only baseline.
- `games/ffxii-oracle-fuzz.json` holds the harness (`A:/AI/ffxii-win/lanes/kimi-build/ffxii_c2_test.exe`) and exe paths.
  Another lifted PE only needs its own harness with the same `--exe/--trials/--seed/--trial/VA...` interface and output.

## Evidence (2026-12-17)

Build: `CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-gtx-oracle-fuzz cargo build --release` in `tools/gtx`; 11 unit tests pass
(output parsing, corpus store/dedup/update, known rules, selection, replay verdicts, and a fake-harness run through
the whole pipeline).

- `A:/AI/ffxii-win/run/oracle-fuzz/run1.json`: 4 functions, 300 trials, seed 1, built-in known file: 0x3D8E50 300
  compared, 0x2FEF30 281, 0x7EF790 60 compared, all 0 mismatches; 0x16F080 (CPUID probe) 300/300 mismatches, all known.
  Exit 0.
- `run2.json`, `replay2.json`: same functions, 100 trials, empty known file: exit 1, 100 new failures in 0x16F080, 5
  stored in `A:/AI/ffxii-win/run/oracle-fuzz/corpus`; replay of that function reproduced all 5 (`still-fails`, exit 1);
  replay of `--va 3D8E50 --seed 1 --trial 5` gives `fixed` (it matches); rerun with the built-in known file: exit 0.

Not covered: functions that only fault natively give `uncompared`/few trials (a harness limit, see the doc). A full
`--all` pass is about 43,000 functions and does not fit one 10-minute budget; use `--sample` and `--seed-count`.

## Proposed INDEX.md row

| gtx oracle-fuzz | Seeded random-input fuzz of lifted functions against retail machine code (wraps the C2 harness); stores failing (function, seed, trial) in a JSON corpus, replays them, exit 1 on any difference not in the known-differences file | `gtx oracle-fuzz run|replay|corpus` (`tools/gtx/crates/oracle-fuzz`) |
