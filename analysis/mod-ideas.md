# Play modes and mod ideas

Companion to `mod-port-candidates.md` (web review) and `nexus-mods-review.md` (what the downloaded mods actually do). This file is the plan: how players switch between vanilla, modded and classic play, and which mods we build ourselves.

## Play modes (profiles)

A profile is a named set of enabled mods, mod settings and gameplay options. Graphics and performance options (resolution, frame rate, shadows, PBR, textures) are not part of a profile unless a mod asks for them, so every profile looks as good as the player's PC allows.

| Profile | What it is | Rules |
|---|---|---|
| Vanilla | The Zodiac Age as shipped | No gameplay mods. Texture, model, audio and UI-only mods allowed, and marked as such. Gameplay options that change rules (XP share, no auto pause and so on) are off. Retail-compare checks (`analysis/retail-compare.md`) keep this path identical. |
| Classic | The 2006 PS2 rules (one license board, original gear, stats, shops, damage cap 9999, MP and mist rules) | Built-in mod pack, kept apart from user mods. Content list comes from the "Classic (PS2) mode inventory" in `nexus-mods-review.md`. |
| Modded | Whatever the player turned on | Default for anyone who enables a gameplay mod. |
| Custom | Player-named copies of any of the above | Saved as `profiles/<name>.ini` beside the exe. |

How it works:
- **Choosing:** launcher (Mods tab gets a profile picker at the top), the in-game Mods menu, and `--profile NAME`. Switching profile rebuilds the mod index, as the Mods menu toggle already does.
- **Saves know their profile:** the save sidecar (`FFXII_<nnn>.mods`, `src/save_state.cpp`) records the profile and the gameplay mods with versions. Loading a save from another profile shows one notice ("made with Classic; switch?") instead of silently mixing rules. Saves stay retail-compatible.
- **Mod kinds:** mod.ini gains `kind = cosmetic | qol | gameplay | content`. Vanilla allows cosmetic only; the Mods menu groups by kind. Gameplay is the default for an unlabeled mod that has scripts or data patches.
- **Vanilla proof:** a `--profile vanilla` story sweep (tools/storyrun) and the C2 retail comparisons run with no gameplay hooks active; any rule-changing hook registered in Vanilla is a bug and gets logged.

## Mods we build (own versions, better than the originals)

Effort: S = a day or less, M = several days, L = weeks.

### Information and UI
1. **Target Info Plus (S-M):** one panel for the target: HP numbers, level, weaknesses/absorbs/immunities, steal and drop tables with what is already stolen, current statuses with time left. Replaces Hunter's Insight, Target Info Plus and Accurate Overhead HP Bars in one mod, drawn with the ImGui overlay or the game's own HUD.
2. **True numbers everywhere (S):** accurate evade, menu stats and damage previews computed by the same formula code the battle uses (hook the formula, do not reimplement it), so they cannot drift from the game.
3. **Dynamic descriptions (S):** item, ability and license text that fills in real numbers (damage, duration, MP) from data tables, so data mods automatically get correct text.
4. **Bestiary and gambit search (M):** filter and search in the bestiary, inventory and gambit lists; sort by type, element, rarity.
5. **Map overlay (M):** synchronized minimap/overlay with accurate borders, markers for unopened chests, rare-game spawn hints and hunt targets (toggle each).
6. **Combat log (M):** scrollable log of every action, damage number, status and steal, with an export for theorycrafting.
7. **Subtitle and font options (M):** already on the roadmap: HD fonts, size, colors, outlines, backgrounds.
8. **Controller button art (S-M):** already on the roadmap: HD Xbox, PlayStation and Nintendo icons, chosen in Config.

### Quality of life
9. **Party XP and LP share (S):** benched members earn a set percentage (0-100%), one slider instead of an on/off mod.
10. **No auto pause / background play (S):** keep running when the window loses focus, with a mute-when-unfocused option.
11. **Inventory and shop extensions (S-M):** higher stack limits, buy/sell quantity entry, shop comparisons of equipped gear, "sell all loot" with a protected list.
12. **Smart gambits (M):** new conditions and actions that the original lacks: "steal if not yet stolen", "reflect-aware cast" (bounce off a reflected ally), "foe: not targeted by an ally", "ally: any + lowest HP%", "status about to expire". Implemented as gambit-table extensions, building on Gambits Plus.
13. **Auto loot pickup (S):** companions collect loot after a fight.
14. **Movie and cutscene controls (S):** pause, skip and replay for movies and event scenes, a scene gallery after first viewing.
15. **Quick travel and speed (S-M):** a tunable speed-up (the PS2-era 2x/4x but any value, with music pitch kept), separate for field and battle.

