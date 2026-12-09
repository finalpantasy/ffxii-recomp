# Kimi: never-executed code map from available run evidence

Date: 2026-12-08. Lane: `kimi-lane`.

## Evidence boundary

A global list of every lifted function not reached by any coverage run was not recoverable from the original artifacts. Most runs had no function-entry tracing. The dispatch census sees indirect calls only; sampling profiles see positive samples only; action-ID sweeps prove executor/data paths, not every callee. Absence from those artifacts was not a valid negative. The all-entry tracer added below supplies direct evidence for new runs.

This report therefore separates:

- `zero_instrumented`: an entry hook was installed, the scenario completed, and no call was logged.
- `proxy_reached`: an action or scenario fired, without proving every associated function.
- `unobserved`: no valid function-level negative evidence.

The only defensible cross-checked zero-entry candidates are 13 functions from `win-lprobe1.log`, one boot/save-load/field run using `examples/luau-cached-attack/loadprobe.luau`. The script hooked 28 functions and logged each one's first two calls. Thirteen have no call line. No positive entries for these 13 were found in the available dispatch census, coverage logs, or sampling profiles. Later uninstrumented runs may still have executed them, so they are candidates for the next instrumented run, not a timeless “never executed” assertion.

## Ranked zero-entry candidates

Byte span is `max - min + 1` from `analysis/maps/functions.tsv`, including trailing alignment. Total span: 5,473 bytes.

| Rank | Function | Bytes | Group confidence | Static reachability / next trigger |
|---:|---|---:|---|---|
| 1 | `0x002CF940` | 929 | Menus/task; reached later | Task handler created by `0x2CF8B0`; creators at `0x280E78`, `0x281A16`, `0x57B965`. **Reached 7,204 times in the later menu trace.** |
| 2 | `0x00581DA0` | 640 | Save/load UI; reached | **6 calls in the confirmed save write.** |
| 3 | `0x00583D60` | 622 | Save/load UI; reached | **1 call in the confirmed save write.** |
| 4 | `0x00394130` | 530 | Unassigned | Task handler created at `0x39464D`; feature not identified. |
| 5 | `0x00581B70` | 514 | Save/load UI; reached | **7 calls in the confirmed save write.** |
| 6 | `0x00580CD0` | 472 | Menus/UI; reached | **1 call in the confirmed save write.** |
| 7 | `0x00229B40` | 469 | Save/load | Conditional call at `0x3147BB`; compare New Game, ordinary load, and Trial save 027. |
| 8 | `0x0057E310` | 436 | Menus/UI, probable | Task lifecycle helper called at `0x57E51B`/`0x57E5E6`; enter and leave the owning task/UI. |
| 9 | `0x005819F0` | 372 | Save/load UI; reached | **44 calls in the confirmed save write.** |
| 10 | `0x005844A0` | 223 | Save/load | Called at `0x27F953` and `0x3147DF`; repeat load variants with `0x229B40`. |
| 11 | `0x00583C00` | 166 | Save/load UI, probable | Conditional on global `0x2CA99B8`; activate the corresponding UI/object branch. |
| 12 | `0x002EF300` | 65 | Unassigned | Content-specific call at `0x50D9C1`; not demonstrably save-screen code. |
| 13 | `0x002EF390` | 35 | Script flag/content | Predicate over save bytes `+0xC00 + index`, called at `0x1C17C3`; needs content with that flag. |

The `0x57E310`–`0x5844A0` address cluster supports UI/save-load investigation but is not enough to assign every function to a named screen. Unassigned rows stay unassigned.

## All-entry tracer and ranked zero map

`src/entry_trace.cpp` now provides opt-in coverage of all 43,312 lifted table entries. It installs one callback per row directly, sets the existing per-thread skip token, and calls the original row without using the 1,024-entry `SetEntryHook` trampoline pool. Hooks are installed before overrides and native mods, with explicit previous-hook chaining. `g_xmm_clean_unsafe` is set while tracing. Snapshots write nonzero counts every five seconds, so watchdog stops still leave useful output. With no `FFXII_ENTRY_TRACE`, no hooks or worker thread are installed.

