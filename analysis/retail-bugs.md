# Defects of the original game (Steam 1.0.4.0) and the recomp

2026-12-17. A list of bugs that ship in the retail game, whether the recomp still has them, and which ones `src/retail_fixes.cpp` fixes. Only defects are listed as bugs; design choices players dislike and popular exploits have their own sections at the end.

Status words: **proven** = reproduced live in the recomp or shown in the code or data; **likely** = the code path matches the claim but no live repro; **unreproduced** = a public claim we could not confirm; **no** = the recomp does not have it.

Sources: Nexus mod descriptions are summarized in `analysis/nexus-mods-review.md` (the public mod pages, PCGamingWiki and the fandom wiki returned 403/402 to automated fetches on 2026-12-17, so their text was taken from search results and the earlier local review). The mod list is at https://www.nexusmods.com/finalfantasy12/mods/top/. PC platform issues (crashes, display, input) are already in `analysis/re-2026-12-10/pc-issues.md` and `analysis/open-issues.md` (B12-B16) and are not repeated here.

## Fixed in `src/retail_fixes.cpp`

All on by default. Config > Bug Fixes turns all of them on or off while playing (ini `RetailFixes`); `--retail-fixes on|off` overrides it, and `--no-retail-fixes` is off; `FFXII_RETAIL_FIXES_OFF=id1,id2` turns single ones off. Each start logs `[retail-fixes] <id>: on|off`.

### evade-display: shown Evade leaves out the parry and shield augments

