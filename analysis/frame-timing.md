# Frame timing (static trace 2026-11-22, retail 1.0.4.0)

Goal: frame rates above 60 fps without changing game speed. This records what drives the simulation step today.

## Setting

- `GameSetting.ini` key names are a pointer table at 0x1DFD050 (31 names). `FrameLimit` is index 18.
- The settings object is `[0x1F82D20]`, with one 4-byte field per name, so FrameLimit is at `+0x48`. The ini writer is 0x1DEE90; the options menu reads the field at 0x1CD812.
- `0x17D8F0` returns the field. Two callers test it for 1 (60 fps): 0x1DD581, and 0x22BDF0. 0x22BDF0 also scans argv for `-nologo`.

## Timing globals (set by 0x1EDDC0, called with fps60 = FrameLimit == 1)

| address | 30 fps | 60 fps | meaning |
|---|---|---|---|
| 0x1F82E38 | 0 | 1 | 60 fps flag (getter 0x1EDE70; 22 callers) |
| 0x1DFE0B4 | 1 | 2 | frames per 30 Hz tick, int (219 refs) |
| 0x1DFE0B8 | 1.0 | 2.0 | the same as a float (71 refs) |
| 0x1DFE0BC | 1.0 | 0.5 | per-frame time scale (260 refs) |

- 0x1EDDC0 also calls the import pair at 0x8C2A90/0x8C2A98 (8-byte caps query, then begin with the result; likely the timeGetDevCaps/timeBeginPeriod pair), saves the period in 0x1F82E40, and sets 0x1F82E3C.
- The 30 fps path ends at 0x8C2AA0 (end).

## Per-frame driver

- 0x250540 runs once per presented frame.
  - In 60 fps mode it passes `n = 1` to the game update 0x184960.
  - In 30 fps mode it passes `n = 1 + (0x181DD0() != 0)`, which is 2 when a frame was late.
  - 0x208F570 accumulates n, so the game counts time in 1/60 s ticks.
- 0x184960(n) stores n in 0x1DFE0C0 (setter 0x1EDEF0; it is stored again at 0x1849A2) before the update.
- The 60 fps helpers 0x1EDDA0, 0x1EDE80 and 0x1EDEC0 combine the flag with 0x1DFE0C0. Together they have 136 call sites; these are where systems choose to run per 30 Hz tick or per frame.
- 0x1EC560 checks a per-mode table (0x1F832B0, index `[0x1DFE40C]`, at most 4). Eight functions in the module (0x1EC6B0 to 0x1EDCD0) gate on the flag.

## Experiment: FFXII_SIM_MULT=k (src/frame_rate.cpp)

- The wrapper on 0x1EDDC0 rescales the three numeric globals to 2k, 2.0k and 0.5/k.
- With k=2 (`win-sim2.log`, 45-100% machine load) the frame rate stayed at 43-59 fps.
- The game ran in slow motion: at 230 s it was still in a courtyard cutscene that the 60 fps baseline passes well before then.
- So these globals set the simulation step but not the frame cap, and 120 fps needs more than new values.

## Frame limiter (0x6234A0)

- The limiter sleeps until `r14 * 1/60 s` have passed since the last frame, then spins on Sleep(0).
  - r14 is 1 or 2.
  - The interval constant is 0x9010A0 = 1/60, or 0x900378 = 1.001/60 when the refresh rate is not a multiple of 10.
- 0x1E03F0 and 0x1D8240 use the same constants to turn the 60 Hz tick count into seconds, so they must not be changed globally.
- VSync off alone still caps at 60 (`win-nv1.log`), so this limiter is the cap.
- The wait (0x6236D9-0x6237AB): 0x5CC930 returns the time in seconds (double).
  The remaining time is now - 0x2CB60E8 (start) - 0x1F2DF10 (last frame) - interval.
  If that is negative, the limiter sleeps once for the remaining milliseconds,
  rounded down to a multiple of 0x2CF2540 (the timer period) minus 1, then spins
  on Sleep(0) and 0x5CC930 until the time is reached. 0x1F2DF10 then advances by
  min(interval, overshoot), so late frames catch up.
- In combat that spin is about 300,000 Sleep(0) and QueryPerformanceCounter calls a
  second (`FFXII_IMPORT_STATS=1`, `win-imp2.log`), roughly 1-2 ms of one core per frame.
  It costs CPU, not frame rate. A host-side precise wait would need the deadline,
  which depends on r14 (frames per interval), held in a register inside the function.

## Experiment 2: SIM_MULT=2, limiter interval halved (`win-sim2b.log`)

- The wrapper on 0x6234A0 divides both constants by k only during the call. Run data `data-iw-nv` has VSync=Off.
- Result: 119.9 fps in calm stretches and 85-117 in combat, at 29% machine load. 120 fps rendering is possible.
- The 1/60 s tick counter 0x208F570 then advances once per frame (about 120 a second), so tick-driven logic runs twice as fast.
- The game measures time in whole 1/60 s ticks: update() takes an integer n, which is 1 at 60 fps and 1 or 2 at 30 fps. A 120 fps frame is half a tick, which these integer counters cannot represent.

Conclusion at the time: higher frame rates would need a 60 Hz simulation with interpolated frames. Superseded: the section "Native 120 fps" below keeps the game speed with whole ticks on every k-th frame.

Open questions:
1. Answered above: the cap is the limiter at 0x6234A0.
2. Whether code outside these globals assumes 60 Hz ticks: the 0x208F570 counter, the n=1/2 update argument, and hard-coded 2:1 parity at the 136 helper call sites.

The likely route past 60 fps is to keep the simulation at 60 Hz and render extra interpolated frames, rather than to shrink the step.

## Render side (first look, 2026-11-22)

- After the update, 0x250540 runs the game's task lists. These are task lists, not display lists; an earlier version of this note called them display lists, which was wrong.
  - 0x2481A0 flips the frame parity 0x208ED5C (xor 1) and sets 0x208F560.
  - 0x248030 walks one linked list of task objects. For each task whose parity bit (bit 17 of +0x40) differs from 0x208ED5C, it calls the task's callback (`call [rbx]`) and then marks the bit, so each task runs once per frame.
  - 0x248030 is called for the three lists at 0x208EA20, then 0x208EA40 and 0x208EA48. With 0x1EDDA0 it also counts frames in +0xB4.
  - 0x2465F0 creates a task: callback at +0, flags at +0x40/+0x44, and a default callback of 0x5C5230.
  - 0x248190 clears 0x208F560.
- 0x250CA0 reads the tick counter 0x208F570, so some list content is tick-timed.
- The render thread consumes the other buffer. Its busiest lifted function, f_00628B40 (called only from 0x629970), copies packet floats into GPU buffers.
- Shader reflection does not name the world matrices: only the 14 post-effect shaders call D3DReflect (`m44_ModelViewProject`, DOF, tonemap). World transforms arrive already baked into the packets.

Plan for interpolation:
1. Keep update() at 60 Hz and present twice per tick: draw the last packet pair again, with the camera blended between the two most recent ticks.
2. To blend the camera, find the view matrix in the packet stream. Approach: dump 0x208EA20-list packets for two consecutive ticks while only the camera moves (scripted right-stick input), and diff them.
3. Character transforms come after the camera and need the same diff method per object.

## Camera (found 2026-11-22 by snapshot diffing)

Method: `FFXII_SNAP=start,count,interval` (src/frame_rate.cpp) writes `.data` snapshots, and `build/run/input/camturn.txt` turns the camera with the right stick for 10 s at a time. Snapshot pairs are labelled idle or turning from the frame dumps, and `tools/snapdiff.py` keeps the floats that change in every turning pair and in no idle pair, then finds orthonormal 3x3 blocks among them (`win-camturn3.log`).

| address | content |
|---|---|
| 0x2097560 | view matrix (world to camera), 4x4 row-major; row 3 is the translation |
| 0x20975A0 | its inverse, the camera's world transform (position in row 3, for example 100.4, 27.7, 128.4) |
| 0x2AED580-0x2AEEC70 | several copies of both (render-side; 0x382660 builds one with `lea rdx, [0x2AED580]`) |
| 0x2CA7F80 | a second, slightly different view (sub-camera; written at 0x4FDDD7, used at 0x382C70, 0x53C862) |
| 0x1EED440 | other words that change only while turning |