`FFXII_ENTRY_TRACE_DELAY=N` delays hook installation by N seconds (capped at 600) to let boot complete. This was necessary because immediate tracing stopped making progress in the initial check. That failed check is not counted as a completed scenario.

`tools/coverage-map` is a dependency-free Rust merger. Its test covers function parsing, multiple traces, unknown rows, zero rows, and chunk metadata. Example:

```bash
D=A:/AI/ffxii-win/cargo-target-kimi/release/ffxii-dev.exe
$D --port 7770 launch --data DATA --run-dir RUN --secs 595 --exe EXE \
  --env FFXII_ENTRY_TRACE=A:/AI/ffxii-win/lanes/kimi-run/trace/full.tsv \
  --env FFXII_ENTRY_TRACE_DELAY=30

M=A:/AI/ffxii-win/cargo-target-kimi/release/coverage-map.exe
$M --functions analysis/maps/functions.tsv --out full-map.tsv full.tsv
$M --functions analysis/maps/functions.tsv --out full-zeros.tsv --zeros full.tsv
```

The final run reached title flags `0x339F43`, then remained in load rather than reaching a player position. It is therefore **title/loading coverage only**, not field coverage. It has no FATAL or Unimplemented line. Results:

| Metric | Count |
|---|---:|
| Ghidra-known functions reached | 1,308 |
| Additional discovered-only trace rows | 11 |
| Known functions zero in this run | 33,875 |
| Zero-function bounding span, including multi-chunk ranges | 18,394,129 bytes |

All 13 earlier zero-entry candidates remain zero in this second instrumented scenario. The raw per-function and zero-only TSVs are local under `kimi-run/trace/`.

Largest zero **single-chunk** bounding spans in this run:

| Entry | Span bytes |
|---|---:|
| `0x004B1190` | 32,136 |
| `0x004C8320` | 28,422 |
| `0x006FF900` | 23,568 |
| `0x004EF940` | 22,073 |
| `0x003CD840` | 21,276 |
| `0x003D2B60` | 20,710 |
| `0x00438860` | 20,603 |
| `0x004D40E0` | 14,891 |
| `0x0025E4C0` | 14,646 |
| `0x001D1660` | 13,753 |

For multi-chunk functions, `max - min + 1` can span unrelated code and exceed 1 MiB. The merger therefore reports `chunks` and ranks single-chunk functions first. Span is an upper bound, including alignment, not an exact instruction-byte count. These ten remain unassigned to a named system until their callers or a later traced scenario identifies them.

### On-demand field trace

`ffxii-dev trace <path.tsv>` now starts the same tracer through the dev server after the game is ready. This avoids using boot-time frame gates as a proxy for the field. The command rejects a second start with `trace already active or unsupported`.

The on-demand run loaded save 029 normally, reached player position `(421.65, 0, 157.18)`, and only then started tracing. It ran for 30 seconds and stopped by PID 51216. Results:

| Metric | Field trace |
|---|---:|
| Known functions reached | 3,371 |
| Additional discovered-only rows | 32 |
| Runtime total (known + discovered) | 3,403, matching the log |
| Known functions zero | 31,812 |

The field log has no FATAL or Unimplemented line. All 13 original candidates are zero in this field observation as well as the title/loading observation.

Merging `full.tsv` and `field-on-demand.tsv` gives 3,527 known functions reached in the union and **31,656 zero in both** (17,327,205 bounding-span bytes). The combined TSV retains separate `run_1` and `run_2` call counts, so later merges can distinguish scenario-specific zeroes. The largest shared-zero single-chunk entries are the title/loading table above except `0x25E4C0`, which ran in the field and is no longer in the shared-zero set.

This is now a reproducible title/loading + field map, not yet battle, menu, Trial Mode, or full-campaign coverage.

### On-demand menu trace

A separate run loaded save 029, opened the party-assignment menu, and confirmed flags `0x100203` on map `0x215` before tracing. It ran for 30 seconds and stopped by PID 63532, with no FATAL or Unimplemented line.

