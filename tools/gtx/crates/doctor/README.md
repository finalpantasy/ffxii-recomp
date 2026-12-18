# gtx doctor

Runs the suite's static checks for one game adapter and prints one JSON report on stdout and a
short markdown summary on stderr. No game is started.

```
gtx doctor --game FILE.json [--only a,b] [--skip a,b] [--with-tests] [--root DIR] [--out DIR]
           [--lift-old DIR --lift-new DIR] [--max-findings N=5] [--timeout S=600]
```

Checks: `hooks-audit`, `modlint`, `importwatch`, `lifter-diff`, `evscript` (verify), `symbols`
(fresh temporary store, import every source, then `conflicts`), `tests` (`cargo test --workspace`,
only with `--with-tests` or `--only tests`). Each one is a subprocess of the same `gtx` executable,
at BelowNormal priority with a time cap.

Exit: 1 if any check has findings; otherwise 2 if a check could not run (`error`) or nothing ran;
otherwise 0. Bad usage is 2. A skipped check never fails the run, but its reason and any missing
input paths are listed. `--out` also saves `doctor.json`, `doctor.md` and each tool's full output.

## Adapter

`doctor.checks` in the adapter names the checks that apply and their inputs; a check that is not
listed is skipped. Relative paths resolve against `doctor.root` (relative to the adapter file),
else the adapter's `root`; `--root` overrides both. See `games/ffxii.json` and
`games/doctor.example.json`.

Limits:
- `hooks-audit` reads a saved hook list, so it is only as fresh as that file. It does not use `--live`.
- `importwatch` with an `exe` needs `handlers` or `swarc`, else it is skipped.
- A timeout kills the child doctor started; for `tests`, compilers started by cargo may finish on their own.

## Evidence (2026-12-17)

From `tools/gtx`, with `gtx` built into `A:/AI/ffxii-win/cargo-target-gtx-doctor`:

```
gtx doctor --game games/ffxii.json --with-tests --timeout 1500 --out A:/AI/ffxii-win/run/gtx-doctor/report
```

Exit 1, 164 s wall, no errors. Reports in that `--out` folder (not committed).

| check | result | ms | what it found |
|---|---|---|---|
| hooks-audit | pass | 107 | 24 hooks, 44,815 catalog rows (list saved by the hooks-audit run earlier that day) |
| modlint | findings (1) | 254 | `examples` wasm sample declares `count.wasm`, which is not built in the tree; the other mods are clean |
| importwatch | pass | 554 | 535 imports in 29 DLLs, 2,042 handlers, 0 unhandled |
| lifter-diff | skipped | 0 | adapter names no lift folders |
| evscript | findings (1) | 2264 | 1,115 scripts, 13.5M instructions; only `evt_t0020` is unreadable (not an EBP2 file, known) |
| symbols | findings (20) | 14612 | 20 addresses named two ways among 35,788 |
| tests | pass | 146311 | 186 passed, 0 failed |

`--only lifter-diff --lift-old lanes/parity-gen --lift-new lanes/perf-gen` (360 files each): 4 finding
kinds (added, removed, changed functions, table), 2.3 s. `--only nope`: exit 2. The example adapter,
whose paths do not exist: every check skipped, exit 2. Unit tests: `cargo test -p gtx-doctor`, 7 pass.

The `evscript` input is a local copy of extracted event scripts in
`A:/AI/ffxii-win/run/gtx-doctor/evscripts` (game files, never in git).

## Proposed INDEX row

| `gtx doctor --game ADAPTER [--with-tests]` | One-command static health check of a game adapter: hooks-audit, modlint, importwatch, lifter-diff, evscript verify, symbols conflicts and cargo test, as one JSON report plus markdown; missing inputs are skipped | `tools/gtx/crates/doctor` |
