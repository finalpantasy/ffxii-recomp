# Kimi lane handoff

Date: 2026-12-08. Base: `runtime-bringup` at `cad1571`. Branch: `kimi-lane`.

All work below is committed. The lane was not pushed or merged. No retail process was started. Game checks used `ffxii-dev launch`, hidden/muted low settings, port 7770, watchdogs below 595 seconds, and PID-only stops.

## Delivered and verified

| Commit | Deliverable | Verification |
|---|---|---|
| `bd6b60d` | `tools/lanelink`, a Rust port with Ninja parsing, main-gen reuse, response files, optional archive, and LLD driver; `analysis/kimi-link-loop.md` | 4/4 tests. Python target/response equivalence. GNU 96.811 s vs LLD 13.458 s = 7.19×. Own-lane Rust link 7.935 s; one-object compile+link 9.084 s. LLD build completed the story A/B without FATAL/Unimplemented/audit errors. |
| `2c28409` | `tools/ffxii-story`, safe save-copy inspection/story/map/flag editor; `analysis/kimi-story-state.md` | 5/5 codec/argument tests. Real save decode-back and CRC repair. On Bhujerba `0x317`, story 1660→5150 changed placed talk objects 30→32 and unplaced 32→30; exactly `0x10001E` and `0x10001F` moved as statically predicted. |
| `247d75d` | `analysis/kimi-profiling.md`: top-30 owner tables for field, battle, and party menu; override decisions and timings | Fresh field/menu runs validated by state and screenshot; established perf-lane battle profile used explicitly. `0x217060` prototype passed final C2 5,000 trials on seeds 1/7 with zero mismatches, but was 27% slower on edge inputs and 51% slower on game-like inputs. Prototype source was removed; no runtime regression is included. |
| `b6d035f` | `analysis/kimi-never-executed.md`: ranked zero-entry candidates and system reach commands | Raw hook/log boundary checked. 13 candidates ranked by byte span, plus setups for battle effects, menus, licenses, Bazaar, hunts, Trial, airships, and save/load. Explicitly scoped, not a global negative proof. |
| `c4e5095` | `analysis/kimi-instruction-coverage.md`: unimplemented census, generic slow paths, exact call sites, proof boundary | Current generated tree/classification has 691 discovered-only Unimplemented sites and zero in Ghidra-known functions. Existing integer/SSE oracle evidence is retained with exclusions stated. Identifies conversion-helper costs and exact hot sites. |
| `a632b54` | SwARc patch `0053`, lazy native scalar/packed float-to-integer conversions; `analysis/kimi-conversion-fast-path.md` | Integer plus plain/soft/lazy SSE oracles all pass with zero failed forms. Full lazy oracle 115.995→112.848 s (2.71% faster). C2 has zero mismatches but mixed timings; two game launches failed before initialization, so no FPS claim. |
| `7bd3075` | Opt-in all-entry runtime tracer plus Rust `coverage-map` merger; expanded `analysis/kimi-never-executed.md` | Tracer covers all 43,312 entries without the 1,024-hook pool. Merger test passes and agrees with runtime counts. Final title/loading run: 1,308 known functions reached, 33,875 zero, 11 discovered-only rows; all 13 prior candidates remain zero. No FATAL/Unimplemented. No field claim. |
| `6a9625a` | `ffxii-dev trace PATH` on-demand activation and a verified field trace | Field position `(421.65,0,157.18)` confirmed before activation. 3,371 known + 32 discovered-only entries, matching the runtime's 3,403. Duplicate start is rejected. Title+field union: 3,527 reached, 31,656 zero. All 13 prior candidates remain zero. No FATAL/Unimplemented. |
| `f9d9f1e` | On-demand menu trace and updated shared-zero map | Menu flags `0x100203`; 1,421 known + 12 discovered-only entries, no FATAL/Unimplemented. Title+field+menu union: 3,560 reached, 31,623 zero. `0x2CF940` ran 7,204 times and is now closed; 12 original candidates remain zero. |
| `740cab8` | Confirmed Inner Ward battle trace and four-scenario map | Action `0x96` executed before activation. 4,528 known + 50 discovered-only entries, no FATAL/Unimplemented. Four-scenario union: 4,774 reached, 30,409 zero. The 12 remaining original candidates stay zero. |
| `263501f` | Late-story Bhujerba trace and five-scenario map | Story 5150/map `0x317`, flags `0x400`, and 32 placed/30 unplaced objects verified. 3,597 known + 36 discovered-only entries, no FATAL/Unimplemented. Five-scenario union: 4,970 reached, 30,213 zero; all 12 remaining original candidates stay zero. |
| `3a59d34` | Screenshot-verified Trial Mode combat trace and six-scenario map | Trial save selection and live Dire Rat combat on map `0x483` verified. 4,610 known + 58 discovered-only entries, no FATAL/Unimplemented. Six-scenario union: 5,465 reached, 29,718 zero; all 12 remaining candidates stay zero. |
| `685cb27` | Story-4000 aerodrome trace and runtime Archades-counter verification | `0x10002A` is placed at `(30.13,0,110.19)` with a valid talk point. 3,408 known + 37 discovered-only entries, no FATAL/Unimplemented. Seven-scenario union: 5,509 reached, 29,674 zero; all 12 remaining candidates stay zero. No flight claim. |
| `53f6fc7` | Airship fare/map-transition trace and eight-scenario map | Counter confirmation reached map `0x7C`; flags stayed `0x139F43`, so no playable-interior/flight claim. 1,985 known + 13 discovered-only entries, no FATAL/Unimplemented. Eight-scenario union: 5,691 reached, 29,492 zero; all 12 remaining candidates stay zero. |
| `8e6b856` | Save-crystal UI traces and ten-scenario map | Visible save list plus slot-selection/confirmation paths, no FATAL/Unimplemented. No `FFXII_001` was created, so no save-write/readback claim. Ten-trace union: 5,743 reached, 29,440 zero; all 12 remaining candidates stay zero. |
| `01ea411` | Rust `lift-route-audit` and expanded instruction proof boundary | 2/2 tests. Full disassembly/generated audit: zero Unimplemented in Ghidra-entry functions, 688 distinct discovered-only trap addresses. 110,388 missing linear-disassembly comments (100,629 `int3`) remain as an explicit exact-chunk/CFG proof gap. |
| `2993928` | Real-field A/B for conversion patch `0053` | Same current-state patched executable and field position for both modes. Render CPU 35.6%→29.3% (17.7% less); game CPU 26.2%→24.4% (6.9% less). Conversion-helper leaf counts fall as expected. No FATAL/Unimplemented and no FPS claim. |
| `fee772f` | Confirmed-battle conversion A/B and contention warning | Both runs execute Attack with no FATAL/Unimplemented. Native uses more CPU, but sampler load differs sharply (156 Hz/25.5% versus 114 Hz/36.6%), so combat is inconclusive-to-unfavorable rather than proof of a patch regression. |
| `014fcf6` | Traced, codec-valid crystal save write | “Save complete” screenshot and valid `FFXII_001`: 353,936 decoded bytes, map `0x215`, CRC `EE36DE09`. The write closes five more candidates, leaving seven. Eleven-trace union: 5,803 reached, 29,380 zero. No readback claim yet. |
| `03981ca` | Save-slot readback through “Load complete” | Readback trace: 2,931 known + 15 discovered-only entries, no FATAL/Unimplemented. Twelve-trace union: 6,295 reached, 28,888 zero; seven original candidates remain. A second attempt stayed on the title, and no restored-field claim is made. |