| Metric | Menu trace |
|---|---:|
| Known functions reached | 1,421 |
| Additional discovered-only rows | 12 |
| Known functions zero | 33,762 |

The title/loading + field + menu union reaches **3,560** known functions; **31,623** are zero in all three. Per-scenario columns are retained in `title-field-menu-map.tsv`.

`0x2CF940` ran **7,204 times** in the menu, closing the largest original zero-entry candidate and confirming its task/menu lifecycle. The other 12 original candidates remained zero through the title/loading, field, and menu observations. The later confirmed save write closes five of them.

### On-demand battle trace

The Inner Ward `fight2.txt` route used low settings copied into its data folder. An initial position-gated attempt expired before the field arrived and was rejected. The accepted run gated on title flags, armed the existing foe-HP pin, and then waited directly for action-executor evidence instead of a player-position proxy.

Action `0x96` (Attack) executed before tracing started. The run traced for 30 seconds with party healing and stopped by PID 47748, with no FATAL or Unimplemented line.

| Metric | Battle trace |
|---|---:|
| Known functions reached | 4,528 |
| Additional discovered-only rows | 50 |
| Known functions zero | 30,655 |

The title/loading + field + menu + battle union reaches **4,774** known functions; **30,409** are zero in all four, with 13,002,728 bounding-span bytes. Every remaining original candidate except the menu-reached `0x2CF940` stays zero in every observation. The battle action does not prove all effect handlers or animations ran; the per-run TSV columns keep that boundary explicit.

### Late-story Bhujerba trace

The `ffxii-story` late copy (story 5150, map `0x317`, entrance 0) loaded normally. State flags were `0x400`; `talkables` returned 62 rows with 30 unplaced and 32 placed, matching the verified story A/B. Tracing then ran for 30 seconds and stopped by PID 1496, with no FATAL or Unimplemented line.

| Metric | Late-story trace |
|---|---:|
| Known functions reached | 3,597 |
| Additional discovered-only rows | 36 |
| Known functions zero | 31,586 |

The five-scenario union reaches **4,970** known functions; **30,213** are zero in every trace, with 12,452,595 bounding-span bytes. All 12 remaining original candidates are zero in the late-story observation too. `five-scenario-map.tsv` preserves separate call counts for title/loading, field, menu, battle, and late-story field runs.

This verifies the late map's executed code, not a coherent full late-game playthrough or all of its optional events.

### Trial Mode combat trace

The title UI entered Trial Mode from Load with one D-pad-down step. The run selected the Ozmone save, accepted the load-complete prompt, and transitioned through map `0x483` loading into visible live combat against Dire Rat. `trial-stage3.png` confirms the battle, party, and combat log; state flags were 0. Tracing ran for 30 seconds and stopped by PID 47156, with no FATAL or Unimplemented line.

| Metric | Trial trace |
|---|---:|
| Known functions reached | 4,610 |
| Additional discovered-only rows | 58 |
| Known functions zero | 30,573 |

The six-scenario union reaches **5,465** known functions; **29,718** are zero in every trace, with 12,285,661 bounding-span bytes. All 12 remaining original candidates stay zero in Trial Mode too. The six-column map covers title/loading, field, menu, ordinary battle, late-story field, and Trial combat.

This verifies Trial entry and live stage combat, not a stage clear, Trial save warning, or every stage.

### Story-4000 aerodrome trace

The save-copy tool produced a story-4000, map `0x314`, entrance-0 save. It loaded with field flags `0x400`. `talkables` shows the previously story-locked Archades counter `0x10002A` placed at `(30.13, 0, 110.19)`, with talk point `(30.13,108.79)`. This verifies the EBP `story >= 4000` gate at runtime. Tracing ran for 30 seconds and stopped by PID 39164, with no FATAL or Unimplemented line.

| Metric | Aerodrome trace |
|---|---:|
| Known functions reached | 3,408 |
| Additional discovered-only rows | 37 |
| Known functions zero | 31,775 |

The seven-scenario union reaches **5,509** known functions; **29,674** are zero in every trace, with 12,280,900 bounding-span bytes. All 12 remaining original candidates stay zero. This covers the map and counter placement, not an actual airship flight.

