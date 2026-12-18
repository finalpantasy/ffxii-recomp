# gtx inspector

A live inspector for a running game: one local web page (served on 127.0.0.1 only, one self-contained
HTML file with inline JS, no network) that reads and edits game memory through a backend. The page never
talks to the game; only the server does.

```
gtx inspector --game tools/gtx/games/ffxii-inspector.json --port 7750     # then open http://127.0.0.1:8725/
gtx inspector --game ... --check                                          # parse, connect, print a JSON summary, exit
```

Flags: `--listen N` (page port, default 8725), `--port N` (FFXII dev port, else `FFXII_DEVPORT`, else 7750),
`--backend ffxii-dev|json|mock`, `--addr HOST:PORT` (json backend), `--header FILE` (more C++ headers),
`--root DIR` (repo root for relative adapter paths; found from the working directory otherwise),
`--read-only` (refuse every write), `--check`. Exit 0 ok, 1 `--check` found a problem (definition warning or
failed memory read), 2 bad usage or unreachable backend.

## Panels

| Panel | Source |
|---|---|
| Structs and memory | `headers` of the adapter (here `src/guest_types.h`, `src/guest_globals.h`), parsed by `cparse.rs`: structs with natural alignment, nested structs, arrays, `Global<T> kName{0xVA}` globals. `static_assert(offsetof/sizeof)` pins are checked; a mismatch is a warning (and `--check` exit 1). Pick a struct and address, or a named global; click a value to edit it; raw hex view. |
| Tables | adapter `tables`: an array of structs at a base address or behind a pointer, a row filter (`show_if_all`/`show_if_any`), columns, row names, and a handler column named through the hook catalog. FFXII: **Party** (stride 0x1C8, slots 0-5 and the guest) and **Tasks** (pool pointer 0x208EA58, 0x70 slots of 0x120, in use when flags bit 0x4000 or byte +0xA2). Click a row to open it in the struct viewer. |
| Watches | adapter `watch`: named globals polled live. FFXII: **Camera** (view, camera world and render view matrices, row 3 = translation) and **Frame timing**. |
| Hooks | backend `hooks` joined with `hook_catalog` (`analysis/maps/hookpoints.tsv`): catalog name, owner, via, how, order; flags shared points, uncataloged addresses and XMM-clean functions. |
| Maps | adapter `maps`: the 24-byte id table (0x1EE23A0) read from the running game, with a Warp button (the game's own map-change request through a Luau hook on 0x248030, as `ffxii-dev warp`; the page polls the result). |
| Screen | backend `shot` as BMP. |
| Top bar | frame count, paused flag, Pause, Resume, Step 1, Step 6. |

Panels show only what the backend reports in `caps`.

## Writes

Editing a field opens a confirm showing address, field, old and new value; only then does the server write,
read back and report. Writes need the per-run token embedded in the page, a `Host` of `127.0.0.1:<port>` or
`localhost:<port>` (against DNS rebinding) and a matching `Origin` if the browser sends one. Values are range-
checked for their type (`u8` 256 is refused) and hex bytes must match the field length. `--read-only` turns all
writes off (pause and step stay).

## Backends and the generic protocol

* `ffxii-dev`: the recomp's dev port (`tools/ffxii-dev/README.md`): `read`, `write`, `hooks`, `ping`,
  `pause`/`resume`/`step`, `shot` (PPM converted to BMP), `lua`. The dev port serves one client at a time, so
  close other `ffxii-dev` sessions while the inspector is connected. No dev-port additions were needed.
* `json`: any program that speaks the generic line protocol, one JSON object per line over TCP (this is how
  Spira or GAW plug in; see the doc comment in `src/backend.rs`):

  ```
  {"op":"info"}                         -> {"ok":true,"name":"spira","caps":["memory","hooks","control"]}
  {"op":"read","addr":4096,"len":16}    -> {"ok":true,"hex":"00ff..."}
  {"op":"write","addr":4096,"hex":"00"} -> {"ok":true}
  {"op":"hooks"}  -> {"ok":true,"hooks":[{"va":..,"owner":"..","via":"..","how":"..","order":0}]}
  {"op":"ping"}   -> {"ok":true,"frames":1234,"paused":false}
  {"op":"pause"|"resume"} / {"op":"step","n":1}
  ```
  Only `memory` is required. Addresses are numbers or `"0x.."` strings. For a game without C++ headers, give
  `extra_structs` (the same C-like syntax) and `extra_globals` in the adapter file.
* `mock`: an in-memory image for demos and tests.

## Adapter file (`games/ffxii-inspector.json`)

`headers`, `extra_structs`, `extra_globals`, `tables`, `watch`, `hook_catalog`, `maps`, `warp` (`"ffxii"`
enables the Luau warp). Everything is optional; a minimal adapter is just `{"headers": ["x.h"]}`.

## Tests and evidence

`cargo test -p gtx-inspector`: 16 tests (struct layout and pin checking, comment stripping, decode/encode and range
errors, table filtering, catalog join, map path parsing, request parsing, token/host/read-only checks, a TCP round
trip of the JSON protocol over a mock, BMP header).

Real session (2026-12-17): hidden, muted, BelowNormal `ffxii-dev launch` (port 7791, 540 s cap, PID 75724, stopped by
that PID only) of a copy of the 2026-12-16 lane exe and a copy of the scenario kit's save data, `FFXII_QUICK=1`.
* `--check`: 9 structs, 23 globals, 2 tables, 44,815 catalog rows, **0 definition warnings** (every `static_assert`
  pin in the two real headers matches the parsed layout), caps memory/hooks/ping/control/shot/lua, exit 0.
* Party table (via `/api/table`): Vaan 1997/1997 HP, Ashe 1422, Fran 2250, Balthier 2942, Basch 2781, Penelo 2999,
  reserves, guest 1139 (the values the notes list for the late-story test save). Tasks table: 17 slots in use,
  handlers 0x2445D0, 0x35C160 ... named `f_<VA>` when the catalog has no name. Camera matrices and frame
  timing (`kFramesPerTick` = 1 at the 30 fps test setting) read live. Hooks tab: 25 hooks (engine: save_runtime,
  overrides, vp8_host, render_scale, config_rows).
* Write: Vaan HP 1997 to 1990 through the API, read back `1990`, restored to 1997. Through the page: a stubbed prompt
  plus the confirm modal (text: address, field, old, new) wrote 1500 and the status line read
  `wrote dc050000 at 0x021B295C`; restored to 1997. Without the token: 403; with a foreign `Host`: 403.
* Pause/step: pause froze at frame 8276, `step 3` moved it to 8280 and kept it paused, resume cleared the flag.
* Maps: the id table read from the running game (id 0 tst_a01, 0x0C ttl_a01, ...). Warp to the current map (0x215): `warp_status` returned `215 ret 0`
  (the game accepted the map change request) with the game still running.
* Screen: `/api/shot` returned a 1,440,054-byte 800x600 BMP (200). Game screenshots are not committed.

Not covered: warp to a different map (state change; same-map request only), the Luau console (not part of the page),
a real Spira or GAW backend (only the protocol and the mock exercise it).

## Dev-port additions wanted

None needed. Nice to have: a `tasks` request that names handlers (the page derives names from the catalog),
and a `read` that reports which ranges are committed so the struct viewer can grey out unmapped addresses.

## Proposed INDEX.md row

`gtx inspector` | Live inspector page for a running game (127.0.0.1 only): struct memory view parsed from C++ headers, tables (party, tasks), camera and globals watch, hook registry joined with the catalog, map warp, screenshot, pause/step; confirmed writes; generic JSON adapter for other games | `tools/gtx/crates/inspector`
