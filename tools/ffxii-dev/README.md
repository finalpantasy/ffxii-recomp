# ffxii-dev

Drive a running FFXII recomp from the command line or an MCP client: read and
write guest memory, run Luau on the game thread, press pad buttons and keys,
pause or step frames, and grab screenshots. Use it to set up a test scenario
(a wipe, a low-HP fight, a menu state) in seconds instead of replaying a long
input script.

## How it works

`ffxii_recomp` opens a TCP dev port on 127.0.0.1 when `FFXII_DEVPORT` is set
(`src/dev_server.cpp`). Requests that touch game state run on the game thread
from the frame limiter (`f_006234A0`), so they never race the game. Without
`FFXII_DEVPORT` the port is not opened and nothing changes.

Wire protocol, one client at a time: a request is one line (`lua <n>` is
followed by n bytes of source); the reply is `ok <n>\n` or `err <n>\n` and an
n-byte body.

| request | does |
|---|---|
| `ping` | frame count, paused or not |
| `lua <n>` | run Luau on the game thread with the mod API; globals persist |
| `read <va> <len>` / `write <va> <hex>` | guest memory (range-checked) |
| `pad <bits> lx ly rx ry lt rt` | hold the virtual pad state |
| `press <bits> <secs>` | press and release pad buttons |
| `tap <bits> [hold] [gap]` | press for `hold` game frames (3), release, wait `gap` frames (4); blocks until done |
| `npcs` | actors the talk search compared with the player in the last 2 s, nearest first (address of x y z, position, distance), plus the current talk target |
| `find <lo> <hi> <hex> [align]` | guest addresses in [lo, hi) holding the bytes, committed pages only, 64 hits max |
| `key <name> <secs>` | SDL key down/up on the game window |
| `shot <path>` | write the next presented frame as PPM |
| `pause` / `resume` / `step <n>` | hold the game thread at the frame limiter; a pause with no request for 60 s resumes on its own, so a killed `tp`/`talk` cannot leave the game frozen (c7700) |
| `quit` | close the connection |

## Build

```
cargo build --release
```

The recomp side builds with the normal CMake build (`src/dev_server.cpp`).
The `key` and `shot` requests need the SwARc patch
`patches/swarc/0048-Win32-dev-keys-and-on-demand-frame-dumps.patch`.

## Replay regression check

Record once (`ffxii_recomp --quick --record session.rec --record-ticks 7200`),
then `ffxii-dev replay-check --replay session.rec --exe-a <old> --exe-b <new>
--data <save folder> --game <game dir> --out <dir>` replays it on both builds
(one exe twice without `--exe-b`) and prints the first differing tick and
fields. Details: `analysis/determinism.md`.

## Commands

```
ffxii-dev launch --data <saves dir copy> --run-dir <dir> --secs 600
ffxii-dev key Return            # open the title menu
ffxii-dev party                 # HP and status of slots 0-5 and the guest
ffxii-dev hp all 1              # every member to 1 HP
ffxii-dev ko 2                  # KO Fran
ffxii-dev lua "return dev.flags()"
ffxii-dev tap dpdown        # one menu step, counted in game frames
ffxii-dev stick 0 1 6           # walk north for 6 s
ffxii-dev shot out.png
ffxii-dev stop
```

`ffxii-dev` with no arguments prints the full list. Port: `--port`,
`FFXII_DEVPORT`, or 7750.

`launch` reads its defaults from the environment:

| variable | meaning |
|---|---|
| `FFXII_DEV_EXE` | recomp exe built with the dev server |
| `FFXII_GAME_DIR` | game install folder |
| `FFXII_DEV_GHOST` | path to `ghost_launch.py` (default `~/.claude/skills/ghost-godot/ghost_launch.py`) |
| `FFXII_DEV_PATH` | folder prepended to PATH for the exe's DLLs |
| `FFXII_INPUT_DIR` | where `--input` script names resolve |

Safety rules `launch` enforces:

- The game always starts on the hidden desktop through ghost_launch. If
  ghost_launch is missing, `launch` refuses instead of opening a visible
  window. `FFXII_BACKGROUND=1` is always set, so the mouse is never captured.
