# Coverage audit: unimplemented instructions and imports (2026-12-03)

Two questions for the early game: does any instruction the lifter could not
translate run, and does the game call any import that has no x64 handler? The
target for both is 0. Perf lane, no build: the generated code is the main
tree's `generated/full` (table.cpp dated 2026-11-29), and the run uses the
newest exe, `A:/AI/ffxii-win/ffxii_recomp-flags.exe` (2026-12-03 10:39).

## Unimplemented instruction sites (static)

`generated/full` has 691 `recomp::Unimplemented` calls at 688 distinct
addresses (three addresses are lifted in two candidate functions each). Each
call is the lifter's stand-in for an instruction it cannot translate, and
it ends the process with a FATAL if it runs (SwARc `dispatch.cpp`).

Each site was matched to the lifted function around it and checked against
`analysis/maps/functions.tsv` (35,183 Ghidra functions):

| Enclosing function | Site inside a Ghidra function's address range | Sites |
| --- | --- | --- |
| Ghidra-known entry | any | 0 |
| Discovered-only entry | yes | 673 |
| Discovered-only entry | no | 18 |

All 691 come from discovered-only entries. These are addresses that a pointer
scan found in data or in an immediate: 0x1B0000, 0x210000 and 0x270000 are
typical round values. 673 of them start in the middle of a real Ghidra
function, so the lifter decoded that function's bytes from a wrong offset. The
real function is lifted from its own entry and never reaches these sites. The
other 18 lie outside every Ghidra function (padding or data inside `.text`).

By mnemonic: undecodable 384, enter 84, out 42, in 41, iretd 38, insb 22, cli
17, outsb 15, outsd 11, cvttps2pi 9, cvtpi2ps 8, insd 8, sti 6, fbstp 3, sldt
2, iretq 1. The privileged and port I/O forms (in, out, cli, sti, iret, sldt)
cannot appear in a user-mode game, and that confirms these are decoded data.
The breakdown is the same as `analysis/lift-classification.json` from
2026-11-19, so nothing changed since then.

None of the 601 candidate functions with a site appears in the dispatch census
of a save-load run (`analysis/maps/dispatch-targets-load2.tsv`, 2,942 indirect
call targets). So no function pointer the game used there points at one.

Result: 0 unimplemented sites in Ghidra-known code. The runtime check is in the
next section: a site that ran would be a FATAL.

## Imports (run)

Three runs of the newest exe on the hidden desktop with
`FFXII_AUDIT_IMPORTS=1 FFXII_IMPORT_STATS=1`, at 100% machine load from other
work: `win-audit1.log` (260 s), `win-audit2.log` (960 s), `win-audit3.log`
(600 s), in `A:/AI/ffxii-win/lanes/perf-run`, from the Inner Ward save. All
three loaded the save with scripted Return presses: the 2E0FA0 flags go
0x339f43 (title menu), 0x139203 (loading), 0x41. `win-audit3.log` dumped a
field frame at 71.7 s (Reks in the fortress corridor; the later Return
presses had opened the battle menu). Each run then stayed in the field
until it was stopped, so the runtime checks cover boot, the title, the load
and idle field time with the battle menu open. They do not cover combat or
events.

What they show:

- **Every import the exe binds has an x64 handler.** The audit prints
  `audit: missing` or `audit: x86-only` while each import slot is bound at
  load. That covers all 538 imports, whether or not a path calls them, and
  no run printed either line. `FFXII_IMPORT_STATS` reports appeared, so the
  environment reached the process.
- **No unimplemented site ran** on that path: no FATAL in any run.
- **Lookups made at runtime with no handler.** These go through
  `GetProcAddress` and `LoadLibrary` after load, so the bind-time audit does
  not see them. Each returns NULL, and the game runs on.

| Lookup | What the game does | What it would need |
| --- | --- | --- |
| `advapi32!RegOpenKeyExW` | Looked up with `RegQueryValueExW`, `RegEnumValueW` and `RegCloseKey` (strings next to each other in the exe). Only the first lookup is logged, so the code gives up on the first NULL. | A read-only forwarder to the host registry, or a handler that returns `ERROR_FILE_NOT_FOUND`. Which key it reads is not yet traced. |
| `user32!OpenDesktopA`, `SwitchDesktop`, `CloseDesktop` | Looked up together, next to the string `Default`: probably a check that the user's desktop is the active one (a locked workstation). | Stubs: a fake handle, and TRUE from `SwitchDesktop`. Never forward `SwitchDesktop` to the host, because a run on the hidden desktop would switch the user's real desktop. |
| `LoadLibraryW(atiadlxx.dll / atiadlxy.dll)`, `LoadLibraryExW(nvapi64.dll)` | GPU vendor libraries (AMD ADL, NVIDIA NVAPI), absent on many retail systems, so the game handles their absence. | Nothing, unless a later feature wants vendor GPU queries. |

Target 0 for "imports called with no x64 handler": met for every bound
import. Four runtime lookups have no handler, and none of them stops the
game.

Call rates (`[imports]` reports): `ucrtbase!strncmp` peaks at
362,466 calls a second during boot loading and 50,334 in the next 30 s.
That makes it the next candidate for the lifter's `crt` inline list, which
already covers memcmp, memcpy and memset.

### The `field` script condition, not BACKGROUND

These runs looked stuck at the title at first, for two reasons:

- `skipto <t> field` never fired. The `field` condition (`src/probe.cpp`
  `CondField`) holds only when the talk-target search called 0x3DA5A0
  (return address 0x25BC76) in the last 0.5 s. That happens only with a
  talk candidate in range. The Inner Ward save starts in an empty corridor,
  so the condition stays false in the field. `run/win-a2rec.log` (10:45)
  met it from a different save. Scripts that must detect the field from any
  save should guard on the flags instead: `skipto <t> notflags 339f43` stops
  pressing once the load leaves the title menu.
- Frame dumps from different runs share names (`frame-NNNNNN.ppm`) in one
  folder. The title image first taken as audit1's last frame was
  overwritten at 11:40 by `win-lead-f7a` (21.5 s into boot).

`FFXII_BACKGROUND=1` does not block scripted input. `InjectTestInput` hands
script events straight to `HandleSdlEvent`, so the filter in
`PumpHostEvents` (SwARc `user32_window.cpp`, about line 1325) drops only
real host events. `ShowWindow` activates the game window whatever
`Background()` says. The `fight7.txt` runs after 11:05 also got input:
`win-fight1`, `win-ovverify` and `win-aboff` log `wait advance - met` and
flags cycling through 0x41, 0x0 and 0x27e after the load. `win-ovverify2`
timed out on `wait advance`. The flags alone do not prove these runs
reached combat.

## Reproduce

- Static count: `rg -o --no-filename 'Unimplemented\(c, 0x[0-9A-F]+u, "[^"]*"'`
  over `generated/full`, then match each site to the nearest preceding
  `void f_<VA>(` and to the `min`/`max` columns of `functions.tsv`.
- Run: lane `run-win.sh` (hidden desktop, muted, BelowNormal,
  `FFXII_BACKGROUND=1` forced) with `FFXII_WIN_EXE` set to the exe above,
  `FFXII_AUDIT_IMPORTS=1 FFXII_IMPORT_STATS=1`, and a script that presses
  Return every 5 s (`perf-run/loadlong.txt`; its `field` guard never fires
  on this save, see above).