- The camera objects are an array at 0x2097300, and 0x20972F0 points at the active one's data (slot + 0x20; set at 0x259893).
- Per-slot state uses stride 0x860 (0x25A2A7: `imul rcx, rax, 0x860`, table 0x2098574).
- So the view matrix is at camera data + 0x240.
- Writers, found with the write watch (`FFXII_WATCH=2097560,80`, src/watch.cpp, `win-watch2.log`):
  - f_00259E90 is camera-system init (one caller). It resets 8 camera objects of 0x110 bytes from 0x2097300, plus one at 0x2097B80, and constructs each with 0x3CBFF0. The 0x860 stride above is a different per-slot table.
  - f_003CBD60, f_003CC080, f_003CBCA0 and f_00202E10 write the camera transform (+0x40..+0x7C). These are camera-object methods; 0x3CBxxx is the camera class.
  - f_00217610 writes the whole view matrix (+0x00..+0x3C); it is likely the generic affine inverse.
- Plan for interpolation:
  1. Hook the render-side copy that puts the view into the packets (0x382660 builds the copy at 0x2AED580).
  2. Keep the view of the previous tick, and for an in-between frame write a blended view: lerp the camera position and slerp the rotation.
  3. Characters need the same treatment later.

### Scene camera function (0x3820C0)

- f_003820C0, called only through the thin wrapper f_0036F510, runs the per-frame camera step end to end:
  - It calls the camera method 0x3CBD60, which writes the camera transform at 0x20975A0.
  - It sets up the render camera object at 0x2AED560: 0x3CBB30, with the aspect ratio stored at 0x2AED570.
  - It multiplies the source matrix into 0x2AEDD30 (0x202D70) and copies the view to 0x2AED580 (0x202C70).
  - It uses the object at 0x2AED4A0 (+0xC0) as scratch.
- One `replace` on 0x3820C0 can therefore record each tick's final camera (view at 0x2097560 and 0x2AED580) and, for an in-between frame, overwrite both with a blend.
- Still open: how to present an extra frame between ticks. That needs either re-running the render submission for the same display lists, or splitting 0x250540's update (0x184960) from its list build and present. 0x208ED5C is task bookkeeping, not a render buffer index, so drawing is done by some of these tasks. Next, sort the tasks in the 0x208EA20-0x208EA48 lists by callback into simulation tasks and draw tasks. An in-between frame then runs only the draw tasks with the blended camera.

## Frame structure from the top (2026-11-22)

- The app object is `GameApplication`, derived from PhyreEngine `Phyre::PFramework::PApplication` (RTTI at 0x1CEBFF8).
  - Vtable at 0x8C5760: 0x17CC70, 0x79F9E0, 0x17CEB0, 0x17CF30, **0x17CCD0**, 0x17CDE0, 0x17CDC0, 0x17CE50, 0x17D090, 0x17D0C0, 0x17D120.
- Slot 4, 0x17CCD0, is the per-frame method. Chain: 0x17CCD0 -> 0x17D6E0 -> 0x22A490 -> 0x22A580, the frame body.
  - The frame limiter 0x6234A0 is called from the framework loop (0x607588), not from this method.
- 0x22A580 switches on the game mode from 0x259240 and calls one handler. Each handler runs update and draw preparation together:

| handler | reaches |
|---|---|
| 0x22BC20 | the per-frame driver 0x250540, then the update 0x184960 |
| 0x22B7E0 | the update 0x184960 directly |
| 0x22B8C0 | the scene camera 0x36F510 -> 0x3820C0 |
| 0x22A770 | the scene camera through 0x36F510 (3 call sites) |
| 0x22B6E0, 0x22AF50, 0x22B000 | other modes |

- Task census (`FFXII_TASKS=<call>[,<call>...]` wraps 0x248030; tree links: parent +0x10, first child +0x18, next sibling +0x20, previous +0x28, child count +0x30):
  - The main list had 42 tasks in `win-tasks3.log` and 19 in `win-tasks4.log`; the other three lists had 1 each.
  - No task callback reaches 0x3820C0 through direct calls, so the scene camera runs from the mode handlers, not from tasks.
- `tools/callgraph.py` answers direct-call reachability questions over the lifted code.
- Correction (2026-11-22): 0x259240 has callers besides the frame body, so `FFXII_MODE_LOG` (which logs the byte at 0x2064AD3 after every 0x259240 call) does not show the handler in use. Call counters (`FFXII_CAMLOG=1` prints them) show the real split: 0x22B6E0 runs for the first 87-138 frames, 0x22B8C0 for a few hundred more during loading, and neither runs in the field.

## Field frame (2026-11-22)

- The field handler is 0x22A770 (the default case of the frame body switch).
- Its driver is **0x2507C0**, not 0x250540. Callers: 0x22AB83 and 0x22AC17 in 0x22A770, and 0x22B832 in 0x22B7E0. Found with the write watch on the tick counter, armed after the field loads (`FFXII_WATCH=208F570,4,4500`; the third field is the start frame).
  - It sets 0x2092748, calls the update 0x184960 with n = 1 or 2 (from 0x17D930), adds 0x184950() to the tick counter 0x208F570, runs the four task lists 0x208EA28, 0x208EA40, 0x208EA48 and 0x208EA50 (0x248030, then 0x244970 on each), and tail-calls 0x228930. With n = 1 it also calls 0x254CC0 and 0x367200.
  - The n from 0x17D930 (via 0x1D6B70, which reads [0x1F82CF0]+0x88) is the 30/60 fps update count: n = 2 when that flag is 0. It is not the TZA speed mode. Speed mode (LB in the field, `>>` icon top right) measured 2026-12-08 in game c83 at 30 fps presented: normal 61-62 ticks/s, x2 about 123, x4 248 at 31 fps. The multiplier is the Config row "Speed Mode Multiplier", stored at 0x1FD4A98 (1 = x2, 2 = x4); it read 0 again after LB turned speed off, and writing it directly while speed is off leaves the tick rate at 62, because the setting is only read when speed mode turns on. Read statically 2026-12-08: the field handler 0x22A770 keeps an update accumulator at 0x2064AC0 and adds step 0x2064AC8 x scale 0x2064AC4 once per pass (0x22AE18-0x22AE34); the loop from 0x22AB90 compares it against xmm6 (not read; presumably 1.0) before each update. The scale is 1.0 unless the speed-mode byte 0x2064AD2 is set (written at 0x22AD07 from 0x358550; LB flips it); then 0x22AAAF reads `float[0x908BA8 + 4 x [0x1FD4A98]]`, a .rdata table {1.0, 2.0, 4.0} (file offset 0x7E79A8). 0x3603C0 returning nonzero forces 1.0 (0x22AADA). 0x229E00 returns the same table entry, 0x229E20 returns the index and 0x229ED0 sets it. How speed mode combines with the 120 fps hooks is not checked. 0x1F83060/64/68 with 0x1FBD80 and 0x1FBE50 are UI-mode functions, not speed.
  - 0x250730 is the same kind of driver for 0x22B6E0 (two task lists, ticks += 2 / [0x1DFE0B4]).
- The camera moves outside the driver. The camera transform at 0x20975A0 is written by 0x3CBD60 (through 0x3CC000 from 0x3829D0 and 0x259820), by 0x3CC080 (from 0x3D9150, 0x258350 and others) and by 0x3CBCA0 and 0x202E10, along several paths from 0x22A770 each frame. 0x3820C0 is only one of them.

### Experiment 3: 120 fps with the driver on tick frames only (`FFXII_SKIP_DRIVER=2`)

- The limiter runs at 1/120 s. A wall-clock accumulator decides once per frame whether a 1/60 s tick is due; on other frames the wrappers on 0x250540 and 0x2507C0 return at once (popping the return address: a `replace` wrapper that skips the lifted body must do `c.rsp += 8`).
- Ticks then follow wall time (about 60 a second while frames run faster). The first version skipped every other frame instead and ran the game at 75% speed when frames fell to 89 fps (`win-spd5.log`).
- The camera does not follow: `FFXII_CAMLOG` sums the yaw change separately for frames that ran or skipped the driver, and the right-stick turn was as large on skipped frames as on driver frames (`win-spd7.log`: 2.3 against 2.6 degrees per frame). At about 118 fps it turned at about 290 degrees a second against 150 at 60 fps. Holding 0x3820C0 to tick frames too did not stop it (`win-spd8.log`), because of the other camera paths above.
- `FFXII_SKIP_HANDLER=1` skips the whole of 0x22A770 on in-between frames. Those frames are then exact repeats with no black or broken images (`win-spd9.log`; consecutive dumps differ by 0.0).
- The render thread draws once per game frame, not per present: the render packet consumer 0x60EC80 (called from 0x608DD0 and 0x608F20, it runs 0x629970) ran about 394 times per tick and 239 per presented frame with the handler skipped, against 330-600 per frame at 60 fps (`win-spd10.log`, `win-spd11.log`). So an in-between frame is presented again, not drawn again.

