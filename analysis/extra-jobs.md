# Extra jobs (more than 12)

`src/extra_jobs.cpp` lets mods add jobs beside the game's twelve. Status (2026-12-17): verified in one hidden, muted run series. A 13th job shows on page 2 of the job wheel, can be picked, opens its own license board, and survives save and load. With the mod gone, the job falls back to none.

## Mod format

```
<mod>/jobs/extra/<id>.txt   line 1: name; lines 2-3: description (optional)
<mod>/jobs/extra/<id>.bin   the whole licd board file (as ps2data/.../board_N.bin)
```

`id` is 12 to 119. If two mods use the same id, the higher-ranked mod wins. `ffxii-mod` writes these files for every custom job with no `replaces` slot. It gives each one the lowest id that no other mod in the folder uses, keeps that id in the job's json as `game_id`, and drops the files when the job takes a slot or is deleted.

## How it works: slot borrowing

The game keeps job ids in a byte, but its code only handles 0-11. The 12 board pointers sit at 0x2EBF1A0 and are read inline by the board screens. Rather than patching every reader, each extra job that a character holds borrows a table slot that no character holds as a real job:

- The extra board goes into that slot, and the real pointer is stashed. The board-load callbacks 0x238390+0x30*k are hooked so a reload cannot overwrite a borrowed slot.
- The getters 0x323670 (job 1), 0x323630 (job 2) and 0x3236B0 (last picked) return the borrowed slot outside the wheel. The setters 0x323740 and 0x3236F0 turn a borrowed slot back into the extra id. Character records, and therefore saves, keep the real extra id.
- The board users 0x3FC900 (has license) and 0x328990 (reset board) map extra ids to their slot.
- The text getter 0x2F9860 names a borrowed slot after its extra job: names are 0x3ED+job, descriptions 0x838+sign.
- The job wheel (handler 0x557DB0, input 0x557B90, icon builder 0x5587E0) gets pages. Page p shows ids 12p..12p+11, and D-pad up/down changes the page. Getters called from the wheel's return addresses see the signs of the shown page, and empty signs are marked taken. Descriptions end with "Up/Down: page X/Y".
- Load sanitizer: a hook on 0x233C10 (after the save load copy) sets any job id that no enabled mod provides to none (0xFF).

The hooks other than 0x233C10 are installed only when at least one extra job exists, because a hook on an XMM-clean function turns that fast path off game-wide. `FFXII_EXTRA_JOBS_LOG=1` logs the loaded jobs, picks and borrows.

## Checks (2026-12-17)

A hidden, muted run with a test mod with ids 12 and 13 (Runeblade, Ninja), from the Studio's board copy:

1. The log listed 2 extra jobs on 2 wheel pages. D-pad down showed page 2 with both names and the custom description.
2. Picking Runeblade for Vaan wrote `0C FF 0C` to record +0x1C3..+0x1C5. The wheel header and the board list showed Runeblade, and the license board was the custom one.
3. Saved at a crystal, relaunched and loaded: still `0C FF 0C` with the Runeblade board.
4. Loaded with an empty mods folder: `FF FF FF`, logged as "held a job no enabled mod provides". No fatal in any run.

## Not checked

- Board preview from page 2.
- D-pad up.
- Frame-time cost of the hooks.
- Licenses learned on a board that a new board does not contain.
- Several characters holding different extra jobs at once.
