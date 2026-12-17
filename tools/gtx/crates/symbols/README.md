# gtx symbols

One store of names with provenance. Every source adds *claims* (address, name, source, file, confidence);
the store keeps them all. Two sources giving one address different real names is a **conflict**.
Placeholder names (`FUN_…`, `thunk_FUN_…`, `DAT_…`, `LAB_…`, `sub_…`) never conflict with real names and lose
to them in `best`.

```
gtx symbols import --source functions|hookpoints|ghidra|globals|trace|docs FILE_OR_DIR... [--offset N] [--label L] [--store PATH]
gtx symbols import --from-game --game games/ffxii-symbols.json [--store PATH]
gtx symbols search TEXT [--source S] [--limit N]      # name substring, or a hex address
gtx symbols info VA                                    # all claims, best name, enclosing function
gtx symbols conflicts                                  # exit 1 when any address is named two ways
gtx symbols export-functions --out NEW.tsv [--min-confidence N]
gtx symbols export-ghidra    --out NEW.txt [--min-confidence N]
```

The store is one JSON file (`--store`, default `gtx-symbols.json` in the working directory). Keep it outside git.
Re-importing a file replaces that file's earlier claims (idempotent). Exit 0 pass, 1 findings (`conflicts`,
`info` on an unknown address), 2 bad usage.

| Source kind | Reads | Confidence |
|---|---|---|
| `functions` | `analysis/maps/functions.tsv` (keeps min/max/chunks/thunk/noreturn/callconv for re-export) | 70 named, 20 `FUN_` |
| `hookpoints` | `analysis/maps/hookpoints.tsv` (name, call counts) | 60 |
| `globals` | `src/guest_globals.h` `Global<T> kName{0xVA}` lines (type kept) | 80 |
| `docs` | markdown: a backticked identifier next to a `0x` address (`` `name` at 0x…``, ``0x… (`name` ``). Plain words and mnemonics are skipped. Heuristic; review with `conflicts` | 50 |
| `ghidra` | CSV/TSV rename export. Header `Name`+`Location` (Symbol Table export) or `name`+`address`; without a header `address,name` or `name,address`. `--offset` rebases | 90 |
| `trace` | `target calls` census (`dispatch-targets-*.tsv`); optional `name` column. Nameless rows only record hit counts | 30 |

## Exports

Both refuse to overwrite an existing file and refuse any path containing `analysis/maps/`; write a new file and diff it.

* `export-functions` writes `functions.tsv` rows (same 8 columns) for every address that has a `functions` record,
  using the best name. Verified on the real store: first seven columns identical to the source file, 15 names changed.
* `export-ghidra` writes `name address f|l` lines (`f` where a function record exists, else `l`), real names only.
  That is the input format of Ghidra's bundled **ImportSymbolsScript.py** (Script Manager, "Symbols" folder),
  which needs no Java or code from us. Not run against a live Ghidra here (none is available to this session); the
  format is from the script's documented input, so confirm on a small file first.

## GAW / FF9

`A:\dev\gaw` holds only the QA repo, local binaries and build caches. The FF9 workbench
(`…\FINAL FANTASY IX\Modding\workbench`) is an asset tool (rigs, hair, textures); it has no exe symbol map, Ghidra
export or address table to import, so there is nothing real to adapt yet. `games/gaw-symbols.json` is the adapter
stub (`"symbols": []`). When an FF9 exe analysis exists, point it at its rename CSV and function map:
`{"kind": "ghidra", "path": "...csv", "offset": 0}`; the Ghidra, trace and generic functions-style inputs need no
FFXII layout. Nothing in GAW was written.

## Evidence

Real import of this repo, 2026-12-17 (`games/ffxii-symbols.json`, store `A:/AI/ffxii-win/run/gtx-symbols/ffxii.json`,
output `import.json`, `conflicts.json`, `new-functions.tsv`, `rename.txt` beside it):

* 43,134 claims at 35,788 addresses: functions 35,183, hookpoints 4,921, globals 23, trace 2,942 hit counts, doc labels 65.
* `conflicts`: **20 real conflicts** (exit 1), e.g. 0x62369C is `fps_limiter_interval` in hookpoints and `FpsHook` in a
  doc; 0x70D090 has a C++ name in one source and another elsewhere. The 20 are worth a human pass.
* `info 3A7050` → inside `FUN_003a7050` (0x3A7050-0x3A7294) via the tightest function range.
* `export-functions`: 35,183 rows, 15 renamed; `export-ghidra`: 4,399 named rows; both refused `analysis/maps/` and an existing file (exit 2).
* `cargo test -p gtx-symbols`: 6 tests on synthetic inputs, pass.

Doc-label false positives: a backticked symbol near an address in prose can name a hook *site* inside a function,
not the function; sites stay separate addresses, so they only conflict when two sources name the same address.

## Proposed INDEX.md row

`| gtx symbols | One store of game symbol names with source, confidence and conflicts: imports functions.tsv, hookpoints.tsv, guest_globals.h, doc labels, Ghidra rename CSV and dispatch traces; search, info, conflicts, new functions.tsv and Ghidra ImportSymbolsScript files | any game with an address map | tools/gtx/crates/symbols |`