- Every launch rewrites the data folder's GameSetting.ini to low settings
  (800x600 window, low quality and shadows, MSAA 2x, depth of field, glare,
  soft particles and self shadows off, VSync off) and runs muted
  (`SDL_AUDIO_DRIVER=dummy`). `--settings keep` (MCP `keep_settings`) skips
  the rewrite. 800x600 is the smallest size the runs have verified.
- The process runs at BelowNormal priority. A detached watchdog kills it after
  `--secs`, capped at 600 in MCP mode.
- `opt [Key value]` (alias `fx`) switches an option live by its ini key: render effects (AmbientOcclusion 0-2, VolumetricFog, LightShafts, Reflections, Sky 0/1), DrawDistance 1-4, the Config rows (FpsOverlay, DepthOfField, Sharpen, FieldOfView, ShadowSharpness, CinemaBars, CharacterPBR, RetailFixes, ButtonIcons, Subtitle*), and any game setting (Shadow, MSAA, PostAA, Quality, ... through `ffxii.settings.set`). No args lists them. With `pause`, two `shot`s around it give a same-frame before/after.
- `stop` and the watchdog kill only the recorded PID, never by image name.
- `launch` refuses when something already answers on the port.

## MCP server

`ffxii-dev mcp` serves MCP over stdio. Tools: `game_launch`, `game_stop`,
`game_ping`, `game_lua`, `game_memory`, `game_party`, `game_input`,
`game_shot` (returns the PNG as image content), `game_time`.

Register it with Claude Code (local scope, run from the repo):

```
claude mcp add ffxii-dev --scope local \
  -e FFXII_DEV_EXE=<path to ffxii_recomp.exe> \
  -e FFXII_GAME_DIR=<game install folder> \
  -- <path to ffxii-dev.exe> mcp
```

## Dev powers

Set a run up for a scenario instead of grinding to it. CLI commands below; the
same ops are the MCP tool `game_cheat` (`op`, `args`).

```
ffxii-dev chars                  # level, EXP, LP, licenses, HP, MP, Mist charge of slots 0-5
ffxii-dev heal                   # HP and MP to max (KO stays: use revive)
ffxii-dev gil 9999999            # or +5000 / -100
ffxii-dev lp all 9999            # or lp 0 +500
ffxii-dev level all 50           # the game's own level-up: stats grow as in play
ffxii-dev exp 1 500000           # EXP, then up to the level it reaches (39)
ffxii-dev licenses all all       # learn every square the game allows: 3 Quickenings each, owned Espers (none, or 92 hex = raw bits)
ffxii-dev maxout 5               # Penelo to level 99 with every license (Quickenings: save at a crystal and reload first; battle reads them at area load)
ffxii-dev items pelt             # givable ids: 2069 loot Wolf Pelt, ...
ffxii-dev inventory potion        # owned counts: 0000 item  12 Potion, ...
ffxii-dev give Wolf Pelt 5       # by name, through the game's give handler
ffxii-dev give 3000-3051          # every magick (Flare is 3021)
ffxii-dev gambit 4                # Basch's active gambit set by name
ffxii-dev gambit list visible     # gambit conditions: 01 Foe: nearest visible, ...
ffxii-dev gambit 4 0 foe: nearest visible then flare   # slot 0 on; battle AI casts it
ffxii-dev gambit 4 0 off          # or on; gambit 4 clear empties the set
ffxii-dev gambit 4 1 ally: any then steal   # refused: the game's own check (0x327A10) says Steal
                                  # cannot target an ally; such pairs crash retail too. "force" skips it
ffxii-dev lua "return dev.actwatch()"   # count battle actions by id (hook on 0x385F60);
ffxii-dev lua "return dev.actcounts()"  # then list them
ffxii-dev lua "return dev.pinfoes(50000)"  # foes the executor sees stay at 50,000 HP
ffxii-dev give 4000-4017 1       # all technicks (unowned ones are dropped from battle)
ffxii-dev status 4 disease         # inflict Disease on Basch through the game (0x30E360, default timer)
ffxii-dev status 4 4               # by bit: 4 is what Prince's Kiss cures, 5 what Nu Khai Sand cures
ffxii-dev status 4 slow off        # cure it; "status" alone lists now/perm/immune masks; raw = plain write
ffxii-dev lead 3                   # Balthier leads (his Mist menu summons Belias)
ffxii-dev lineup 0,2,5              # Vaan, Fran, Penelo active (Vaan leads); the rest to reserve
ffxii-dev act e3 0 foe                # Cataclysm (Concurrence) from Vaan on a live foe, no menus
ffxii-dev give 1000-11A3 1       # a hex range: one of every weapon and armor
ffxii-dev give 0002 99 set       # set the count instead of adding
ffxii-dev names find Libra       # any word-table entry: sub/index name
```

