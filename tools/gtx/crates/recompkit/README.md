# gtx new-recomp

Inspects a Windows PE game exe and writes a feasibility report and the first lift plan for SwARc. Read-only:
it never runs the target, never changes the game folder, and never removes or bypasses a protection.

```text
gtx new-recomp EXE [--out DIR] [--name NAME] [--swarc DIR] [--handlers FILE] [--compare-pe REF.json]
gtx new-recomp --adapter-skeleton NAME [--exe EXE] [--out DIR] [--force]
```

JSON on stdout; exit 0 = feasible with no findings, 1 = findings (verdict other than `feasible`, a protection
indicator to review, imports without handlers, a `--compare-pe` mismatch), 2 = bad usage or unreadable input.

## What it writes (`--out`, default `recompkit-<name>-<sha8>`)

| File | Content |
|---|---|
| `report.json` / `report.md` | target (hash, machine, base, entry, PDB reference by file name only), verdict, sections, code size, unwind and exception metadata, imports by DLL, middleware, graphics/audio/input APIs, runtime hints, anti-tamper indicators |
| `target.json` | the `tools/inspect_pe.py` document, key for key (`analysis/target-*.json` shape) |
| `imports.json` | every import by DLL; with SwARc sources found (`--swarc DIR`, default the SwARc checkout) or `--handlers FILE` each carries `handled`, `x86-only` or `no-handler` (the `gtx importwatch` logic) |
| `maps/functions.tsv` | SwARc function map seeded from the `.pdata` unwind table (unchained entries) plus the entry point |
| `maps/jumptables.tsv` | header only; SwARc recovers jump tables itself |
| `maps/exports.tsv` | the PE export table |
| `maps/lifter.manifest` | skeleton: directive list, TLS-callback `entry` lines, hints for setjmp and CRT imports |
| `lift.sh`, `LIFT-PLAN.md` | WSL commands: build `recomp_lift` out of tree, `SMOKE=1` entry-function lift, full lift, optional Ghidra export |

`GAME_EXE` is read from the environment by `lift.sh`, so no local path lands in the report folder.

## Verdicts

`feasible` (ordinary x86 or x86-64 PE), `review` (protection indicators of severity `warn`: protector section
names, executable sections with entropy over 7.2, fill-only or expanding code, entry outside code, many TLS
callbacks, protector or anti-cheat names), `not-applicable` (managed .NET image, or a Unity player with Mono or
IL2CPP: the game logic is not in the exe), `unsupported` (other CPUs). Indicators of severity `info` (Authenticode
signature, debugger-check imports, Steam launch check) do not change the verdict.

## Evidence (2026-12-17, outputs in `A:/AI/ffxii-win/new-recomp/`)

* **FFXII** `FFXII_TZA.exe` 1.0.4.0: `--compare-pe analysis/target-1.0.4.0.json` gives **0 differences** (SHA-256,
  sections and entropy, 30 DLLs / 538 imports, 35,713 exception entries, 7,997,440 file-backed `.text` bytes,
  entry 0x808EE4, PDB `FF12X64.pdb`). Verdict `feasible`, anti-tamper `info-only`. Middleware: PhyreEngine, Lua
  5.2.1, zlib 1.2.11, CRIWARE, Ogg Vorbis (weak), Bullet, Steamworks; D3D11, DXGI, D3DCompiler, WASAPI, XInput,
  DirectInput. All 538 imports have SwARc x64 handlers. The seeded `functions.tsv` has 24,360 rows, 24,337 of
  them in the Ghidra map (35,183 rows): the 10,846 missing are leaf functions, which have no unwind entry. Run
  time 0.5 s.
* **FF9** (`FF9.exe`, x64 Unity player from the owner's install, SHA-256 `aedfd04154bf...`): verdict
  `not-applicable` (Unity player with Mono: game logic is in managed assemblies), 14.4 MB `.text`, 61,532 unwind
  entries, OpenSSL, libcurl, PhysX, zlib 1.2.3; D3D9/11/12, DXGI, XInput by string only (loaded at run time),
  OpenGL static; no protection indicators beyond debugger-check imports. 332 of 516 imports lack an x64 SwARc
  handler, which does not matter because the exe is not a lift target. GAW's FF9 work belongs on the managed side.

## Limits

* Signatures are strings and import names, case-insensitive: a hit is a prompt to look, not proof (the strong and
  weak needle lists are in `src/sigs.rs`).
* PE32 files get no seeded function map (no unwind table); use the Ghidra commands in `LIFT-PLAN.md`.
* The Windows file/product version resource is not parsed; take it from the file properties.
* Delay-import descriptors with the old virtual-address form are converted; `inspect_pe.py` did not.

## Proposed INDEX row

| new-recomp | Inspect a PE game exe: feasibility verdict, middleware and anti-tamper indicators, seeded SwARc maps and lift commands; `--adapter-skeleton` for `games/<name>.json` | `gtx new-recomp EXE [--out DIR] [--compare-pe REF.json]` | Any Windows PE; FFXII numbers match `inspect_pe.py`, FF9 correctly `not-applicable` (Unity) |
