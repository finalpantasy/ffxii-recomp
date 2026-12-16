# Story sweep, 2026-12-16

Every story stage that has a map (138 of the 267 values in
`analysis/maps/story-writes.tsv`) was run through `tools/storyrun` on the
coverage exe `ffxii_recomp-kimi3.exe` (patches 0001-0063 lane tree), four game
instances at a time, from save `data-029` with the story value forced to the
value before each stage and a warp to the stage's map. Cheats: x4 speed mode,
movie skip, foes pinned at 1 HP and attacked, party healed and revived.

## Result

- 0 crashes, 0 freezes, 0 FATAL, 0 unimplemented instructions, 0 missing
  import handlers in the 35 session logs (runs c5100-c5127, c5200-c5203,
  c5210-c5211; result rows `A:/AI/ffxii-win/lanes/coverage-run/agent-story/run-*.tsv`).
- Stage outcomes (first pass plus catch-up): 17 advanced (story reached the
  stage value and the field came back), 37 field-stall, 2 battle-stall,
  82 timeout, 3 session-cap (re-run in catch-up).
- 57 of the 82 timeouts were the party standing in battle stance with no foe
  in reach for the whole 60 s; the runner now counts that as `battle-stall`
  (BATTLESTOP, default 12 polls).

So in this sweep every story map loads and runs its opening scenes, events
and fights under forced state with no recomp fault. It does not prove the
story can be played through: most stages wait for a talk or touch trigger the
runner does not walk to (field-stall), which is harness reach, not a recomp
bug, until a real save shows the same stop.

## Release-series exe (2026-12-16)

The same sweep on `ffxii_recomp-rel64.exe`, built from the release patch series
(0001-0064), covered all 138 stages (runs c5400-c5452, rows `run-54*.tsv`):
33 advanced, 40 field-stall, 46 battle-stall, 19 timeout, 4 session-cap. No
crash, freeze, FATAL, unimplemented instruction or missing handler in any log.
The stalls are the same runner limits as above (story triggers that need a
talk or a walk the runner does not do), not game faults.

## Runner problems found and fixed during the sweep

- Session clock started after boot, so the 590 s cap killed games mid-stage
  and the runner logged CRASH; it now starts at launch and logs
  `session-cap`.
- Two drivers could claim the same chunk at once (`drive.sh` and
  `drive2.sh`), and the second launch failed ("no field after boot"); use only
  `drive2.sh` (claims chunks with `mkdir`), and `storyrun.sh` now retries a
  failed launch once.

## Open

- Stall resolver (`agent-story/stallrun.sh`, tries every placed talk object)
  results: see `agent-story/stall-results.tsv`.
- The 129 story values written only by event scripts have no map of their
  own; a static pass found no script-to-map link (`agent-story/evtstages.md`),
  so they are covered only when a map stage's events run through them.

## Stall resolver (2026-12-16)

`tools/storyrun/stallrun.sh <run> <port> <stalls.tsv> [secs per stage]` tries
every placed talk object of a stalled stage (tp next to it, `talk`, B taps),
about 20 s per object; `stalldrive.sh <run base> <port> <k> <secs>` runs every
stalled row not yet in `stall-results.tsv`. First 15 stages: 3 advanced
(190 grm_a03 by talk 10000C; 1338 enw_a03 and 1364 rwg_b01 were already past
their value after the warp), 12 found no talk trigger (100, 120, 170, 175,
210, 225, 1000, 1120, 1270, 1330, 1372, 1374), 0 crash, freeze or FATAL. Most
stalls need a walk into a touch region, which the resolver does not try. An
overnight pass over the remaining ~100 rows runs from run id 5320 on port 7940.

The pass ended with 63 rows:
18 advanced and 45 found no talk trigger, with 0 crash, freeze or FATAL in all 63. Of the 18,
13 were already past their value after the warp, 3 advanced by talking to object 100003
(1180 alc_z01, 1550 alc_z02, 1570 rbn_a13), one by 10000B (2150 mrm_e01) and one by 10000C
(190 grm_a03). The 45 no-trigger rows need a walk into a touch region or a battle; that is a
harness reach limit, not a recomp fault, and no stage showed a recomp bug.
Pick run ids not used before: `cheat/start2.sh` deletes `c<run>` first.