Slots are 0-5 Vaan, Ashe, Fran, Balthier, Basch, Penelo, a list such as
`0,3`, or `all` (members who have joined). Levels only go up, and the Status
screen shows changes the next time it opens. Ids are hex: 00xx items, 10xx-11xx
weapons, armor, accessories and ammo, 20xx loot, 30xx magicks, 40xx technicks,
60xx gambits, 80xx key items. `give` goes through the game's own handler for the
id's category, so the menus list what it adds; a raw count write would not.
Some ids in a range are unused placeholders that show up as "Reserve".

Calls into game code (level, EXP, licenses, give) run as jobs on the game
thread from a hook on the per-frame task walker 0x248030, so they need the game
running frames; a paused game is stepped two frames. The layout behind all of
this is in `analysis/formats/save.md` ("Live layout").

## Luau helpers

Helper commands and `game_lua` load `src/prelude.luau` first, which defines a
`dev` table:

- `dev.party()`, `dev.flags()`, `dev.ticks()`, `dev.addr(slot)`
- `dev.hp(sel, v)`, `dev.ko(sel)`, `dev.revive(sel, v)`; `sel` is a slot
  number or `"all"`
- `dev.watch(va)` and `dev.counts()` count calls of a lifted function

`ffxii.hook` works from `lua` too, so a hook can hold state across frames (for
example, keep every member at 1 HP so the next real hit ends the fight).

## Game facts the helpers rely on

