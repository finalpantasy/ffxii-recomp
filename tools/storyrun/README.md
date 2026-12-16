# Story runner

Plays through the whole story ladder with cheats and the game's own x4 speed
mode, so problems show up without playing the game by hand. It drives a
dev-port build (`FFXII_DEVPORT`, `tools/ffxii-dev`) and expects the coverage
lane layout (`A:/AI/ffxii-win/lanes/coverage-run`, `cheat/start2.sh`, save
folder `data-029`).

- `stages.tsv`: every story value from `analysis/maps/story-writes.tsv`, the
  value before it, and the map of the first map script that writes it (map
  ids from `tools/map_ids.py`). `mapstages.tsv` keeps the 138 rows that have
  a map (the other 129 values are written by events with no map of their own).
- `storyrun.sh <run> <port> <stages> <first> <count> [secs]`: one game
  session. For each stage: story = value before, `warp <map> 0`, then every
  2 s: force x4 speed (0x1FD4A98 = 2, 0x2064AD2 = 1) and skip a playing movie
  (`sr.luau`), tap B through events, kill foes in battle (foes pinned at 1 HP,
  `act e3`, heal, revive), close save prompts. A row per stage goes to
  `run-<run>.tsv` with the result: `advanced` (story reached the value and the
  field came back), `field-stall` (free field, value not reached: usually a
  talk or touch trigger the runner does not walk to), `timeout`, `FREEZE`
  (tick counter stopped for 12 s; screenshot and optional `HOTPROF` profile)
  or `CRASH` (dev port gone; log tail saved). FATAL lines are counted per stage.
- `drive.sh <lane 0|1> <run base> <port> [stages per session]`: runs every
  other chunk, so two lanes cover the list side by side; log greps for
  unimplemented instructions and missing handlers go to `issues.txt`.

The story values are forced, so a scene can see state it would never see in
play (party, items, flags). Treat a `field-stall` or `timeout` as harness
reach until a normal save shows the same thing; `CRASH`, `FREEZE` and FATAL
are the findings.
