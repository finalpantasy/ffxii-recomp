# Nexus mod review (32 packages, read-only)

Source: `A:/AI/ffxii-win/nexus-extracted/` (third-party, never run). Addresses below are absolute guest VAs as the mods print them. They match our notes (image base 0x120000, memcpy stub 0x861EBA, memset stub 0x861EC0), so a mod address is a guest VA with no translation. Every mod runs on retail 1.0.4.0 through the FF12 LUA Loader, which assembles x64 stubs and writes a `jmp` over original bytes. We have lifted C, not bytes, so each patch site must become a function hook, a manifest `hook <VA>` line, or a rewritten parent function.

Depth note: Past, the two loaders, Accurate Evade Chance, Accurate Menu Stats, Accurate Overhead HP Bars and Dynamic Description were read closely. The other Lua mods were read for options, addresses and intent only (their patch bodies were not traced instruction by instruction). Sections say so where it matters.

License: no package has a license or readme. Script headers say only "Made by <author>". Treat all as "all rights reserved; ask the author before reusing code or data". We should write our own versions from the behavior, which is what this review supports.

Authors: Xeavin (Insurgent suite, Overhead HP Bars, Preview Icons, Party XP Share, Global Settings, Movie Playback Plus, No Auto-Pause, Smart Reflect, Overlay Map, Thrifty Bazaar), LowPriorityCitizen (Evade, Map Borders, Menu Stats, Remedy Description, Hunter's Insight, Target Info Plus, Shop Menu Extension, Inventory Unleashed), FehDead (Dynamic Description), Sinnex (Licenses text), FS701 (Bestiary), ffgriever (loaders).

## Summary table

| Mod | Category | Mechanism in mod | Our approach | Effort |
|---|---|---|---|---|
| Accurate Evade Chance | Stat display/fix | Code patch 0x30A6BC, recomputes evade with parry/shield augments | Luau hook or native fix of the stat block builder; also fix the real combat formula | S-M |
| Accurate Menu Stats | Display fix | Code patch 0x30A69B, runs recompute on menu copy | Same function as above; one combined fix | S |
| Accurate Overhead HP Bars | HUD fix | Patch 0x2C838C plus 3 divisors, custom tm2 | Luau hook for percent, hash-keyed texture | S-M |
| Dynamic Description | UI text engine | About 15 layout patches, template Lua, menu pack walk | Text patch pass at load plus control-code support | M-L |
| Descriptive Inventory | UI text | Uses Dynamic Description API; 0x254F30, 0x292667 | Built on our version of the above | M |
| Dynamic Remedy Action Description | UI text | Lua, 0x27B9CB, 0x27BAEA, 0x3588B0 | Same engine, per-language templates | S-M |
| Dynamic Preview Icons | UI art | 779 tm2 icons, per item | Hash-keyed texture replacement plus item-to-icon table | S |
| Improved Licenses Descriptions | Text data | Replaces battle_pack section_061 sub 010 | Text patch (`patch/` lines) | S |
| More Bestiary Pages | Text data | Replaces menuhandbook_monster.bin/.dat, penelosdiary.bin | Text patches | S |
| Accurate Map Borders | Texture | Replaces clutpack_ys section_002.cl2 | Texture replacement | S |
| Smart Reflect | Combat logic | Patches around 0x322822; retarget on KO | Luau hook on reflect target chooser, or native | M |
| Full Party Experience Share | Progression | 4 patches 0x2F8BE3..0x2F8CE2, stub calls 0x320AB0 | Engine option; hook the EXP award loop | S-M |
| Global Gameplay Settings | Settings | Patches 0x240210, 0x240294, 0x253B2A, 0x394486; stores 16 config keys globally | We have settings API; add a "global settings" ini layer | M |
| Hunter's Insight | HUD | New task (0x244F50) draws drop/steal/poach list below target info | Native HUD panel (ImGui overlay or game UI), data from bestiary tables | M-L |
| Inventory Unleashed | Limits | About 20 sites for caps and 3-digit boxes | Engine option with real data limits; 3-digit UI | M-L |
| Shop Menu Extension | UI | Shop quantity logic, 0x2CA97E..0x2CC5D6 | Native shop rework | M |
| Synchronized Overlay Map | UI | Patches 0x253D9E, 0x253E50, 0x3C6062 | Small Luau hook | S |
| Target Info Plus | HUD | Patches 0x2C027F, 0x295DCC; more elements | Luau hook or native HUD | S-M |
| Thrifty Bazaar | Economy | Bazaar sell logic 0x2FEF0A, 0x3008A0, 0x30ADC0 | Luau hook plus data | M |
| Movie Playback Plus | Fixes | 5 options (see section) | Mostly done natively; add volume and failure cleanup | S-M |
| No Auto Pause | Fix | Window focus patches | Engine flag (background input) | S |
| Insurgents Vision | Options | 11 toggles (see section) | Config rows; FOV and bars already done | S-M |
| Insurgents Manifesto | Platform and QoL | 2,827-line Lua; 36 gambits, smart steal, true invisibility, animation files | Per-feature natives; 36 gambits already done in Gambits Plus | L |
| Insurgents Forge | Formula API | 30 assembly wrappers for game formulas, formula tables | Our Luau API exposing the same primitives | L |
| Insurgents Toolkit | Cheat Engine table | One .CT file, never opened | Reference only (strings pass not done) | n/a |
| Insurgents Past | Classic mode | See the Classic section | Built-in Classic mode | L |
| WPs Better Sounds | Audio | One se000.win.sab | Loose-file override | S |
| smileToDots | Texture | tex2pack_ys.bin replacement | Texture or loose-file override | S |
| Nostalgia Colors | Post FX | ReShade/SweetFX color grade via dxgi.dll proxy | Native post-process pass in our renderer | S-M |
| FF12 Randomizer 1.8.2 | Randomizer | 2,006 files, CSV data and docs | Seed-based randomizer built on data patches | L |
| FF12 LUA Loader | Platform | See API section | Our Luau API (gaps listed) | n/a |
| FF12 External File Loader | Platform | Loose file override | We have it | n/a |

## Per-mod sections

### Accurate Evade Chance (LowPriorityCitizen, loader 1.7.1+)
- Touches: no data files. Config `config/AccurateEvadeChanceConfig.json`, key `evasionBoostParryBonus` (default 30), hot reloaded through a file-change handler.
- Hooks: code at 0x30A6BC (5 bytes, returns to 0x30A6C1). Calls 0x30FED0 (stat recompute) and 0x322C50 (augment check, arg 0x1D). Copies a 0x1C8-byte character record with the memcpy stub 0x861EBA.
- Memory: augment table pointer `[0x2EBF040]`; record fields: parry +0x0D, weapon evade +0x0E, shield evade +0x0F, combined evade +0x11, magick evade +0x12, augment bitfields +0x68/+0x78, model evade types at +0x50/+0x52.
- Behavior: parry bonus (cap 100) when the parry augment bit is set; shield augments {0x03, 0x58, 0x59, 0x5A} add the augment record's +0x04 value to evade and magick evade; combined evade is `100 - ceil(ceil(a*b*c/100)/100)` over shield, weapon and parry.
- Limits: patch site is mid-function; hard-coded offsets; assumes menu and battle share one builder.
- Native: fix the stat builder once (hook 0x30A6xx range or rewrite it), make the parry bonus a setting. S-M.

### Accurate Menu Stats (LowPriorityCitizen)
- Hooks: 0x30A69B (8 bytes, returns 0x30A6BC). Copies the record plus 12 bytes at +0x50, calls 0x30FED0 on the copy, copies 0x24 bytes (copy+0x24) to the menu destination.
- Effect: the menu shows computed stats instead of stale cached ones. Related to our save notes (cached Attack Power at +0x36). Our `luau-recompute-stats` example already recomputes at load; this does it live. Native: same fix as above. S.

### Accurate Overhead HP Bars (Xeavin, loader 1.9.7+)
- Hooks: 0x2C838C (percent = hp*100/max, clamps negative; r15 = hp, rbx = max) and three `divss` at 0x2C5FC9, 0x2C605B, 0x2C60ED whose divisor becomes 101.0f.
- Texture: ships `scripts/AccurateOverheadHPBars/hp-bars.tm2` (264 KB), registered at runtime with game calls 0x24A4E0 (create record, name `aohpb`) and 0x24A1D0 (set). Runs in `onFlip` after `onInitDone`.
- Bug fixed: the original shows 0% bars at low nonzero HP and full bars at 99%.
- Native: percent hook plus our hash-keyed texture replacement; no runtime texture registration needed. S-M.

### Dynamic Description (FehDead v1.2.0, loader 1.10.1+)
- Real-time item and action descriptions from Lua templates (`templates/equipment/0..36.lua`, `action/1..8.lua`); limits `equipment.itemLimit=420`, `action.itemLimit=182`. Tags: `{dt:...}`, `{rgb:}`, `{icon:N}`, `{scale}`, `{vpos}`, `{widespace}`, `{tabularize}`. Export of finished text to the Insurgents Descriptive Inventory config; `customAttributes.json` API for other mods.
- Reads language from `[0x1F82D20]`. Walks the menu resource pack through the section table at 0x209AC60 (23 sections, 8-byte pointers; group stride 0x14, count at section+0x1C, entries start +0x20, variable size with a leading size byte). Credits Xeavin for the walk.
- Hooks: layout patches 0x2B10CB/D0/D4 (text advance, RTL), 0x2B0DA5/AA, 0x2B1AE6/ED (uses 0x209CC40), 0x29246B/73, 0x29267A, 0x292AF2. A `dd_refresh` symbol is polled every 1000 ms; file watch hot reload.
- Limits: polling; 62 files, about 68 KB of i18n strings; patches break if text layout code changes.
- Native: generate strings once per load into the resident help tables (no per-frame work), add the tags as text control codes in our text layer. M-L.

### Full Party Experience Share (Xeavin)
- Patches 0x2F8BE3 (`48 85 C0` to `test esp,esp`), 0x2F8C34 (`jmp` over a call), 0x2F8C96 (stub: call 0x320AB0 with edx = 0, null-check, continue at 0x2F8CA7), 0x2F8CE2 (`cmp ebx,4` to `cmp ebx,9`: party loop covers reserve slots). Overlaps sites that Past's NoGuestExperience also edits (0x2F8BF6, 0x2F8CC5).
- Native: option in the EXP award routine; guard guests with the Past rule. S-M.

### Global Gameplay Settings (Xeavin)
- Stores 16 settings globally (battle mode, speed, target lines, cursor memory, vibration, screen shake, subtitles, camera axes, speed multiplier, sound language, music type, volumes) in a config Lua instead of per save. Hooks 0x240210, 0x240294, 0x253B2A/2F, 0x394486; calls the 0x2DDE60 settings accessor.
- Native: our `ffxii.settings` API plus the `ffxii_recomp.ini` already cover most. Add the per-save-to-global layer. M.

### Hunter's Insight (LowPriorityCitizen v1.0.6)
- New HUD list below Target Info: steals, drops, special drops, poaches, cycled every `cycleTime` (60 = about 1 s); config `x`, `y`, `scale`, `alwaysShowItems`; ships `HuntersInsight.mrp` (736 bytes, UI layout). Creates a game task through 0x244F50 and draws with 0x244960/0x245000/0x245020; reads bestiary data via 0x296360, 0x29CC00, 0x2A00F0, 0x2B58B0, 0x2F9860 (text).
- Limit: cycle time is in game frames (frame-rate assumption; 60 = 1 s). At our 120+ fps it must count 60 Hz ticks.
- Native: an ImGui or game-UI panel from the same loot tables; time in seconds. M-L.

### Inventory Unleashed (LowPriorityCitizen v1.0.3)
- Raises item stack limit and shop limits, widens shop and party number boxes to 3 digits (`Max AddContent Amount`, `Max Shop Amount`, `Unavailable to Buy Amount`, `Shop 3 Digits Numbox`, `Shop Menu Modification`, `Party Menu 3 Digits`). About 20 sites: 0x29CC00, 0x29FF60, 0x2FD2F5/302, 0x3FD197, 0x3FDFA0, 0x5636B6, 0x5638EB, 0x56A864/69, 0x56CAD3/DE/EB, 0x56D01A/20, 0x56D544/4B, 0x56D784/8B, 0x56DBB2.
- Limit: save format stores a byte per item; raising above 99 may overflow. Verify the field width before adding a native option. M-L.

### Shop Menu Extension (LowPriorityCitizen)
- Reworks shop quantity logic; hooks 0x2CA97E, 0x2CAA03, 0x2CAA70/75, 0x2CAAC3/CF, 0x2CB269, 0x2CB309, 0x2CC5AD/D6; calls 0x317B70, 0x320AB0, 0x322C50, 0x323890; data 0x2EBF038, 0x2EBF138. Not traced in detail. M.

### Smart Reflect (Xeavin)
- When the reflected target is down, redirects to another valid target. Hooks 0x322822 area (`jmp 0x322822`), calls 0x265020, 0x2F8E70/90, 0x2FFA60, 0x303A00/B90, 0x321170, 0x334790, 0x334A70, 0x3A1920; data 0x208E6A0, 0x2EBF138; offsets 0x698, 0x6A0, 0x714, 0x780, 0x988, 0x990, 0xEA9. Not traced in detail.
- Native: Luau hook on the reflect target chooser, then pick from live targets with a seeded RNG. M.

### Synchronized Overlay Map (Xeavin)
- Hooks 0x253D9E, 0x253E50/56, 0x3C6062/69; calls 0x377750; data 0x2092750, 0x209E5B0/B4, 0x2B45A00. Hides the overlay map when the minimap is off. S.

### Target Info Plus (LowPriorityCitizen v1.0.1)
- Shows more elemental affinities (loop over element bytes) on the target panel. Hooks 0x295DCC/D1, 0x2C027F, 0x2C029A, 0x2C02C5; data 0x208F570. S-M.

### Thrifty Bazaar (Xeavin)
- Bazaar sells with no wasted loot. Hooks 0x2FEF0A, 0x3008A0, 0x30ADC0, 0x56D4C0; calls 0x322C50; data 0x2EBF058, 0x2EBF190 (character table). M.

### Dynamic Remedy Action Description (LowPriorityCitizen)
- Descriptions for Remedy-type actions with live values. Hooks 0x27B9CB, 0x27BAEA, 0x29CD90, 0x3588B0, 0x35D330; memset stub 0x861EC0; data 0x916C28, 0x1E0C460, 0x1F82D20, 0x208F570, 0x209BE80, 0x2EBF118. Per-language config. S-M (on the shared text engine).

### Dynamic Preview Icons (Xeavin v1.0.1)
- 779 `.tm2` icons at `x64/scripts/config/DynamicPreviewIconsConfig/equipment/N.tm2`; a Lua loads the one for the selected item. Native: our texture replacement plus a small hook that picks the id. S.

### Improved Licenses Descriptions (Sinnex v1.2.0)
- Three variants (colored, detailed, morecolored), each one file: `image/ff12/test_battle/us/binaryfile/battle_pack.bin.dir/section_061.bin.dir/section_010.bin` (4.9-6.1 KB). Past replaces the same sub-section, so they conflict. Native: text patch lines per license; merge with Classic. S.

### More Bestiary Pages (FS701 v1.3.1)
- Two sets (Struggle for Freedom, Zodiac Age). Replaces `myoshiok/<lang>/handbook/menuhandbook_monster.bin` (9.6 KB) and `.dat` (6 KB) and `test_battle/us/binaryfile/penelosdiary.bin`. The `.lua` files (up to 283 KB per language) feed a "Foedex/Clan Primer text replacer" script that is not in the package. Native: text patches; our text tools handle these formats. S.

### Accurate Map Borders (LowPriorityCitizen)
- Replaces `clutpack_ys.bin.dir/section_002.cl2` with blurred or sharp border variants (a choice). Texture/loose file. S.

### Movie Playback Plus (Xeavin v1.0.0)
- Options: CorrectMovieBuffering (0x1B85CC..E3, 0x67AC61..69, state at +0x2E8/+0x2EC/+0x8E0), CorrectMovieChannels (0x6797F3, 0x67980D, 0x7B9290/99/9C), MovieOpenFailureCleanup (0x67A588, 0x67A94B, 0x6CCA70, 0x16DDD0), MoviePlaybackLifecycle (429 lines; 0x17D980, 0x1848B7/E0/FB, 0x1B7D30, 0x1B7F30, 0x1B82F0, 0x1B837B/82, 0x1B83B0, 0x1B8411/16, 0x1B85E8, 0x33FA20, 0x33FEC0, 0x357300..24, 0x35B740..D9, 0x35B8D6), MovieVolumeControl (0x7B92D7/DC, 0x7B9AF0, 0x7B9D43/4A, 0x8F3134, 0x1CEBBA8). Config `movieVolume` 0-100; has a ModMenu entry.
- Reads movie state from 0x1F81218, the same global our movie skip uses.
- Overlap: we already correct the 5.1 channel map at hook 0x67980D (same site). The bugs it fixes in buffering, open failure and lifecycle may not exist in our runtime (our movie path is SwARc's, not the retail decoder thread timing); verify with a stress run before copying. Volume control is a real feature to add (Config row). S-M.

### No Auto Pause (Xeavin)
- Keeps running when the window loses focus and accepts pad input. Hooks 0x1E0F20, 0x253CA0/C3/CC, 0x79968A, 0x7996B6/C2, 0x799765, 0x7A0A80, 0x7A2229/43; reads 0x1F3DA06, 0x1F7FFE0, 0x1F82D20, 0x209AC30. Native: a setting that makes the focus check always true, plus background pad polling (we run windowless tests already, so the path exists). S.

### The Insurgent's Vision (Xeavin v1.5.2)
- Config JSON with `state` and optional `parameter`. Options and sites:
  - customFieldOfView (60.0 default): 0x255B54, 0x255B69, 0x257760/68, 0x38236C/74, 0x3A44C8. Done natively (F9/F10, Config row).
  - customMinimapZoom (5.7): 0x1B0F90. Missing in ours.
  - minimapRotation: 0x265200, 0x3C2B7D/82, 0x3C4101/06, 0x3C4575/7D, 0x3C5CE7/07, 0x4002E5/EA. Missing.
  - noBlackBars: 0x17FFD0, 0x19141B/20, 0x29D003, 0x29D1EF, 0x29D3BE/C3, 0x29D42B/32, 0x2A2E3E, 0x2DC290. Done natively (SwARc 0076).
  - noCombatLog (0x2BE7DA, 0x2C0B89, 0x2C0D6E), noMinimap (0x246245/4B, 0x24635C), noOverheadHpBars (0x2C7892), noOverheadStatusEffects (0x2C78D5), noPostProcessing (0x180049), noTargetArrow (0x3F7230), noTargetCircle (0x28C5A0). All one-site toggles; Config rows with one hook each. Missing in ours.
- Native: a "HUD" Config page (rows are scarce: main Config page borrowed ids are the pattern) or the Mods menu. S-M total.

### The Insurgent's Manifesto (Xeavin v1.5.2)
- 2,827-line Lua plus 130 MB of animation data. Options (default): smartStealingGambits (on), trueInvisibility (on), thirtySixGambitsAndOneSet (off), hideEquipmentOutOfBattle (off), customAutoSheatheDelay (on, value 1), noHiddenEffectsOnPause (on), noChainLootPickupPunishment (off), noAutoPause (off), noAutoSave (off), noIntroLogo (on), noCrashDumper (on). Description also lists Quick License Purchase.
- Data: `mods/deploy/ff12data/ps2data/image/ff12/in/common/pc_skillmotion.bin` and `obj_finish/in/chara/<c10>/<c1011>/c1011_NN.ca` animation files (per-character finish animations), used with the loader's file override.
- Native: smart steal gambits, 36 gambits (done in Gambits Plus), Quick License Purchase, and no auto save are separate small features; skill motion files are loose overrides. Quick start (`--quick`) already skips logos. L total, S each.

### The Insurgent's Forge (Xeavin v1.0.4)
- A formula API for modders: `formulas.lua` (224 lines; per-action lists of formula ids such as `[20] = {5,6,7,8,9,10,22,33,34,41}`), `classes/` (about 28 typed struct helpers: battle actor keep/model/work, unit keep/work, proc keep/work, ARD class/unit, augments, licenses, statuses, elements, affinities, colors, quaternion, arrays, lists), `assemblies/` (30 wrappers that call game functions: addAugment, removeAugment, addStatusEffect, removeStatusEffect, applyKnockback, getReflectTarget, getRandomNumber, modifyHp, modifyMp, modifyGil, modifyMistCharges, modifyContent, setLevel, showCombatLog, showNumberText, teleportLocation, refreshStats, getTerrainType, getLocationMistStrength, getOneHitKillState, getModelEvadeTypes, getCharacterType, isInteractable, getKnockbackRange, status and augment duration getters, modifySkyPiratesDenStats), and `middlewares.lua`. Options hold refresh flags for hot reload.
- Native: this is the capability list for our Luau game API. Needs typed structs and named wrappers; see API gaps. L.

### The Insurgent's Descriptive Inventory (v1.2.2)
- Adds descriptive text to inventory entries via the Dynamic Description API. 0x254F30, 0x292667/6C; reads 0x1F82D20. Per-language configs (ch, cn, de, es, fr, in, it, kr, us; 147 lines each). Text-first; ship as text patches. M.

### The Insurgent's Toolkit (v1.9.0)
- One Cheat Engine table, `The Insurgent's Toolkit.CT` (13 MB). Not opened. It is a reference for addresses and structs only; a `strings` pass would list its fields if we need it.

### WPs Better Sounds, smileToDots
- WPs: `ps2data/sound/se/sead_data_win/se000/se000.win.sab` (10 MB, sound effects bank). smileToDots: `ps2data/image/ff12/myoshiok/us/packfiles/tex2pack_ys.bin` (4.8 MB, replaces a texture pack, likely status or face icons). Both are plain loose-file overrides that our mod index already serves. Needs no work beyond a mod.ini wrapper. S.

### Nostalgia Colors (v1.0)
- ReShade/SweetFX with `dxgi.dll`, `ReShade.fx`, `Sweet.fx`, `SweetFX_settings.txt`, shaders and textures. A color grade for a PS2 look. Do not ship the proxy. Native: implement a color grade pass in our renderer (LUT or curves), with preset values read from `SweetFX_settings.txt`. S-M.

### FF12 Randomizer 1.8.2
- 2,006 files, 108 MB: `data/*.csv` (abilities etc.), name lists, doc images; a runtime tool, not examined. Native: a seeded randomizer built on data-record patches (treasures, licenses, shops). L; check the author's license first.

### FF12 LUA Loader 2.0.5 and External File Loader 1.6.1
See the API section below.

## Classic (PS2) mode inventory

Source: The Insurgent's Past 1.5.0 (Xeavin). "Foes, licenses, actions, equipment, items, gambits, treasures, traps, and more will work like in classic." Modules are chosen by installer. Every Lua patch verifies the original bytes first. All need loader 1.7.2+.

### A. Code changes (ClassicGame.lua options and companion modules)
1. Effect capacity 24 to 8 (ClassicEffectCapacity): mask `and reg,0x1F` to `0x0F` and `cmp eax,0x18` to `cmp eax,8` at 0x2FC4F9, 0x2FC513, 0x2FC519, 0x2FC9E7, 0x2FCB0D, 0x2FCB22, 0x2FCD6D, 0x3B0385.
2. Unique Quickening license nodes: 0x323E71 (stub calls 0x324280, returns 0 or 3 for unclaimed nodes).
3. Forced Jobs (initial job assignment): 0x55DC6E, 0x560CE8, 0x561137; reads `[0x209AC30]+0xDE0`, calls 0x282DF0, 0x2C1A80 (data 0x2F97390), 0x2D45C0, 0x320A40; clears record +0x1C3/+0x1C5 when 0xFFFF.
4. Classic shops: 0x2FAABD (`75 13` to `jne 0x2FAAC4`).
5. Treasure Hunter augment threshold: 0x2FB0ED (`cmp esi,0x5F` to `0x5A`).
6. Offering augment: 0x2F97FF (multiplier 10 to 50: `mov ecx,0x32; mul ecx`, returns 0x2F9808).
7. Ability constants: Spellbreaker 0x38B18C, Serenity 0x38B1DD, Adrenaline 0x38BC44, Focus 0x38BC95 (`mulss xmm0,[0x8FCC90]` constant swapped); Souleater 0x38E7F3 and 0x38E837 (`[0x901B38]`).
8. Shades of Black: 0x387AD9 (random spell from word ids 0x12-0x1A or 0x1B-0x23, RNG 0x379CD0, 88% threshold).
9. Horology 0x38E758 (result scaled by r8d squared over constant at 0x1CEBC08). Charge 0x38E77D (store to 0x2AEE010).
10. Wither 0x38E886 (`shr eax,1`, jump to 0x38E89A) and Addle 0x38E8C6 (jump 0x38E8DA); Numerology by function list. Action effect list pointers: Wither 0x1EF9830, Addle 0x1EF9838, Numerology 0x1EF9880 point at new dword lists (for example `0, -1, 0xB, 0x2F, 0x88, -1`).
11. ClassicMist (34 sites; 0x300CB6, 0x300D69, 0x300E04, 0x30570D, 0x30C5B2, 0x30D5E3, 0x30D87A, 0x30DC1F, 0x30E0B5, 0x30F5AE, 0x31050B, 0x329C37, 0x3116AA, 0x389BF9, 0x38E103, 0x38E1B6, 0x38E282, 0x38EFCE, 0x38EFE9, 0x38F096, 0x38F136, 0x38F1D0, 0x38F4D9, 0x38F55E, 0x38F578, 0x390A23, 0x30200E, 0x302F5F, 0x302F9E, 0x3084D3, 0x308CD1, 0x29AC3A, 0x29AC4A, 0x329430). Mist abilities cost MP instead of mist charges; the max MP limit can be bypassed by mist bars; an unfilled bar is blue. On `onSaveLoad` it converts 40 characters: record = `[0x2EBF190] + 8 + i*0x1C8`, mist bars (+0x4E) = min(MP(+0x4C) / max MP(+0x28), max bars(+0x37)), zero s16 at +0x06. Event flag `cm_state` marks conversion.
12. DamageLimit (27 sites, all 0x388E1A..0x38F960): each damage store clamps to 9999 (0x270F) instead of the retail 0x2710 path; writes damage globals 0x2AEDFD0, 0x2AEE004/08/0C/10/14.
13. ClassicTreasures: 0x2FAEF2 (call of RNG 0x379CD0 replaced); table 0x2EC3E60 (12-byte entries: id, flags +4/+8; count +0x28): respawn only after 3 new locations.
14. SharedTreasureHunter: 0x2FB03F, 0x2FB0C3; loops 4 party slots (0x31B9F0 slot to id, 0x2367A0 id to character, `[char+0x698]` state, skip flags 0x80000003 in +0x64|+0x3C; augment bit 2 at +0x6B or +0x7B).
15. HideNotAdjacentLicenseNodes: 0x559F56, 0x559FBB; flag 0x1000 at node +0x18; hidden label text id 0x2714 via 0x2F9920.
16. NoConfigurableGuestAndEsperGambits: 0x285083, 0x285D10, 0x56958E (`mov dword [rsp+0x40],0`); text id 0xCED via 0x2F9860; checks character id +0x60 (guests 6/7, espers 7..0x19).
17. NoEsperMPRequirement: 0x303C0E (6 bytes), class byte at `[[rbx+0x698]+4]` > 0x1A skips MP cost (jump 0x303C38).
18. NoGuestExperience: 0x2C114B (writes `[rdi+0x18/0x20/0x24]`, text 0x3EB, calls 0x20E620, 0x2DD7E0), 0x2F8BF6 and 0x2F8CC5 (`sub al,7; cmp al,0x20`).
19. UncontrollableGuestsAndEspers: 0x277027 (`test byte [r12],9` to `3`), 0x27C30B (`F6 00 09` to `03`), 0x299C4E (`A8 01` to `A8 07`), 0x31F770 (skip when class byte > 6).
20. FreeItemsForGuestsAndEspers: 0x3037C2, 0x30EF89; class byte <= 6 skips item consume and availability check.

### B. Data changes (ClassicGame, 1,739 files; per language de/es/fr/it/us plus `in`)
- `image/ff12/test_battle/<lang>/binaryfile/battle_pack.bin.dir/`: sections 003, 007, 008, 010, 012, 013 (32 KB; the 557 x 52 byte equipment table is here), 014 (32.6 KB), 015, 016, 018, 028, 029, 030, 031, 037, 039, 057, 058, and `section_061.bin.dir/` sub-sections 000, 001, 003, 006, 008, 009, 010, 012. Our notes identify section 13 as the weapon table; the others (foe stats, actions, status, license data, spell data, gambit text) need decoding to list per field. Not diffed here.
- Menu text: `help_action.bin`, `help_menu.bin`, `listhelp_action.bin`, `listhelp_status.bin`, `menu00.bin`, `menu_command.bin`, `menu_message.bin` (every language).
- License boards: `in/.../board_1..12.bin` (12 boards back to the classic layout); `myoshiok/in/bin_menu/license_chip.bin`, `item_gra03.as7`; `myoshiok/<lang>/packfiles/mrppack_ys.bin.dir/section_011.mrp`; `myoshiok/<lang>/tm2_menu/lic_8_c.tm2` (2.1 MB); `handbook/menuhandbook_tutorial.dat` and `...000.dat`.
- Field scripts (about 350 maps): `plan_master/<lang>/plan_map/<area>/<map>/global/<map>.ebp.dir/section_000.bin` for areas alc, ald, asp, bds, bhm, bog, bul, dor, dst, ene, enw, fon, frs, gil, glf, gol, grm, hne, lus, mfr, mic, mnt, mrm, naf, nal, ozm, pbc, pla, rbl, rbn, rrp, rsn, rui, rwf, rwg, sav, slm, srb, var, vic, wdl, ztc, plus `event/men_z/men_z0002`. These place treasure, traps and foes (and respawn rules).
- Area data: `plan_master/in/plan_map/<area>/area/<area>.ard.dir/section_004.bin` (bds_a/b/c, bhm_a, bog_a/b, ztc_c and others).
- ClassicMist data: battle_pack section 016 (5 KB). DamageLimit data: section 014 (32 KB).
- EsperSummonCutscenes (196 files): `plan_master/<lang>/event/sum_a..sum_m/sum_X0000/sum_X0000.ebp.dir/` sections 000, 008, 009 (short summon cutscene).
- ArchadesPinewoodChops (25 files): `event/alc_a/alc_a0280` and maps alc_b03, alc_b04, alc_f01, alc_f02 (Archades cab needs 9 chops instead of 3).
- PharosBlackOrbs (35 files): maps rbl_b01, rbl_g02/g03, rbl_h02/h03, rbl_i02/i03 (orb spawns every 3 foes instead of 1).

### C. How to build a Classic mode
1. Make "Classic" a profile in the mod index: a bundle of data patches (A/B sets), Luau hook scripts (A items), and per-feature toggles, all shown in the Mods menu and launcher.
2. Do the data side first with our field-operation patches: diff each battle_pack section and the text files against the archive original with `tools/vbf.py` and `tools/ff12text.py`, and record only changed fields (small, mergeable, no whole-file copies that conflict with the Licenses or Bestiary mods). Field script (EBP2) edits need a section-level diff tool; they are the least mergeable part.
3. Code side: write each A item as a hook or manifest hook. Items 1, 7-10 and 12 are constants and formulas that become data-driven tables in our engine instead of byte patches. Items 16-20 are one "guests and espers" policy group. Item 11 (mist as MP) and item 12 touch save data: use the mod save-state sidecar for the converted flag (their `cm_state` flag).
4. Key risks: the damage cap hooks 27 functions that our lifter already inlines; do it by clamping at the store sites (manifest hooks) or a post-formula filter hook. Mist conversion changes saves; keep it reversible. Frame rate: none of Past's code is time-based, so it is safe at any fps.
5. Effort: L (about 2-3 weeks); data diff 1 week, code 1-2 weeks.

## API coverage gaps

### What the FF12 LUA Loader exposes (from mod scripts and plugin strings)
- `memory`: `readArray`, `writeArray`, typed accessors `u8/u16/u32/u64/s8/s16/s32/float[addr]`, `string`, `parse`, `loadfile(path, addr)`, `alloc/dealloc`, `allocExe/deallocExe` (memory near the exe so rel32 jumps reach), `assemble(text, symbolsOrAddr)` (x64 assembler with `%symbol%`, `.align`, `.db/.dw/.dd/.dq`, labels), `registerSymbol`, `registerGlobalSymbol`, `getSymbol`, `unregisterSymbol`, `unregisterAllSymbols`, `execute(va, ...args)` and `executea` with `memory.arg.*` typed arguments.
- `event`: `registerEventAsync("exit"|"onInitDone")`, `registerEventSync("onFlip"|"onSaveLoad", fn, once)`, `registerFileChangeHandler(path, fn(path, stats, created, deleted), recursive)`, `registerFlagCallback`, `createFlag/setFlag/getFlag` (named event flags), `executeAfterMs`, `registerSaveHandler`, `registerLoadHandler`.
- `config`: `path`, `loadJson`, `saveJson`, `layout`, `rtl`. `lfs`: `attributes`, `dir`. `checkMinVersion(major, minor, patch)`.
- `dialog` (plugin strings): `mes`, `ames`, `amest`, `amesv`, `aask`, `aaske`, `addItemMes`, `show`, `fromJson`, `fromJsonFile` (in-game message boxes and questions, built from text control tags).
- `message.convert` (text to game encoding), `flags.new` (bit-flag helper; 20 uses), `modmenu` (`addTable`, `registerCallback`, `setValue`, `getValue`, `setActive`; in-game mod menu rows), `imgui` (full Dear ImGui over D3D11; text and input widgets), `input` (binding table, device slot, controller type, glyph query, dead zone, navigation capture and consume, history banks), `vm` (script VM extension functions, used by Manifesto), `filesystem` (io replacement; `popen` refused), `hooks`.
- Loader internals named in `ff12-lua-loader.dll` strings: Config screen rows and handlers (`config_screen_open`, `config_page_row_descriptor`, `config_stepper_handler`, `config_keybind_row_handler`), key rebinding (`input_binding_set_key`, `input_bindings_write_file`), controller prompt glyphs, `event_effect_*` and `event_scene_in_progress` (cutscene state).
- Loader ini: file watch limits (150 dirs and 300 files per period, 100 ms), `simulate64bitAllocs`, modmenu (`enabled`, `skipInactiveRows`, `partyMenuPosition`), slider acceleration (max x5, ramp 1,500 ms start, 4,000 ms duration), `allowExperimental` plugins.
- External File Loader: ordered `paths` list (later wins), relative to game dir, `mods\deploy\ff12data\ps2data\...` mirrors the archive; `logAccess`, `sizeCache`. We already do this with priority, hot reload and text/field merging (better).

### Gaps in our platform
1. Typed memory views by name. Mods use raw offsets (+0x1C8 records, +0x698 state, 0x2EBF190 table). Our `guest_types.h` has few structs. Add: character record (0x1C8, 40 entries), battle unit keep/work, augment record, license node, item table entry, party state at 0x209AC30, settings block. Expose to Luau as `ffxii.types.Character[i].mp`, etc. Needed by Forge, Hunter's Insight, Smart Reflect, Classic.
2. Calling game functions by name from Luau: `memory.execute(va, ...)` has no stable equivalent documented for us. Expose `ffxii.call(va, ...)` and a named list (modifyHp, addStatusEffect, getRandomNumber 0x379CD0, showNumberText, etc.).
3. Mid-function hook sites. About two-thirds of the patch sites are not function entries (0x30A6BC, 0x2C838C, 0x322822). We can hook entries and manifest `hook <VA>` lines. We need a documented mid-function hook with register/flag access (`cpu` is there), or rewritten parents. A list of needed sites would drive manifest additions.
4. Per-frame and lifecycle events: `onFlip` (every present), `onInitDone`, `onSaveLoad` and `registerSaveHandler`. We have hooks and `ffxii.save`, but check that Luau has frame, init-done, save-load and exit events; add them if not.
5. Text control codes and message boxes: `dialog.*` (ask, message, item message) and `message.convert`. We have `ffxii.ui.notice` only. Add `ffxii.ui.message`, `ask` (with choices), and a documented control-code set (icons, color, scale, tab) shared with Dynamic Description.
6. In-game mod option UI beyond toggles: `modmenu` tables and an ImGui channel; we have `setting =` lines and the F5 menu (toggle, choice, slider). Missing: text fields, key rebinding rows, a hot-key capture, grouped tables. Probably fine for now.
7. Runtime texture registration (hp-bars.tm2 via 0x24A4E0/0x24A1D0). Our hash-keyed replacement covers it for textures the game already loads; an API to add a new UI texture and draw it (for HUD panels such as Hunter's Insight) is missing.
8. Draw and task helpers: creating a game task (0x244F50) with a handler, drawing text and sprites in the HUD layer. Hunter's Insight depends on it. We have `ui` overlay (ImGui) after present; a game-layer draw API (text, sprite, position in the 1280x720 UI space) is not exposed to Luau.
9. Assembler and allocation in scripts. Not needed for us (lifted C), but mods rely on `allocExe` for code caves; our hooks make it moot. No gap if we port the logic.
10. Input binding and controller glyph API (`input.*`): mods rebind keys and read glyphs. We write `keymap.ini` and have a controls card; expose read access to bindings and the active controller type to Luau.
11. File-change watch from Luau: we have `--mods-watch` for the mod index, but a Luau `onFileChange` for a mod's own config is missing. Hot reload of `settings.ini` is covered by `on_change`.
12. JSON/config helpers: `config.loadJson/saveJson`. We have `ffxii.mod.setting`; add small JSON helpers (host-side, sandboxed to the mod folder) for structured configs such as the Dynamic Description templates.
13. Time units: Hunter's Insight (60 ticks = 1 s), Manifesto sheathe delay and Mist effect timing count game frames. Our API should offer tick time (60 Hz game ticks) and real seconds, never raw frames.
14. Data-driven constants for Classic: ability multipliers, effect capacity, damage cap, shop rules, EXP rules as engine tables with field-level patching (not byte patches). Needs engine work (not API).
15. Augments and status API: Forge-style add/remove augment, add/remove status, duration getters. Provide as `ffxii.battle.*`.
16. Save-state: covered (`ffxii.save`). Classic mist conversion needs a save-version marker; the sidecar can hold it.
17. Tooling gaps for Classic: a section-level diff and patch tool for battle_pack sections other than 13 and for EBP2 field scripts (text-only support exists). Needed to express Classic as small patches instead of 1,739 whole files.
18. Compatibility facts: Past and Past-compatible mods overlap on `battle_pack section_061/010` (Licenses text), `NoGuestExperience` and Party XP Share on 0x2F8BF6/0x2F8CC5, and Movie Playback Plus on 0x67980D. Our merge report should list these as `needs-patch`.

### Order of value
1. Typed structs plus `ffxii.call` (unlocks Forge-style mods, Smart Reflect, Hunter's Insight).
2. Classic mode as data diff plus 20 hooks.
3. HUD toggles from Vision and Target Info Plus; Accurate Evade/Menu Stats/HP Bars fixes (small, clear bug fixes).
4. Dynamic Description engine (text control codes and layout).
