# gtx: reusable game tools

One executable (`gtx <tool>`), one crate per tool under `crates/`, shared helpers in `crates/core`.
Rust only, no Python. JSON on stdout, notes on stderr, exit 0 pass / 1 findings / 2 bad usage.
Games are described by an adapter file (`--game games/<name>.json`, see `gtx_core::Game`); a tool
reads only the fields it needs and must also work without an adapter when its inputs are plain files.
Adapters: `ffxii` (the recomp, first), `spira` (Spira Engine, `F:\AI\Spira Engine`, tools at
`A:\dev\spira\studio\tools\game`), `gaw` (`A:\dev\gaw`, FF9 workbench). Read game repos read only; do
not edit them. Write outputs to new folders. Never put game files or saves in git.

Each tool lives only in its own crate (plus its own adapter example under `games/`), so tools can be
built in parallel without touching one another. Build: `CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-gtx cargo build --release`.
Done = unit tests on synthetic inputs, one real run on real inputs with the evidence path in the
crate README, and a proposed INDEX.md row (text only, in the crate README; the owner adds it).

| Tool | What it does | Other games |
|---|---|---|
| hooks-audit | Checks the live hook registry (dev port `hooks`) against `analysis/maps/hookpoints.tsv`: hooks on XMM-clean functions (they switch the fast path off), several mods on one point, hooks on parity-open sites, hooks whose function is missing from the catalog. Reuses the catalog reader in `tools/ffxii-dev/src/hookpoints.rs` (copy the parts needed). | Spira/GAW: same audit over a plugin/mod hook list given as JSON |
| perfdiff | Compares two profiles (hotprof `prof-*.txt`, Spira `ST bench` JSON, generic `name value` tables) by function or metric; sorts regressions and wins, applies a noise threshold, exit 1 on regression. | Spira bench JSON, any profiler text |
| savediff | Decodes two saves with a layout file (offset, type, name, optional enum) and lists changed fields by name. FFXII layout from `analysis/formats/save.md` (RC4 + zlib container; key derivation in that doc). | Layout files for Spira saves, GAW/FF9 saves |
| modlint | Static checks for a mod folder: ini fields, requires/conflicts cycles, patch lines aimed at missing records, `add s` index collisions, missing files, bad Luau/WASM names. Reuses the rules in `src/mod_index.cpp` and `src/text_merge.cpp` (port the rules, do not link C++). | Spira plugin folders, GAW mod folders (rule sets per adapter) |
| scenario | Runs a recorded scenario (load a save, warp, run N seconds, collect checks) against a game and writes pass/fail JSON: fatals, fps floor, last-frame hash. FFXII driver is the dev port (`ffxii-dev launch`, `--map`, `FFXII_QUICK`). Driver trait so another game plugs in a launch command plus a status probe. | Spira (launch command + `ST bench`), GAW |
| lifter-diff | Diffs two lift output folders (`gen_*.cpp`, `table.cpp`) by function: which bodies changed, grouped by cause (sites added or removed, flags, XMM locals), with counts. Fast: hash per function body. | Any SwARc lift |
| oracle-fuzz | Runs random inputs through lifted functions against retail machine code and keeps failing seeds. Build on the C2 harness (`ffxii_c2_test`, `analysis/retail-compare.md`); start by wrapping it, then add seed storage and replay. | Any lifted PE |
| symbols | Merges names from Ghidra exports, doc labels, hookpoints.tsv, mod authors and runtime traces into one store with provenance and conflicts; writes `functions.tsv` rows and a Ghidra rename script; search and info commands. | GAW's FF9 workbench exe analysis |
| importwatch | Runs a target for N seconds (through the recomp's `FFXII_IMPORT_STATS` / `FFXII_AUDIT_IMPORTS` output, or a parsed log) and ranks imports by call rate, with which lack handlers. For a plain PE, list imports from the PE and rank against a handler list. | Any Windows exe |
| framegraph | Parses a frame capture (the recomp's D3D11 record log / `FFXII_CBSCAN`, `FFXII_DUMP_TARGETS`) into passes, render targets, shader hashes and constant-buffer owners, and writes a self-contained HTML page. | Spira (wgpu captures), any D3D11 trace |
| doctor | Runs the static checks above (hooks-audit, modlint, importwatch, lifter-diff, evscript verify, symbols; `--with-tests` for cargo test) for one adapter and prints one report; the adapter's `doctor` section names checks and inputs. | Any adapter: see `games/doctor.example.json` |
| new-recomp | Inspects a PE game exe and writes a feasibility report plus the first SwARc lift plan (seeded `functions.tsv` from `.pdata`, manifest skeleton, WSL lift commands); `--adapter-skeleton` scaffolds `games/<name>*.json`. | Any PE: Spira native builds, GAW (Unity players report not-applicable) |

Notes for every tool: respect `A:\dev\AGENTS.md` (no new top-level folders in A:\dev), run any game only
hidden, muted, BelowNormal, 10 minutes at most, never kill a process you did not start (record PIDs),
no story spoilers in output.