Conclusion: 120 fps output needs the render thread to draw the last frame's packets a second time with a blended camera. Holding the game thread to 60 Hz is easy (skip 0x22A770), and the images stay clean. The open work is on the render side:
1. Find where the view and projection enter the packets: a per-view constant buffer (then a blended camera can be written there) or per-object matrices built on the game thread (then the blend must go through the packet build).
2. Make the render thread re-run its submission (0x608DD0/0x608F20) for the last packet buffer on an in-between frame.

### Where the view reaches the GPU (`FFXII_CBSCAN=1`, `win-cbs1.log`)

- SwARc's D3D11 forwarder has a debug hook on buffer uploads (`recomp::hle::g_buffer_upload_hook`, called from Unmap of a written buffer and from UpdateSubresource). `src/cbscan.cpp` uses it to search each upload for the camera of the last four frames: its world position, and the first row and first column of the view matrix at 0x2097560.
- Constant buffers (bind flag 0x4) carry the view, uploaded per draw:
  - 928 bytes, about 160 uploads a frame: view column-major at 0x50 and row-major at 0x110 in every upload.
  - 8864 bytes, about 550 uploads a frame: view column-major at 0x1F80 in about 72% of them.
  - A few 4096-byte uploads hold the view row-major at 0xE8.
- The camera position never appears as three plain floats, and vertex buffers (bind 0x1, 32736 bytes) match only by chance.
- So the view is not baked into vertices. An in-between frame can get a blended camera by patching these constant-buffer uploads. The view-projection and model-view-projection products in the same buffers still need to be found, and a replayed frame has to issue the uploads again.

### Render thread (2026-11-22)

- The thread starts at 0x5FE1F0 (a jump to 0x6106A0; its address is passed at 0x607DA8). 0x6106A0 loops over a 256-slot command ring at renderer + 0x40, 40 bytes a slot, with an index at +0x2830. It waits on each slot's event (0x5CD840). Command 1 calls 0x60A410(renderer, [slot+0x30], [slot+0x38]), clears the slot and signals [slot+0x50] (0x5CD650).
- 0x60A410 runs one ring command, not one frame: about 5.4 calls per presented frame in the field (`win-rt1.log`, `FFXII_CAMLOG` prints the count as `fr`). Calling it twice per command with the same arguments froze the game at boot (`win-rt2.log`), so a frame cannot be redrawn by repeating commands.
- Paths for an in-between frame:
  1. Record a frame's D3D11 immediate-context calls in the SwARc forwarder, then replay them with the view patched in the known constant-buffer offsets. This needs the view-projection products found as well.
  2. Have the game thread post a second set of ring commands for the same packets. This needs the packet lifetime and the command producer to be traced.

### Constant-buffer layout (`FFXII_CBSCAN_DUMP=<frame>`, `cbdump.bin` from `win-cbd1.log`)

The dump holds the first 64 uploads each of 928 and 8864 bytes after the given frame, each one with the view and camera matrices of that moment.
- **8864 bytes:** the view is at 0x1F80-0x1FBF, transposed, with the translation in the fourth column (rows are the view's columns: 1.000, -0.000, 0.0085, -97.917 ...). A separate screen-space projection follows at 0x1FC0-0x1FFF: 401.4 and -624.4 on the diagonal, -2048 offsets, and -1 in the w row.
- **928 bytes:** the combined projection times view (screen space, transposed) is at 0x2D0-0x30F. Its last row, at 0x300, is minus the view's third column (0.008, -0.3275, -0.9448, 137.076). The 3-float view matches at 0x50 and 0x110 from the first scan are rotation-only blocks. In these samples 0x50-0x7F holds NaN, so that block is unused for these draws.
- No buffer holds the plain camera position.
- To draw with a blended view V' instead of V:
  - write V' (transposed) at 8864:0x1F80;
  - replace the 928:0x2D0 block M = P·V with M·V⁻¹·V'. V⁻¹ is the camera transform at 0x20975A0, so the projection is not needed.
- How to issue a second frame is still open. A route to evaluate is to record each frame on two D3D11 deferred contexts, with the in-between one receiving the patched buffer data at Unmap, and then run both command lists with a present between them. Deferred contexts accept only WRITE_DISCARD (and NO_OVERWRITE for some buffers) and cannot do queries or readback, so the game's map types decide whether this works.

## Native 120 fps (2026-11-22): `--fps N`, `FFXII_SIM_MULT=k`

The game updates k*60 times a second at unchanged speed: 1/60 s of
tick-counted time passes once every k frames. Verified at k=2
(`win-sp120h.log`, `fight7.txt`, 300 s, 81% machine load from other work):
calm field stretches present 115-120 fps with 59.9-60.2 ticks a second, and
the tick rate never goes above 60. When the machine falls behind, the frame
rate drops toward 60 (two frame bodies per present) and, below that, the game
slows down as it does at 60 fps. The run logged no fatal errors.

Pieces (src/frame_rate.cpp):
1. **Timing globals:** the 0x1EDDC0 wrapper sets 0x1DFE0B4/0x1DFE0B8 to 2k
   and 0x1DFE0BC to 1/(2k).
2. **Tick frames:** each driver (0x250540, 0x2507C0, 0x250730) counts its own
   calls. Only every k-th call advances the tick counter 0x208F570, and on
   the other calls 0x184950 returns 0 to the callers that add the result to
   tick time (TickGatedCaller). 0x250730 adds the tick itself, because its
   own `2 / [0x1DFE0B4]` add is 0 at k > 1.
3. **Frame time:** 0x1E03F0 keeps a time debt in 0x1F82D28: wall time minus
   ticks times 1/60 s. 0x1E04F0 gives one frame's time. When the debt
   passes one frame, 0x1E05F0 sets 0x1F82D30, and the frame function
   0x17D6E0 runs the frame body 0x22A490 again (its loop at 0x17D836). Both
   callers keep 0x184950's tick count of 1, and a hook divides their
   interval by k (0x1E043A, 0x1E0528). An earlier build gated these to 0;
   then every frame looked late and each present ran two frame bodies
   (`win-sp120b.log`: 115 presents, 230 updates and 115 ticks a second,
   which is double speed).
4. **Limiter:** the render-thread limiter 0x6234A0 waits r14 * interval, with
   r14 = [0x1DF08F8] (frames per present, sent by the update 0x184960
   through render command 0x17ECB0). A hook at 0x62369C divides the
   interval by k in xmm0. The constants 0x9010A0/0x900378 stay unchanged
   in memory, because game-thread code (0x1E03F0, 0x1E04F0) reads them
   while the limiter sleeps.
5. **Game-thread pacing:** the 0x22A580 wrapper holds the game thread to a
   fixed 1/(60k) s step, up to 4 steps behind. The limiter alone does not
   hold the game thread to one frame per present above 60.
6. **Hard-coded 60 fps sites:** these are instruction hooks (manifest `hook`).
   - 0x518F50 adds an acceleration on odd countdown values. At k*60 it adds
     on every 2k-th value (hooks 0x519001 and 0x519015).
   - 0x51B150 samples a 30-entry table at counter/2 with a 1/2 blend. At
     k*60 it samples at counter/2k with blend (counter mod 2k)/2k (hooks
     0x51B1A5 and 0x51B1CF).
   - 0x32AE70's decay factor is 0.5^(1/(2k)).
   - 0x1EDEC0's every-second-count test becomes every 2k-th.
   - 0x32D4AA eases the float at [rdi+0xF8] toward a target with a fixed
     per-frame blend (keep 5/6 of the old value on the flagged path, 2/3 on
     the plain one). At k*60 the hooks at its stores (0x32D4E3, 0x32D505)
     recover the target from the 60 fps result and blend with
     1 - keep^(1/k), so the value covers the same ground per 1/60 s.
     0x32D3D0 is the horizontal analog-axis filter (input: byte axis 0 from
     0x46DB10 minus 0x80, dead zone from 0x46DB20; 0x32D620 takes axis 1),
     called from 0x32C910 about 100 times a second in battle. It reaches the
     stores only while the stick is outside the dead zone, so `fight7.txt`
     (stick straight north) never touches them. `FFXII_FILTER_LOG=1` logs
     each store. With right-stick X pushes in battle (`input/fight7-x.txt`,
     `win-fx1.log` and `win-fx2.log`) the plain path settles at -0.04189 per
     frame at 60 fps and -0.02083 at 120 fps (about 2.5 a second in both),
     with the same time constant: about 6% (60 fps) and 8% (120 fps) of the
     gap is left after 0.1 s. The flagged path (0x32D4E3) smooths the
     camera reset: pad word bit 0x0004 (R3, XInput `rs`; the word at
     0x2AD9E18 that 0x46DB40 returns uses the PS2 bit order, mapped with
     `FFXII_PADLOG=1` and `input/pad-map.txt`) makes 0x32C910 call
     0x32DC00, which sets flags 0x40300000. `input/fight7-r3.txt` presses
     R3 every 4 s in the fights. Its input shrinks as the camera turns back,
     so the curve is a closed loop rather than a plain 5/6 decay. As
     fractions of the settled value, the 60 fps run (`win-r3b.log`) reaches
     41/65/88% at 0.000/0.017/0.050 s and the 120 fps run (`win-r3a.log`) at
     0.007/0.024/0.058 s: the same curve, one 120 fps frame later.

Adjusted (2026-11-22): 0x3E5D60 sets up a fixed-point oscillator whose
step [+0x4C6] is a 30 Hz rate divided by frames per tick, and in 60 fps
mode (the 1EDE70 call at 0x3E5DF2) adds one step to the phase [+0x4C4]:
1/60 s at 60 fps, 1/120 s at k=2. FpsHook at 0x3E5E03 (`hook 003E5E03
fps_phase_offset`) multiplies the added step by k. In `win-phase1.log`
(`fight7-x.txt`, `--fps 120`, about 95% machine load) it logged steps
1024 -> 2048 and 341 -> 682, the 60 fps values, with no fatal.

Per-frame motion check (2026-11-26, about 1% machine load): a Luau probe
(`A:/AI/ffxii-win/run/mods-tick`) logged the tick counter 0x208F570 and the
player's x, z (pointer from the talk search, 0x3DA5A0 called from 0x25BC76)
after every field handler call (0x22A770). Walking at `--fps 120` (save 011,
Bhujerba, `input/walk120.txt`, `win-walk120.log`) gave 1,329 handler calls
per 665 ticks. The player moved on every update, 544 of them updates with no
tick, by an even 0.05 units an update: half the 60 fps step, so the same 6
units a second. Movement therefore runs every frame at native 120, not only
on tick frames. An idle run with every frame dumped (`win-anim120.log`)
showed Vaan's idle animation changing in all 63 consecutive frame pairs, but
writing a PPM every frame slowed it to about 52 presents a second, so that
run alone does not separate tick frames from in-between ones.

Not adjusted:
- 0x53B129, debug text formatting.
- The other 1EDE70/1EDDA0/1EDE80 sites. A game-clock A/B check covers them
  in aggregate: `fight7.txt` with `FFXII_TEST_CLOCK=game` (inputs land on
  the same tick at both rates) at k=1 (`win-gc1.log`, 58.6 fps mean) and
  k=2 (`win-gc2.log`, 77.9 fps mean, about 85% machine load) gives the
  same tick schedule of 2E0FA0 state changes (battle and event starts and
  ends) within about 1-2%: for example 2863/2868, 12078/12064, 14740/14679
  and 15760/15663 ticks. A per-frame system running at double speed in
  battle (ATB, movement, animation) would shorten those spans by about half.
  Battle randomness explains the small drift. Individually, they were checked by reading only,
  not one by one in game.

Lifter: the SwARc manifest directive `hook <VA> <name>` emits
`::recomp::Probe(c, VA, name)` before the instruction without making VA an
entry. The game takes the call with `recomp::SetProbeHook`
(`x86/probe_hook.h`).

Diagnostics: `FFXII_SPEEDLOG=1` logs every 5 s:
- fps and ticks a second;
- the ticks each update added;
- each driver's calls per present;
- the field handler's call sites;
- the limiter's wait and frames per present.

It works at 60 fps too, for a baseline.

## Survey of frame-global readers (2026-11-26)

`tools/survey_frame_globals.py` disassembles every function in
`analysis/maps/functions.tsv` and records each access to the three globals,
with the first instruction that uses the loaded value. Output:
`analysis/maps/frame-global-reads.tsv` (437 sites). Linear disassembly finds
fewer sites than Ghidra's reference counts (210 against 219, 47 against 71,
181 against 260), so the table is a lower bound.

