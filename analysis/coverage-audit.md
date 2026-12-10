# Coverage audit: unimplemented instructions and imports (2026-12-03)

Two questions for the early game: does any instruction the lifter could not
translate run, and does the game call any import that has no x64 handler? The
target for both is 0. Perf lane, no build: the generated code is the main
tree's `generated/full` (table.cpp dated 2026-11-29), and the run uses the
newest exe, `A:/AI/ffxii-win/ffxii_recomp-flags.exe` (2026-12-03 10:39).

## Unimplemented instruction sites (static)

`generated/full` has 691 `recomp::Unimplemented` calls at 688 distinct
addresses (three addresses are lifted in two candidate functions each). Each
call is the lifter's stand-in for an instruction it cannot translate, and
it ends the process with a FATAL if it runs (SwARc `dispatch.cpp`).

Each site was matched to the lifted function around it and checked against
`analysis/maps/functions.tsv` (35,183 Ghidra functions):

| Enclosing function | Site inside a Ghidra function's address range | Sites |
| --- | --- | --- |
| Ghidra-known entry | any | 0 |
| Discovered-only entry | yes | 673 |
| Discovered-only entry | no | 18 |

All 691 come from discovered-only entries. These are addresses that a pointer
scan found in data or in an immediate: 0x1B0000, 0x210000 and 0x270000 are
typical round values. 673 of them start in the middle of a real Ghidra
function, so the lifter decoded that function's bytes from a wrong offset. The
real function is lifted from its own entry and never reaches these sites. The
other 18 lie outside every Ghidra function (padding or data inside `.text`).

By mnemonic: undecodable 384, enter 84, out 42, in 41, iretd 38, insb 22, cli
17, outsb 15, outsd 11, cvttps2pi 9, cvtpi2ps 8, insd 8, sti 6, fbstp 3, sldt
2, iretq 1. The privileged and port I/O forms (in, out, cli, sti, iret, sldt)
cannot appear in a user-mode game, and that confirms these are decoded data.
The breakdown is the same as `analysis/lift-classification.json` from
2026-11-19, so nothing changed since then.

None of the 601 candidate functions with a site appears in the dispatch census
of a save-load run (`analysis/maps/dispatch-targets-load2.tsv`, 2,942 indirect
call targets). So no function pointer the game used there points at one.

Result: 0 unimplemented sites in Ghidra-known code. The runtime check is in the
next section: a site that ran would be a FATAL.

## Imports (run)

Three runs of the newest exe on the hidden desktop with
`FFXII_AUDIT_IMPORTS=1 FFXII_IMPORT_STATS=1`, at 100% machine load from other
work: `win-audit1.log` (260 s), `win-audit2.log` (960 s), `win-audit3.log`
(600 s), in `A:/AI/ffxii-win/lanes/perf-run`, from the Inner Ward save. All
three loaded the save with scripted Return presses: the 2E0FA0 flags go
0x339f43 (title menu), 0x139203 (loading), 0x41. `win-audit3.log` dumped a
field frame at 71.7 s (Reks in the fortress corridor; the later Return
presses had opened the battle menu). Each run then stayed in the field
until it was stopped, so the runtime checks cover boot, the title, the load
and idle field time with the battle menu open. They do not cover combat or
events.

What they show:

- **Every import the exe binds has an x64 handler.** The audit prints
  `audit: missing` or `audit: x86-only` while each import slot is bound at
  load. That covers all 538 imports, whether or not a path calls them, and
  no run printed either line. `FFXII_IMPORT_STATS` reports appeared, so the
  environment reached the process.
- **No unimplemented site ran** on that path: no FATAL in any run.
- **Lookups made at runtime with no handler.** These go through
  `GetProcAddress` and `LoadLibrary` after load, so the bind-time audit does
  not see them. Each returns NULL, and the game runs on.

| Lookup | What the game does | What it would need |
| --- | --- | --- |
| `advapi32!RegOpenKeyExW` | Looked up with `RegQueryValueExW`, `RegEnumValueW` and `RegCloseKey` (strings next to each other in the exe). Only the first lookup is logged, so the code gives up on the first NULL. | Implemented on the existing in-memory registry, including wide open/query/enumerate and x64 close. `win-kimi-registry-hle-trace.log` shows RegOpenKeyExW returning ERROR_FILE_NOT_FOUND (2), with no FATAL. |
| `user32!OpenDesktopA`, `SwitchDesktop`, `CloseDesktop` | Looked up together, next to the string `Default`: probably a check that the user's desktop is the active one (a locked workstation). | Implemented: an opaque handle, TRUE from `SwitchDesktop`, and no host desktop switch. `win-kimi-desktop-hle.log` has no missing-handler warning or FATAL. |
| `LoadLibraryW(atiadlxx.dll / atiadlxy.dll)`, `LoadLibraryExW(nvapi64.dll)` | GPU vendor libraries (AMD ADL, NVIDIA NVAPI), absent on many retail systems, so the game handles their absence. | Nothing, unless a later feature wants vendor GPU queries. |

Target 0 for "imports called with no x64 handler": met for every bound
import. Four runtime lookups have no handler, and none of them stops the
game.

Call rates (`[imports]` reports): `ucrtbase!strncmp` peaked at
362,466 calls a second during boot loading and 50,334 in the next 30 s.
The lifter now inlines its 24 call sites through import slot 0x8C2FF8, with the
same -1/0/1 result normalization as the HLE handler. In the later Inner Ward
load (`win-kimi-strncmp.log`), strncmp is absent from the census while the other
reports and field probes continue, with no FATAL or import-audit failure.

### The `field` script condition, not BACKGROUND

These runs looked stuck at the title at first, for two reasons:

- `skipto <t> field` never fired. The `field` condition (`src/probe.cpp`
  `CondField`) holds only when the talk-target search called 0x3DA5A0
  (return address 0x25BC76) in the last 0.5 s. That happens only with a
  talk candidate in range. The Inner Ward save starts in an empty corridor,
  so the condition stays false in the field. `run/win-a2rec.log` (10:45)
  met it from a different save. Scripts that must detect the field from any
  save should guard on the flags instead: `skipto <t> notflags 339f43` stops
  pressing once the load leaves the title menu.
- Frame dumps from different runs share names (`frame-NNNNNN.ppm`) in one
  folder. The title image first taken as audit1's last frame was
  overwritten at 11:40 by `win-lead-f7a` (21.5 s into boot).

`FFXII_BACKGROUND=1` does not block scripted input. `InjectTestInput` hands
script events straight to `HandleSdlEvent`, so the filter in
`PumpHostEvents` (SwARc `user32_window.cpp`, about line 1325) drops only
real host events. `ShowWindow` activates the game window whatever
`Background()` says. The `fight7.txt` runs after 11:05 also got input:
`win-fight1`, `win-ovverify` and `win-aboff` log `wait advance - met` and
flags cycling through 0x41, 0x0 and 0x27e after the load. `win-ovverify2`
timed out on `wait advance`. The flags alone do not prove these runs
reached combat.

## Reproduce

- Static count: `rg -o --no-filename 'Unimplemented\(c, 0x[0-9A-F]+u, "[^"]*"'`
  over `generated/full`, then match each site to the nearest preceding
  `void f_<VA>(` and to the `min`/`max` columns of `functions.tsv`.
- Run: lane `run-win.sh` (hidden desktop, muted, BelowNormal,
  `FFXII_BACKGROUND=1` forced) with `FFXII_WIN_EXE` set to the exe above,
  `FFXII_AUDIT_IMPORTS=1 FFXII_IMPORT_STATS=1`, and a script that presses
  Return every 5 s (`perf-run/loadlong.txt`; its `field` guard never fires
  on this save, see above).

## Combat, events and menus (2026-12-03, coverage lane)

