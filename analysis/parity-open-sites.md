# Parity: classification of the open 60 fps branch sites (2026-11-28, static reading)

Covers "Still open" item 2 of `frame-timing.md`, "Parity sites". Method: capstone
disassembly of `x64/FFXII_TZA.exe` (image base 0x120000, absolute VAs), reading
the containing function and, where needed, its callers and callees. Nothing was
run. "Read" means seen in the disassembly; "inferred" means concluded from it.

Reminders: 0x1EDDA0 returns 0 on the 60 fps branch (so `test eax,eax; je` or
`jne` over it picks 60 fps when eax is 0). 0x1EDE70 is a plain load of the 60 fps
flag 0x1F82E38 (read), so its callers take the 60 fps branch on every update,
unlike 0x1EDDA0, which also depends on the 30 Hz step flag.

Result: no confirmed GAP. 14 sites are OK, 7 are UNSURE (the sign-flip and
"+0x3C = 1" setters, 0x253D8F and 0x40AF1D).

## Table

| Site | Function | 60 fps branch vs 30 fps branch | Verdict |
|---|---|---|---|
| 0x24BDBD | 0x24B9B0 (effect/state update, one case) | 60: always decrements nibble (bits 4-7) of w[rbx+0x378] and sets state [rbx+0x370] = 1. 30: decrements only if the nibble is nonzero | OK |
| 0x258C36 | 0x258B90 (called from the field handler 0x22A770 at 0x22A921, 0x22AC27, 0x22ADBA) | 60: copies a 0x1C0-byte block to a snapshot buffer after calling 0x3D9150. 30: no copy | OK |
| 0x25DFCA | 0x25DF00 (per-entity command step loop) | 60: if byte [rsi+0x16] is set, clears it and (when 0x1ED180 is 0) ends this pass. 30: clears it and continues | OK (inferred) |
| 0x2A7CAF | 0x2A7C70 (color fade setter) | 60: zeroes the start color [rbx+0x20] when no fade is running. 30: keeps the current color | OK |
| 0x2A990D | 0x2A8C50 (tail of an entity state switch) | 60: sets flag [rsi+0xC0] = 1. 30: sets state byte [rsi+0xB0] = 1 | OK |
| 0x33277F | 0x332750 (timeline updater, dt in xmm1) | 60: when pending word [rdi+0x290] was set (and 0x250000 returns 0), clears it and returns 1 without updating. 30: updates | OK |
| 0x37726E | 0x377230 (list loop, called from 0x22B268 and 0x22B940) | 60: skips an entry whose w[+0x224] is nonzero. 30: processes it | OK (inferred) |
| 0x37D451 | 0x37D1F0 (curve evaluator, time t in xmm2) | 60: end test is `t - 0.5 > end`. 30: `t - 0 > end` | OK |
| 0x3D9171 | 0x3D9150 (camera apply) | 60: asks 0x1EDAD0 first and skips applying when it returns nonzero. 30: applies | OK (inferred) |
| 0x3D96B9 | 0x3D92C0 (camera start) | 60: switches the double-buffer index [rbx+0x330] = edi at once. 30: leaves it | OK |
| 0x46E9C4 | 0x46E990 (sound timeline, dt in xmm1) | same pending-word early return as 0x33277F (word [rbx+0x160]) | OK |
| 0x46EBA3 | 0x46E990 | 60: track state byte = 3. 30: calls 0x2DF680 and sets state 2 | OK |
| 0x46ED3B | 0x46E990 | 60: threshold `time > start + 1.0`. 30: `time > start` | OK |
| 0x442C59 | 0x4428F0 (emitter position from a path) | 60: samples path 0x430B90 at `age & ~1`, then interpolates with 0x3A2B20. 30: samples at `age` | OK (inferred) |
| 0x253D8F | 0x253C70 (pad button handler) | 60: if latch dword 0x209E5B4 is nonzero, clears it and skips the button-combo tests this call. 30: tests them | UNSURE |
| 0x3E286C, 0x3E2948 | 0x3E2810, 0x3E28F0 (ramp setters) | 60: stores -duration instead of +duration at [obj+0x2C] | UNSURE |
| 0x3E2F9C, 0x3E3061, 0x3E32E6 | 0x3E2F30, 0x3E2FD0, 0x3E3200 (ramp setters) | 60: also sets dword [obj+0x3C] = 1 | UNSURE |
| 0x40AF1D | 0x40ACF0 (per-entry list updater) | 60: asks 0x1EDCD0 about the current area and takes the 0x40AFE3 path when it says 0. 30: always takes 0x40B06F | UNSURE |

## Why the OK sites are OK