| Global | Sites | Functions |
|---|---|---|
| 0x1DFE0B4, int frames per 30 Hz tick | 210 | 116 |
| 0x1DFE0B8, the same as a float | 47 | 39 |
| 0x1DFE0BC, float time scale | 181 | 82 |

Uses of 0x1DFE0B4:

| Use | Sites | Pattern |
|---|---|---|
| Multiply (`imul`, `lea x*3/5/8`, `shl`) | 125 | ticks to frames: `timer = N * B4`, then the timer counts down 1 per update |
| Divide (`div [B4]`) | 35 | a per-tick amount to a per-update step: `2 / B4`, `0x20 / B4` |
| Convert to float | 25 | float math, mostly 0x32Axxx-0x32Dxxx (camera and easing) |
| Other | 25 | add, sub, compare, register copies; read by hand |

The two floats are only multiplied, divided and added. They can hold any
value, so they need no per-site work, except where a product is truncated to an integer (0x3A7050, 2026-11-28; `analysis/dt-truncation-sites.md`).

**What this means for any frame rate.** If the game updates once per
presented frame at a chosen rate R, 0x1DFE0B4 should be R/30.

- For R a multiple of 30 (30, 60, 90, 120, 150, 180, 240), R/30 is a whole
  number. The multiply and float sites need nothing. The tick counter must
  then advance every R/60 updates; that is 1.5 at R = 90, so the
  every-k-th-call gate in `src/frame_rate.cpp` becomes an accumulator.
- The divide sites truncate. `2 / B4` is already 0 at 120 fps, which is why
  0x250730's tick add is hooked. Done for 120 fps (2026-11-26): the
  manifest has `hook <VA> fps_div` on all 34 other `div [B4]` sites. Before
  the divide, `FpsHook` rewrites the dividend so the quotient is this
  update's share: share i of B4 is floor((i+1)a/B4) - floor(ia/B4), with i
  counted per site over distinct updates. Every B4 updates then add up to
  a exactly, all objects one site handles in an update get the same step,
  and amounts that are multiples of B4 do not change. Found through the
  save-crystal glow: at `--fps 120` the cyan glow on the party never faded
  (at 60 fps it is gone within a second); with the hooks it fades like at
  60 (`win-cr60c.log` against `win-cr120d.log`, data-eq, `crystal3.txt`).
  Which site drove the glow was not isolated. The sites with amount 2
  (0x22A19A, 0x252A2B, 0x252A9D, 0x258E58, 0x2695F6, 0x3A83AE, 0x407A77) had
  a step of 0 at 120 fps; the 6/B4 sites (0x28A5A6, 0x28A6FC) ran at 2/3
  speed. Rates that are not multiples of 30 still need B4 to be fractional.
- For R not a multiple of 30 (144, 165), R/30 is fractional, and every
  multiply site needs a hook that writes round(N × R / 30), and every
  convert-to-float site the exact value. The manifest `hook` directive can
  do this; most sites are one load followed by one `imul`, so the hook list
  can be generated from the survey table.

**Narrow fields.** About 18 multiply sites store the product in a byte and
about 29 in a 16-bit word (the first narrow store within a few instructions
of the multiply, so the count is approximate). A byte timer holds
255 updates, so `N * B4` overflows once N × R / 30 > 255. Two sites already
overflow in the shipped 60 fps mode:

- 0x3399B0 stores `B4 * 150` in the byte at +0xB4, which counts down by 1
  per update (0x33995E). At 30 fps that is 150 updates (5 s). At 60 fps 300
  wraps to 44, so the wait is 0.73 s instead of 5 s; at `--fps 120` 600
  wraps to 88, again 0.73 s. What the timer controls is not known yet.
- 0x425BC8 caps a signed byte counter (+0x456, +0x457) at `B4 * 90`. At
  60 fps the cap, 180, reads back as -76 through `movsx`. The compare
  against `B4 * 3` that follows is unsigned, so the counter still passes it;
  the effect is not known.

Higher rates need these fields widened: either the lifted code stores the
full value into a side table keyed by the field address, or the hook clamps
and scales the countdown. This is the main cost of rates above about 120.

Not covered: code that counts frames without reading 0x1DFE0B4 (fixed
`cmp counter, 60` style constants and the 136 callers of the 60 fps helpers
0x1EDDA0, 0x1EDE80 and 0x1EDEC0). The four hard-coded sites already hooked
for `--fps 120` were of that kind.

## FrameLimit option in the menus (2026-11-26, static reading)

- Setter 0x1DF340(settings, index, value) writes `settings[index]`; FrameLimit
  is index 18 (0x12). Getters: 0x17D8F0 returns FrameLimit, 0x17E070(menu
  index 1..23) returns the field for a menu row, 0x17E540 is its setter.
