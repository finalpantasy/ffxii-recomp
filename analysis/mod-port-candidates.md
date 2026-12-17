# FFXII TZA mod port candidates

Research date: 2026-12-16. Web research only; nothing downloaded.

## Method and limits

- Nexus pages block direct fetches (HTTP 403 or a bot check). Data came from a read-through proxy of the public Nexus "top" listings and mod pages, plus search snippets and Steam discussion threads.
- Ranking is the Nexus "past two weeks" order and the endorsement counts shown there (middle figure of each entry; the page does not label them, so treat as approximate). A fresh all-time ranking was not retrievable.
- "How built" is taken from each page. Most pages do not describe internals. "Lua loader" means a script run by ffgriever's FF12 LUA Loader on top of the FF12 External File Loader (loose files in place of VBF entries). Retail-only parts of those loaders are not run by our recomp; their behavior must be reimplemented with our hooks.
- Permissions: many authors forbid reuse, forks and AI use without asking. Ask the author before porting anything marked "ask". Our mod system needs the author's consent, not just a technical fit.
- Difficulty: Easy = files or a data-table patch are reusable. Medium = small Luau reimplementation. Hard = large rewrite or tied to retail exe internals.

## Platform note (not a port target)

| Mod | Nexus id | What it is | Note |
|---|---|---|---|
| FF12 External File Loader (3.3k endorsements) | 170 | Loads loose files instead of VBF entries | Our mod index already does this; we need only the same folder layout understanding so mod files drop in. |
| FF12 LUA Loader (2.5k) | 171 | Lua scripts that patch memory, hook and call game functions; asmJit; plugin DLLs; mod menu | Many mods below depend on it. Our Luau/WASM/native API replaces it. Mod scripts call retail addresses, so each script needs address translation to our lifted functions. Terms: credit author, ask before forks. |
| VBF Browser | 3 | Extract/replace VBF files | We have `tools/vbf.py`. |
| DrakLab Mod Loader | 45 | Installs loose-file mods | Replaced by our mod folders. |
| tkMalloc Fix | 475 | Keeps allocations in 32-bit space | Not needed as a port: the recomp hands out guest memory lowest-first from 64 KiB (SwARc `GuestAllocator`, fixed-base exe), which keeps allocations low the same way; the 32-bit pointer code itself is still there. |

## Candidates