No generated code, saves, game assets, executables, or run artifacts are tracked. Final source changes are new Rust tools, opt-in entry tracing, one isolated SwARc patch, and `analysis/kimi-*.md`; the rejected override and temporary C2 changes are absent.

## Exact merge order for Claude

Preferred after review: merge `kimi-lane` as one branch into `runtime-bringup` with a merge commit. Do not push from this lane.

If cherry-picking instead, use ancestry order:

1. `c4e5095` — instruction audit, docs only.
2. `2c28409` — story tool and live-verified report.
3. `bd6b60d` — Rust link tool and measured link report.
4. `b6d035f` — scoped zero-entry map, docs only.
5. `247d75d` — profiling report, docs only; contains no enabled override.
6. `a632b54` — lazy conversion patch and measured report; no generated-code dependency.
7. `7bd3075` — opt-in all-entry tracer, Rust merger, and scoped title/loading map.
8. `6a9625a` — on-demand dev activation and verified title+field map.
9. `f9d9f1e` — menu trace; closes `0x2CF940` and updates the shared-zero map.
10. `740cab8` — confirmed battle trace and four-scenario map.
11. `263501f` — late-story Bhujerba trace and five-scenario map.
12. `3a59d34` — Trial Mode combat trace and six-scenario map.
13. `685cb27` — story-locked Archades counter verification and seven-scenario map.
14. `53f6fc7` — airship map-transition trace and eight-scenario map.
15. `8e6b856` — save-crystal UI traces; no save-write claim.
16. `01ea411` — per-site route auditor and exact-chunk/CFG proof gap.
17. `2993928` — real-field conversion A/B; docs only.
18. `fee772f` — battle conversion A/B and contention warning; docs only.
19. `014fcf6` — confirmed crystal save write; closes five candidates.
20. `03981ca` — slot readback through load completion; no restored-field claim.
21. Final `kimi-lane` HEAD — this handoff, docs only.