- The options handler 0x1D1660 flips the value at 0x1D494F:
  `FrameLimit = (FrameLimit != 1)`. Its multi-choice rows (for example +0x18
  at 0x1D4972) step by direction `bl` and wrap.
- 0x1EDDC0 (timing globals) runs only once, at startup, from 0x22BDF0, so a
  FrameLimit change takes effect after a restart in the retail game too.
- `FrameLimit == 1` is tested at 0x22BE15 (startup), 0x1DD586 (display-mode
  enumeration) and 0x1D495D (menu). A raw value of 2 would read as 30 fps in
  all three, so a higher choice should live in a recomp setting with the
  game field kept at 1.
- The config menu display (0x23B330, 0x23B6F0, 0x23BD40) is driven by
  message codes (0x2CA6, 0x1C) and copies values through 0x17E070 into
  +0xC4/+0xC8 of a menu object. Where the "30"/"60" labels come from is not
  found yet; the debug listing 0x1CD0E0 has its own table at 0x1DFCAD0.

### 30/60/120/240 in the menu (2026-11-26)

- The labels are strings 307 ("30 FPS", value 0) and 308 ("60 FPS", value 1)
  of `ps2data/image/ff12/test_battle/<lang>/binaryfile/menu_command.bin`.
- `src/fps_menu.cpp`: when the game opens that file, `src/mods.cpp` serves a
  copy (the mod-merged text, else the archive original) with string 308
  widened to "240 FPS", records where the read puts it in guest memory, and
  rewrites the label there for the current choice.
- A manifest `hook 001D4965 fps_menu_limit` sits before the setter call in
  the FrameLimit case of 0x1D1660 (`esi` = new value). It steps 30, 60, 120,
  240 by `bl`, keeps the game field at 1 for 60 and up, and saves the choice
  as `FrameRate = N` in `<exe dir>/ffxii_recomp.ini`. The 0x1EDDC0 wrapper
  reads it at startup when the field is 1 and no `--fps`/`FFXII_SIM_MULT`
  is set; `--fps` always wins.
- In windowed mode the game's cursor skips VSync and Frame Rate Limit, as in
  retail; test in borderless (`ScreenMode=SM_BORDERLESS`).
- Verified headless at 60 fps (`win-fpsmenu9.log`): five right presses gave
  120, 240, 30, 60, 120 and the row showed "120 FPS"; the next start with no
  `--fps` logged `SIM_MULT=2` (`win-fpsmenu10.log`). At `--fps 120` the
  scripted Y press that opens the main menu was lost (`win-fpsmenu1.log`).
- Since 2026-11-26 the row also offers 144 and 165 (`fps_menu::kRates`: 30,
  60, 120, 144, 165, 240). Verified (`win-fpsmenu13.log`): with
  `FrameRate = 165` saved, the next start logged `165 fps: 5.5 frames per
  30 Hz tick` and the row showed "165 FPS". Stepping through the new choices
  with the pad is not verified: two timed-press runs (`win-fpsmenu11/12`)
  lost or gained a dpdown under load and landed on other rows.
- Not done: no restart prompt between rates from 60 up (the game field does
  not change); the label cache in `mods.cpp` does not refresh on mods hot
  reload.

## Pad input at k*60 fps (2026-11-26)

The game's pad input is a ring of samples per pad at 0x22CAE90 (byte 0 write
head, byte 1 read head, 16 samples of 0x24 bytes, 0x294 bytes per pad).
- Producer: the per-frame callback 0x35EC90 calls 0x35FCA0 (one pad:
  0x35FDD0), which reads the pad (0x35F420), computes pressed/released
  (0x35FAC0) and key repeat (0x35FBD0, timers at pad +4/+5 counted in
  samples), and steps rumble (0x35F690, also counted in samples).
- Consumer: 0x35FF90 (one pad: 0x360019) moves the read head by at most
  0x184950() samples and stores the count at 0x22CAE98; the drain 0x36FDF0
  ORs that many samples into the pad words at 0x2AD9E04. Both are called
  back to back at five sites (0x22A7EC, 0x22AF6D, 0x22B013, 0x22B8FE,
  0x22BC46).
- PhyreEngine's own XInput layer (0x7A2140, object at guest 0x3E76EC0,
  button bytes +0x43C..0x44B, virtual getter 0x79D670) feeds 0x79D010,
  which posts change events; the menus and field get their presses from
  the ring, not from these events.

At `--fps 120`, with a sample queued every rendered frame and one taken per
tick, the backlog sat at 9-13 of 16 samples (`win-lead-ring120.log`):
presses arrived about 10 ticks late or were overwritten. Taking k samples
per tick removed the backlog but key repeat then ran k times faster (one
dpdown moved the cursor two rows, `win-lead-fix120b`). The fix skips
0x35FCA0 on in-between frames (`PadSampleHook` in `src/frame_rate.cpp`),
so the game gets its 60 Hz sample stream; the backlog is now 0-2 samples.
Verified: 7 dpdowns moved the Graphics Settings cursor exactly 7 rows and 5
dprights stepped Frame Rate Limit 120, 240, 30, 60, 120, 240
(`win-lead-fix120c..f`, 71% machine load). `FFXII_PAD_EVERY_FRAME=1`
turns off the drain and sample gates for A/B.

Two related changes from the same day: skipped drains clear the edge words
(pressed, released, repeat) as an empty drain does, and the pacing wrapper
predicts the next driver call's tick phase, so the drain runs on tick
frames (`FFXII_INPUT_TRACE`, `win-lead-intrace.log`).

## Rates in steps of 30 fps (2026-11-26)

`--fps N` (`FFXII_FPS=N`) now takes any multiple of 30 from 60 up: 90, 120, 150, 180, 240. `FFXII_SIM_MULT=k` still works and means 60k. In `src/frame_rate.cpp` the integer k became the rate R:

- `Per()` = R / 30 is the game's whole frames per 30 Hz step (0x1DFE0B4). Rates like 144 or 165 need fractional frames per step; see the next section.
- `TickAt(n)` = (n·60) mod R < 60 picks the tick updates: every second update at 120, two of every three at 90.
- The limiter, the debt interval, the pacing step, the filter and decay rescales and the oscillator step use R / 60 as a real number.

Two fixes came out of the 90 fps test:

1. **VSync field.** The settings object follows the key table at 0x1DFD050: Language, Resolution, ScreenMode, Quality, Brightness, VSync, ... FrameLimit is key 18 (+0x48), as before. VSync is key 5 (+0x14). The present-interval callback had read +0x0C, which is Quality, so it asked for interval 1 with `VSync=Off`.
2. **Catch-up body.** 0x17D6E0 runs its body 0x22A490 a second time when the frame-time debt (0x1F82D28) reaches one frame, and sets [0x1F7F4B8] = 1 for that pass (0x17D846). The game-thread pacing in 0x22A580 had made that second body wait a full step as well. It then took exactly the time it was meant to pay back, the debt never fell, and every present ran two bodies: at 90 fps the game presented exactly 45 with 90 updates (`win-any90b.log`). Catch-up bodies now skip the wait and do not advance the schedule.

Verified (`fight7-x.txt`, Inner Ward save, `data-iw-nv`):

| Run | Machine load | Presented fps (calm field) | Ticks per second | Doubled frames per 5 s |
|---|---|---|---|---|
| `win-any90c.log` (90 fps) | 88-96% | 89.9 | 60.0 | 0-7 |
| `win-any120c.log` (120 fps) | 44-73% | 116-120 for the whole run | 60.0 | 0-26 |
| `win-any120.log` (120 fps, before the fix) | 80-85% | 87-107 | 59 | up to 156 |

## Any rate from 60 up: 144, 165 (2026-11-26)

`--fps N` now takes any rate from 60 up. At a rate R that is not a multiple of 30, frames per 30 Hz step are fractional (4.8 at 144, 5.5 at 165). 0x1DFE0B4 (B4) can only hold a whole number, so the recomp stores P = round(R / 30) there (5 at 144, 6 at 165), puts the exact R / 30 in the float B8 and 30 / R in BC, and corrects the code that reads B4:

- **Products.** `tools/gen_fps_scale_hooks.py <exe> analysis/maps/functions.tsv analysis/maps/jumptables.tsv` follows each B4 load through register copies, cmov and branch merges to the instruction that multiplies it (imul, lea, shl, cvtsi2ss/sd). It writes manifest lines for the instruction after it: `fps_scale_<reg>` rescales the integer result by (R / 30) / P and rounds; `fps_fscale_ss|sd_<xmm>` does the same for a float. Where the register only maybe holds B4 (after a cmov or a merge), `fps_pre_<reg>` checks before the product whether the operand equals P, and a `fps_cscale_*` hook scales only in that case. A product that lands on a branch target gets `fps_pre_always` on the instruction before it. The generator printed 175 lines; they are in `analysis/maps/lifter.manifest` above the Frame Rate Limit hooks.
- **Hand-written sites.** `fps_divshare_ebx` at 0x258DAE and `fps_divfloor_r9d` at 0x3AF12F (divisions the generator does not model), `fps_tbl_2bda90` at 0x2BDADD (a table of 12, 15, 20, 25, 30 frames scaled by B4; the hook writes round(n · R / 30)), and `fps_byte6_3e2e49` at 0x3E2E49 (6 · B4 stored in a byte).
- **Counter sites.** 0x1EDEC0, 0x519001, 0x51B1A5 and 0x51B1CF used "counter mod B4 == 0" or counter / B4. They now use `StepAt(c)`, which is true when floor(c · 30 / R) changes, and `Steps(c)` = floor(c · 30 / R).
- **`fps_div`.** The per-tick amount a is split over the updates as floor((i+1)·a·30/R) − floor(i·a·30/R), so the shares add up to a over every 30 Hz step.

The hooks do nothing at multiples of 30 (`Fractional()` is false), so 90, 120 and 240 run the old code. `FFXII_NO_B4_SCALE=1` turns them off for A/B checks, and `FFXII_B4_SKIP=lo-hi,...` (hex VAs) turns off the hooks in those ranges, for finding a site that misbehaves.

Accepted small errors: compare, add and subtract sites that use B4 as a whole number of frames (0x26C1B2, 0x26C361/0x26C38E, 0x2F18DC, 0x472B00/37/6E, 0x2F408D/0x2F40A9, 0x422457) stay on P, so those timers are off by less than one frame per 30 Hz step.

Verified (`fight7-x.txt`, Inner Ward save, `data-iw-nv`, machine load 60-100% from other work throughout):

| Run | Presented fps (calm field) | Ticks per second | Notes |
|---|---|---|---|
| `win-f165.log` (165 fps) | 155-165 | 60.0 | frames from 150 s on render correctly; about 70,000 hook calls per 5 s |
| `win-f144skipA.log` (144 fps) | 136-144 | 60.0 | |
| `win-f144abOn.log` / `win-f144abOff.log` (144 fps, hooks on/off) | up to 143.8 / 142.3 | 60.0 | both stall at 3-10 fps for about a minute while machine load is at 100% |
| `win-f120reg.log` (120 fps, regression) | 112-120 | 60.0 | 93-100% load |

A 144 fps run that first looked slow with the hooks on (`win-frac144.log`, 35-55 ticks/s) was machine load: the A/B pair stalled the same way with the hooks off. `win-f144abOn.log` alone logged 2,364 `[sead] Action exhausted!!` errors from the sound driver during its stall; no other run did, including other runs with the hooks on. Not yet explained.

## 240 fps run (2026-11-29)

`ffxii_recomp-ramp.exe`, `--fps 240`, `fight7-x.txt` from the Inner Ward save, 300 s, speed log every 5 s, no fatal (`win-f240.log`). Calm stretches present 230-240 fps at 60.0 ticks/s. Three spells fell to 93-171 fps, and the game slowed with them: 40.7, 38.5, 44.4 and 47.0 ticks/s (about 55 s and 250-265 s into the run). The same script at 120 fps held 59.7-60.1 ticks/s throughout (`win-prof1.log`). The cause is the design: one 1/60 s tick passes every R/60 frame bodies, so a body rate below R slows the game even when it is far above 60. The rule "slow down instead of skipping" matches the original game below 60 fps; between 60 fps and the target it is a choice, which is open with the owner.

A second 240 fps run with the machine at 63-98% load from other work (`win-f240b.log`) presented 58-233 fps and ran at 29-60 ticks/s: at 58 fps only 29 ticks/s, so the catch-up covers about one extra update per presented frame and no more. The game thread then has to run R updates a second, which a loaded or slow PC cannot, so the slowdown grows with the target rate. Keeping speed above 60 fps would mean lowering the effective rate at run time (every R-scaled count in flight, such as delays, ramps and timers, would be briefly off), or the startup default picking a rate the machine sustains, as the scale decision already asks.

Lowering the rate at run time is riskier than it looks (survey 2026-11-29). About 180 manifest hooks scale B4 into frame counts when something starts (delays, effect lengths, timers), and those counts stay in guest memory: after a drop from 240 to 120 every one already running lasts twice as long until it ends. The phase helpers `Steps`, `TickAt` and `FrameAdvance60` also count from global frame totals and would need re-basing at each switch. The lower-risk alternative keeps R fixed and lets a behind game run more updates per presented frame than the current catch-up allows; that helps only when presenting, not the game thread, is the limit. Neither is built. Owner decision (2026-11-29): leave it for now; default 60 fps play is unaffected, and a game that falls short of a high target slows down instead.

## Parity sites (2026-11-28, static reading)

Above 60 fps the game must match 60 fps in everything but smoothness. The B4 survey above covers code that reads 0x1DFE0B4. This pass reads the other kind: code that picks the 60 fps branch through the helpers and then hard-codes a 1/60 s step. Callers: 0x1EDDA0 (68), 0x1EDE70 (28), 0x1EDEC0 (43), 0x1EDE80 (7), 146 sites in 121 functions (capstone disassembly; an independent review checked each fix).

How the helpers decide:

- 0x184960(n) sets the 30 Hz step flag 0x1DFE0C0 to 1, then clears it in 60 fps mode unless n == 1, [0x2092748] == 0 or the mode byte 0x2064AD3 is 1, and the timing object [0x1F82E18] has +0x118 == 0.
  - The field driver 0x2507C0 sets [0x2092748] = 1 around its update call. It passes n = 2 normally, and n = 1 while [[0x1F82CF0]+0x88] is set. That byte is set by 0x1DA090, which logs `[FileCache] OnMapJumpBefore`, so it means a map jump.
  - So in field mode 2 the flag is 0 (`win-tick60.log`: flag 0 on all 77 logged frames). It is 1 in mode 1 during a map jump, and on every 0x250540 frame (modes 3 and 5) unless +0x118 is set.
- 0x1EDDA0 returns 0 when fps60 and the flag is clear: the 60 fps branch. 1 means "a whole 30 Hz step this frame".
- 0x1EDEC0(c) returns (~c) & 1 on that branch. 42 of its 43 call sites pass a task's +0xB4, which 0x248030 increments once per task-list run, so the existing StepAt(c) wrapper is right.
- 0x1EDE80 returns [0x2064AD8] + [0x2064AA8] on that branch. The frame body 0x22A580 flips [0x2064AD8] on every frame except in modes 4 and 6 (0x22A644). [0x2064AA8] is the pass index of the field handler's speed loop 0x22ABA0..0x22AD69 (incremented at 0x22AD60, reset at 0x22AD77).

Fixed (manifest `hook <VA> par_*`, `ParityHook` in `src/frame_rate.cpp`; all inactive at 60 fps and with `FFXII_NO_PARITY=1`):