| # | Mod (Nexus id) | Category | What it changes | How built | Permissions | Port difficulty |
|---|---|---|---|---|---|---|
| 1 | The Struggle for Freedom (59), 1.5k endorsements | Overhaul / difficulty | New license boards (original jobs optional), rebalanced weapons, gear and abilities, tougher enemies and Trial Mode, revamped Espers, shop/treasure/reward changes, New Game+ and license reset via Montblanc | Replaced data tables (boards, battle_pack, treasure, shops, text), made with Draklab, Zodiac Planner and License Editor tools | No re-upload; modify, fork, asset use and AI use need author permission. Ask. | Easy for tables if permitted (our per-field patches fit); Medium for the Montblanc NG+ script |
| 2 | Foreign Lands (79) | Overhaul / difficulty | Rebuilt license boards (eastern inspiration), many new abilities, rebalanced weapons; variants with quickenings or solo boards | Replaced data tables (board files, battle_pack) | Not retrieved. Ask. | Easy to Medium (data) |
| 3 | The Planetary Age (313) | Overhaul / content | 12 new jobs and boards, revamped magicks and technicks, gear split, shops, bazaar, gambits, treasure | Data tables plus required prerequisite mods (Insurgent framework) | Not retrieved. Ask. | Hard (needs the Insurgent features and many table families) |
| 4 | The Insurgent's Vision (220), 654 endorsements | UI / camera | FOV (default 60), minimap zoom/rotation/off, no black bars in cutscenes, hide overhead HP bars, status icons, combat log, target arrow/circle, no post-processing; in-game config menu | Lua loader script, JSON config, in-game menu | No terms stated. Ask. | Medium. We already have FOV, post-AA and a settings menu; the black-bar removal is still open in our notes. |
| 5 | The Insurgent's Bountiful Bundle (185), 1.1k | Cheats / QoL | God mode, one-hit kill, always chain, unlimited quickening chains, EXP and LP multipliers, auto loot, foes drop all items, unlimited/always steal, quick respawn, rare game always spawns, movement speed multiplier, revealed maps, infinite summon/chocobo time | Lua loader scripts, JSON config; one feature hijacks a developer function | No terms stated. Ask. | Medium (about 25 small toggles; each is a hook or a memory write) |
| 6 | The Insurgent's Manifesto (218) | Framework / QoL | Skips gambit tutorial, restores a Nalbina mini-game, Dalan resets (hunts, jobs, gambits, stats), extends the script VM (memory read/write, call functions), new text tags; Smart Stealing Gambits, True Invisibility, 36 gambits in 1 set, auto-sheathe delay | Lua loader, Lua config file; documentation on GitBook | No terms stated. Ask. | Hard as a whole (VM extension is retail-ABI specific); Medium for single options |
| 7 | The Insurgent's Companions (217) | Party | Party of 4 (4th joins chains), configurable guest gear, guests can be reserved or ride chocobos, no game over while a guest lives, full party in towns, Esper with full party | Lua loader plus Manifesto | No terms stated. Ask. | Hard (party and task internals) |
| 8 | The Insurgent's Forge (386) | Framework | Lua formulas for damage, healing and status; middleware around every formula; teleport party, add items | Six Lua modules plus assembly calls into the exe; formulas assigned in Toolkit's Battlepack editor | Reuse only with credit and notice conditions; conflicts with Past and Bountiful Bundle options | Hard (replaces hardcoded exe formulas). Our own "named formula stages" plan covers the idea better. |
| 9 | The Insurgent's Past | Classic mode | Restores PS2 behavior (Classic Game, damage limit 9999, MP mist) | Lua script plus data | Not retrieved. Ask. | Hard (many mechanics) |
| 10 | Classic Mode (252) | Overhaul / PS2 revert | PS2 boards, stats, gear, items, abilities, shops, chests, summon animations, keeping Zodiac Age graphics and audio; 9 languages | Data tables from PS2 game data (with ffgriever's tools) plus The Insurgent's Past script. Page says temporarily unavailable | No terms stated. Ask. | Medium to Hard |
| 11 | The Insurgent's Descriptive Inventory (319), 528 | Text / UI | Fuller item descriptions (variants for SFF and Foreign Lands; translated configs) | Lua loader, config files, text | Not retrieved | Medium (text patches plus a Luau hook for generated text) |
| 12 | Dynamic Description (466) | Text / UI | Real-time inventory descriptions | Lua loader | Not retrieved | Medium |
| 13 | Hunter's Insight (400), 212 | UI | Rotating panel under Target Info showing steals, drops, special drops, poaches; progress saved to JSON | Lua loader script, Lua config, JSON save | No upload; modify, fork, AI use need permission. Ask. | Medium (draw hook plus per-mod save data, both supported) |
| 14 | Quick Casting (366) | Combat QoL | Actions finish on hit, not on animation end; character can move after own animation | Lua loader | Personal use only. Ask. | Medium to Hard (animation timing internals) |
| 15 | Unlimited Effect Capacity (368), 197 | Engine limit | Raises the effect capacity limit | Lua loader | Not retrieved | Medium (our recomp may not have the cap on the same terms) |
| 16 | Smart Stealing Gambits (453), Master Thievery (451) | Gambits / steal | Stop stealing when empty; steal repeatedly to get all items | Lua loader | Not retrieved | Medium |
| 17 | Auto Loot Pickup (364), Easy Loot Pickup (362) | QoL | Companions pick up loot after battle; saves lost drops | Lua loader | 364: personal use only. Ask. | Medium |
| 18 | All the Chests (108) | Data tweak | Every chest spawns 100%; removes gil from some late-game farmables; Plus version makes chests respawn | Edited treasure tables (Treasure Editor, VBF Browser, DrakLab) | Permissive: reupload with credit, modify, convert; ask only about AI use and forks | Easy |
| 19 | Always Spawn Treasures (376) | Data tweak | Treasures ignore spawn chance and uniqueness | Likely tables or Lua (not stated) | Not retrieved | Easy to Medium |
| 20 | Longer Buffs (109), 654 | Data tweak | Longer duration of all buffs except Berserk | Likely status duration table | Not retrieved | Easy |
| 21 | Perfect Level Up Stats (378), 206 | Data / script | No randomness in level-up stat gains | Likely Lua or tables | Not retrieved | Easy to Medium |
| 22 | Less BS (96), 177 | QoL | Reduces some frustrating RNG | Not stated | Not retrieved | Medium |
| 23 | Generous Montblanc with true NG+ and Job Reset (107) | Script + data | Montblanc offers items and gold; true New Game+; job reset | Not stated (script and event data) | Not retrieved | Medium (event script text/data plus save writes) |
| 24 | Trial Stage Selector and Stage 100 save (115), 246 | Trial mode | Pick starting trial stage; save after stage 100 | Not stated | Not retrieved | Medium |
| 25 | Giza Plains Weather Changer (117), 295 | QoL | Change Giza weather after Weather Eye event | Not stated | Not retrieved | Easy to Medium |
| 26 | Nostalgia Colors (22), 212 | Graphics | Restores PS2 colors, removes green tint; toggle with Scroll Lock | Zip put in the exe folder (appears to be an injected post-process, not described) | No upload; modify, fork, AI use need permission | Medium (reimplement as a color-grade pass in our renderer; the files are not reusable) |
| 27 | XII Hook / FPS Unlocker (70), 277 | Engine | Frame rate, FOV, gamma, game speed, free camera. Works only on v1.0.3 | Exe injection DLL | Not retrieved | Not needed. We already have native any-rate frame rate and FOV; a free camera is a possible new Luau feature. |
| 28 | Enhanced Face Textures: Party (55, 1.4k), Guest (64), NPC (89), Judge (105) | Textures | Higher-quality faces | Replaced texture files | Not retrieved. Ask. | Easy (files) once our texture container handling is verified |
| 29 | Enhanced Clothing (50); Weapon (157), Monster (162), NPC (159), Summon (161), Party and Guest (155) Re-Upscaled Textures; HD Environment and Structures (182) | Textures | AI-upscaled game textures | Replaced texture files | Not retrieved. Ask. | Easy (files) |
| 30 | High Poly Party Member (256), Vaan Reskins (41), The Zodiac Age Remastered (292) | Models / visuals | Higher-detail party models; Vaan outfits; visual remaster | Replaced model and texture files | Not retrieved | Easy to Medium (model format must load in our path) |
| 31 | FF12 Randomizer (72), 215; Open World Randomizer (224) | Randomizer | Randomizes treasure, shops, enemies, music; open-world variant requires collecting key items | External program writes data files, then loaded by the file loader. Open World is MIT, source in a public randomizer repo | MIT (Open World) | Medium (the generator can run unchanged; our file layout and table patches must accept its output) |
| 32 | Zodiac Planner (5), VaanSkyPirate; License Editor | Tools | Visual license-board editor; writes `board_1.bin` to `board_12.bin` | Standalone tools, not game mods | Not retrieved | Easy (output is plain files; useful for creators) |
| 33 | The Insurgent's Toolkit (160), 641 | Tool | Cheat Engine table editing save, battle_pack, foe data, location data, UI; teleport, shops, bestiary | Cheat Engine table on the retail exe | Personal use only | Not portable (retail memory addresses). Our dev port and Luau could provide similar tools. |
| 34 | Old License Board with IZJS Extra Lores (24), Zodiac Sphere | Boards | Original PS2 boards plus extra lores; an FFX-style sphere grid | Replaced board tables | Not retrieved | Easy |
| 35 | Insurgent small mods: Scalable Foes (293), Stat Lores (299), Itemized Bazaar (349), Thrifty Bazaar (346), Lucky Loot (321), Learnable Foecraft (391), Smart Reflect (350), Accurate Overhead HP Bars (496), Target Info Plus (455) | QoL / combat | Enemy scaling, lore tweaks, bazaar changes, roaming loot, learn foe skills, Reflect redirect, HP bar fix, more affinities in target UI | Lua loader scripts with configs | Mostly unstated. Ask. | Medium each |
| 36 | Fan translations: PT-BR (497), Thai (353) | Text | Full text translations | Replaced text and font files | Not retrieved | Easy to Medium (needs our text merge; font tables) |

## Recommended first five

1. **All the Chests (108)**: Easy and permissively licensed; it proves the loose-file and data-table path with a visible, testable result (chest spawn).
2. **The Struggle for Freedom (59), with the author's permission**: the flagship overhaul; almost all data tables, so it exercises per-field merging, board files and text at full scale. This is the best test of the mod system.
3. **The Insurgent's Vision (220)**: the most common QoL mod. Mostly settings and hooks that fit our Luau and in-game settings menu, and it closes our open "story-scene bars" gap.
4. **Enhanced Face Textures / Re-Upscaled texture packs (55, 64, 89, 157, 182)**: Easy, file-only, widely installed; shows that existing asset mods drop in unchanged (permissions to confirm).
5. **The Insurgent's Bountiful Bundle (185)**: about 25 cheat and QoL toggles. Each is a small Luau hook, so it is a good benchmark of the hook API, per-mod settings and save data, and it has 1.1k endorsements.

Next up if these go well: Hunter's Insight (400), Longer Buffs (109), Foreign Lands (79), Nostalgia Colors as a native color-grade pass.

## Sources

- [Nexus Mods FFXII: top files (via read-through proxy)](https://www.nexusmods.com/finalfantasy12/mods/top/)
- [Nexus FFXII top, ranks 31-60](https://www.nexusmods.com/finalfantasy12/mods/top?offset=30)
- [External File Loader (170)](https://www.nexusmods.com/finalfantasy12/mods/170)
- [LUA Loader (171)](https://www.nexusmods.com/finalfantasy12/mods/171)
- [Struggle for Freedom (59)](https://www.nexusmods.com/finalfantasy12/mods/59)
- [Foreign Lands (79)](https://www.nexusmods.com/finalfantasy12/mods/79)
- [Insurgent's Manifesto (218)](https://www.nexusmods.com/finalfantasy12/mods/218)
- [Insurgent's Vision (220)](https://www.nexusmods.com/finalfantasy12/mods/220)
- [Insurgent's Bountiful Bundle (185)](https://www.nexusmods.com/finalfantasy12/mods/185)
- [Insurgent's Companions (217)](https://www.nexusmods.com/finalfantasy12/mods/217)
- [Insurgent's Forge (386)](https://www.nexusmods.com/finalfantasy12/mods/386)
- [Insurgent's Toolkit (160)](https://www.nexusmods.com/finalfantasy12/mods/160)
- [Classic Mode (252)](https://www.nexusmods.com/finalfantasy12/mods/252)
- [Quick Casting (366)](https://www.nexusmods.com/finalfantasy12/mods/366)
- [Auto Loot Pickup (364)](https://www.nexusmods.com/finalfantasy12/mods/364)
- [Nostalgia Colors (22)](https://www.nexusmods.com/finalfantasy12/mods/22)
- [Hunter's Insight (400)](https://www.nexusmods.com/finalfantasy12/mods/400)
- [All the Chests (108)](https://www.nexusmods.com/finalfantasy12/mods/108)
- [The Planetary Age (313)](https://www.nexusmods.com/finalfantasy12/mods/313)
- [Open World Randomizer (224)](https://www.nexusmods.com/finalfantasy12/mods/224)
- [Steam discussion: best mods for a new player](https://steamcommunity.com/app/595520/discussions/0/604162514919582208/)
- [Wccftech: Zodiac Planner custom license boards](https://wccftech.com/final-fantasy-xii-zodiac-age-custom-license-boards/)
