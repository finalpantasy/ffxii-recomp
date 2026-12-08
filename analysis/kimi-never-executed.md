# Kimi: never-executed code map from available run evidence

Date: 2026-12-08. Lane: `kimi-lane`.

## Evidence boundary

A global list of every lifted function not reached by any coverage run is not recoverable from the existing artifacts. Most runs have no function-entry tracing. The dispatch census sees indirect calls only; sampling profiles see positive samples only; action-ID sweeps prove executor/data paths, not every callee. Absence from those artifacts is not a valid negative.

This report therefore separates:

- `zero_instrumented`: an entry hook was installed, the scenario completed, and no call was logged.
- `proxy_reached`: an action or scenario fired, without proving every associated function.
- `unobserved`: no valid function-level negative evidence.

The only defensible cross-checked zero-entry candidates are 13 functions from `win-lprobe1.log`, one boot/save-load/field run using `examples/luau-cached-attack/loadprobe.luau`. The script hooked 28 functions and logged each one's first two calls. Thirteen have no call line. No positive entries for these 13 were found in the available dispatch census, coverage logs, or sampling profiles. Later uninstrumented runs may still have executed them, so they are candidates for the next instrumented run, not a timeless “never executed” assertion.

## Ranked zero-entry candidates

Byte span is `max - min + 1` from `analysis/maps/functions.tsv`, including trailing alignment. Total span: 5,473 bytes.

| Rank | Function | Bytes | Group confidence | Static reachability / next trigger |
|---:|---|---:|---|---|
| 1 | `0x002CF940` | 929 | Unassigned | Task handler created by `0x2CF8B0`; creators at `0x280E78`, `0x281A16`, `0x57B965`. Exercise the associated task/menu lifecycle. |
| 2 | `0x00581DA0` | 640 | Save/load UI, probable | Save-block consumer called by `0x581B70`; drive different UI state/index branches. |
| 3 | `0x00583D60` | 622 | Save/load UI, probable | Called at `0x581EE7` and `0x5844BE`; try empty/occupied slots, overwrite, and selections. |
| 4 | `0x00394130` | 530 | Unassigned | Task handler created at `0x39464D`; feature not identified. |
| 5 | `0x00581B70` | 514 | Save/load UI, probable | Callback registered at `0x581B2A`; exercise its eight state branches. |
| 6 | `0x00580CD0` | 472 | Menus/UI, probable | `message == 15` branch at `0x5804D0`; open/close the owning UI and its message-15 lifecycle. |
| 7 | `0x00229B40` | 469 | Save/load | Conditional call at `0x3147BB`; compare New Game, ordinary load, and Trial save 027. |
| 8 | `0x0057E310` | 436 | Menus/UI, probable | Task lifecycle helper called at `0x57E51B`/`0x57E5E6`; enter and leave the owning task/UI. |
| 9 | `0x005819F0` | 372 | Save/load UI, probable | Child task handler created around `0x580FFF`; exercise the parent UI flow. |
| 10 | `0x005844A0` | 223 | Save/load | Called at `0x27F953` and `0x3147DF`; repeat load variants with `0x229B40`. |
| 11 | `0x00583C00` | 166 | Save/load UI, probable | Conditional on global `0x2CA99B8`; activate the corresponding UI/object branch. |
| 12 | `0x002EF300` | 65 | Unassigned | Content-specific call at `0x50D9C1`; not demonstrably save-screen code. |
| 13 | `0x002EF390` | 35 | Script flag/content | Predicate over save bytes `+0xC00 + index`, called at `0x1C17C3`; needs content with that flag. |

The `0x57E310`–`0x5844A0` address cluster supports UI/save-load investigation but is not enough to assign every function to a named screen. Unassigned rows stay unassigned.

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