Exe `A:/AI/ffxii-win/lanes/coverage-run/ffxii_recomp-base.exe` (lane at 93035e3, linked
with the main tree's `generated/full` objects). 17 runs through the lane `run-win.sh`
(hidden desktop, muted, `FFXII_BACKGROUND=1`), `FFXII_AUDIT_IMPORTS=1`,
`FFXII_TEST_CLOCK=game`, frames dumped every 100-300 frames. Scripts are
`build/run/input/cov-*.txt`. Every run ended on the run timer (240-1200 s); none
printed FATAL, hit `recomp::Unimplemented`, or printed an `audit:` line.

| scenario | script (run) | reached? (frame evidence) | result |
|---|---|---|---|
| Battle: walk, zone change, target, fight | `cov-battle1` (b1) | yes: panther target list at 6600, combat log, spell effects and party HP falling (Basch 2781 to 2683) at 6900 | clean |
| Battle menu commands 0-4 (Magicks, Mist, Gambits, Items) | `cov-battle2/3` (b2, b3) | not shown: b2 dumped 1 frame, b3 was stopped at 3 frames | open |
| Zone change (field to ruin) | `cov-battle1` (b1) | yes: fade 4800, new zone 5100 | clean |
| Opening FMV (New Game) | `cov-newgame1` (n1) | yes: title, Dalan/Rabanastre FMV and wedding FMV, 800-2400 | clean |
| Story cutscene with subtitles | `cov-shop1` (s1; save 004 loads into one) | yes: Bhujerba skyferry dialogue, 1950-4200, two scene cuts | clean |
| Menus: party, equip, weapon change, license board | `cov-menu2` (m2), `cov-menu1` (m1) | yes: equip list and swap 2520-3240, license board 3840-4080 | clean |
| Crystal save prompt | `cov-battle1`, `cov-crystal1-6` (c1-c5) | prompt opens (b1 3000-3900); no script confirmed it, every save file byte-identical to its seed | open (scripts) |
| Crystal save to a spare slot and read back | retail-compare A1 (`tools/retail/queues/a2_009_a1.txt`) | yes, earlier: recomp wrote `FFXII_031`, same game state as retail's | covered there |
| Shop buy/sell | `cov-shop1` (s1) | no: save 004 starts in a cutscene | open |
| Game over | `cov-gameover1` + HP-1 Luau mod (go1, go2) | no: HUD stays at full HP; the mod's HP address (0x209B088) is not the live value | open (see below) |

Runtime lookups seen in these runs are the same six as above (atiadlxx/atiadlxy,
nvapi64, xinput1_3, `RegOpenKeyExW`, `OpenDesktopA`/`SwitchDesktop`/`CloseDesktop`);
combat, cutscenes, the FMV and the menus added none.

Speed: the runs shared the machine with other jobs at 100% CPU. go2 took 10 minutes
for 300 frames (1500 to 1800). Run one at a time on a quiet machine.

Open: battle menu commands, Mist/Quickening, KO and revive, shop, game over. Game over
and KO need the live HP address first (memory scan in a running field, matching HUD
values against the 0xC0-stride table and the battle actors).

### KO, revive and the battle menu (2026-12-04, coverage lane)

Same exe and `run-win.sh`, one run at a time, 600-900 s each (the machine was still
at 100% CPU from other jobs). These runs did not set `FFXII_AUDIT_IMPORTS`. None of
the 8 runs (sc1, go3-go9) printed FATAL or hit `recomp::Unimplemented`.

Live party HP (run sc1, a Luau scan of .data for the save-029 HUD values before and
during a fight): each character has a struct with max HP (u32) at +0 and current HP
(u32) at +0x24, stride 0x1C8: Ashe 0x21B2B00, Balthier 0x21B2E90, Basch 0x21B3058,
Larsa (guest) 0x21B4060. Only +0x24 dropped in the fight. The 0xC0-stride arrays at
0x209B088 and 0x22C80A0 changed too but are copies: writing them did not move the HUD.
`examples/luau-coverage-hp1` now holds +0x24 at 1 and logs falls and revives.

| scenario | script (run) | reached? (frame and log evidence) | result |
|---|---|---|---|
| KO in battle | `cov-gameover1` + HP-1 mod (go3) | yes: Basch to 0 HP, KO icon, "Select a new party leader" | clean |
| New leader prompt | `cov-gameover2` (go4-go9) | yes (go7): Ashe became leader. Pad A never opened the Select Leader panel (go4, go6); Return opens it, pad d-pad moves it, keyboard Down does not (go8) | clean |
| Revive by the party | go7 | yes: Balthier and Basch 0 HP to 1 HP (HP-1 mod) after party spells | clean |
| Battle menu, cursor down to Gambits and Items | go7 | yes: Attack / Magicks & Technicks / Mist / Gambits ON / Items, cursor on Items | clean |
| Mist submenu (Summon, Quickening) | go9 | yes: Mist panel, cursor on Quickening, 5088-5808 | clean |
| Libra, Cura in the combat log | go9 | yes: "Basch uses Libra", Larsa casting Cura | clean |
| Game over | go4-go9 | no: the party revives its fallen (gambits) before all three are down | open |

Not the cause: the test clock. `FFXII_TEST_CLOCK=game` follows the tick counter
0x208F570, which kept running through the leader prompt (go5 log), so scripted presses
fire there. Do not hold a fallen character at 0 HP by writing +0x24: go9 left Basch
alive and acting at 0 HP (HUD "0 2781", casting Libra), an invalid state.

Next for game over: turn the party's gambits off through the battle menu (Gambits row,
now reachable by script) or take the Phoenix Downs out of the inventory, then rerun
`cov-gameover2`. The crystal save prompt likely needs the same Return-then-pad order
as the leader prompt.

### Game over and the dev port (2026-12-04, coverage lane)

KO flag (go10, a Luau diff of the party structs across a fall): +0x40 is the status
word, 1 when KO'd (alive was 0x20000000 or 0x60000000; Basch shows 0x40000000 in the
field). +0x98 goes from 0xFF to 0 on KO, and 0x22C8478 looks like an alive count. The
party's slots are 0-5 (Vaan 0x21B2938, Ashe, Penelo, Balthier, Basch, Fran) and 13 for
the guest (Larsa 0x21B4060). `examples/luau-coverage-hp1` now also KOs the three
reserves (HP 0, status 1) at frame 61.

| scenario | run | reached? (frame and log evidence) | result |
|---|---|---|---|
| Active party wiped, reserves alive | go10 | yes: "Assign members to the party" panel, not GAME OVER | clean |
| Wipe with reserves KO'd | go11, go12 (script) | no: go11 had the reserve guards swapped (fixed); go12 ended before the last member fell | open there |
| GAME OVER and return to title | dev1 (dev port) | yes: reserves KO'd by write, a Luau hook held the active three at 1 HP, panther hits ended the fight; GAME OVER screen, Return goes to the title (flags 0x339F43) | clean |
| Revive from a KO state | dev1 | yes: status 0 and HP restored by write, the party fought on | clean |

None of go10-go12 or dev1 printed FATAL or hit `recomp::Unimplemented`. go11 and go12
set `FFXII_AUDIT_IMPORTS=1` and printed no `audit:` lines.

Do not KO active members by writing +0x40 directly: the HUD shows KO but the battle
actors do not, and the game stalls (flags 0xAB6) until they are revived. Reserves can
be KO'd by write.

The dev port (`FFXII_DEVPORT`, `src/dev_server.cpp`) and the `tools/ffxii-dev` CLI and
MCP server replace long input scripts for these scenarios: in dev1, live keys loaded
save 029 in about 20 s (the scripted load takes 72 s), and the wipe above took a few
commands. See `tools/ffxii-dev/README.md`.

Still open: crystal save confirm (walking north from save 029 reaches the panthers, not
the crystal; steer by the player position next), shop buy/sell, battle menu commands
through the dev port.

## Dev-port scenario runs (2026-12-07, coverage lane)

Runs dev2-dev10 and w1-w3 in `lanes/coverage-run`, hidden, muted, 800x600 low settings. 0 FATAL, 0 Unimplemented.

