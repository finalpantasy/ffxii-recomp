# Deterministic mode and input replay

## Use

```
ffxii_recomp --record session.rec [--state-log rec.state] [--record-ticks N]
ffxii_recomp --replay session.rec --state-log play.state
ffxii-dev replay-check --replay session.rec --exe-a <old> --exe-b <new> --data <dir> --game <dir> --out <dir> [--map HEX:ENT]
ffxii-dev replay-diff a.state b.state
```

`--deterministic` alone applies the virtual clock and sync point. Record and replay
imply it. Use `--quick --map HEX:ENT` so every run loads the same save and place,
and start every run from its own copy of the data folder (`replay-check` does).

## What varies between runs

| Source | Handling |
|---|---|
| Wall clock (QueryPerformanceCounter, tick counts, system time, `_time64`, RDTSC) | The simulation thread reads a virtual clock, 1/60 s per frame body (SwARc patch 0120). Other threads keep real time, because the render thread paces on it and waits need real deadlines. |
| Effects RNG (float at 0x1EF93E8, twin 0x22D92E0) | Reseeded at the sync point. |
| Battle LCG (0x22C256C, seeded from a map-load counter) | Reseeded at the sync point. |
| MT19937 at 0x1F7F600 (seeded from time at boot; random directions) | Reseeded through the game's own seed functions. |
| Tick counter and half-rate parity | Reset during the sync. |
| Number of frame bodies loading takes | RNGs are held while the map reloads. |
| Late confirm press from `--quick` leaving the battle menu open | Cancelled with the virtual pad before the sync. |
| File loads finishing at disk speed | Loads asked for by the simulation thread run at once (below). |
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
tick and fields.

## Results (save 029, Golmore `--map 1BF:2`, 7200 ticks, scripted field and battle input)

Not yet reproducible over the whole session. One recording run and two replays of
the final build, every field compared:

| Pair | Identical ticks | First difference |
|---|---|---|
| record vs replay 1 | 2,913 | actor 0 gets its position (a tick or more earlier in one run) |
| record vs replay 2 | 2,914 | the same |
| replay 1 vs replay 2 | 2,913 | the same |

A later pair of replays cut off at 2,930 ticks matched on every field, so the
split does not happen in every pair. Party HP ended equal in all three runs of
the final build; the scripted input causes little combat.

Before loads were made synchronous, the effects RNG differed from tick 1 to 3
and one actor could still be unloaded when recording started. Neither was seen
since.

## The load queue

The request manager is at `[0x1F81160]`. `0x1A0BB0` and `0x1A0C50` (manager,
request, run_now) put a request on a locked list (`+0x50`, lock `+0x28`); a
loader thread runs it with `0x1A07B0`, which calls the callback or queues it at
`+0x98`, then returns the request to the pool (`+0xB8`). In deterministic mode,
requests queued by the simulation thread are passed `run_now = 1`, so they are
done before the call returns (729 during the save load and map reload in this
session).

## What still diverges

- **One actor placement near tick 2913.** No file is opened and no request is
  queued after the sync point (traced on every thread), so this is not disk
  loading. Something else finishes on another thread's time; work handed to the
  render thread is a guess, not tested. Next step: find what writes the actor's
  flags and position (`actor +0` bits 0x01800000, `+0xF0`) at that tick.

## Limits

- 60 fps only.
- Sound completion and movie playback still follow real time; a session that
  waits on a voice line or a movie may drift.
- Mouse input is not recorded. A live recording made with no pad connected was not
  tested.
- A recording is tied to the save, map and build of the game data it was made on.
  Recordings and saves stay out of the repository.