| Hook | Site | 60 fps behavior | Before the fix at R fps |
|---|---|---|---|
| 0x22A655 | 0x1EDE80 bit 0x2064AD8 | true every 2nd frame (30 Hz) | R/2 a second; now StepAt(g_frame_no) |
| 0x1EDEA7 | 0x1EDE80 speed-loop term [0x2064AA8] | passes after the first run every frame (60 a second per pass) | R a second per pass; now only on bodies that start a 1/60 s frame |
| 0x67AC19, restored at 0x67AC22/0x67AC33 | movie player 0x67ABF0 (from 0x1B8400) | takes a decoded frame on odd call counts [+0x530]: 30 a second | R/2 movie frames a second |
| 0x3B41D1 | 0x3B4160 transition: cycle w[rsi+0xA] and lifetime w[rsi+0x8] | cycle x2 (30 Hz steps to frames); lifetime in frames | cycle x R/30, lifetime x R/60 (0 = no limit, kept) |
| 0x1EBD14 | 0x1EBCF0 ramp length [rbx+0x10] (200 to 0) | 80 frames | 80 R/60 |
| 0x1EBD9F | 0x1EBD70 ramp [rcx+0x30] (255 to 0, step [rcx+0x38]) | 8 frames | 8 R/60, step -255/length |
| 0x1EC1F5, 0x1EC208 | 0x1EC060 stick turn step | per 1/60 s | x 60/R |
| 0x51D157 | 0x51CDE0 decay [rbp+0x94] *= f per 30 Hz step | sqrt(f) per frame | f^(30/R) per update (f < 0 keeps sqrt's NaN) |
| 0x2F40B9 | 0x2F4020 blink bit (count w[rbx+2]) | 15 Hz | was 30 Hz at 120, 41 at 165, no blink at 144; now the count falls by 1 per 60 fps frame |
| 0x3749A2, 0x393D0D | 0x374950 slot counter [slot+0x6C] against [slot+0x24] | +1 per frame (2 per frame at 30 fps: the counter is in 1/60 s) | +1 per update; now once per 60 fps frame. 0x2EFA70 sets [slot+0x24] = 2 x edx (0x2EFAF3). Its callers pass constants (8, 0x18, 0x1E), except 0x3939B0, which passes 10 x B4; 0x393D0D sets that back to 20 |
| 0x3399C4 | 0x3399B0 byte timer [r15+0xB4] (B4 x 150) | 300 wraps to 44: 0.73 s | was 2.2 s at 90, 1.4 s at 144, 0.35 s at 165; now 44 R/60, which keeps the 60 fps wrap on purpose |
| 0x24BCF5 | 0x24B9B0 start delay w[rbx+0x364] (state 1, objects in lists 0x1F710F0[1..7]) | -2 per frame body | R/60 as fast (0x24B9B0 runs 7 times per body at any rate); now -2 only when FrameAdvance60() |
| 0x3A708D, 0x3A713D | 0x3A7050 fade word [[0x2F97348]+0x35A] -= cvttss2si(dt) | dt 1.0: -1 per call | dt below 1 truncated to 0: the fade never ended; now a fraction accumulator per site (not yet seen running in game) |
| 0x425BDC, 0x425C33, 0x425BFD, 0x425C0D, 0x425C50, 0x424154 | 0x4256E0 signed byte counters +0x456/+0x457 (inc per call, cap 90 B4, reset 30 B4, compares 3 B4 and 30 B4) | the 180 cap does not fit the byte: both wrap every 256 updates (4.3 s) | wrapped every 256 updates at R fps too, R/60 times as often (0x4256E0 runs per body: 7,668 calls at 60 against 15,466 at 120, `win-pg60.log`, `win-pg120.log`); now +1 per 60 fps frame with the 60 fps constants 180, 60, 6 and 60 |
| 0x3749A2 (flag-1), 0x32E049, 0x32E052 | 0x374950 slot counter (+2 per call on flag-1 frames) and 0x32E040's call of 0x32E070, reached from the loading handler 0x22B8C0 outside the drivers | 60 calls a second | every body (600 of 600 in loading at 120 fps); now 60 a second outside a driver (`Flag1Outside()`, driver depth tracked in the 0x250540/0x2507C0 wrappers). 0x32E070 in loading: about 67 a second at 60 fps, 138 at 120 before, 81 after; loading took 7.7, 7.8 and 7.5 s (`win-f1g-60.log`, `win-f1old-120.log`, `win-f1g-120.log`). Inside the loading handler alone it matches: 457 calls in 913 bodies at 120 fps and 462 in 462 at 60, all from 0x22BB08 with the flag set (`win-f1s-120.log`, `win-f1s-60.log`); the 81 included field bodies in the same 600-body windows |
| 0x2692C4, 0x2692FC | actor turn start 0x2690D0: turn-ramp length w[rec+0x60] = xmm2 / [0x1DFE0BC] in 0x2EC380, with xmm2 already in frames (speed [rec+0x58] is time-scaled) | 15 frames (save 011) | divided twice, so R^2: 63 frames at 120; now xmm2 = max(1, xmm2 x 60/R), 31 frames at 120 |
| 0x266166 | actor init 0x265FF0: default turn step pi/20 at rec+0x6C, without the time scale its setter 0x26AAD0 applies | pi/20 per frame | pi/20 per frame (R/60 as fast); now pi/20 x 60/R |
| 0x45C82A, 0x45C870, 0x45D19A, 0x45D1E0, 0x45DBAA, 0x45DBF0, 0x45E79E, 0x45E7DA, 0x45F51E, 0x45F55A; 0x526DD2, 0x528F4A | age-gated effect timers in 0x45C450, 0x45CDC0, 0x45D7D0, 0x45E3C0, 0x45F140 (countdowns reloaded with N x B4) and 0x526D80, 0x528F00 (counter x B4) | bodies run 60 a second after the age preamble 0x2F2530; B4 = 2 | B4 = round(R/30) at a 60 a second cadence: intervals R/60 as long (0x45C450 family) or firing R/60 as often (0x526D80); now B4 = 2 there (`par_age_b4_*`); the generated `fps_scale`/`fps_pre`/`fps_cscale` hooks on the same loads are dropped (`PARITY_OWNED` in `tools/gen_fps_scale_hooks.py`) |
| 0x442C6A, 0x40AA3A | 0x4428F0 path offset (x BC) and 0x40AA20 phase (BC x rate, only from 0x54B1F0), both age-gated | BC = 0.5 | offset and phase at 60/R; now BC = 0.5 there (`par_age_bc_*`) |
| 0x54B374, 0x54B379 | 0x54B1F0's call of 0x40FEF0 (pose oscillators 0x40FF30, 0x413C80) | oscillators step once per age frame | the `par_osc` 60/R scale, right under 0x40ACF0, slowed them to 60/R here; now off inside this call (`par_age_osc_*`) |
| 0x43F1B1, 0x43F1C2 | particle emitter 0x43EF40 (per body, dt 60/R): emits on even 1/60 s frames when time - last >= interval | one emission check per frame | R/60 calls of an even frame each emitted at interval 0; now the first call of each frame only, and last is stored as the whole frame (`par_emit_43ef40`) |

Flag-1 frames (`f_00250540`, `f_002507C0`): on 0x250540 frames with [0x1F82E18]+0x118 == 0, and on 0x2507C0 frames during a map jump in mode 1, the flag stays 1. Every 1EDDA0/1EDE80/1EDEC0 system then takes a whole 30 Hz step per update, which made them run R/60 times as fast as at 60. On those frames the driver now runs only on tick updates (60 a second). The 0x250582 tick add was already gated. `FFXII_NO_FLAG1_SKIP=1` turns this off. Code in the frame handlers outside the drivers still runs every body.

`FrameAdvance60()` is true on frame bodies where floor(g_frame_no x 60 / R) changes. All passes and sites in one body share it, and StepAt(g_frame_no) implies it.

In game (2026-11-28, `ffxii_recomp-parity2.exe`, `fight7-x.txt` from the Inner Ward save, 300 s each, `FFXII_SPEEDLOG=1`): at 120 fps 257 of 299 speed lines show 120 frames per 60 ticks (the rest 119 or 121), at 165 fps 230 show 165 (57 show 164); ticks reach 17,940 in both, with no fatal (`win-par2-120.log`, `win-par2-165.log`). The scripted stick bursts move the leader the same distance at 120, 165 and in the Comi run without the parity hooks: path 25.7, 24.0, 27.6 (120) and 27.1, 25.0, 28.0 (165) against 26.9, 24.8, 29.8 per three-line burst, with turn sums within 5%. The movie, blink, ramp and transition fixes were not timed on screen.

Checked and not changed:

- The five "+1.0 frame-time float" hooks of the first patch (0x2F3E60, 0x3A8C43, 0x46F26D, 0x4FF182, 0x33399A) are removed. Each site runs once per spawn: 0x2F3BC0's only caller is 0x441E71, 0x3A8AE0 allocates and initializes, and 0x4FF110's only caller is 0x3A810C. The +1.0 is one 1/60 s of age given while the world update 0x314020 runs ([0x22C2548] is set at 0x314047 and cleared at 0x31435D). The unpatched code is already consistent at R.
- Object-counter parity ([rbx+0x40]/[rbx+0x44] at 0x3A8950, 0x44CB85, 0x4503F5, 0x5246ED/0x524717): +0x40 is the integer age in 1/60 s (0x2F25E4) and the preamble 0x2F2530 returns 0 when the age has not advanced. So these bodies already run at most 60 times a second. Not a gap, assuming each check sits after the preamble's nonzero return. Settled 2026-12-03: the gated bodies are rate-correct by cadence, but the ones that also read B4 or BC mixed two clocks and are fixed (table above); 0x43F1B1 is not age-gated and was a gap (0x43EF40, fixed); 0x54B360 is in the gated body 0x54B1F0 (fixed). Details in `analysis/parity-open-sites.md`, "Age-gated effect bodies".

Still open:

1. 0x374950 slots: of the 0x2EFA70 and 0x375900 callers, only 0x228C70 and 0x3939B0 read B4, and 0x228C70 sends it to 0x227E20 instead. Callers that pass a duration through (0x280140, 0x2CC960, 0x2CC9C0) were checked one level up only. Settled 2026-11-29: 0x2CC960 and 0x2CC9C0 turn a millisecond argument into 30 Hz ticks (`imul 0x3C`, then x 0x10624DD3 >> 39, so ms x 60 / 2000) and pass it to the slot setter 0x2EFA70; of their 15 call sites, 4 pass the constant 200 ms and the rest a register with no read of 0x1DFE0B4-0x1DFE0C0 or 0x1F82E38 in the 0x200 bytes before the call, so the slot length does not depend on the frame rate, and the countdown in 0x374950 is rate-corrected by the 0x3749A2 hook. 0x280140 is a command switch that only forwards. 0x374950 is also called from the mode handlers 0x22B952 and 0x22BC74, outside the drivers.
2. **Unclassified 60 fps branches** (classified in `analysis/parity-open-sites.md`, 2026-11-28: no gap confirmed; 0x253D8F settled OK and 0x40AF1D fixed (pose oscillators) since; the 0x3E2F30 ramp setter is rate-correct, and its turn-length input was fixed at 0x2692C4/0x2692FC): 0x24BDBD, 0x258C36, 0x25DFCA, 0x2A7CAF, 0x2A990D, 0x33277F, 0x37726E, 0x37D451 (a 0.5 frame offset), 0x3D9171, 0x3D96B9, 0x46E9C4/0x46EBA3/0x46ED3B, 0x442C59 (frame snapped to even); and on 0x1EDE70: 0x253D8F, 0x3E286C/0x3E2948 (sign flip), 0x3E2F9C/0x3E3061/0x3E32E6 (+0x3C = 1), 0x40AF1D. All have a final verdict in `analysis/parity-open-sites.md`, "Status of every site" (2026-12-03); 0x442C59's BC scale at 0x442C6A was a gap and is fixed.
3. **Whole-P sites at 144/165** (read 2026-11-28): 0x26C330 (one-time delay B4 + edx x R/30), 0x26C1B2 (a threshold compare), 0x2F18DC (a progress ratio), 0x472B00/37/6E (a table look-back by one 30 Hz step) and 0x422457 (a counter that starts at B4 and fires at 11 x B4, which the 0x422481 hook rescales, so the interval is 10 x R/30 within a frame) are one-time or within one frame. None repeats a P-long period, so none is a rate error.
4. 0x425BC8's signed byte cap (B4 x 90): fixed 2026-11-28 (`par_bytectr_4256e0`, table above).
5. Flag-1 frames outside the two drivers (census 2026-11-28, `analysis/parity-open-sites.md`, "Flag-1 census"): fixed for 0x374950 and 0x32E040 in the loading handler; the boot handler 0x22B6E0 is fixed too (its driver 0x250730 runs only on tick updates, 2026-11-29); the blink 0x2F4020 has a fix that no run has reached. Nothing in this item is left open.

## Flip-model swap chain (2026-12-16)
The game creates a windowed blit-model swap chain with one buffer. SwARc 0069 turns it into
FLIP_DISCARD with two buffers and, when `IDXGIFactory5` reports tearing support, ALLOW_TEARING, so
a VSync-off window presents at once instead of waiting on the compositor. Only formats 28, 87, 10 and
24 with one sample are converted; if creation fails the game's own description is used.
ResizeBuffers keeps the count and flags. Present adds DXGI_PRESENT_ALLOW_TEARING only for interval
0 on a windowed tearing chain. `FFXII_FLIP=0` keeps the game's swap chain. Verified: D3D11 c6661
(log `flip model: FLIP_DISCARD, 2 buffers, tearing on`), VSync off with interpolation, sharpening
and the FPS overlay c6662 (120.1 fps shown, frame correct), Vulkan c6663, `FFXII_FLIP=0` c6664;
0 FATAL.

## Live rate switch (2026-12-18)

Config > Graphics Settings > Frame Rate Limit now applies at once, and the dev port takes `fps [R]` (`ffxii-dev fps 120`; 30, or 60 to 1000, not saved). `--fps` and the ini still pick the start rate. `ffxii::frame_rate::RequestRate` (`src/frame_rate.h`) stores the request; the frame body 0x22A580 applies it at its start, on a body that is not a catch-up repeat (`kFrameRepeat` 0), so nothing of the game is mid-update. `ApplyRate` then:

1. writes FrameLimit (+0x48) as the game reads it (1 for 60 and up, 0 for 30) and sets the frame globals: flag 0x1F82E38, B4 = round(R/30), B8 = R/30, BC = 30/R (30 fps: 0, 1, 1.0, 1.0);
2. converts the 30 fps tables when crossing 30 <-> 60+: 0x33F020 (60 path of 0x1EDDC0) rewrites tables in .data in place and cannot be undone by arithmetic, so the first conversion is recorded byte by byte (22,274 bytes between 0x1F20530 and 0x1F264AC) and later switches swap each byte that still holds the other rate's value; bytes the game changed since are kept and counted in the log;
3. reruns the derived setters of 0x1EDDC0 with the new globals: 0x32AE70 (decay), 0x3333D0 (0x2EC0F90), 0x337A00 (0x2EC0F80/84) and 0x2BDA90 (table 0x209E610). Before this change the boot path ran them with B4 = 2 and only then raised B4, so above 60 fps those values stayed at their 60 fps settings; the boot path now reruns them too;
4. re-bases the phase helpers (`TickAt`, `StepAt`, `FrameAdvance60`, driver update counters and the 0x22A580 pacing clock) to the switch frame, so the first tick update falls on the first body at the new rate.

The pad hooks (0x35FCA0, 0x35FF90, 0x36FDF0) are now installed at every rate; 0x36FDF0 had been installed only when the start rate was above 60. It is installed XMM-safe.

Not handled: frame counts the scale hooks set before the switch keep their old-rate length until they end (an effect started at 240 fps lasts twice as long after a drop to 120; one started at 60 ends early after a raise), as the 2026-11-29 survey above expected. `--interp` is not turned on or off by a live switch. The retail help line for the row is "Set a frame rate limit." and never mentioned the next start; it is unchanged.

Verified (exe from this branch, hidden and muted, 800x600 low settings, `FFXII_SPEEDLOG=1`, save 029 via `--quick`):

- Save's own field map (0x215), started at 60: 60 -> 120 -> 165 -> 30 -> 60. 60 held 58-60 fps at 60.0 ticks/s; 120 reached 102-115 fps at 59.1-60.1 ticks/s; 165 reached 108-119 fps at 58.8-59.6 ticks/s and then fell to 36-55 fps with 26-35 ticks/s while the GPU was 88% busy with other work; 30 held 28-29 fps at 59.4-60.0 ticks/s (one 14 fps second); back at 60 it held 59.7-59.9 fps at 59.9-60.1 ticks/s. No FATAL (`lanes/live-fps-run/run4-live-215-golmore.log`).
- Started at 30 in Golmore (0x1BF:2), the first 30 -> 60 switch ran 0x33F020 at run time and held 55-58 fps at 59-60 ticks/s (`run1-live-from30.log`).

Not verified: a battle. Golmore, the map with foes, ran 9-21 fps at every rate (30 included) during the test, and the same map also falls from about 117 to 4-13 fps a few seconds after reaching the field at 120 fps with the unchanged base exe started at `--fps 120` (`run3-boot120-base.log`), so it says nothing about the switch. Below the cap the game slows instead of catching up (ticks/s follow fps), as before.

## Match Screen (2026-12-22)

Match Screen is the default frame rate: the game updates once per refresh of the screen its window is on. It is a choice on the Frame Rate Limit row, `Auto` in the launcher, `--fps screen`, `FrameRate = screen` in the ini and `ffxii-dev fps screen`. A saved number or `--fps N` still wins.

- **Rate.** `screen_rate::RateFor(hz)` (`src/screen_rate.h`) is the refresh rate up to 240, else its largest whole division at or below 240 (360 Hz gives 180). It is never below 60. A watcher follows the window to another screen, or a changed refresh rate, and requests the new rate live.
- **Slow PCs.** Above 60 fps the game must run that many updates a second, or it plays in slow motion. `screen_rate::SlowGuard` counts updates; after three seconds in a row under 92% of full speed the rate drops to the next division of the target that the PC managed (144, 72, 60). The full rate is tried again at the next area load. A fixed rate above 60 is protected the same way. The log line is `[frame_rate] too slow: ...`.
- **Interpolation.** Frame Interpolation applies at 60 fps or less, so it is off on a faster screen.
- **Tests.** `FFXII_SCREEN_RATE=<hz>` stands in for the screen. `FFXII_BACKGROUND` runs stay at 60 fps with the guard off unless it is set. `screen_rate_test` covers the divisions and the guard.