### Gameplay and content
16. **Difficulty sliders (M):** enemy HP, damage, stats and AI aggression as separate sliders, plus scalable foes by party level. Profile-aware, so Vanilla keeps them at 100%.
17. **Formula middleware (M-L):** named, overridable formula stages for damage, healing, status chance, steal and drop (the Insurgent's Forge idea, but as our filter-hook chain so several mods can each tweak one stage).
18. **License board and job editor (L):** an in-game and launcher board editor that writes data patches, plus a job-import format so overhauls ship as data instead of binary files.
19. **Randomizer (M-L):** treasure, shops, enemy drops, steals, license boards and bosses, with a seed, logic that keeps the game beatable, and a spoiler-free tracker.
20. **New Game+ and trial extensions (M):** carry over chosen items/levels, trial stage select, saving between trial stages.
21. **Weather and time control (S):** choose weather in areas that cycle it (Giza etc.) after it is unlocked.
22. **Fourth party member / companion control (L):** guests and a fourth active member with gambits, building on the per-player control seam needed for co-op later.

### Graphics and audio
23. **Color modes (S):** Nostalgia-style PS2 colors and a "no green tint" grade as a post pass with a strength slider, instead of a fixed palette swap.
24. **HD textures and PBR characters (L):** in progress (texture loader, Gemini masters, PBR shader).
25. **Sound packs (S):** better-quality SFX and the original-versus-remastered soundtrack switch per area, using the audio routing goals.

### Tools for modders
26. **Mod template generator (S):** `ffxii-dev newmod <id> --kind qol` writes mod.ini, folders and a sample Luau script.
27. **Live data inspector (M):** browse and edit battle_pack records, characters and enemies while the game runs, then save the changes as a patch file.
28. **Compatibility checker (S):** run `--mods-list` merge reports for a set of mods and explain each overlap in plain words.

## Order

1. Profiles and mod kinds (small, and every later mod depends on them).
2. The info and QoL group (1, 2, 3, 9, 10, 11, 13, 14): high value, small effort, mostly data reads and overlay drawing.
3. Classic mode pack, once the inventory is checked against the game data.
4. Formula middleware, difficulty sliders and smart gambits.
5. Randomizer and board editor.

## What the downloaded-mods review changed (`nexus-mods-review.md`)

- **Same addresses:** retail mods patch absolute VAs that equal our guest VAs, so their findings carry over. About two thirds are mid-function sites, so our versions use manifest `hook` lines or rewritten parent functions, not entry hooks.
- **Classic needs a diff tool first:** The Insurgent's Past ships 1,739 whole files (about 18 `battle_pack` sections, menu text, the 12 boards, about 350 field scripts) plus about 20 code rules (effect cap 8, MP-based mist, 9999 damage cap, treasure respawn, shared Treasure Hunter, hidden license nodes, guest and Esper rules). Classic is built as field-level patches, so a Rust `ffxii-dev datadiff` that diffs st2e sections and EBP2 scripts into our patch format comes first. Ask the author before reusing that data; no package has license text.
- **One fix for several mods:** Accurate Evade Chance and Accurate Menu Stats patch the same stat builder (0x30A69B-0x30A6C1); one native fix covers both (idea 2). Accurate Overhead HP Bars fixes 0x2C838C and three divisors.
- **Frame rate:** Hunter's Insight counts 60 Hz frames and breaks above 60 fps; ours use ticks or seconds.
- **Known overlaps to merge, not stack:** Past and Improved Licenses (`battle_pack` sections 061/010), Past's NoGuestExperience and Full Party XP Share (0x2F8BF6, 0x2F8CC5), Movie Playback Plus and our 5.1 hook (0x67980D).
- **API gaps to close before the info/QoL group:** `ffxii.call` and typed structs in Luau, drawing on the game's own HUD layer, message boxes with text control codes, read access to input bindings, a per-frame event, and time in ticks. Config rows are scarce, so mod options live in the Mods menu.
- **Already covered natively:** FOV, black bars, 36 gambits (Gambits Plus), 5.1 movie channels. Texture, sound and text mods are loose or text overrides (effort S). Nostalgia Colors becomes the color-grade pass (idea 23).

Revised order: (1) profiles and mod kinds, (2) API gaps above, (3) info and QoL group, (4) `datadiff` then the Classic pack, (5) formula middleware, difficulty, smart gambits, (6) randomizer and board editor.