Most of these are not time steps at all. They choose a value or code path once
per event, and the choice does not accumulate over calls.

- 0x24BDBD (read plus inference). The decrement is followed by `[rbx+0x370] = 1`
  (0x24BDED), which moves the state machine off this case, so it runs once per
  entry into the state, not once per call. The 30 fps branch only differs by
  waiting while the nibble is 0. The containing function 0x24B9B0 steps its
  timelines with dt = 2 x [0x1DFE0BC] on the 60 fps branch (0x24BBE9 to 0x24BC16,
  read), and the recomp sets that global to 30/R, so dt there is already 60/R
  ticks.
- 0x258C36 (read). The 60 fps branch only copies a block of input state into a
  snapshot buffer. A copy repeated R/60 times a second changes nothing.
- 0x25DFCA (read, inferred). The byte at [rsi+0x16] is set to 1 at 0x25E127 (the
  fall-through for unknown states). On the next call the 60 fps branch clears it
  and may end that pass. That is a delay of one call, 1/R s instead of 1/60 s,
  with no counter that runs ahead. The step loop at 0x25DFA0 is already gated by
  0x1EDE80 (0x25DFA9), which is hooked.
- 0x2A7CAF, 0x2A990D, 0x3D96B9, 0x46EBA3 (read). One-shot setters or state
  assignments. Each writes a constant or a value derived from existing fields.
- 0x33277F, 0x46E9C4, 0x37726E. The same "pending word" pattern appears in
  0x2F2530 (0x2F2550 to 0x2F2570, read): a nonzero word means the entry was just
  reset, `0x250000() == 0` clears it, and on the 60 fps branch that one call is
  skipped. It happens once per set, not once per time unit. For 0x37726E the
  word is the same w[+0x224] that 0x2F2530 clears, so skipping the entry for that
  one call is the same one-shot skip (inferred). This does not say whether the
  per-entry work in 0x377230 itself runs per frame body at R fps; that is outside
  this site.
- 0x37D451 and 0x46ED3B (read). Fixed offsets in the same units as the time
  value they are compared against: 0.5 for the curve end (constant at 0x1CEBB70,
  read from the file) and 1.0 for the sound timeline start (constant at 0x187CED8
  + rip, value 1.0, read). The time value in 0x46E990 is advanced by the dt that
  0x24B9B0 passes (60/R ticks, see above), so the offset is a fixed amount of
  game time and does not scale with R. For 0x37D451 the caller 0x3DD06B takes
  the time from a record field ([rbx+4]); I did not trace who advances it, so
  that verdict assumes the same unit.
- 0x3D9171 (inferred). 0x1EDAD0 is a lookup keyed on a few record fields and the
  area (it calls 0x1EC560 and an import, read); it returns a boolean, not a
  time. The rest of 0x3D9150 re-applies already computed camera data every call.
- 0x442C59 (inferred). The sample point is a function of the integer age
  [rbx+0x44] only, so repeating the call at higher rates gives the same position.
  I assumed +0x44 is the 1/60 s integer age, as +0x40 is in 0x2F25E4; not
  verified for this object.

## UNSURE sites

**0x3E286C and 0x3E2948 (sign flip).** Setters 0x3E2810 and 0x3E28F0 read
`1.0 / max(duration, min)` into xmm7, store `xor sign(duration)` into
[obj+0x2C] on the 60 fps branch (a negative duration means "60 fps units"), and
store `(target - current) x 1/duration` into [obj+0x1C] and [obj+0x20]
(read). They run once per script command, so the setters themselves are not
rate-sensitive. The error would be in whatever steps the ramp: if it treats a
negative [obj+0x2C] as "decrement by 1 per call", it runs R/60 times as fast.
I could not find the consumer: instruction scans for readers of +0x2C, +0x3C,
+0x70, +0x74 in 0x3E1C50..0x3F3D76 found only the save/load serializer 0x3E1C50
and unrelated functions. What would settle it: find the readers of
[obj+0x2C] (objects come from the 0x20E600 lookup, ids from the setters'
callers at 0x3E3B14/0x3E3B33) or log a ramp's step count per second at 60 and
120 fps. If a reader decrements per call, the fix is the existing pattern, gating
that decrement on `FrameAdvance60()`.

