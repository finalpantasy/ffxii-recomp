# gtx hooks-audit

Audits a hook list against the hook point catalog. JSON on stdout; exit 0 clean, 1 findings, 2 bad usage.

```
gtx hooks-audit (--live [--port N] | --hooks FILE) [--catalog TSV] [--parity MD] [--root DIR]
                [--game FILE.json] [--no-parity] [--only kind,kind]
```

Hook list: `--live` asks the running recomp's dev port for `hooks` (port: `--port`, `FFXII_DEVPORT`, 7750);
`--hooks FILE` reads the saved `ffxii-dev hooks live` text (lines `VA order via owner how`) or JSON.
Catalog and parity doc default to `<root>/analysis/maps/hookpoints.tsv` and
`<root>/analysis/parity-open-sites.md`; root is `--root`, `FFXII_REPO_ROOT`, the nearest parent holding the
catalog, or the adapter's `root`. A missing catalog skips the catalog checks (stderr note).

## Findings

| kind | meaning |
|---|---|
| `xmm-clean` | hook lies in a function the catalog marks XMM-clean; any such hook turns the clean-call fast path off everywhere |
| `shared-point` | several different owners hook one address/target (listed in `order`) |
| `parity-site` | hook address or its function is listed in the parity doc's tables (verdict text included; `FIXED` means a `par_*` hook already patches it) |
| `not-in-catalog` | hook address is not a catalog row |

## JSON hook list (for other games)

```json
{"hooks": [{"target": "on_hit", "owner": "my-plugin", "via": "lua", "how": "before", "order": 0},
           {"va": "0x24B9B0", "owner": "modA"}]}
```

A bare array also works. Each entry needs `va` (hex string or number) or `target` (any string);
`owner`, `via`, `how`, `order` are optional. Entries with only `target` get the shared-point check; the
catalog and parity checks need `va`. No `games/spira.json` / `games/gaw.json` example is shipped: no real
Spira or GAW hook list was found to base one on.

## Evidence (2026-12-17)

Real run: hidden, muted `ffxii-dev launch` (port 7797, 180 s cap, PID-only stop) of the cfgrows-build exe, then
`gtx hooks-audit --live --port 7797`: 24 engine hooks, 44,815 catalog rows, 131 parity addresses, no findings
(exit 0). Files in `A:/AI/ffxii-win/run/hooks-audit/`: `hooks-live.txt`, `audit-live.json`. A planted list
(`hooks-planted.txt`: the 22 real hooks plus 0x121000, two owners on 0x24B9B0, 0xABCDEF) gives one finding of
each kind (`audit-planted.json`, exit 1). Unit tests: `cargo test -p gtx-hooks-audit` (5 pass).

## Proposed INDEX.md row

`gtx hooks-audit` | Audits a live or saved hook list (dev port `hooks`, or JSON) against the hook catalog: XMM-clean hooks, shared points, parity-doc sites, uncataloged addresses | `tools/gtx/crates/hooks-audit`
