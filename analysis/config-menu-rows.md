# Config > Graphics Settings: where rows come from

Code: `src/config_rows.cpp` (rows, hooks, ini), `src/fps_menu.cpp` (text patching).

## Mechanism (retail, VA absolute)
- The page is built by 0x23BD40 from a static table at 0x914710: 24 slots (0x18, hard-coded loop at
  0x23BFC0-0x23C053) of 5 dwords `[id, kind, caption, label id, help id]`. The slot count cannot grow
  without a relift, so new rows REUSE slots whose rows are unused. Slot index == row id.
- Kind 2 with caption 0x10 is an option row (value cycles through a count). Counts are in the choice
  table at 0x914900 (36 bytes per row id, count first).
- Row handlers are keyed by row id (ids 1..0x17): step 0x17DB90 (ecx=id, edx=value, r8 = direction),
  get 0x17E070, set 0x17E540, value text 0x23B530 (r8 = output buffer, one-byte game charset).
- Label string id = 1000 + index in `menu_command.bin`; help id = 3000 + index in `help_menu.bin`.
  Free entries used: label 0x506 (s 286), 0x507 (s 287), 0x50C (s 292, was Display Adapter);
  help 0xCE8 (s 304), 0xCE9 (s 305), 0xD0B (s 339). Strings are replaced by `text::Rebuild`.
- Widget 0x23B6F0: row at +0xC0, value +0xC4, disabled flag +0x1CC (event 0x2CA2 sets, 0x2CA3 clears).

## How rows are added
`BuildPage` hook (0x23BD40) rewrites slots 2, 3, 4 and their choice counts, then runs the original.
Step/Get/Set/Text hooks serve those ids and delegate every other id to the original. A hook that
replaces a function without calling the original MUST pop the return address (`c.rsp += 8`), or the
stack cookie check fails (C0000409).

Rows: id 2 FPS Overlay (`FpsOverlay`), id 3 Render Scale (`RenderScale`), id 4 Renderer (`Renderer`).
Values go to `<exe dir>/ffxii_recomp.ini`; at start `ApplyIni()` turns Renderer and FpsOverlay into
`FFXII_RENDERER` / `FFXII_FPS_OVERLAY` unless set already (CLI flags set the same env, so they win).

## Gotcha: row id 4 starts greyed
With one display adapter (0x17FDA0 returns 1) the page sends the disable event stored at 0x914CB0 to
the widget of row 4 (Display Adapter). The enable event is at 0x914CC0. `BuildPage` copies the enable
event over the disable one, so row 4 is usable. The page mask at [page+0x720] stays 0.

## Verified (hidden, muted, 800x600 run)
All three rows show, cycle and write their ini keys; help text shows; Display Buffer toggles
Double/Triple (original handler); no FATAL. A saved `Renderer = vulkan` reached the renderer start.

## Gaps
- FPS Overlay and Renderer apply at the next start: SwARc `dxgi.cpp` reads `FFXII_FPS_OVERLAY` once
  into a static; a live toggle needs that one-line change in SwARc.
- Labels are English only (replaced strings), like the Frame Rate Limit row.

## GPU choice in the Renderer row (B19)
The game picks its GPU from `DeviceID`/`LUIDLow`/`LUIDHigh` in GameSetting.ini at start (LUID
first, then device id). Row 4 used to be Display Adapter, which set those. On a PC with more than
one GPU the Renderer row now lists every API on every GPU (`D3D11 - RTX 4090`, `Vulkan - ...`;
value = renderer * GPUs + GPU index) and writes the three settings into the live settings struct,
which the game saves to GameSetting.ini when the menu closes; it applies at the next start, as in
retail. GPUs come from host DXGI `EnumAdapters1`, without software adapters, the Microsoft basic
driver (vendor 0x1414) and repeats of the same name and device id (this PC lists its RTX 4090
twice; retail counts one GPU). With one GPU the row is plain D3D11 / Vulkan.
`FFXII_ADAPTERS_ALL=1` keeps the filtered entries, for tests.

Verified (c5470, FFXII_ADAPTERS_ALL=1): the row cycled through 3 GPUs per API, and leaving the
menu wrote DeviceID 140 and the basic driver's LUID to GameSetting.ini. At the next boot (c5471)
the game replaced that choice with the 4090, so a GPU the game does not accept cannot stick.
Not verified: a real two-GPU PC (none here).