- Source: Nexus "Accurate Evade Chance" (LowPriorityCitizen); `nexus-mods-review.md`.
- Bug: the stat builder 0x2FEF30 writes the combined Evade (record +0x11) from parry (+0x0D), weapon evade (+0x0E) and shield evade (+0x0F) only. Battle also applies the parry license bonus (augment 4, +30 for the leader or a character who parries) and the shield-evade augments 0x58, 0x59, 0x5A and 3 (each adds the augment table's u16 at +4). So the Equip and Status screens show a lower Evade than the character really has.
- Repro: data-029 save, Basch has parry 0, weapon evade 16, shield evade 15 and the shield augment: the Equip screen shows 31.
- Recomp: **proven**. Fixes off: record bytes 0x21B3058+0x0D..0x11 = `00 10 0F 00 1F` (31). Fixes on: 41 (Vaan 63, Balthier 34, Penelo unchanged at 30); the Equip screen shows Vaan's 63.
- Fix: entry hook on 0x2FEF30; after the original, when the record is a party member (R+5 == 0), recompute +0x11 as round(100 * (1 - prod(1 - e/100))) with the augment bonuses added (each e capped at 100). Also recomputes all 40 records after a save load (0x233C10), because the cache is filled from the save.
- Simplification: the parry bonus is always +30; combat uses 25 when `(kind & 7) == 0`, which no party member has.
- Cost: S (done).

### equip-preview: previewed Evade ignores the previewed accessory's augment

- Source: Nexus "Accurate Menu Stats" (LowPriorityCitizen); `nexus-mods-review.md`.
- Bug: previews call 0x2FEF30 with other gear (0x30A4E0 passes the highlighted item; shops too), but the evade augments came from the worn gear's bits (record +0x78). Gear grants augments only through accessories: 0x30FED0 checks 0x322C50(6, id, 0), takes the gear row of [0x2EBF0F8] and, when 0x31E9A0 returns 3, sets the augment at row +0x1A. Item 0x116A adds augment 4 (the parry bonus).
- Repro: Vaan on the data-029 save, preview 0x116A: Evade 63 in the preview, 74 once worn.
- Recomp: **proven**. A probe (`A:/AI/ffxii-win/lanes/eqprev/probe.luau`, `inplace2`) previews every gear id 0x1000-0x11A3 in each of the five slots and compares with the full recompute 0x30FED0 on the record wearing it (record restored after each). Before: 5 differences per character, all 0x116A, all Evade. After: 0 for characters 0-3, 0 with 0x116A worn (removing the augment), 0 with all licenses learned.
- Fix: the preview path of the evade hook works out each augment from the previewed accessories, the class masks ([0x2EBF130] row +0x50/+0x54) and learned licenses ([0x2EBF038] rows of type 2, ids at +0x8..+0x16), as 0x30FED0 does. Not tested: a license and the worn accessory granting the same augment (none did on this save).
- Why not the mod's way: 0x30FED0 on a copy of the record elsewhere gives wrong stats (it depends on the record's address). (An early probe also saw a loaded save's cached stats move under a fresh recompute; on 2026-12-17, with the fixes on, a recompute of all six members of save 029 changed 0 bytes, so that was the unfixed Evade byte.)
- "Stale cached stats in menus" (Accurate Menu Stats) is this same preview path, 0x30A69B inside 0x30A4E0, and is covered by this fix.
- Cost: S (done).

### hp-bar: overhead HP bar is empty while the character is still alive

- Source: Nexus "Accurate Overhead HP Bars" (Xeavin); `nexus-mods-review.md`.
- Bug: 0x2C8310 picks one of 26 bar images by `HP * 100 / max / 4` through the byte table at 0x916F08. Index 0 is 0x15, the empty image, so any HP under 4% of max draws an empty bar that looks like a KO.
- Repro: set a party member's HP to about 1-3% of max in the field (`ffxii-dev hp 4 30`, Basch 30/2781).
- Recomp: **proven**. Fixes off: table bytes `15 14 14 13`, empty bar. Fixes on: the hook writes 0x14 (one-segment image) when HP > 0 and 0x15 at 0 HP; the same HP shows the sliver. Side by side: `A:/AI/ffxii-win/lanes/retailfix/run/cmp-bar2.png` (top off, bottom on), and `cmp-bar.png` (55/2781 off against 30/2781 on).
- Fix: makes the read-only page of 0x916F08 writable once, entry hook on 0x2C8310 that asks 0x320640 for the actor's HP and sets table byte 0 before the original runs.
- Not fixed: the mod's other claim, a full bar at 99% (it changes three divisors at 0x2C5FC9/0x2C605B/0x2C60ED to 101), was not checked.
- Cost: S (done).

### text: two typos in English field and event text

- Source: found by scanning the extracted English EBP text (`tools/ff12text.py` dumps); no public report needed, the bytes are the evidence.
- sav_b01.ebp (328,512 bytes), offset 0x4998C: a line reads "you / you luck!" (duplicated word across the line break). Patched to "you / luck!" with NUL padding inside the same string slot.
- var_b01.ebp (163,840 bytes), offsets 0x2712A, 0x271AD, 0x27230: "hanger off" for an airship hangar (three copies). Patched 0x3E (e) to 0x3A (a): "hangar".
- Recomp: **proven** in data (byte-identical files). With fixes on, warping to sav_b01 (0xF3) and var_b01 (0x31D) logged `[retail-fixes] text: <file> +0x<off>` for all four patches; with fixes off no text lines appear. The lines were not shown on screen (the scenes are story-gated).
- Fix: hook on the VBF reader 0x215110; after a read, patch only when the entry size matches, the bytes lie inside the read and the original bytes match exactly. No game data is stored in the repository beyond the few changed bytes.
- Cost: S (done). More typos can be added as table rows.

### Review follow-ups (2026-12-17)

- Switching Bug Fixes, or loading a save while they are off, rebuilds each member's shown Evade on the next field frame: 0x2FEF30 builds into a scratch block and only byte +0x11 is copied, so no other cached stat changes (`[retail-fixes] shown Evade rebuilt`). Checked on save 029: off shows the original game's numbers (65, 21), on shows the fixed ones (63, 34).
- hp-bar: a shown value of 0 always gets the empty image, so a KO'd member drawn after a living one under 4% no longer inherits its sliver.
- text: a read that reports more bytes than the file holds is ignored.
- equip-preview: the ten gear augments are looked up once per stats build, the license table once and each license type once, so a full sweep of every gear item in five slots takes about a second (0 differences, also with all licenses learned).

### keymap: a refused keymap.ini is dropped without a word

- Bug: 0x196550 drops the whole keymap for the original keys when a nonzero code appears twice anywhere in the three sets or is on the refused list (35 dwords at 0x1DF13E0); 0x1965E0 also needs every action of [Keyboard1] bound to a code 1-152 (it means to check all three sets but tests the first one three times). Nothing tells the player, and the F4 card listed the refused file's keys.
- Fix (`src/config_rows.cpp`, `KeymapProblem`, always on): the same rules on the host. A refused file is logged (`[keys] keymap.ini not accepted ...`), the controls card opens on every start with the reason (which key, which two actions) and lists the keys the game really uses.
- Checked: Enter on both [Keyboard1] and [Keyboard2] Circle: the log and card named it, and the live table 0x1F80F90 held the original keys (40 79 35 64); a normal start logs nothing (`lanes/btnart/kmap`).

## Fixed in the lifter manifest or by a hook (always on)

### Boot hang at the logos: a lost sound-file load result

- Symptom: about one start in 20 with several games starting at once stayed on black or the boot logos forever, with frames still presented.
- Cause: the sound-file loads 0x1D6D90 and 0x1D6FB0 store the caller's result slot in one global, 0x1F82CC0, set the slot to -1 and queue the read. The completion callback 0x1D6D70 runs on the loader thread and wrote the result first and cleared the global second. The boot task list (pool 0x22C31C0, runner 0x32E070, wait loop 0x32E520) waits in state 3 until 0x46DFE0 sees the slot 0x215EFF4 leave -1, then starts the next entry's load at once, which sets the global again. When the loader thread was preempted between its two stores, its late clear erased the new load's pointer, so that result was never written and the game thread spun in 0x32E520 forever. A stuck game showed exactly this: global 0, slot -1, the head task in state 3. Retail has the same race, but the window there is two adjacent stores, so it rarely if ever shows.
- Fix: a `patch 001D6D70` line in `analysis/maps/lifter.manifest` rewrites the callback in the same 26 bytes to clear the global before writing the result, so the next load can only start after the clear.
- Recomp: proven by the stuck process's memory and the disassembly. Before the fix 2 of about 50 starts (6 at a time) hung; with it 72 of 72 starts (12 rounds of 6) reached the field.


### area load: a material without its main texture

- Symptom: the game ended while loading map 0x2C8, once in about ten loads (null read at 0x1E3FAE on the resource loading thread).
- Cause: 0x1A5B30 asks 0x1E3F70 for the main texture of every mesh. That function looks up the material parameter `TextureSampler` (0x18D240) and uses the answer without a check, so a material whose class lacks it reads through a null pointer. Why the parameter was missing in that one load is not known.
- Fix: `SamplerHook` in `src/retail_fixes.cpp`, always on. It checks the lookup first, waits up to 0.2 s per run in case another thread is still filling the class in, and otherwise answers 0, "no texture", which 0x1A5B30 already handles for a material with no parameters. Each case logs one `[retail-fixes] map ...` line with the class and its parameter names (8 at most).
- Checked (2026-12-21): a script made the area loader's lookups fail on purpose. Three failures in a row in 0x2C8: the wait got the texture after 15 ms. 665 failures over loads of 0x1BF and 0x2C8: every load reached the field, 0 FATAL, and the next loads were normal. 14 ordinary reloads of 0x2C8 and 0x1BF before that never hit the case. Not covered: the drawing code (0x1E4283, 0x1E6334, 0x1F7990) asks for the same name for sprites and primitives and also uses the answer unchecked (0x1E35FE reads it); failing those lookups by force ends the game. It has not been seen to happen on its own.

### steal: Steal on a non-foe reads a null pointer

- Bug: 0x390390 takes the target's steal list from `[battle actor + 0xE60]` only for foes and sets rdi = 0 otherwise, then reads `[rdi+0x32]`: a crash in retail and the recomp. The menu never allows it, but a gambit can ("Ally: any -> Steal", coverage c27), and mods can set gambits.
- Fix: manifest `patch 003903D7` (same 13 bytes) points rdi at an empty steal list at 0x2F97F00 (three 0xFFFF words, written by `retail_fixes::Install`), so the action takes the game's own "nothing to steal" path 0x39048A.
- Checked: all six members on "Ally: any -> Steal" (forced past the gambit check) in the save-029 field: 7 Steal calls on party members, the game ran on, 0 FATAL.
## Confirmed, not fixed

| Bug | Source | Repro | Recomp | Location | Cost |
|---|---|---|---|---|---|
| Turn-ramp time divided by the time scale twice | own code reading (`analysis/frame-timing.md`) | turn ramps 4x longer than intended at 120 fps | proven in code; corrected above 60 fps by `par_turn_2690d0`; at 60 fps it is retail behavior | 0x2690D0, sites 0x2692C4/0x2692FC | S (decide whether 60 fps keeps retail feel) |
| Save write is not atomic: CopyFileW over the slot, fclose result ignored, slot removed with `_wremove` on failure | own code reading | disk full or crash during save | no: SwARc CopyFile is atomic with `.bak` (`kernel32_file.cpp` 648-697); the ignored fclose remains | 0x866562, 0x866611 | S |
| Debug-menu typos: "satnding", "wehre", "jump to a entered map" | text scan | debug event scripts only | proven in data, invisible to players | evt_t0086, evt_t0096 | S (not worth it) |

## Claims not reproduced or uncertain

| Claim | Source | Notes |
|---|---|---|
| Overlay map stays visible with the minimap off | Synchronized Overlay Map (Xeavin) | 0x253D9E/0x253E50; may be intended; not tried |
| Target panel shows only one weakness element | Target Info Plus | 0x295DCC, 0x2C027F; possibly a layout choice |
| Remedy descriptions do not reflect the Remedy Lore licenses | Dynamic Remedy Action Description | text vs. live values; arguably missing feature |
| License descriptions are vague or wrong | Improved Licenses Descriptions (Sinnex) | battle_pack section 61 sub 10; wording, not checked line by line |
| Shop quantity handling (buying in bulk) | Shop Menu Extension | 0x2CA97E..0x2CC5D6, not traced |
| Reflect bounces to a KO'd target and is wasted | Smart Reflect (Xeavin) | 0x322822; may be design |
| Hidden effects keep ticking during pause | Insurgents option `noHiddenEffectsOnPause` | not tried |
| Map border texture blurry/misaligned | Accurate Map Borders | clutpack_ys section 2; cosmetic |
| Movie buffering stalls, open-failure leaks | Movie Playback Plus | 0x1B8400, 0x67A480; our movie path differs (SwARc), 5.1 channel map already fixed natively at 0x67980D |
| Crash in the Nabreus Deadlands | Steam discussions | not reproduced; the story sweep (`analysis/story-sweep-2026-12-16.md`) had no crash |
| "pikram eater eater", hyphenation in byu_a03, "hinderance" | text scan | uncertain: may be names or period spelling |
| tkMalloc out-of-memory crash | PC reports | not affected: 64-bit guest heap (`analysis/mod-port-candidates.md`) |

## Design, not bugs

Auto pause on focus loss (No Auto Pause), experience only for the active party (Full Party Experience Share), bazaar loot consumption (Thrifty Bazaar), damage and inventory caps (Inventory Unleashed), gambit count. These belong to options or mods, not to retail fixes.

Overhead HP bar steps: the bar has 26 pictures in 4% steps. The three `divss` by 26.0 (0x916484) at 0x2C5FC9, 0x2C605B and 0x2C60ED map a picture index to its place in the strip; 99% HP picks picture 24, not the full one, so the bar does not look full at 99%. Accurate Overhead HP Bars changes the divisor to 101 because it ships 101 pictures (1% steps): finer steps, not a fix. The low end (empty bar while alive) is fixed above.

## Exploits: leave alone

Popular exploits (for example chain farming, Henne Mines license-point farming and treasure-RNG manipulation) are not removed.

## Ranking used

Player impact per effort: evade-display (seen on every Equip screen) > hp-bar (every fight at low HP) > text typos (two scenes, tiny) > equip preview with augments > menu stat refresh > keymap message.
