# gtx importwatch

Ranks a Windows exe's imports against the handlers a recomp implements, and turns a recomp run log
into per-import call rates.

```text
gtx importwatch static EXE [--handlers FILE | --swarc DIR] [--log FILE] [--top N]
gtx importwatch log FILE   [--handlers FILE | --swarc DIR] [--manifest FILE] [--inline-min RATE] [--top N]
gtx importwatch handlers SWARC_DIR      # print the derived handler list (dll!name, ` x86` suffix = x86-only)
```

JSON on stdout; exit 0 = nothing found, 1 = findings, 2 = bad usage or unreadable input.

* **static** lists the PE's imports per DLL (32- or 64-bit, `object` crate). With a handler list it reports
  `no-handler` and `x86-only` imports; with `--log` they are ordered by measured call rate.
* **log** parses `[imports] calls per second` blocks (`FFXII_IMPORT_STATS=1`, top 40 every 30 s),
  `audit: missing|x86-only` lines (`FFXII_AUDIT_IMPORTS=1`), `hle: import X has no handler` trace lines and
  `[dispatch]` blocks (`FFXII_DISPATCH_STATS=1`). Rates are averaged over all windows (an import below the
  top-40 cutoff counts as 0 there) with peak and window count. `inline-candidate` marks a pure CRT import
  (memory, string, ctype, float math) at or above `--inline-min` calls/s (default 1000) that the manifest's
  `crt` lines (`--manifest analysis/maps/lifter.manifest`) do not inline yet.
* **Handler list**: text, one `dll!name` per line, `#` comments, optional ` x86` marker; or `--swarc DIR`
  reads SwARc C++ sources (`HLE`, `HLE64`, `HLE_NAMED`, `HLE_NAMED_X`, `DataExport`, local `#define`
  wrappers, multi-line calls). `api-ms-win-crt-*` resolves to `ucrtbase.dll` as the runtime does; other
  API sets match by name.

Known limits: d3d11 COM methods that the runtime forwards without a registered name (for example
`ID3D11BlendState::SetPrivateData`) show as `no-handler` in log mode when `--swarc` is used; the audit log
lines are the authority for those. Ordinal imports appear as `#ordinal`. Other games: any PE, any handler list.

## Evidence (2026-12-17)

* Unit tests: `cargo test -p gtx-importwatch` (6 pass: log windows and audit lines, handler sources with
  wrapper macros and multi-line calls, list and manifest parsing, inline rules, command exit codes, bad input).
* Static, real exe (read only, FFXII_TZA.exe 1.0.4.0): 535 imports in 29 DLLs (kernel32 115, d3d11 and
  others), `--swarc F:/AI/Recomps/ref/SwARc` derives 2,032 handlers and finds 0 unhandled, which agrees with
  the project notes. Before data exports and multi-line macros were parsed it reported 6 data exports and
  every msvcp140 stream method as missing or x86-only, so the parser was checked against the sources.
* Log, real run: `A:/AI/ffxii-win/run/win-imp4.log` (10 windows). Top rows: `Sleep` 286,374/s,
  `QueryPerformanceCounter` about 279,000/s; flagged inline candidates `ucrtbase.dll!strncpy` (9,201/s) and
  `vcruntime140.dll!strstr` (1,586/s); `strncmp` was hot in that log but is already inlined in the manifest.

## Proposed INDEX.md row

| importwatch | `gtx importwatch static EXE --swarc DIR` / `log FILE --manifest MANIFEST` | List a PE's imports against a recomp's handler list; rank a run log's import calls per second; flag handlerless imports and hot pure-CRT imports worth a `crt` manifest line. Any Windows exe. |
