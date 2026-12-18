# Deterministic mode and input replay

## Use

```
ffxii_recomp --record session.rec [--state-log rec.state] [--record-ticks N]
ffxii_recomp --replay session.rec --state-log play.state
ffxii-dev replay-check --replay session.rec --exe-a <old> --exe-b <new> --data <dir> --game <dir> --out <dir> [--map HEX:ENT] [--strict]
ffxii-dev replay-diff a.state b.state [--strict]
```

`--deterministic` alone applies the virtual clock and sync point. Record and replay
imply it. Use `--quick --map HEX:ENT` so every run loads the same save and place,
and start every run from its own copy of the data folder (`replay-check` does).

## What varies between runs

| Source | Handling |
|---|---|
| Wall clock (QueryPerformanceCounter, tick counts, system time, `_time64`, RDTSC) | The simulation thread reads a virtual clock, 1/60 s per frame body (SwARc patch 0120). Other threads keep real time, because the render thread paces on it and waits need real deadlines. |
| Effects RNG (float at 0x1EF93E8, twin 0x22D92E0) | Reseeded at the sync point. Still differs afterwards, see below. |
| Battle LCG (0x22C256C, seeded from a map-load counter) | Reseeded at the sync point. |
| MT19937 at 0x1F7F600 (seeded from time at boot; random directions) | Reseeded through the game's own seed functions. |
| Tick counter and half-rate parity | Reset during the sync. |
| Number of frame bodies loading takes | RNGs are held while the map reloads. |
| Late confirm press from `--quick` leaving the battle menu open | Cancelled with the virtual pad before the sync. |
| Pad input | Recorded and replayed as the block the game reads, once per tick. |

## Sync point

1. Wait for 600 bodies of free field, so the first load's streaming finishes.
2. Reload the same map through the game's map-change request (0x314440), with the
   RNGs held while it loads.
3. Reset clock, ticks and parity at the first free body, wait 180 bodies.
4. Anchor: reseed, tick 0. Recording and replay start here.

## State log

One line per tick: map, story, scene flags, both RNG states, party HP/MP/status and
every actor's flags, HP and position. `replay-diff` reports the first differing
tick and fields. It skips the effects RNG unless `--strict`.

## Results (save 029, Golmore `--map 1BF:2`, 7200 ticks, scripted field and battle input)

Not yet reproducible over the whole session. One recording run and two replays of
the final build:

| Pair | Identical ticks | First difference |
|---|---|---|
| record vs replay 1 | 2,913 | actor 3 position (placed in one run, not yet in the other) |
| record vs replay 2 | 2,913 | the same |
| replay 1 vs replay 2 | 2,915 | the same |

After that the runs drift: party HP or status first differs at tick 4539 to 4673,
and the last party member's final HP is 987, 969 and 1139 (of 1139). The other
party members ended at their starting HP, so the input script exercises only a
little combat.

One earlier run, with a 180-body first wait, gave a record and replay identical
for all 7,200 ticks (effects RNG excluded); the second replay of that pair
differed from tick 0. So a fully matching run happens when loading lands the same
way, but it is not reliable yet.

## What still diverges

- **Asset streaming.** Loader threads finish at real-time speed, so an actor can be
  placed some ticks earlier in one run than another (seen: actor 3 around tick
  2915, 7 ticks apart; with a shorter first wait, actor 4 not loaded at tick 0).
  Everything that reads that actor then drifts. Fixing it means making the
  simulation wait for outstanding loads at a fixed tick, which needs the game's
  load queue traced.
- **Effects RNG.** All draws come from the simulation thread, but ticks 1 and 2
  drew a different number (15 against 17 and 19), likely effects alive from before
  the sync. Later ticks draw equal counts from shifted states.

## Limits

- 60 fps only.
- Sound completion and movie playback still follow real time; a session that
  waits on a voice line or a movie may drift.
- Mouse input is not recorded. A live recording made with no pad connected was not
  tested.
- A recording is tied to the save, map and build of the game data it was made on.
  Recordings and saves stay out of the repository.
