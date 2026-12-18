# Extra jobs (more than 12)

`src/extra_jobs.cpp` lets mods add jobs beside the game's twelve. Status (2026-12-17): verified in one hidden, muted run series. A 13th job shows on page 2 of the job wheel, can be picked, opens its own license board, and survives save and load. With the mod gone, the job falls back to none.

## Mod format

```
<mod>/jobs/extra/<id>.txt   line 1: name; lines 2-3: description (optional)
<mod>/jobs/extra/<id>.bin   the whole licd board file (as ps2data/.../board_N.bin)
```

`id` is 12 to 119. If two mods use the same id, the higher-ranked mod wins. `ffxii-mod` writes these files for every custom job with no `replaces` slot. It gives each one the lowest id that no other mod in the folder uses, keeps that id in the job's json as `game_id`, and drops the files when the job takes a slot or is deleted.

## Picking an added job

The job picker setting (`JobPicker = list|wheel` in `ffxii_recomp.ini`, `--job-picker list|wheel`, the Mods menu row "Job picker", and the launcher's Mods tab on a mod that adds jobs) chooses how players reach added jobs:

- **List beside the wheel** (default): a panel on the right of the job wheel lists every job, the twelve first and then "Added by mods". D-pad up and down move through the whole list; the wheel turns to that job's sign and page, so its description, board preview and the game's own "Choose this license board?" keep working. Left and right still turn the wheel within its page. The panel is drawn by the Mods menu overlay (`src/mods_menu.cpp`, `JobList`) from `extra_jobs::ListSnapshot`, takes no input, and shows only while the wheel's input handler runs, so it hides under the confirm box and the board preview. It follows the look of the game's own menu lists: no frame, a dark band fading in from the left with thin light edges, white text with a soft shadow, small spaced capitals for headings ("JOB", "ADDED JOBS") and the count, the white glove cursor bobbing beside the current job, and white arrows when more jobs lie above or below. Jobs held by party members are grey, as the game greys what cannot be chosen, and a job turns grey as soon as it is picked.
- **Wheel pages**: D-pad up and down change the page; descriptions end with "Up/Down: page X/Y".

The list moves the cursor by writing the wheel's sign byte (+0x358) and refreshing the icons and description box; the wheel then turns to it as it does for left and right.

In Mod Studio an added job's card has an "On the job wheel" picture: a page of twelve signs where a click on a free sign moves the job there (`job_set game_id`, 12-119; page = id / 12 + 1). `jobs_list` returns every added job in the mods folder under `wheel`, and the Mods menu and launcher list the jobs each mod adds.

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

A second run (same day, 40 added jobs from two mods, 52 in all):

1. The list showed beside the wheel; D-pad down walked from White Mage into the added jobs and through page 3, with the wheel turning to each job and its description following. D-pad up walked back.
2. The board preview of a page-3 job showed its board (the job borrowed a slot for the preview and gave it back after).
3. Choosing Beastmaster (id 33) wrote `21 FF 21` to Vaan's job bytes.
4. The Mods menu showed the "Job picker" row and each mod's added jobs; switching it to wheel pages saved `JobPicker = wheel`, and D-pad down then changed the wheel page with no list. No fatal.

A third run (2026-12-17, the list redrawn in the game's style):

1. The list showed with the new look; Ninja, set as Ashe's second job through memory, was grey, and so was Runeblade right after Vaan picked it.
2. Two characters on added jobs at once: Vaan on Runeblade (12) and Ashe on White Mage/Ninja (13). Each borrowed its own slot (6 and 11), the party menu named both, and Ashe's second board was the Ninja board.
3. Licenses learned before stay learned: they are per-character bits (record +0x19C), not per board, so Ashe's learned licenses showed as learned on the Ninja board, and licenses the new board lacks stay set (their effects were not checked).
4. Cost: in 600 field frames none of the hooked getters, setters, board users or the text getter was called; opening the main menu made 6-7 getter calls and about 600 text-getter calls (the getter is called for every menu string; it changes only job names). The hooks cost nothing measurable in play.
5. The launcher's Mods tab showed the "Adds jobs" names and the job picker control (List beside the wheel / Wheel pages).

## Not checked

- The Mods menu picker row and its Back + Y shortcut with a real pad. The dev tool's pad does not reach the Mods menu (Back + Y opened the game's main menu instead); the keyboard works.
- Battle: hook call counts were measured in the field and menus only.