- Party structs start at 0x21B2938, stride 0x1C8. Slots 0-5 are Vaan, Ashe,
  Fran, Balthier, Basch and Penelo (the game's order); slot 13 is the guest.
- +0x00 max HP, +0x24 current HP, +0x40 status (1 = KO).
- 0 HP alone does not KO; the member stays up at 0 HP.
- Writing KO straight onto active members updates the HUD but not the battle
  actors, and the game stalls. `dev.revive` recovers it. To get a real wipe,
  KO the reserves directly, hold the active members at 1 HP with a hook, and
  let an enemy land the hits.
- If any reserve is alive when the active party falls, the game opens
  "Assign members to the party" instead of GAME OVER.
- `dev.flags()` is 0x339F43 at the title menu, 0x139203 while loading and
  0x41 in the field.

## Input under load

When the PC is busy the game can drop to about 11 fps. Wall-time presses
(`press`, `key`) then either fall between the game's input polls or, if held
long, auto-repeat in lists. Use `tap` for menus: it counts game frames, so it
behaves the same at any frame rate, and it works while paused. MCP
`game_input` `press` uses `tap`. Keys still work for the title and load
screens; give them 0.5 s or more under load.

## Getting around

- `ffxii-dev warp 122 [ent]` loads a map by id (`lanes/coverage-run/maps.tsv`; 122 is Rabanastre / Muthru Bazaar, 314 the Rabanastre Aerodrome). With the player placed (field or field battle) it calls the game's own map-change request 0x314440(map, ent, 10, 1) from the field tick 0x248030, 3.6-5.1 s per map (c489: 0x122, 0xD1, 0x31D, 0xEC, 0xB8), keeping the live party, items and story; a refused request (a load still running) is retried for 40 s. `warp 122 0 slow`, or a warp from the title or a menu, goes (pad Start, X, Yes) and the newest save, about 25 s; it needs the field (the pause menu must open). `warp 122 0 armed` only arms it, so the next map load (for example the first load from the title screen) lands there. The hook rewrites the save block's map id (+0x1244) and entrance (+0x1240) as 0x233C10 runs, once.
- `ffxii-dev walkto <x> <z>` and `walk <dx> <dz>` walk with `pos` feedback. The stick is camera-relative, so the tool measures the stick-to-ground map with two short pushes and corrects it every step; when blocked it sidesteps.
- `ffxii-dev npcs` lists who is near; the talk target is non-zero when B would talk to someone.
- The position `pos` reports is a per-frame copy (a second copy sits at +0x10): writing it does not move the player. `pos` follows the object the player controls (`[0x2099D78] + 0xB8`), so it keeps updating on a rented chocobo, where the talk search is off.
- Luau `ffxii.read_*`/`write_*` raise an error on unmapped guest addresses instead of crashing the game.
- `ffxii-dev tp <x> <z> [y]` moves the player in hops of 1.5 units, each rewriting every copy of the player's x y z (found by value in 0x2000000..0x3000000) while paused, then running 2 frames (`FFXII_TP_FRAMES`). The game tracks the player's navigation cell and only follows a position change between neighbouring cells, so one long write leaves the stick dead; the hops avoid that. The destination must be walkable: one inside a rock, stall or NPC leaves the player stuck until a `tp` back. The game sets y from the ground after a valid hop. Example: Ozmone Plain (421.7, 154.4) -> (438.8, 154.4) in 13 hops, then walks normally.
- Talk targets show up in the game log as `[probe] talk target 0x0 -> 0x500016 at player 33.07 100.72`. Walking a sweep and reading these lines finds the shopkeepers; `npcs` shows the current target. Example: the Muthru Bazaar Clan Provisioner answers at (33.7, 101.8) on map 122.
- `ffxii-dev talkables [maxdist]` replaces the sweep: it lists every object the talk search (0x25BAD0) walks, crystals, counters and clerks included, with the talk id `npcs` prints. Counters carry a talk offset (+0x40/+0x48 of the transform when its byte +0x107 bit 0 is set) toward the customer side, and the row prints that talk point; `unplaced` marks objects at 0,0,0 that the map has not placed (story-locked). Example, Rabanastre Aerodrome (314): `100010` Flights to Bhujerba, `100011` Flights to Nalbina, `100013` Docent.
- Menus: pad Y opens the main menu only in the free field (flags 0); after a load or warp the battle menu is often open (flags 41) and Y does nothing until A closes it. Clan Primer is 7 D-pad downs from Party (`tap dpdown`), Bestiary one more; its Need column counts the kills left per species (c8210).
- `ffxii-dev touches [all]` lists walk-in (touch) regions of the live map, armed and placed ones nearest first (script groups 0x2098E10, region range [G+0x1DA, +G+0x1D2), shape [obj+0xB8]); `tptouch [k]` teleports onto one. A teleport does not always fire it (c8302); walk the last step in.
- `ffxii-dev foes [all]` lists field foes nearest first from the actor table (0x236820: base [0x208E688], 0xF50 bytes each, count 0x208E6A0; foe = byte +5 is 1 and word +0 has bit 0x04000000; x y z at +0xF0). `ffxii-dev tpfoe [k] [gap]` teleports to 3 units (or gap) short of the k-th nearest foe, so the party engages at once; `tpfoe slot <s>` picks an actor slot from `foes all`. Checked in Golmore 0x1BF (c8100): tpfoe from 28 units away, and the gambits killed the foe within seconds. Also MCP `game_cheat` ops `foes` and `tpfoe`.
- `ffxii-dev talk <id> [open [shot.png]]` stands at that talk point and turns until `id` is the talk target. `open` presses B, saves the shot, then closes the dialog: A first (it cancels a menu or choice), B only when A changed nothing (plain text). A blind B after a talk accepts the default, which buys a fare or a shop quantity.
- `state` ends with `map X entrance N` from the save block, which the game keeps current on every map change. The flag word (fourth field) in the field differs by map: 0 on Ozmone Plain, 400 in aerodromes and on the Skyferry; dialogs show 12DF...., shops and fades 139603.

## Frame capture (offline)

Run the game with `FFXII_DUMP_TARGETS=<secs>` and/or `FFXII_D3D_PASSLOG=<secs>`, then:

```
ffxii-dev sheet <run dir> --log <game.log> [--only 0,3-9] [--cols 4] [--cell 480] [--out sheet.png]
ffxii-dev passes <game.log> [--frame N] [--detail] [--ps HASH]
```

`sheet` turns every `rt-*.ppm` in the folder into one PNG contact sheet, each cell labeled with its
index, size, DXGI format, percent not black and max value (read from the log's `rt N:` lines).
`passes` prints the `[passlog]` pass table; `--detail` adds the per-draw viewport lines and `--ps`
keeps only passes using that pixel-shader hash. Both need no running game.

## Shot analysis (offline, PNG or PPM)

```
ffxii-dev bars <img...> [--thresh 12]     # black rows/columns at each edge, content rectangle and aspect
ffxii-dev diff <a> <b> [--out d.png] [--amp 8] [--thresh 8]   # mean error, PSNR, % changed, changed box, amplified diff
ffxii-dev strip <dir|img...> [--match s] [--cols 4] [--cell 480] [--out f.png]   # labeled contact sheet of a shot series
```

`bars` ignores a 0.5% stray-pixel allowance per row or column, so HUD marks do not hide a bar.
`diff` needs equal sizes. `strip` skips its own `strip.png` and `sheet.png`.

## Model viewer

`view open --data DIR` starts the game in Dalmasca Westersand by day (map 0EC) at 2560x1440 with an orbit camera and the HUD hidden. `view set yaw=180 pitch=8 dist=3 height=1` moves the camera around the target (`view target player|<actor hex>|x,y,z`), `view shot out.png` grabs one clean frame and `view turntable --n 8 --out sheet.png` a labeled ring of views. `view solo NAME` leaves one party member (`view party` restores) and `view reload` warps back into the map so edited files load again (`--mods DIR` with mods watch; texture edits show live without it). MCP `game_view` returns shot and turntable images. Details: `analysis/model-viewer.md`.

## Scenario launcher

```
ffxii-dev --port 7790 scenario <name> --base <data dir> [--map HEX[:ENT]] [--story N] [--shots 12] [--gap 3] [--lua CODE] [--env K=V] [--wait TEXT]
```

Replaces `lanes/coverage-run/lbx.sh`: copies the base data folder to `<root>/data-<name>`, patches
`FrameLimit`/`Language`, starts the hidden muted game with `FFXII_QUICK=1`, waits for the ready line,
writes the story value (u16 at 0x2164480, `--story-addr` to change), runs any `--lua`, warps in a
background thread while the shot timer runs, stops the game (by recorded PID) and writes
`s1.png..` plus `strip.png` into `<root>/<name>/`. Needs `FFXII_DEV_EXE`, `FFXII_GAME_DIR` (and
`FFXII_DEV_PATH`) as `launch` does. Root defaults to `A:/AI/ffxii-win/lanes/scenarios`
(`FFXII_SCEN_ROOT`). `scenario --help` lists all options.

## Session recap

```
ffxii-dev recap <transcript.jsonl> [--max 12]
```

Reads a Claude Code transcript (`~/.claude/projects/<project>/<session>.jsonl`) and prints: the task
(first user message), files edited (by edit count), commit messages, build/test commands with
ok/FAIL (a heuristic: error text in the output), other tool errors, and the last assistant message
with its "open"-looking lines. It is plain text extraction, no model, so read FAIL lines as hints.

## DXBC disassembly

```
ffxii-dev dxbc <file|dir> [--out DIR] [--grep TEXT]
```

Disassembles `sh-<stage>-<hash>.dxbc` blobs (`FFXII_D3D_DUMP_SHADERS=1` writes them; the hash matches
the pass log's `vs`/`ps` columns) with the system `d3dcompiler_47.dll`, fxc style with instruction
numbers. A directory prints line counts, or writes `<name>.dxbc.txt` files with `--out`; `--grep`
keeps only shaders whose listing contains the text (e.g. a constant buffer or `discard`).

The dev port serves one connection at a time, so never hold a `Client` open while another
connection needs the game (`scenario` connects per shot). MCP tools added: `shot_tools` (bars, diff,
strip, sheet, passes, dxbc, recap with a CLI-style `args` list) and `game_scenario`. Copy the game exe to
`A:/AI/ffxii-win/tooling-bin/` and point `FFXII_DEV_EXE` there; do not run lane exes.

## Live capture, regression check, shader table

```
ffxii-dev scenario <name> --base <data> --map HEX --story N --capture-at S [--shaders]
ffxii-dev regress <baseline dir> <new dir> [--match s] [--max-changed 1.0] [--min-psnr 35] [--thresh 8] [--out r.png] [--bless]
ffxii-dev shaders <dir> [--log game.log] [--hash H] [--sort size|draws]
```

- `--capture-at S` sets `FFXII_D3D_PASSLOG` and `FFXII_DUMP_TARGETS` (and `FFXII_D3D_DUMP_SHADERS=1` with
  `--shaders`) at launch and, after the run, writes `sheet.png` (render-target contact sheet), `passes.txt` and
  `shaders/*.txt` into the run folder. S counts seconds from the game's first Present, so the env
  cannot be aimed at a moment it has not reached yet: look at `ready after N s` from a plain scenario
  first (it varied from 18 s to 114 s with machine load and dumps) and choose S a little later. The game
  stays up until S+20 s.
- `regress` pairs shots by file name. PASS/FAIL line first; a shot fails above `--max-changed` percent of pixels
  differing by more than `--thresh`, below `--min-psnr`, with a size change or when missing. `--out` writes
  baseline | new | diff x8 for the failing pairs; `--bless` copies the new shots over the baseline.
- `shaders` lists dumped `sh-*.dxbc` files with stage, size, instruction lines, cbuffers, textures, sample and
  discard counts and, with `--log`, the passes (and draw counts) of the logged frame that use each hash;
  `--hash` prints one disassembly.
All three are also in the MCP server (`regress` and `shaders` under `shot_tools`; capture options through `game_scenario`).

## Bar scan and log timeline

```
ffxii-dev barscan <dir|img...> [--thresh 12] [--min-bar 4] [--match s]
ffxii-dev timeline <game.log> [--all]
```

`barscan` runs `bars` over a series in natural file order (s2 before s10), marks every change with `*` and
names the first shot with bars of `--min-bar`+ rows at top and bottom and the first one clear again. A 4:3
window around a 16:9 picture counts as bars, so judge against the window shape.
`timeline` turns a run log into events (with the last known second from `[quick] ... at X s` and shot lines),
the frame rate between shots, fatal/unimplemented lines and the top warnings.

## Phyre textures

```
ffxii-dev phyre info <file|dir>...
ffxii-dev phyre png <file|dir> <out file|dir>
ffxii-dev phyre pack <png> <template.dds.phyre> <out.dds.phyre>
ffxii-dev phyre verify <file|dir>...
```

`.dds.phyre` = PhyreEngine cluster header + raw mip chain. PTexture2D fields sit before the class-name
string (mip count - 1 at -20, width/height at -8/-4); the pixels start 37 bytes after the format string.
Formats seen: ARGB8 (B G R A bytes) and BC5 (two BC4 halves, X then Y). `png` writes mip 0 (ARGB8 with
alpha; BC5 as X, Y and a reconstructed Z in blue). `pack` uses the original file as template: an unchanged
PNG gives the template back byte for byte (this includes BC5, whose encoder is lossy); an edited PNG
rebuilds every mip with a 2x2 box filter (ARGB8 exact, BC5 re-encoded from X and Y). `verify` over
`A:/AI/ffxii-win/retex/original`: 464 of 464 round trips byte-identical, all lengths match their header.
Only 180 of 310 ARGB8 files have an original mip chain equal to a box-filter regeneration of mip 0, so a
regenerated chain differs slightly from the game's own tool for the rest.

## texmap and texpack (character retexture pipeline)

- `ffxii-dev texmap <phyre root> [--dump DIR] [--out texmap.tsv]` computes the engine's texture-override hash (XXH64 of the mip-0 rows, DXGI format, size) for every `.dds.phyre` and, with a `FFXII_TEX_DUMP` folder, marks which were seen in game. `texmap hash <file>` hashes one file.
- `ffxii-dev texpack <png> <orig.dds.phyre> --mod DIR [--kind color|normal|spec] [--srgb] [--bc7-normal] [--init-mod ID]` writes `<mod>/textures/<HASH>_<base>.dds` through texconv (BC7 color, BC5 normal, full mip chain). `texpack --masters DIR --orig ROOT --mod DIR` packs a whole `cNNNN/<base>/legacy_color.png|normal.png|spec.png` tree and skips up-to-date outputs.
- texconv (DirectXTex, MIT) lives in `A:/AI/ffxii-win/deps/texconv/` (override with `FFXII_TEXCONV`).
- Check in game: run a scenario with `--env FFXII_TEX_LOG=1 --env FFXII_MODS_DIR=<mods root>` and look for `[tex] <hash> WxH -> <file>` in the log.
- `ffxii-dev phyre masters <original root> <masters dir> [--all]` fills in missing `<masters>/cNNNN/<base>/legacy_color.png` (with `--all` also `legacy_normal.png` and `legacy_spec.png`) from the originals and never overwrites a file. `texpack --masters` skips color masters that are identical to the original, so only edited ones are packed. Packing runs texconv on the CPU (`-nogpu`), so large masters take about 40 s each.
- `ffxii-dev texmap coverage <original root> --base <data dir> --dump <dir> [--runs MAP[:ENT]@STORY,...]` runs one hidden scenario per map and story with `FFXII_TEX_DUMP` set, then scores `texmap.tsv` and prints matched/total per character id. `texmap` takes `--dump` several times to merge dumps (the per-run `texdump` folders under each scenario folder also work).
- `ffxii-dev texcheck <mod dir> --map texmap.tsv [--log game.log]` validates each `textures/*.dds`: known hash and the original it replaces, accepted format, full mip chain, aspect ratio, normals as BC5/BC7, duplicate hashes; with a `FFXII_TEX_LOG=1` log it lists replacements the game applied.
- `scenario --preset party|field|late|zoom|face` fills in map, story, FOV and camera turn (your other flags override; `--base` defaults to `FFXII_SCEN_BASE` or the coverage-run save 029 copy). `--orbit S` holds the right stick S seconds after the warp. `--orbit-deg D` turns the camera D degrees in a closed loop on the camera yaw (world matrix at 0x20975A0), after a 9 s settle because the camera ignores the stick right after a warp; `face` uses 180 for a front view of the party.
- `ffxii-dev texdiff <name> --mods <mods root> --preset party --shots 4 --gap 5` runs the scenario twice (empty mods folder, then yours with `FFXII_TEX_LOG=1`) and writes amplified per-shot diffs to `<root>/<name>-diff/`. The first shots after a warp show a fade and glow, so use a gap of 5 s or more.
- texpack now uses texconv's DirectCompute path (`--cpu` forces the CPU encoder) and runs `--jobs N` (3) texconv processes at once. On a 2048x4096 master the CPU encoder took 110 s and the GPU 1.7 s, both about 52.9 dB PSNR against the source; 20 masters pack in 9 s.

## datadiff: whole-file data mods to patch lines

`ffxii-dev datadiff <original> <modded> [-o patch.txt] [--verify]` diffs one text/record file (EBP2 script,
st2e table, word table, pack such as `battle_pack.bin`) and writes the recomp's patch format: changed strings
as `key = text`, changed record fields as `p 13 r 1 0x1A u8 = 5` (u8/u16/u32 guessed from aligned changes),
and `remove p 13 r 556` for records dropped from the end of a table.

`ffxii-dev datadiff --dir <original root | .vbf> <mod root> -o OUT [--verify]` walks a mod's tree (the part
after `ff12data/` is the archive path), reads each original straight from `FFXII_TZA.vbf` (default: the Steam
install; `--vbf` overrides), understands External File Loader section files (`X.dir/section_NNN.bin`, nested
`section_061.bin.dir/section_MMM.bin`, EBP2 sections numbered by header slot 0x10+4k) and writes
`OUT/patch/<archive path>.txt` plus `OUT/datadiff-report.txt` (one line per input: status, patch lines, path).
Files that hold no text or records (images, script code, `.ard` sections) are listed as copies.
`--verify` reads every patch back, applies it to the original with a Rust port of the recomp's rebuild
(`src/textfmt.rs`) and reports each input as `exact` (same bytes), `padding` (same up to trailing zeros),
`units` (same strings/records, different layout) or `FAIL`. `datadiff --cat <archive path> -o file` extracts a
file from the archive. Output is game-derived: keep it local.

### classic build

`ffxii-dev classic build <Past .zip or folder> <mods dir> [--vbf P] [--force]` builds a `classic` content mod (mod.ini with `profiles = classic`) from the player's own copy of The Insurgent's Past, Classic option: `patch/` lines (text, data fields, `e` code ranges, `e K file` section files, `remove`) and `files/` for the pieces that cannot be patch lines (.ard sections, .tm2, .dat, board_*.bin). The tool is built from the player's own downloads; nothing from the Past or the game is stored in this repository. A folder it did not write is never overwritten without `--force`.

## pbrmaps (character PBR companion maps)

`ffxii-dev pbrmaps <original root> --mod DIR [--masters DIR] [--only cNNNN] [--size N] [--solve N] [--green down|up] [--metal heuristic|none]` writes `<HASH>_orm.dds` (BC7: R AO, G roughness, B metal) and `<HASH>_h.dds` (BC4 height) into `<mod>/textures/` for every character texture set that has a `_n` normal map, keyed by the base color's override hash, plus `pbrmaps.tsv` with each channel's source. Height is the Frankot-Chellappa (Fourier Poisson) integral of the normal map on a mirrored grid (checked against a synthetic bump, correlation above 0.97), with the slow drift removed; AO is a multi-scale cavity term of the height; roughness is `1 - spec.G`; metal is a spec-map heuristic unless a master gives it. Masters (`<masters>/cNNNN/<base>/`): `normal.png`, `spec.png`, `ao.png`, `roughness.png`, `metal.png`, `height.png`, or a full `orm.png`. Naming and slots (t27/t28) are in `analysis/character-pbr-plan.md`. `texcheck` accepts both suffixes (BC7 ORM, BC4 height).

### nexus import

`ffxii-dev nexus import <mod .zip or folder> <mods dir> [--vbf P] [--all] [--force]` turns a downloaded External File Loader style mod into recomp mod folders. `--all` treats each sub-folder as one mod. Game data (any folder holding `ps2data/` or `gamedata/`, including FOMOD `source -> destination` folders such as `lang/packfiles`) goes through `datadiff` (patch lines where possible, `files/` otherwise, `.dir` sections rebuilt); multi-option downloads become one mod per option, all left disabled; a single-option mod is enabled. `mod.ini` gets `kind` guessed from the contents (textures and sounds only: cosmetic; Lua only: qol; else content). LUA Loader scripts (`x64/scripts`) are copied under `legacy-lua/` and never run; the report lists the addresses and `memory.*`/`event.*`/`modmenu.*` calls they use (they patch the retail code, so they need porting to Luau). Loader DLLs, ReShade files and Cheat Engine tables are listed as not importable. Each mod folder gets `nexus-import-report.txt` and `datadiff-report.txt`. Only `.zip` archives are read. Known gaps: sections a mod adds beyond the original container's section count (Esper Summon Cutscenes sections 008/009) and a text section where the original has none (bds_a01) are reported as errors. Longer or shorter EBP2 text sections become `add s <j>` and `remove s <i>` lines; binary pack sections become `e <k> file` section files.

### bench

`ffxii-dev bench <exeA> <exeB> [--preset NAME] [--secs N] [--runs R] [--fps F] [--gpu] [--res WxH] [--render-scale K] [--settle S] [--env K=V] [--ini K=V]` runs the same scenario preset on two builds, alternating A, B, A, B (R each). Each run is a hidden, muted `scenario` that warps to the preset scene, settles (15 s), then polls the dev port's frame counter for N seconds and notes when it changes (about 50 microseconds per poll), so frame times are good to ~0.1 ms. It prints mean fps, 1% low and frame-time p50/p95/p99/max per run and the median per build, and keeps `bench.tsv` in each run folder (`bench stats <bench.tsv>...` re-reads saved samples). `--gpu` is the GPU-bound setting (3840x2160, render scale 2.0 through `FFXII_RENDER_SCALE`; older builds ignore the scale). `scenario` gained `--bench S`, `--bench-settle S`, `--res WxH` and `--ini K=V` (any GameSetting.ini key). Numbers move with other work on the machine: only runs made together compare.

### hookpoints and hooks

`ffxii-dev hookpoints build` writes `analysis/maps/hookpoints.tsv`, the catalog of every hookable point (entries, probes, replace/crt lines, dispatch targets, task handlers, globals, labels found in the notes). `hooks search <text>`, `hooks info <VA>`, `hooks list --kind K` read it; `hooks add <VA> <name> [--why T] [--dry-run] [--relift|--relift-dry]` checks the address is an instruction start inside a lifted function with no probe, appends a `hook` line to `lifter.manifest` and prints the relift command. MCP tool `hook_points` (op search, info, list, add; add needs `confirm`). Details: `analysis/hook-points.md`, "Hook point catalog".