| Scenario | Result |
|---|---|
| Save crystal: save to slot 001, exit to title, load it back | Clean (dev4). Same position (421.65, 0, 157.18), party intact. |
| Battle Items command (Hi-Potion on a party member) | Clean (dev4). HP 500 -> 2597. |
| Battle menu: player-cast magick | Clean (dev10). Ozmone Plain, Ashe HP set to 300, battle menu switched to Ashe, White Magicks > Cure on Ashe: HP 300 -> 1422, Ashe MP 294 -> 289 (Cure costs 5). Balthier's magick lists stay closed (none learned). |
| Shop buy/sell | Clean (dev9). Muthru Bazaar (map 122) Clan Provisioner at (33.7, 101.8): bought an accessory (gil 76845 -> 75645), sold a bow (75645 -> 75870), shop closed back to the field. Reached with `warp 122 0 armed` and `walkto`. |
| License board (main menu Licenses) | Clean (w1). Fran, LP 29 -> 4: bought Gambit Slot (25 LP) on the board after the Yes/No prompt; star mark set on the cell. Header LP, board scroll and cost popups render. |
| Equipment change (main menu Equip) | Clean (w1). Vaan accessory Diamond Armlet -> Orrachea Armlet: Defense 21 -> 22, max HP 1997 -> 2022, Magick Resist 17 -> 18. |
| Gambit edit (main menu Gambits) | Clean (w2). Vaan row 1 condition Foe: HP = 100% -> Foe: HP < 500, then restored to HP = 100% (action Steal unchanged). Action list (Technicks page) also opens. |
| Save crystal interaction (Ozmone Plain) | Clean (w2), but no teleport: walking to (420.5, 154.4) gives talk-target 0x100014 and B opens only "Save your current game? Yes/No". Key Items has no Teleportation Stone, so the Teleport choice is not offered. Not tested further. |
| Rabanastre Aerodrome (0x314) | Not reached (w3, clean while trying). Map 0x314 (rbn_b01) loads as Westgate (area map and NPC talk work: Adventurer dialogue at (23.8, 71.4)); the west end is a dead end, an east door at (66.6, 74.0) shows "!" but B did nothing. No ticket counter found; the aerodrome is likely another map id. |
| Key Items (Inventory) | Clean (w2). List of 10 items, description box for Crescent Stone. |
| Rabanastre Aerodrome id search (x1-x8) | Not found in the rbn_a range; no ticket scenario reached. Loaded by area-map name: 0x121 North End, 0x122 Muthru Bazaar, 0x123 East End, 0x124 Southern Plaza, 0x127 Amal's Weaponry, 0x128 Panamis's Protectives, 0x129 Migelo's Sundries, 0x12A Yugri's Magicks, 0x12B Batahn's Technicks, 0x12C Yamoora's Gambits, 0x12D Samalzalam Manor, 0x12E The Clan Hall, 0x130 The Sandsea, 0x131 Eastgate, 0x132 Southgate, 0x133 Westgate, 0x314 Westgate, 0x35C rbn_x01 (palace interior, area name shows the file name). Not verified: 0x38E (rbn_y01) and 0x032 (rbn_z01); the loads stalled on the Load Complete screen. Ids 0x125 and 0x12F are not in maps.tsv and crash on load (FATAL access violation, guest 00000000): not real maps, not a game defect. No FATAL or Unimplemented on any real map. |
| Rabanastre Aerodrome found (c8-c10, 2026-12-08) | 0x314 (rbn_b01) entrance 0, loaded from the title with the fixed `warp`, shows the area label "Rabanastre / Aerodrome": a hall with counters and waiting benches; player starts at (12.0, 101.7), walking +x goes in. The earlier "Westgate" label came from other runs (w3, x-runs) and is not explained yet. Ambient NPCs at talk targets 0x10002E (68.6, 104.8) and 0x10001D (74.8, 100.4) only show over-the-head lines. Ticket counter not reached yet. 0x38E and 0x032 entrance 0 stay on a still frame (flags 0x139603, frames advancing, no FATAL); the pause menu cannot open there. |
| Battle Mist menu and Quickening on Ozmone Plain (c18-c21, 2026-12-08) | After `maxout all` + `heal`, fought Black Chocobos at (383, 174) with Balthier leading. Battle menu, Mist submenu and the Quickening list (Red Spiral, Intercession, with help text and rank column) all open and render; Balthier's Steal landed (Dark Magicite). Confirming Red Spiral or Intercession does nothing: the list stays up and the field does not advance while the menu is open. c20: `licenses all` now learns through the game (0x323910), so each character gets 3 Quickenings of their own (Basch: Fulminating Darkness, Ruin Impendent, Flame Purge, ranks 1-3) and Mist charge 3; the old raw bits gave everyone the same Red Spiral list. The entries are still greyed with a foe in range, also with MP written to 1665 (HUD 999), so neither MP nor Mist charge is the gate. c21: after `maxout` + `heal`, a crystal save to slot 001 (Save complete; the save list shows level 99 and three Mist bars), Exit to Title and Load Game 001, the same list is white. Fulminating Darkness picks a target (Black Chocobo A-C), runs the Quickening chain screen (timer, Balthier Tides of Fate, Basch Fulminating Darkness, Ashe Heaven's Wrath, Shuffle) and the finisher; the foe dies (172 EXP, 1 LP) and the field resumes. 0 FATAL. Battle usability is fixed at area load, so dev changes to licenses need a save and reload (or a map change) before Quickenings work. No FATAL or Unimplemented in the log. `stick` is now frame-counted, so walks stay the same length at ~1-28 fps. |
| Summon on Ozmone Plain (c22, 2026-12-08) | `give C012-C01E` (the Esper key items the learn check 0x323D10 asks for), `licenses 4 all` (Basch learns 12 Espers; Belias stays with Balthier, the game's one-holder rule), `maxout all`, crystal save to 001, Load Game. Battle Mist > Summon lists Mateus, Adrammelech, Hashmal, Cuchulainn, Famfrit, Zalera, Shemhazai, Chaos and more, all usable. Mateus: summon animation, the party HUD becomes Basch + Mateus (9999 HP, timer), Mateus casts Flash-Freeze, chain 2, the Black Chocobos die and the loot drops. 0 FATAL, 0 Unimplemented. |
| High-tier magicks on Ozmone Plain (c23-c24, 2026-12-08) | `give 3000-3051` (all 82 magicks through the game's give handler), `maxout all`, no reload needed. Battle Magicks & Technicks shows White, Black, Time, Green, Arcane and Technicks; Arcane lists Dark, Ardor, Death, Darkra, Darkga; Black runs Fire to Sleepga with Shock, Scourge, Flare, Scathe. Basch cast Ardor (about 15,400 damage, Black Chocobo dies) and Flare (Zaghnal B dies, 300 EXP, 2 LP, chain 2). c24: Time Magicks lists Slow, Immobilize, Disable, Gravity, Reflect, Balance, Vanish, Bleed and more; Gravity on a Hybrid Gator lands (794 shown, MP spent). 0 FATAL, 0 Unimplemented in c23 and c24. |
| Spells through gambits (c25-c26, 2026-12-08) | New `gambit` command writes the active gambit set (`[0x2EBF190] + 0x5B10 + (char * 3 + set) * 0x34`) and rebuilds the battle list with 0x327DE0(rec8); names come from the gambit records (`[0x2EBF0D8]`, name id at +0x14) and word sub-table 0. After `give 3000-3051`, `maxout all`: Basch "Foe: nearest visible -> Flare", Ashe "-> Holy", Balthier "-> Scathe". Walking into the Black Chocobos, all three cast on their own, repeatedly (HUD labels Scathe, Flare, Holy; 13,212 damage; MP spent). No menu driving needed. 0 FATAL, 0 Unimplemented. |
| Loot sale (Muthru Bazaar Clan Provisioner) | Clean (x8). Map 122, (33.3, 101.6), talk-target 300016. B opens Buy/Sell/Bazaar; Sell > LOOT tab (LB twice from Armor): Teleport Stone, price 100, quantity prompt total 100, B: gil 76845 -> 76945, inventory 12 -> 11. Shop closed back to the field with A. 0 FATAL, 0 Unimplemented. |
| Clan Primer: Hunts and Bestiary | Clean (w2). Hunts list (6 hunts, Complete badges), Bestiary list with entry detail page (Cactoid, 3D model, 1/2 page) rendered. Clan rank Vanguard, 183278 points. |
| Area map (back button) | Clean (w3). Rabanastre/Westgate map renders. |

Gotchas:
- Pad names for tap: confirm b, cancel a, main menu y, gambit action list x. After a screenshot, wait for the file before reading it (shot returns early at low fps).
- Shell scripts: a double-quoted Windows path with a backslash before a variable does not expand; use forward slashes in paths passed to ffxii-dev.
- Slot FFXII_000 is the autosave; zone changes overwrite it. Seed dirs copied from a run can carry a stale autosave. data-029 was restored from `build/run/saves/steam/FFXII_029`.
- Warp at load: Luau hook on 0x233C10 that writes save block 0x2164280 +0x1244 (map id) and +0x1240 (entrance) before the original runs. Map ids: `lanes/coverage-run/maps.tsv`.
- At 11-27 fps wall-time pad presses drop or auto-repeat; use `ffxii-dev tap` (frame-counted). Keyboard Up/Down do not move dialog cursors; pad dpup/dpdown do.
| Technicks through gambits (c27-c30, 2026-12-08) | `sweep.sh` set each action 0x9A-0xBA on Basch's gambits. c27 crashed (FATAL read of guest 0x32) on "Ally: any -> Steal": Steal's effect handler 0x390390 reads the target's steal list through `[battle actor + 0xE60]`, null for a party member. Retail x64 has the same null read, so the recomp matched it; the trigger was a gambit pair the menu never allows. Found the game's gambit check 0x327A10(action, 0x6000 + gambit, flag) (target type vs ability byte +0xC: 0x8 foe, 0x4 ally, 0x1 self); `ffxii-dev gambit` now refuses what it refuses (`force` overrides). c29/c30 with the check: all 29 technicks accepted only on legal sides (First Aid, Infuse, Revive ally/self; Charge, Libra self; rest foe), 0 FATAL. New `dev.actwatch()` hooks the action executor 0x385F60 and counts calls per id (several per action: it runs while an action is pending). Shades of Black, Horology, Charge, Infuse ran; the rest found no foe in reach after the party cleared the area, so their effect handlers are not yet covered. |
| All 24 technicks executed (c32, c35-c37, 2026-12-08) | With foes pinned (`dev.pinfoes(50000)`: the action hook writes max HP +0x24 and HP +0x48 of every record with byte +5 = 1, the foe flag, so the same foe stays up) and `give 4000-4017 1` (technicks; give id 0x4000 + action id - 0x9E; without it, unowned technicks are dropped from battle although the gambit check 0x327A10 still accepts them), every technick 0x9E-0xB5 reached the action executor 0x385F60 on Ozmone Plain: Shades of Black, Horology, Stamp, Achilles, Charge, Infuse, Souleater, Wither, Addle, Bonecrusher, Steal, Telekinesis, Expose, Shear, Charm, Sight Unseeing, Numerology, Poach, 1000 Needles, Traveler, Gil Toss on foes; First Aid, Libra and Revive through Ashe or Balthier (not on Basch's boards), Revive on a KO'd Basch (stood up at full HP). 0 FATAL, 0 Unimplemented. Ids 0xB6-0xBA (Painflare, Hellfire, Flash-Freeze, Frostwave, Flash Arc) accept gambits but nobody in save 029 uses them; not covered. |
| Every magick executed (c38-c49, c61, 2026-12-08) | `sweep.sh` over 0x00-0x51 with Ashe, Balthier and Basch (`licenses all`, `give 3000-3051`), foes pinned: 80 of 81 magicks reached the action executor 0x385F60 on Ozmone Plain, 0 FATAL, 0 Unimplemented in every run. Debuffs go on foes only (`ONESIDE=1`): with ally sides set too, Sleep, Stop, Confuse, Silence and Break landed on the party and stalled later ids. Death kills a pinned foe (pinning skips records at 0 HP), so ids after it need a fresh target. Raise and Arise ran on a KO'd Basch. The cures need a status to fire; `pairs.sh` has Balthier put it on one ally ("Ally: Basch") and Ashe cure it: Blind->Blindna, Silence->Vox, Poison->Poisona, Break->Stona, Blind->Esuna, Poison->Esunaga, Protectga->Dispelga all ran. Cleanse (0x09) cures only Disease (its status mask is bit 16), so Slow, Countdown and Bio never triggered it; c61 put Disease on Basch with `status 4 disease` and Ashe cast it. 0x51 is an unused entry. |
| Items through gambits (c50-c55, c57-c60, 2026-12-08) | `give 0000-00FF 20`, then `pairs.sh` (Balthier puts damage or a status on Basch with a forced ally gambit, Ashe uses the item) and `sweep.sh` for foe items. Ran through the action executor 0x385F60, 0 FATAL, 0 Unimplemented: Potion, Hi-Potion, X-Potion (after Fire), Ether, Hi-Ether (after Syphon), Elixir, Phoenix Down (after Death), Gold Needle (Break), Echo Herbs (Silence), Antidote (Poison), Eye Drops and Remedy (Blind), Handkerchief (Oil), Chronos Tear (Stop), Nu Khai Sand (Countdown), Soleil Fang, Lightning Fang, Bacchus's Wine, Megalixir, Baltoro Seed, Dark Energy, Rime Fang, Domaine Calvados and all four Meteorite entries (0x6B-0x6E; c55, foe side). Reserved action ids 0x6F and 0x70 accept a self gambit and run without error. Prince's Kiss and Nu Khai Sand (status bits 4 and 5, put on Basch with `status 4 4` and `status 4 5`; c60) and Serum (Disease; c57, c59). Every item 0x52-0x6E has now run. |
| All 13 Espers (c22, c62-c74, 2026-12-08) | From c22's save 001 (Basch knows 12 Espers), Battle > Mist > Summon, entry K, target Basch, then Dismiss and `heal` (now also refills the Mist bars: current at rec8 +0x4E, set to the charge level at +0x20; Cúchulainn, rank 2, took 3 to 1). Summoned and fighting on Ozmone Plain, 0 FATAL, 0 Unimplemented: Mateus (c22), Adrammelech (c62), Hashmal (c63), Cúchulainn (c64), Famfrit (c65), Zalera (c66), Shemhazai, Chaos, Zeromus, Exodus, Ultima, Zodiark (c67-c72; executor ids 0x10D-0x112). One summon per fresh game: after Famfrit the battle menu opened for Ashe, so later steps of a multi-summon run went to her menu. c73: Belias (executor id 0x106) after making Balthier leader. The d-pad in the field opens Select Leader, which is what moved the menu to Ashe. New `lead [slot]` calls the game's setter 0x327850 (leader byte [0x2EBF190] + 0x5AA4 = 0x21B83B0, copy at 0x22C8070); a plain write left the HUD with no leader. c74: `lead 1` then `lead 4` switch control cleanly, 0 FATAL. |
| All 18 Quickenings in real chains (c75-c80, 2026-12-08) | From c22's save, Ozmone Plain foes pinned at 30000 HP (`dev.pinfoes`), leader picks list entry K through Battle > Mist > Quickening, then the chain screen is mashed (Y X A B) while every member's Mist bars are refilled. Balthier/Basch/Ashe chains ran Fires of War, Tides of Fate, Element of Treachery, Fulminating Darkness, Ruin Impendent, Flame Purge, Nordswain's Glow, Heaven's Wrath, Maelstrom's Bolt; after `lineup 0,2,5` (new, game routine 0x3261D0) Vaan/Fran/Penelo chains ran Red Spiral, White Whorl, Pyroclasm, Feral Strike, Whip Kick, Shatterheart, Intercession, Evanescence, Resplendence, and ended twice in the Inferno Concurrence. All 18 ids 0xD0-0xE1 counted by the executor hook; 0 FATAL. The battle menus remember their cursors and the main menu wraps, so `cheat/quick.sh` finds the hand cursor's row in a shot (`tools/handrow`, Go) after every press. An 18 MB `dev.msnap` (Lua table) took c76 down; snaps now use Luau buffers (1 byte per byte, 8 MB in 0.2 s). | clean |
| Every battle action through the executor (c81-c82, 2026-12-08) | New `ffxii-dev act <id> [user] [target]`: the game's own pair 0x385F60 (compute into a zeroed 0x148-byte ctx) then 0x3112F0 (apply), ctx in .data page padding at 0x2F97600. Checked against a plain Attack (928 damage) and Cataclysm (2420). Ran all 8 Concurrences (Inferno through Black Hole), Mist Charge x3, Chain Bonus, all 16 Esper attacks 0xC0-0xCF (Kill and Final Eclipse kill the foe), the 16 ammo and measure effects 0xF6-0x105 (party user on a foe) and all 211 foe skills 0x116-0x1F0 (a pinned foe on Balthier, party healed after each, Self-Destruct, Mass-Destruct, Self-Sacrifice and Kamikaze last). With the earlier magick, technick, item, Quickening and Esper passes every named action id in the table has run. 0 FATAL, game up after each sweep. This exercises effect math and status code; foe animations are not played this way. | clean |
| Speed mode x2 and x4 (c83, 2026-12-08) | LB in the field turns speed mode on (`>>` icon top right) and off. Ticks per second measured from the tick counter over 5 s: normal 61-62 at 30 fps, x2 about 123, x4 248 at 31 fps after setting Config "Speed Mode Multiplier" to x4 (0x1FD4A98 1 -> 2, found with memdiff). The game kept running; 0 FATAL. Notes in `analysis/frame-timing.md`, field frame section. | clean |
| Gate Crystal teleport (c84-c85, 2026-12-08) | Save Crystals (blue: Ozmone Plain ozm_b04 talk-target 0x100014, Rabanastre Eastgate rbn_a17 0x10000F) offer only "Save your current game?", even with Teleport Stones. Gate Crystals are orange: Rabanastre Southgate rbn_a18 (map 0x132), at (115.3, 149.8), talk-target 0x100011. B gives "Rabanastre Crystal / You touch the gate crystal." with Save / Teleport / Done and a STONES 12 counter (the count comes from 0x309FB0, called for item 0x2000 from 0x30A03B). Teleport lists the visited destinations (Rabanastre, Dalmasca Estersand, Bhujerba, Dalmasca Westersand, Ogir-Yensa Sandsea, The Tomb of Raithwall, Jahara, ...); Bhujerba played the teleport effect and arrived at Bhujerba Aerodrome (map 0x317) with stones 12 -> 11. 0 FATAL. Map scripts don't mark gate crystals (all 81 crystal maps have the same telepo strings); rbn_a18 alone also has `checkTelepoCondition`/`talk_crystal`. | clean |
| Airship tickets and flights (c91-c94, 2026-12-08) | Rabanastre Aerodrome rbn_b01 (map 0x314) has three counters, found with `talkables` by their talk offset (+0x40/+0x48 when byte +0x107 bit 0 is set, 1.4 toward the customer side): 0x100013 Docent (63.94, 93.61), 0x100010 Flights to Bhujerba (33.76, 110.36), 0x100011 Flights to Nalbina (30.13, 97.63). The Archades counter is not placed yet at this point of the story (0x10002A-0x10002E sit at 0,0,0). "Passage is 200 gil" with By leisure craft / By private cabin / I've changed my mind. Leisure craft (c92, c93): gil 76845 -> 76645, departure cutscene, then aboard the airship asp_a01 with the Chief Steward's welcome; the steward 0x100070 sends you to the chief steward in the sky saloon to rest until arrival (not reached yet). The airship shop (Assistant Storekeeper, counter 0x100014) sold 10 Chronos Tear, 76645 -> 76045. Private cabin (c94): 76845 -> 76645, about 10 s of cutscene, then Nalbina Town Aerodrome nac_b01 (map 0x320); its counters are 0x10000C Docent and 0x10000D Flights to Rabanastre. 0 FATAL in c91-c94. | clean |
| Airship flights, both classes and both directions (c99-c100, 2026-12-08) | Leisure craft to the end (c99, `skyferry.sh`, 282 s): Rabanastre 0x100011 -> Skyferry Observation Parlour asp_a01 (0x7C) -> "Sky Saloon" door at (19.4, 52.1) -> asp_a02 (0x7D). The first talk at the front desk (0x100073, Rande) plays the House Lirschell scene (about 40 pages, one fade); the same desk then answers as the Chief Steward, and accepting a cabin lands at Nalbina Town Aerodrome (0x320), 76845 -> 76645. Private cabin Rabanastre -> Bhujerba (counter 0x100010, 200 gil) lands at Bhujerba Aerodrome byu_b01 (0x317); Bhujerba's 0x100031 "Flights to Rabanastre" asks 250 gil and lands back at 0x314 (76645 -> 76395). Bhujerba Aerodrome also has 0x100020 (Docent desk) and 0x10002D; 33 of its talk objects are unplaced at this point of the story. 0 FATAL in c99-c100. | clean |
| Archades flights (c105, c107, 2026-12-08) | Story-4000 save made with `ffxii-story`: the Rabanastre counter 0x10002A sold a 200 gil leisure fare, and the Skyferry landed at Archades Aerodrome 0x31A (c105). The Archades counters stay unplaced below story 5150: the map script (alc_e01.ebp, 0x2FF4F-0x2FF7F) gates its spawn blocks at story >= 4000, 4100 and 5150. Comparing `talkables` at story 4000 and 5150 found 100025 (Private Airships desk), 100026, 100027 (Flights to Balfonheim) and 100028 (Flights to Nalbina) placed only at 5150 (shots c107/t25, t27, t28). c107: Nalbina leisure fare, gil 76845 -> 76645, then Skyferry 0x7C, Chief Steward boarding pages, Sky Saloon 0x7D, landing at Nalbina Town Aerodrome 0x320 (c107/land3.png). 0 FATAL. | clean |
| Chocobo rental and riding (c101, 2026-12-08) | Rabanastre Southgate rbn_a18 (0x132): `talkables` plus `talk <id> open` on the 8 placed talk objects found the stable keeper 0x100024 (Gurdy, "Only 500 gil", Sounds fair / No, thanks; closed with A, no gil spent) next to 0x100016 (Chocobo Aficionado), 0x10002B, 0x100018 and others. Accepting the rental takes 500 gil (76845 -> 76345), fades and places the party on a chocobo in Giza Plains sav_d01 (0x0FD) with the ride timer (160 counting down) and Sprint / Dismount prompts; the stick moves the rider; Dismount asks Yes / No (default No) and Yes returns to foot. Tool gap found and fixed: `pos` came from the talk-search probe, which stops while riding, so it froze at the old map's value; it now reads the controlled object at [0x2099D78] + 0xB8 (as the talk-search caller does at 0x25B849). 0 FATAL in c101. | clean |
| Config menu (c250-c250, 2026-12-08) | Field start (data-c22 save), `tap y` main menu, dpup wraps to Config, B. Rows: Graphics Settings, Controls, Battle Mode, Battle Speed, Target Lines, Cursor Position, Vibration, Screen Shake, Subtitles, Camera axes, Speed Mode Multiplier. Changed Battle Speed slider mid -> Fast end (dpright x2) and Cursor Position Last Selection -> Default; backed out (A x2) and re-entered: both persisted; restored both (shots m3 original, m4 changed, m6 persisted, m7 restored). FATAL 0 in c250/dev-7761.log. | clean |
| Trial Mode stage 1 (c252-c252, 2026-12-08) | Title (Return, A out of stray Load screen), dpdown to Trial Mode, B; "Select save data to use to begin the Trials" (read-only import of save 001, "Load complete."), B -> map 0x483 loading (139B43) -> field flags 0 in ~25 s, Stage 1 Dire Rats, party on gambits. Stage cleared at ~65 s, auto-advanced to Stage 2 (map 0x484, Alpha Wolf, 2-Chain). Start -> PAUSE (A Back / X Exit to Title Menu / Y Quit) -> X -> confirm box (cursor default No) -> dpup, B -> title (flags 339F43, map 0). Shots c252/t1..t11. FATAL 0 in c252/dev-7761.log. | clean |
| Treasure chests and loot (cNNN-cNNN, 2026-12-08) | c200, Giza Plains 0x0FD ent 0 (Ozmone 0x213 has no placed pickups at start). Field pickups talk ids 100013 (shot c200/chest1.png: "You obtain a tuft of Phoenix Down!"), 100012 (c200/p2.png: "You obtain an X-Potion!", item 0002 0->1), 100011 (c200/p3.png: Lightning Fang 0013 2->3, no text in the shot). Flags 00032104 -> 00032100 after each; re-talk refused "not the talk target" (stays opened). Re-entering 0x0FD re-armed all four (32104) and relocated them (100011-13 unplaced, 100010 placed at 52.5 -91.5). Gil unchanged 76845 (no gil pickup met). 0 FATAL. Not covered: a true treasure chest with gil, killed-foe loot | open: pickups work and stay opened; no real chest box or foe-loot test; game process ended (595 s cap) before the last pickup 100010 was taken |
| Magick, technick, gambit shops and bazaar (c400-c401, 2026-12-08) | Magick: map 0x12A Yugri's Magicks, talk 100006; Stop 900 gil bought, gil 76845->75945, list star (owned mark) appeared (m7 shows "OK" mark, m8 shows star). Technick: map 0x12B Batahn, talk 100012; First Aid 600, gil 76845->76245, star appeared (k7/k8). Gambit: map 0x12C Yamoora, talk 10000C; "Foe: nearest visible" 50, gil 76845->76795, star appeared (g3/g4). Bazaar: 0x12A Yugri bazaar answers "No bazaar goods currently available" (b1.png); not bought, no loot-unlock done. Shots in coverage-run/agent-shops/. 0 FATAL in c400, c401. | open: bazaar purchase not covered (no goods unlocked; needs loot sold first); magick/technick/gambit clean |
| Hunt bills and Clan Centurio (c300-c302, 2026-12-08) | The Sandsea = map 0x130 (Notice board = talk 10000A at 71.05 44.36; 10000B is the exit to 0x123). Board list dialog shows White Mousse V / Ring Wyrm III / Marilith V / Enkelados II (already Accepted) with Mark/Rank/Status columns. Read White Mousse (Bill No. 5, petitioner Sorbet, Rabanastre): header page, text page, "Will you go and speak to the petitioner? Yes/No" -> Yes -> petitioner map screen (flags 139603). Re-read board: White Mousse = Accepted (c302/board2.png). Clan Hall = map 0x12E: talk 100020 (Monid, "This ain't no place for children!") and 10001B (Bansat, "New member, are you? ... hunter here in Clan Centurio") both show dialog and close cleanly. Not reached: Montblanc (10001D at 37.04 6.92 55.10 upstairs, talk refuses from ground; tp to y 6.9 snaps back to 0) and petitioner Sorbet. 0 FATAL in c300 and c302 logs. | open: bill read/accept and Clan Centurio member talk work; Montblanc rank/reward talk and Sorbet talk not reached |
| Hunt completion, Bill No. 5 White Mousse (c350-c382, 2026-12-09) | Bill accepted at 0x130 / 10000A and still Accepted after fast warps with no save (agent-hunts4/q2.view.png); after Yes the petitioner map screen (flags 139603) closes with keys z c v Space BackSpace Tab then a, b. Sorbet not found on 0x122, 0x127-0x12D, 0x130-0x133, 0x314, 0x35C; 0x121, 0x124, 0x12E not scanned; `talk` on several 0x123 NPCs hung (once the dev port dropped). Gil 76845 unchanged. 0 FATAL | open: petitioner not located (parked after three attempts); next: read the location from Clan Primer > Hunts in game, then scan 0x121/0x124/0x12E |
| Autosave CRC mismatch (static, 2026-12-08) | Some slot-000 autosaves fail `ffxii-story`'s CRC check. CRC routine 0x3BB220 covers [8, 0xE200) of the save block 0x2164280 and stores the result at +0xE200 and +0. The autosave path 0x5844A0 (called from 0x3147DF with r9d = 1) builds the header in the alternate buffer 0x21BA940 but computes the CRC over the primary buffer, so the stored CRC can disagree with the written bytes. The other caller, 0x57E3BA, loads without verifying the CRC. The original binary does the same, so the game loads these saves and only the editor rejects them (`--force` overrides). | faithful parity |
| Rabanastre moogle transport, Southgate -> Muthru Bazaar (c550, 2026-12-08) | evidence: run c550 (data-s4000, port 7765); warp 132 (Southgate); talk 100028 (moogle, name "Home", "Welcome to the Moogling, kupo."); 2nd B opens menu "Where would you like to go, kupo?" = The Sandsea / Muthru Bazaar / Eastgate - Dalmasca Estersand / Westgate - The Aerodrome / Cancel (agent-travel/m2.png); dpdown, cursor on Muthru Bazaar (m3.png), B; state map 132 -> 122 (flags 139603 then 400), player 39.36 -9.00 62.47 (m4.png); gil 76845 before and after (free); no FATAL in c550 | clean for the Muthru Bazaar leg; open: other 3 destinations and the return trip not exercised |
| Bazaar unlock and purchase (c461, 2026-12-08) | counters set to 99, one sale at Yugri -> "New bazaar goods are now available!", Bazaar list shown, Antidote Set bought (gil 76945->76845, Antidote 70->73); shots agent-bazaar2/t6,t7,t8 | clean for unlock and purchase in the recomp; open: recipe table and check function address not located |
| Bazaar recipe table and unlock flag (c121-c123, 2026-12-09) | Recipe table is built at runtime in the heap (13B6F502, same address across a warp), 36-byte records: three (loot id, count) pairs, goods ids, up to three (item, qty) results, price at +30; record 2 (loot 0x2069 x2 + 0x2020 x1, price 250) matches Gilt Shield. Selling 2 Drab Wool (0x205C) at Yugri 0x12A from a fresh save: counter 0x21B80D4+0x5C 0 -> 2 and the byte at 0x21B82D4 (right after the 512 counters) 00 -> 03, then 07 after the Bazaar was opened; Bazaar enabled with Antidote Set (agent-bazaar2/x7, x8). 0 FATAL | open: bit-to-recipe mapping and the check function (no direct reference to 0x21B80D4 in tza.asm) |
| Every weapon category attacks (c260-c262, 2026-12-08) | All 17 categories attacked a foe on Ozmone Plain, foe HP total dropped in a 9 s window with only that member's Attack gambit on (Fran, Balthier, Basch active via `lineup 2,3,4`, `licenses all`, weapon written to record +0x50, ammo +0x52, equipped bit set in the inventory word, stats recomputed with 0x30FED0). Drops (id, who, HP): sword 1002 Fran 665; greatsword 100C Balthier 8994; katana 1019 Basch 1355; ninja sword 1026 Fran 9480; spear 102B Balthier 4861; pole 1036 Basch 663; rod 1079 Fran 410; staff 1081 Balthier 296; mace 108B Basch 469 (c261; 543 in c262; a first 9 s window read 0); measure 1094 Fran 86; axe 1062 Balthier 48541 (c261), Fran 227 (c262); hammer 1069 Fran 4931; dagger 106E Balthier 7882; hand-bomb 109A + Onion Bombs 119C Basch 5156; bow 1042 + Onion Arrows 1184 Fran 1148 (ammo 22 -> 22); crossbow 1051 + Long Bolts 118D Balthier 5690 (21 -> 21); gun 1057 + Onion Shot 1194 Basch 56 (21 -> 21; c260 gun 105A + 1194 Balthier also hit foes, 99 -> 99). Shots: agent-weapons/r1a.png, r1c.png (c260 fight, damage numbers on screen). Logs: 0 FATAL, 0 Unimplemented in c260, c261, c262. Output lines: agent-weapons/r1.txt, r2.txt, r3.txt, r4.txt. | clean, 0 FATAL. Ammo counts stay flat because FFXII never uses up equipped ammo, the same as the original |
| Real treasure chest box (c510, 2026-12-08) | c510 reached the field in about 90 s. Warped grm_a03 0x139 ent 0, `talkables 1000` showed 32104 objects (100011 at 153.5 42.2, 10000F, 100010, 100014, 100015); `talk 100011 open c510/chest1.png`: Potion 0000 96 -> 97 (c510/inv1.txt vs inv2.txt), flags 32104 -> 32100, gil 76845 unchanged. Other chest-flag objects seen in 0x13B, 0x13C, 0x13E, 0x140. 0 FATAL | clean for item; open: no gil chest tested, 100011 may be a field pickup rather than a boxed chest |
| Foe-kill loot (gambits only, c512, 2026-12-08) | maxout/heal all, no pinfoes. Warp Giza 0x0FD, `tp 88 95` beside foes 200016/20001A; party fought on gambit "Foe: nearest visible -> Attack" (c512/s1.png, Basch 8284 -> 8256). Within 60 s actor 200016 became 400016 and moved to 53.2 -1.0 76.3 (removed), and inventory diff (c512/before.txt vs after.txt) gained `2023 loot Fire Stone` and `2073 loot Horn`; no field pickup touched (100010-13 still 32104), gil 76845 unchanged. No ground drop object appeared in `talkables`/`npcs` (loot went straight to inventory). A second 30 s round gave no further kill or delta. 0 FATAL | clean: loot goes straight to inventory on the kill, as in the original (FFXII has no ground drops from foes); one kill tested |
| Party swap, active <-> reserve (c270, 2026-12-08) | Ozmone Plain (map 0x213) from data-c22. `tap y` -> Party, B (hint "Characters on the left are in the party"), cursor to Ashe (active), B removes her; cursor to Vaan, B adds him. lineup before `party Balthier Basch Ashe guest D \| Vaan Fran Penelo`; after Ashe out `Balthier Basch guest D \| Vaan Fran Ashe Penelo`; after Vaan in `Vaan Balthier Basch guest D \| Fran Ashe Penelo`. B on a reserve while the party is full does nothing. Shots agent-party/m1,m2,m4,m5,m6.png | clean (0 FATAL in c270/dev-7761.log) |
| Party swap, second (c270, 2026-12-08) | Same menu: Basch (leader) out, Fran in. lineup `Vaan Balthier guest D \| Fran Basch Ashe Penelo` then `Vaan Balthier Fran guest D \| Basch Ashe Penelo`. Shots m15, m16 | clean |
| Change leader via Party screen (c270, 2026-12-08) | Removing the leader (B on Basch in the Party list) hands the lead on: `lead` 4 Basch -> 0 Vaan, the blue leader mark moved to Vaan (m13 vs m15). Adding a member does not change the leader (stayed Basch after Vaan joined, m6). Action List (X) on a member is the spell list, not a leader change | clean; open: no direct "make X leader" control found |
| Leader/party buttons in the field (c270, 2026-12-08) | lb, rb, back, rs, ls, x, dpleft, dpright in the field changed neither `lead` nor `lineup` | open: ZA's field leader-switch input not found |
| Party change during battle (c270, 2026-12-08) | With flags 0x41 (battle) `tap y` opened the Attack/Magicks/Mist/Gambits/Items menu (m10, m11), not the main menu; dpright cycled the member shown (Vaan -> Basch, m12). No Party row in battle. KO-driven "Select a new party leader" and "Assign members" panel were already covered (go7, go10) | open: no voluntary in-battle swap offered; not repeated |
| Zodiac job, first pick (c470, 2026-12-08) | Licenses on Fran (job bytes rec +0x1C3/+0x1C4/+0x1C5 all FF) showed the 12-job ring (agent-jobs/job_list.png); Archer chosen through the Yes/No prompt (j4.png); the game wrote 08 FF 08 and the Archer board opened (board.png). Input: B confirms, A cancels; `press b 0.4; sleep 2` in the ring, `tap b` drops presses there. 0 FATAL | clean |
| Zodiac job, second pick (c480, 2026-12-09) | B on the Archer board's "Second Board" cell opens the job ring (the cursor starts there); White Mage via B, Up, B wrote Fran's +0x1C3/+0x1C4/+0x1C5 08 FF 08 -> 08 00 00, header "White Mage/Archer" (agent-jobs2/b5.png). 0 FATAL, 0 Unimplemented | clean; open: the 30 LP cost was not seen (u8 at +0x190 set to 100 stayed 100, header showed 29, so +0x190 is likely not the LP the header reads) |
| License purchase deducts LP, game routine (c486, 2026-12-09) | LP is a u32 at party record +0x190 (a u8 write left the old upper bytes, which is why the header read 29); bits are 46 bytes at +0x194. Learn routine 0x323910(rec, id, 1, flags 0) on Fran: id 0x30 LP 100 -> 10 (cost 90), id 0x31 10 -> 0 (cost 10), bits set each time; at LP 5 id 0x32 still set its bit and LP clamped to 0, so the cost check lives in the menu, not the routine (agent-lp/buy0-3.txt). 0 FATAL | clean for the routine; open: B-purchase on the board UI and its low-LP refusal not shown (board cursor field not found) |
| Autosave CRC root cause (static, 2026-12-08) | Builder 0x583D60: with the buffer-select flag set (autosave caller 0x3147DF passes r9d=1) header fields +0x4C/+0x50/+0x54 go to the alternate buffer 0x21BA940, but the CRC call at 0x583F81 always reads the primary 0x2164280 over [8, 0xE200). Recomputing over c22/FFXII_000 with every subset of the 15 byte-runs that differ from FFXII_001 gives the stored CRC 826FE7CE only when 0x4C/0x50/0x54 come from slot 001 (agent-savecrc/). 205 saves: 108 pass, 97 fail; every slot-000 autosave fails, every slot-001 passes. The CRC routine's two callers never compare a stored value, so the game does not check it on load | clean: original-game behavior, the recomp matches it; `ffxii-story` may warn instead of refusing on slot 000 |
| Story event advances the counter (c557, 2026-12-09) | Static: ozm_b04.ebp runs an on-load sequence gated on story == 1650 (0x3AAC) that stores story 1658 (0x3AE9, the map script's only story store). Live: data-s1650 (`ffxii-story set --story 1650` on data-s1620 FFXII_000, map 0x215 entrance 9) loaded straight into the scene, flags 12DFFAC3, story 1650 -> 1658, subtitle "I guess this one was a success!" (agent-story3/s1.png). Earlier tries at 1620/1660 played nothing because neither value matches the gate. 0 FATAL | clean |
| Battle EXP, LP and natural level-up (c370, 2026-12-09) | Vaan set to lv 20 with EXP 61051 (5 short of 61056); one gambit kill in Giza with Vaan, Ashe, Basch active: Vaan lv 20 -> 21, EXP 61051 -> 61263, LP 22 -> 23, max HP 8765 -> 8809, max MP 746 -> 754; Ashe and Basch EXP +212; reserves Fran, Balthier, Penelo got +1 LP and no EXP (as in the original: LP goes to the whole party, EXP to the active members) (agent-battle2/chars0.txt, chars1.txt). 0 FATAL | clean; the level-up banner shot was missed |
| Status ailment applied and cured (c370, 2026-12-09) | `status 0 poison`: status word 40000000 -> 40000100, purple icon and a 550 tick (1/16 of max HP) in agent-battle2/p3.png, HP 8765 -> 8215; poison then cleared within about 4 s; Antidote by `act 5B` 73 -> 72 with the bit clear | open: the bit cleared on its own, likely because the dev command sets no duration; needs a foe- or spell-applied Poison and the Items-menu Antidote |
| Warp to map 0x214 and to 0x215 entrance 0 (c113, 2026-12-08) | Fresh game from the c520 save: `warp 214` loaded ozm_b03 in 107 s (map id 0x214), then `warp 215 0` loaded ozm_b04 entrance 0 in 111 s, player at 439.26 1.41 152.18 (map id 0x215). The c520/c521 dev logs have no FATAL, Unimplemented or fault line; c521 ends mid title-reload print | clean: the earlier hang and port loss were the 595 s run cap (title-roundtrip warp took about 110 s each under load) |
| Map sweep deaths triaged (c140-c146, 2026-12-09) | 37 "died" rows from the all-map sweep: 33 matched to runs whose logs end 595-597 s after start (the run cap, killed mid-warp); 0 FATAL, Unimplemented, exception or access violation lines in c610-c677. The 4 unmatched (0x032, 0x07C, 0x309, 0x31D) each ran on a fresh game without dying: 0x309 in 47 s, 0x31D in 7 s, 0x032 alive on the map (flags 139603), 0x07C alive at flags 12F3FE03 after 150 s (asp_a01, the airship boarding map, where a steward scene waits for input) (reports/deaths.md) | clean: no crash; the deaths came from the run cap with the slow title-reload warp |
| Story scenes on load across maps (c570-c576, 2026-12-09) | A scan of all map scripts found 1261 story equality gates; 5 maps with a gate followed by a larger store were tested from `ffxii-story set` saves at entrance 0. grm_a04 0x13A 225 -> 235, rui_a04 0x0BB 3120 -> 3130, glf_a01 0x2EF 1640 -> 1650 (dialog needed B taps), var_a04 0x33A 4100 -> 4147: each played its scene (scene flags 12DFFAC3/12DFFEC3) and wrote the story value. byu_a04 0x326 (gate 680) stayed in field at story 680. FATAL 0 in every run; shots in coverage-run/agent-story4/. | clean (4), open: byu_a04 scene not triggered at entrance 0 |
| Map re-sweep with fast warp (7761, 7763, 2026-12-09) | The 112 ids that were not field in the first sweep, rerun with `warp` via 0x314440. Half 1: 40 reached field, 10 timed out at scene flags, 4 title/test maps went to title as expected, bhm_a02 0x307 went to title, rwf_a01 0x1FD died 19 s after the warp. Half 2: 40 reached field, 14 timed out at scene or dialog flags (1BB203, 139603, 12DFFF83, 339603, 12FBFF03 ...), 2 died (0x364 alc_z03, 0x463 rbl_g01). Total 80 of 108 game maps reach field. var_a04 0x33A is one of the timeouts and is known to play a story scene, so timeouts are expected to be scenes waiting for input; triage running. | targeted rerun below; 24 scene timeouts and bhm_a02 remain to triage |
| Fast-warp former deaths, targeted rerun (c2000, c2002, c2004, 2026-12-09) | Fresh story-5150 checkpoints, one hidden muted 800x600 process at a time. rwf_a01 0x1FD rendered its revenge-dialogue scene; alc_z03 0x364 rendered its indoor cutscene; rbl_g01 0x463 reached Subterra and rendered the "Origin in Darkness" title. All three processes stayed alive, with 0 FATAL, Unimplemented, access-violation or exception lines. Screenshots: `lanes/coverage-run/agent-map-repro/rwf.png`, `alc.png`, `rbl2.png`; logs: `c2000/dev-7761.log`, `c2002/dev-7761.log`, `c2004/dev-7761.log`. The original sweep's three death labels do not reproduce on this build; no engine fix is indicated. | clean: scenes reached; field-after-scene not required for this crash check |
| Fast-warp scene timeouts, targeted input (c2006, 2026-12-09) | var_a04 0x33A rendered an NPC dialogue with a Close prompt; dor_z01 0x356 and glf_z01 0x35A rendered their scenes. Frame-counted B input did not produce field control during these bounded checks, so they remain scene timeouts, not completed transitions. All three stayed alive with 0 FATAL, Unimplemented, access-violation or exception lines. ttl_d01 0x47B was not reached: the prior scene was still active and refused the next warp. Shots `lanes/coverage-run/agent-map-repro/scene-33A.png`, `scene-356.png`, `scene-35A.png`; log `c2006/dev-7761.log`. | open: scene completion/input; no crash reproduced |
| Bazaar unlock check (c820, 2026-12-09) | Check routine 0x30B270 walks 128 recipe records (header `st2e` at 13B6F4F0, 0x24 stride, records from 13B6F510): result items at +04..+0C, price +10, record flags +14, three (loot id u16, count u8) at +16/+1A/+1E. Flag byte per recipe at 0x21B82D4 + idx (bit0 unlocked, bit1 in stock, bit2 seen); the routine sets 3 when all three sold-loot counters reach their counts. Live: counters poked to Fire Stone 2 / 0x2051 3, one Fire Stone sold at Yugri (0x12A): counter 02 -> 03, recipe 2 byte 00 -> 03, 07 after the menu opened, Bazaar listed Gilt Shield 250 gil (coverage-run/agent-bazaar/b5.png). The earlier c121 row's recipe index was off by one (2069+2020 is recipe 1). | clean (purchase not tested) |
| Quickening chain in battle (c850, 2026-12-09) | Ozmone Plain 0x213, foes pinned at 30000, Basch (Quickenings 0xD0-0xE1 from the c20 free learn) used Battle > Mist > Quickening: Mist bars 3/3 -> 0/3, flags 41 -> 100203 (target) -> 139BFF (chain screen) -> back to 0/41 and the fight resumed; chain ran D9 Fulminating Darkness x2, DB Flame Purge, D7 Tides of Fate. Full-screen sequence rendered (coverage-run/agent-mist/q3-8.png, Tides of Fate banner). FATAL 0. Foe HP drop not isolated because pinned foes reset to 30000. | clean |
| License board purchase and refusal via menu (c870, 2026-12-09) | Vaan, Y > Licenses > board: Light Armor 7 (id 0x8F, 50 LP from the board's cost popup) bought, LP 60 -> 10, license byte 0x21B2AA8+17 0x7E -> 0xFE, licenses 74 -> 75; a hook on 0x323910 logged one call `id=0x8F a3=1 fl=0`. At 10 LP, Daggers 4 (45 LP) showed "Insufficient license points.", LP and all 46 license bytes unchanged, no learn call. The board reads LP when the main menu opens, so pokes need a menu reopen. Shots coverage-run/agent-license2/b1, b2, c2. FATAL not checked (run folder removed by stop). | clean |
| Treasure pickup (c900, 2026-12-09) | Giza Plains 0x0FD, pickup 100012 at (122.4, 52.5) via `tp` + `talk 100012 open`: "You obtain an X-Potion!" (coverage-run/agent-chest/chest1.view.png), X-Potion 0 -> 1, pickup flags 00032104 -> 00032100; after re-entry all four pickups were re-armed (random-spawn kind). A Fire Stone (0x2023) also appeared in the same inventory diff, as in c200. c940 hooked the add-item dispatcher 0x3008A0: each pickup makes exactly one add (stack 300B97, 2FB0C8, 1CCFAC8); the Fire Stone and an unrelated E032 arrive 5-20 s later, also with no chest opened, from the battle action executor (307AC2 -> 30AB90 -> 3112F0, the path the guest used to cure Poison), most likely a party or guest action such as Steal. FATAL 0. Fixed and gil chests not tested. | clean (extra item is not from the chest; its action not named) |
| Trial Mode stages 1-5 (c920, 2026-12-09) | From the title (flags 339F43), Trial Mode with save data-c22 (level-99 party on gambits): map 0x483 loaded (139B43 -> 139203 -> field 0) in about 15 s, then stages cleared on their own through 0x484, 0x485, 0x486, 0x487 (clear flags 1019F9 / 139BFB) in about 115 s; HUD shows "Stage 5" in coverage-run/agent-trial/t5.png. FATAL 0. Stage-clear text and the Trial save prompt not captured. | clean |
| Poison duration vs original (c800, c890-c999, 2026-12-09) | Poison timer u32 at party record +0xDC starts at 25200 / 25800 / 24000 for Vaan / Basch / Balthier = 300 units/s x (100 - 0.5 VIT) s, the original game's formula (Maltzsan FAQ 3b); it falls about 300 units/s and, with the guest KO'd, Balthier's Poison ran 8450 -> 0 in 29 s and cleared. The ~4 s clears seen in c370/c800 were the guest (0x21B403C) curing the ally: action 3 via 0x307300 -> 0x385F60 -> 0x3112F0 with mask 0x100. The u16 at +0x14C (3600, wraps every 12 s) is the poison damage phase. Items-menu Antidote in battle not reached; `act 5B` clears the bit without using an Antidote. Battle menu (cc1000, guest KO'd, gambits cleared): Items > Antidote (entry 6) > Ashe: status 00000100 -> 00000000 about 3 s after confirm with 45 s of Poison left, Antidote 90 -> 89, flags 41 -> 0 (coverage-run/agent-antidote/m1, m3). FATAL 0. | clean |
| Steal technick from menu (c1080, 2026-12-09) | Ozmone Plain 0x213, Black Chocobo B pinned, gambits cleared, guest KO'd; Basch: Battle > Magicks & Technicks > Technicks > Steal > foe. Two fails ("couldn't steal", no inventory change), then "Basch stole a piece of Dark Magicite": add-item 0x3008A0 id 202F n 1, loot 202F 0 -> 1, stack 31145C (in 0x3112F0) <- 30AB90 <- 307AC2, the same path as the item that appeared during the treasure test. Repeat: "Black Chocobo B has nothing to steal.", no add (coverage-run/agent-steal/n5.png, q3.png). FATAL 0. Item not checked against the steal table. | clean |
| Bestiary kill counter (c1060, 2026-12-09) | Giza Plains 0x0FD, data-c22 on gambits: hyena kills moved a u16 pair at 0x2162780 (0x40 into a table at 0x2162740) 1,1 -> 3,3 -> 4,4, and a second pair at 0x21620C0 1,1 -> 2,2; species mapping not proven. Y > Clan Primer > Bestiary opens the Hyena 008 page (Observations 1/2, Sage Knowledge 2/2, 40 of 78) with no defeated count on the page (coverage-run/agent-bestiary/m12.png). FATAL 0. | open: counter-to-species mapping and an Observations unlock tied to a kill count |
| Treasure gil and Diamond Armlet tables (c1040-c1041, 2026-12-09) | Giza Plains records in sav_d01.ebp +0x280 (4 x 0x18 bytes: gil chance +0x0B = 30%, normal items +0x0C/+0x0E split at 50, armlet items +0x10/+0x12 split at 95, gil +0x14/+0x16 = 260 each, flag 0x40 = random 1-260); roller 0x2FAFD0 hooked (coverage-run/agent-chest2/h.luau). No armlet: 21 openings = 10 gil (all 1-260; 95, 208, 113, 88 matched the gil counter) + 11 items, each one of its record's two normal items. Diamond Armlet 0x115E on leader Vaan: 10 openings = 8 items all from the armlet table (0x3F / 0x19) + 2 gil rolls (145 matched); gil still drops because these records' armlet gil equals the normal gil. Dev logs removed by stop, FATAL not grepped. | clean |
| Loot chain counter (c1100-c1101, 2026-12-09) | Ozmone Plain 0x213, data-c22, Black Chocobo kills: HUD shows "3-Chain" above the party list (coverage-run/agent-chain/a0.png, k1.png), fades after a few seconds, not shown at chain 1. Counter candidates u8 0x208D3D4 (1, 2, 3, 4) and u8 0x209A030 (0, 2, 3). FATAL 0. | open: reset on a different species and the counter address being checked |
| Balfonheim flight and Archades counter ids (c108-c109, 2026-12-08) | Story-5150 save at 0x31A. 100026 is the Flights to Rabanastre counter (c108/t26.png), so all four Archades counters are now named. c109 ran `cheat/flight.sh 100027` end to end: leisure fare, gil 76845 -> 76645, Skyferry 0x7C, Sky Saloon 0x7D, landing at Balfonheim Port Aerodrome 0x31D (c109/fl-land.png). 0 FATAL. The counters spawn a few seconds after the map loads, so `talk` now waits up to 10 s for an unplaced target. | clean |

### Crystal save confirmation through the dev port (2026-12-07)

Current native build with dev patch 0048, save 009 copied as FFXII_000, 800x600,
low/disabled effects, dummy audio and hidden desktop. The first dev-port run reached
the crystal warning but hit its 300 s watchdog. The second completed the flow:
load, battle-menu close, walk to the crystal, Yes, warning, spare slot 001, explicit
Yes confirmation. `kimi-crystal2-complete2.png` shows "Save complete" and the list
reads back the Dreadnought Leviathan entry. FFXII_001 exists and differs from the
seed; FFXII_000 remains byte-identical to save 009. No FATAL, Unimplemented or
import-audit line appeared. The game was stopped by its recorded PID.

This closes the crystal-save script gap. Shop buy/sell and dev-port battle commands
remain open.

### Rejected battle-command attempt (2026-12-07)

A dev-port run on save 029 opened Attack and showed "No Available Target". A blue
background shape was mistakenly identified as an enemy during the live session; it
was not combat evidence. The run was stopped by its recorded PID and does not close
battle-command coverage. Do not count command screens without a live target or an
observed command effect.

### Real Attack effect through the current dev build (2026-12-07)

The Inner Ward autosave and `fight2.txt` reached the soldier tutorial in a hidden,
muted 800x600 low-effects run. Vaan's current HP fell from 103 to 83.
`kimi-inner-fight2.png` contains the soldier and Basch's explicit confirmation that
Attack was selected and a foe targeted. `kimi-inner-fight3.png` shows the resulting
hit and then "No Available Targets" after the enemy fell. No FATAL, Unimplemented
or import-audit line appeared; the game was stopped by its recorded PID.

This is valid Attack effect evidence. The other battle commands were not exercised
before the encounter ended and remain open. The rejected save-029 attempt above is
not superseded or counted as combat.

### Shop route still open (2026-12-07)

A low-settings dev-port run of save 004 plus `cov-shop1.txt` reached Rabanastre
Eastgate after manual load-list keys. The scripted movement then visited street and
door NPCs but produced no merchant, Buy/Sell screen, Gil change or inventory change
before the 480 s watchdog. There was no FATAL, Unimplemented or import-audit line.
This does not close shop coverage. A known merchant target and verified position are
needed instead of another exploratory walk.