There are no source-level dependencies among the tool commits. The order above preserves ancestry and keeps all analysis with its corresponding implementation.

## Open work and limitations

1. **Coverage beyond twelve traces:** the union reaches 6,295 known functions with 28,888 zero in every trace. Slot readback reaches “Load complete,” but a restored-field check is still open. Add playable airship interiors/arrival, Trial stage clear/save flow, Bazaar recipes, hunts, and more battle effects before claiming a broader never-executed set. Seven original candidates remain zero.
2. **Instruction proof:** `lift-route-audit` mechanically confirms zero traps in Ghidra-entry functions and reports 688 distinct discovered-only trap addresses. A complete emission proof still needs exact Ghidra chunks and control-flow reachability: 110,388 linear-disassembly sites lack emitted comments, but 100,629 are `int3` padding/data and the current bounding ranges cannot classify the rest reliably. Existing semantic oracle exclusions remain documented in `analysis/kimi-instruction-coverage.md`.
3. **Conversion follow-up:** patch `0053` passes every oracle mode and improves the full lazy oracle and one field capture, but mixed C2 and battle results prevent a general performance claim. Battle contention differed sharply, so neither a regression nor a win is established there. Repeat field and battle under equal low machine load before considering an inline variant that rebuilds generated objects.
4. **Profiling quality:** the established battle ranking was captured at 100% machine load, and the fresh menu tail has only 206 busy game-thread samples. Repeat on a quiet machine before using small share differences for optimization. Rejected fresh battle attempts are not evidence.
5. **Story state:** the save tool verifies specific placement gates, not a coherent late-game playthrough. Party, inventory, hunts, and unrelated dialogue flags may remain inconsistent. No single story value places every special and ordinary NPC simultaneously.
6. **Link archive:** the optional 182 MiB generated archive took 20.918 s to create and showed no useful improvement. Direct LLD plus main-gen object reuse is the recommended loop.

## Reproduction entry points

```bash
CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-kimi \
  cargo test --manifest-path tools/lanelink/Cargo.toml
CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-kimi \
  cargo test --manifest-path tools/ffxii-story/Cargo.toml
```

Detailed build, game, C2, and hyperfine commands are in each `analysis/kimi-*.md` report. Raw measurements and logs remain local under `A:/AI/ffxii-win/lanes/kimi-run/` and are not part of the merge.