### Airship fare and map-transition trace

A fare-path attempt with tracing enabled at the counter remained on map `0x314` with transition flags and was rejected as a flight. A second run completed the counter confirmation without tracing and reached map `0x7C`; tracing then ran for 30 seconds and stopped by PID 21700, with no FATAL or Unimplemented line.

| Metric | Airship map-transition trace |
|---|---:|
| Known functions reached | 1,985 |
| Additional discovered-only rows | 13 |
| Known functions zero | 33,198 |

Flags remained `0x139F43`, so this is evidence for the fare/map-transition path only, not a playable airship interior or completed flight. The eight-scenario union reaches **5,691** known functions; **29,492** are zero in every trace, with 12,212,481 bounding-span bytes. All 12 remaining original candidates stay zero.

### Save-crystal UI traces

The known crystal `0x100014` opened a visible file list on unused slot 001, confirmed by `save-ui.png` with flags `0x339203`. The list trace ran for 30 seconds and stopped by PID 12576: 1,380 known functions and 11 discovered-only rows, with no FATAL or Unimplemented line.

A second run traced slot selection and confirmation input for 30 seconds, reaching 1,690 known functions and 13 discovered-only rows, with no FATAL or Unimplemented line. **No `FFXII_001` was created**, so this is not save-write or readback evidence. That attempt remains a UI-interaction trace only.

The ten-trace union reaches **5,743** known functions; **29,440** are zero in every trace, with 12,199,079 bounding-span bytes. All 12 remaining original candidates stay zero. Actual readback remains open. The later interactive write below succeeded where these fixed-delay attempts failed.

### Confirmed crystal save write

The successful interactive sequence exposed the exact blockers in the earlier fixed scripts: after choosing the crystal's Yes, a **“Checking save data”** modal must finish before slot input. Selecting unused slot 001 then opens a confirmation that defaults to **No**; one D-pad-up followed by B selects Yes. Tracing was active from the ready slot list through the write.

`save-write-complete.png` shows “Save complete” and the Ozmone entry in slot 001. The process stopped by PID 62528. The new `FFXII_001` is 9,987 bytes encoded and passes `ffxii-story inspect`: 353,936 bytes decoded, rotation 17, story 1660, map `0x215`, entrance 9, CRC `EE36DE09`. The run has no FATAL or Unimplemented line.

| Metric | Confirmed save-write trace |
|---|---:|
| Known functions reached | 1,923 |
| Additional discovered-only rows | 13 |
| Known functions zero | 33,260 |

The write closes five more candidates: `0x581DA0` (6 calls), `0x583D60` (1), `0x581B70` (7), `0x580CD0` (1), and `0x5819F0` (44). **Seven** original candidates remain unreached. The 11-trace union reaches **5,803** known functions, with **29,380** zero in every trace and 12,185,466 bounding-span bytes.

This verifies a real crystal save write and codec-valid output, but not yet readback from that slot.

### Save-slot readback

The readback run showed the new slot 001 selected, loaded it with tracing active, and reached **“Load complete”** in `readback-loaded.png`. It stopped by PID 59696 with no FATAL or Unimplemented line.

| Metric | Readback trace |
|---|---:|
| Known functions reached | 2,931 |
| Additional discovered-only rows | 15 |
| Known functions zero | 32,252 |

A post-overlay field-position check was too early and returned no position. A second attempt stayed on the title and is rejected. Accordingly, this proves slot readback through load completion, **not** a verified return to the field. The 12-trace union reaches **6,295** known functions; **28,888** are zero in every trace, with 11,909,790 bounding-span bytes. None of the seven remaining original candidates ran in this readback.

## Requested systems and how to reach the next evidence

Use `ffxii-dev` on ports 7770–7779. These setups are for new runs with entry watches armed before the action. They do not retrofit function coverage onto old logs.