**0x3E2F9C, 0x3E3061, 0x3E32E6 (+0x3C = 1).** Setters 0x3E2F30, 0x3E2FD0 and
0x3E3200 start a ramp: [obj+0x88] = 1 (active), [obj+0x70] = 0 (progress), and
[obj+0x74] = 1/duration (a per-step increment), then on the 60 fps branch also
[obj+0x3C] = 1 (read). The same consumer question applies: if progress +=
[obj+0x74] runs once per call, ramps finish in 60/R of their 60 fps length at
R fps. The flag +0x3C = 1 probably tells the consumer "per-frame units", which
makes a missing rate scale there the likely bug (inferred, not read). Settle it
by finding the code that adds [obj+0x74] to [obj+0x70] and checking whether it
multiplies by [0x1DFE0BC] or runs on `FrameAdvance60()`. If it does neither,
hook that add (scale the increment by 60/R, or gate on `FrameAdvance60()`).

**0x253D8F.** In 0x253C70, the only references to the latch dword at 0x209E5B4
are 0x253D82 (compare), 0x253D98 (clear), 0x253E45 and 0x253E5D (set) (all
within this function, scanned over the whole text section, read). When the latch is
set, the 60 fps branch clears it and skips the button-combo tests for that call;
the 30 fps branch keeps testing. That is a one-call debounce after an action. At
R fps the debounce is one call, 1/R s, and the buttons stay down for the same
real time, so the combo could trigger again in a different number of calls than
at 60 if the tests are level-triggered (button held) rather than edge-triggered.
What would settle it: whether ebp/r14 (the button words) are edge or level, or a
counter on how many times the latch is set per button press at 60 versus 120.

**0x40AF1D.** In 0x40ACF0 the 60 fps flag (0x1EDE70) sends each list entry down
a path that, when 0x1EDCD0 returns 0, runs 0x40FF30, 0x413C80 and 0x411650
(entry updates) and then 0x416FB0. When 0x1EDCD0 returns 1, or on the 30 fps
branch, the shorter 0x40B06F path runs. 0x1EDCD0 checks the current area id
against a table (0x6DC, 0x190, 0x294, ... 0xE1) or a name lookup, so it is an
area whitelist, not a timer (read). I did not read 0x40FF30, 0x413C80, 0x411650
or 0x416FB0, which decide whether this is a per-call counter. What would settle
it: read those four callees for counters and per-call increments, and find how
often 0x40ACF0 is called (per frame body or per tick).

## Noticed, not classified

- 0x24BCE2..0x24BD00 in 0x24B9B0: `w[rbx+0x364] -= 2` (floors at 0), with no
  0x1EDDA0 test around it (read). It looks like a 30 Hz countdown in 1/60 s
  units. If 0x24B9B0 runs once per frame body at R fps, it counts R/30 times
  as fast as at 60. Not on the task list; check who sets +0x364 and the
  caller frequency before treating it as a gap.
- 0x377230 runs per entry on every call; the early-out above only covers the
  pending-word case. Whether 0x377230 runs on every frame body (from 0x22B268
  and 0x22B940, outside the drivers) was not checked here.

## Runtime call counts (2026-11-28, lead)

Luau counter mod (`A:/AI/ffxii-win/lab/countmods/parcount`), `fight7-x.txt` from the Inner Ward save, 300 s each, calls per 600 frame bodies (the clock is 0x24B9B0, which runs 7 times per body):

| Function | 60 fps (`win-pd60.log`) | 120 fps (`win-pe120.log`) | Runs per |
|---|---|---|---|
| 0x24B9B0 | 4,200 | 4,200 | frame body (one call per object list 1-7) |
| 0x3703A0 -> 0x3DFFE0 | 2,400 | 2,400 | frame body (4 per body) |
| 0x40ACF0 | 1,200 | 1,200 | frame body (2 per body) |
| 0x40ED80 | 0 | 0 | not reached in this script |
| 0x377230 | 600 | 600 | frame body |
| 0x253C70 | 600 | 600 | frame body |
| 0x3E2810, 0x3E28F0, 0x3E2F30, 0x3E2FD0, 0x3E3200 | 0 | 0 | not reached (`win-pc60.log`) |

So every UNSURE site whose function was reached runs R times a second at R fps: any per-call counter in 0x40ACF0's path, 0x253C70 (the 0x253D8F debounce) or 0x377230 runs R/60 times as fast as at 60 fps. The 0x3E2xxx ramp setters did not run in this script.

Fixed: 0x24BCE2's start delay `w[rbx+0x364] -= 2` (0x24BCF5), `par_delay_24b9b0`: it now subtracts only on bodies that start a 1/60 s frame (`ffxii_recomp-par3.exe`, no fatal at 60 and 120 fps, 120 fps presented).

Gotcha: a mod hook on the frame body 0x22A580 (a `replace` function whose wrapper paces the game thread) broke 120 fps: the run presented 60 fps with two driver calls per frame, and callees of the field path were never reached (`win-pd120.log`, `win-pc120.log`). Not investigated; hook something else as a frame clock.