| System | Current function-level result | Save state / commands for the next instrumented run | Reachability |
|---|---|---|---|
| Battle effects | No unique handler can be named from unobserved action IDs. All 543 action records reference 17 handler VAs; none is exclusive to unused entries or `0xB6`–`0xBA`. | Save 029, Ozmone Plain: `warp 215`; use the existing `act` setup for `B6 B7 B8 B9 BA`, then hook the 17 handler VAs and run real foe animations. This adds executor/data coverage, not proof of all conditional callees. | High |
| Menus | Only the tentative UI candidates above. | Save 029; arm watches, `tap y`, exercise less-used panels and every open/close path; read `counts` afterward. | High |
| License board | No negative function rows; `0x323910` is positively dev-called. | Save 029: `lp all 9999`, open Main Menu > Licenses, buy through the board UI rather than `licenses all`. | High |
| Bazaar | Ordinary buy/sell is not recipe coverage; no function negatives. | `give 2000-20FF 20`, `warp 122`, `talk 300016`, select **Bazaar**, buy a recipe while watches are armed. | High |
| Hunts/clan | No function-level negative rows. | Save 029: `warp 12E`, `talkables`; accept an open hunt, defeat its mark, claim reward. Use an earlier save if no hunt is open. | Medium |
| Trial Mode | No function list; mode entry is uninstrumented. | Seed save 027 (map `0x493`), enter Trial Mode from the title, clear a stage, and test Trial save/load with watches armed before entry. | Medium |
| Airships | No function-level negative rows; story-locked routes are now reachable. | Use `ffxii-story set INPUT OUTPUT --story 4000 --map 0x314 --entrance 0`, launch the copy, then `talkables`; Archades counter `0x10002A` should be placed. For late Bhujerba population use story 5150/map `0x317`, verified in `analysis/kimi-story-state.md`. | High after story patch |
| Save/load | The 13 scoped zero-entry candidates are the main list above. | Arm all 13 watches, then repeat crystal save/readback, new empty slot, occupied-slot overwrite, and Trial-save warning. Read `counts` after each completed scenario. | High |

### Battle table cross-check

The executor's handler-index lists are at guest VA `0x1EF96C0` and handler pointers at `0x1EFA5C0`, referenced by the action executor disassembly around `0x385F60`. `B6`, `B8`, and `BA` use effect class 7, handler index 2, `0x387FD0`; covered Esper actions `C0`–`CF` share those classes. `B7` and `B9` use class 105 with an empty handler list. This rules out a fabricated “unique unreached battle handler” table, but does not prove every handler's early-exit paths ran.

## Entry-watch commands

With `D` set to the current `ffxii-dev` binary and a port in 7770–7779:

```bash
$D lua 'for _,v in ipairs{0x229B40,0x2CF940,0x2EF300,0x2EF390,0x394130,0x57E310,0x580CD0,0x5819F0,0x581B70,0x581DA0,0x583C00,0x583D60,0x5844A0} do local r=dev.watch(v); if r~="watching" and r~="already watched" then error(r) end end return "armed"'
# Complete exactly one labelled scenario.
$D lua 'return dev.counts()' > scenario-counts.txt
```

Use a long-form result schema so later runs can be aggregated without losing scope:

```text
run_id  scenario  group  function_va  byte_span  lift_origin
instrument  proxy_key  calls  first_seen_tick  status
static_reachability  next_setup  artifact_path  notes
```

Valid statuses: `reached_entry`, `zero_instrumented`, `proxy_reached`, `unobserved`, and `unknown`. A global never-reached map requires the same candidate set instrumented across every contributing run, or a new low-overhead all-entry trace. The existing `SetEntryHook` trampoline pool is limited to 1,024 functions, so it cannot simply be applied to all 35,183 rows without a new runtime mechanism.

## Artifacts inspected

- `examples/luau-cached-attack/loadprobe.luau` and local run log `win-lprobe1.log`.
- `analysis/maps/functions.tsv`, `analysis/maps/dispatch-targets-load2.tsv`, and `analysis/lift-classification.json`.
- Coverage action-sweep artifacts and `analysis/coverage-audit.md`.
- Existing sampling profiles and static disassembly `tza.asm`.

No retail process or new game run was used for this report.
