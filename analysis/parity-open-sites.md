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
"+0x3C = 1" setters, 0x253D8F and 0x40AF1D). That was the first pass; every
site has a final verdict in "Status of every site" at the end (2026-12-03).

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
| 0x442C59 | 0x4428F0 (emitter position from a path) | 60: samples path 0x430B90 at `age & ~1`, then interpolates with 0x3A2B20. 30: samples at `age` | branch OK; the BC scale after it (0x442C6A) was a GAP, fixed 2026-12-03 (see "Age-gated effect bodies") |
| 0x253D8F | 0x253C70 (pad button handler) | 60: if latch dword 0x209E5B4 is nonzero, clears it and skips the button-combo tests this call. 30: tests them | OK (settled 2026-11-29, see below) |
| 0x3E286C, 0x3E2948 | 0x3E2810, 0x3E28F0 (ramp setters) | 60: stores -duration instead of +duration at [obj+0x2C] | fixed 2026-11-28, completed and checked in game 2026-11-29 (see below) |
| 0x3E2F9C, 0x3E3061, 0x3E32E6 | 0x3E2F30, 0x3E2FD0, 0x3E3200 (ramp setters) | 60: also sets dword [obj+0x3C] = 1 | OK (settled 2026-11-28, see below) |
| 0x40AF1D | 0x40ACF0 (per-entry list updater) | 60: asks 0x1EDCD0 about the current area and takes the 0x40AFE3 path when it says 0. 30: always takes 0x40B06F | OK (pose oscillators fixed 2026-11-28, see below) |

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

Settled for 0x3E2F30 (2026-11-28, save 011, Luau probes `rampdur`/`rampsrc*` in
`A:/AI/ffxii-win/lab/countmods8`). The consumer is 0x5131C0 (adds at 0x51324F and
0x514685): `+0x70 += +0x74`, and when +0x3C is set it clears it and multiplies
that first step by [0x1DFE0B8]. It runs 5 times per frame body at both 60 and
120 fps (6,000 calls per 1,200 bodies). The only caller seen is 0x3E3340, which
passes duration = max([0x1DFE0B8] x [obj+0x18], x), so the duration is in
frames at the current rate (30 at 60 fps, 60 at 120) and the ramp takes the
same wall time; the B8 first step matches too. The other max term x was not
OK: it is w[rec+0x60], passed on by 0x2EC3F0 (tail jump from 0x2EBF7A) to
0x2E79A0. A hardware watch found its only writer in this scene: 0x2EC380
stores xmm2 / [0x1DFE0BC], called from the actor turn start 0x2690D0
(0x2692C7, 0x2692FF) with xmm2 = max(1, |delta| / [rec+0x58] x [obj+0x98 or
0x9C]). [rec+0x58] already carries the time scale (pi/40 at 60 fps, pi/80 at
120), so xmm2 is in frames and the second division made the length grow with
R^2: 15 frames at 60 fps, 63 at 120 (0.25 s against 0.53 s). Fix:
`par_turn_2690d0` at 0x2692C4 and 0x2692FC passes max(1, xmm2 x 60/R); in
`win-rturn2120.log` xmm2 is 7.95 at both rates, so the length is 31 frames at
120 against 15 at 60. Also fixed in passing: actor init 0x265FF0 stores the
default turn step pi/20 at rec+0x6C (0x26615B) without the time scale, while
its setter 0x26AAD0 multiplies by [0x1DFE0BC]; `par_turn_266166` scales the
default by 60/R. The 0x2EBF63 store (|delta| / [rec+0x6C]) did not run in this
scene. The other 13 callers of 0x2EC380 pass constants (0x263328, 0x263361),
zero, or event-script arguments popped by 0x267DB0 (0x351800, 0x351D35,
0x357B3A; 0x343FC5 an integer), which are in 30 Hz ticks, so one division is
right there. All 8 `divss x, [0x1DFE0BC]` sites in the exe were read for the
same double scaling: 0x2EC3A4 is this one; 0x26C33B, 0x2E85F6, 0x2E8B96,
0x2ED336, 0x3E9505 and 0x3E96C7 convert integer or argument times in 30 Hz
ticks; 0x359016 divides a per-frame position change (0x3A1920 distance) by the
time scale, which gives a rate-independent per-tick speed. The direct call 0x3E39C7 was never reached; 0x3E2FD0 and 0x3E3200 are
still unreached.

**0x253D8F (first read 2026-11-28; settled OK 2026-11-29, see "Ramps completed" and the pad sections below).** In 0x253C70, the only references to the latch dword at 0x209E5B4
are 0x253D82 (compare), 0x253D98 (clear), 0x253E45 and 0x253E5D (set) (all
within this function, scanned over the whole text section, read). When the latch is
set, the 60 fps branch clears it and skips the button-combo tests for that call;
the 30 fps branch keeps testing. That is a one-call debounce after an action. At
R fps the debounce is one call, 1/R s, and the buttons stay down for the same
real time, so the combo could trigger again in a different number of calls than
at 60 if the tests are level-triggered (button held) rather than edge-triggered.
What would settle it: whether ebp/r14 (the button words) are edge or level, or a
counter on how many times the latch is set per button press at 60 versus 120.

**0x40AF1D (first read 2026-11-28; settled OK, see "Lead review of the per-body follow-up": both phases are time-scaled, the entry progress writers are setup copies, and sibling 0x40AA20 is time-scaled too).** In 0x40ACF0 the 60 fps flag (0x1EDE70) sends each list entry down
a path that, when 0x1EDCD0 returns 0, runs 0x40FF30, 0x413C80 and 0x411650
(entry updates) and then 0x416FB0. When 0x1EDCD0 returns 1, or on the 30 fps
branch, the shorter 0x40B06F path runs. 0x1EDCD0 checks the current area id
against a table (0x6DC, 0x190, 0x294, ... 0xE1) or a name lookup, so it is an
area whitelist, not a timer (read). I did not read 0x40FF30, 0x413C80, 0x411650
or 0x416FB0, which decide whether this is a per-call counter. What would settle
it: read those four callees for counters and per-call increments, and find how
often 0x40ACF0 is called (per frame body or per tick).

## Noticed, not classified

Both resolved: 0x24BCE2 is fixed (`par_delay_24b9b0`), and 0x377230 is OK (section 3 of the per-body follow-up; 0x465690 only scanned). See "Status of every site" at the end.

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

Gotcha (fixed 2026-11-28): a mod hook on the frame body 0x22A580 (a `replace` function whose wrapper paces the game thread) broke 120 fps: the run presented 60 fps with two driver calls per frame, and callees of the field path were never reached (`win-pd120.log`, `win-pc120.log`). Cause: the entry-hook check sits in `f_0022A580_lifted`, and the trampoline the hook got as its original called the table entry, which is the wrapper, so pacing and the frame count ran twice. SwARc 0f9114f (patch 0039) gives the trampoline the lifted body of replaced functions (`kLiftedBodies`). With it, a hook on 0x22A580 at 120 fps sees 600 calls per 4,200 calls of 0x24B9B0 and the run holds 119.9 fps at 60 ticks/s (`win-tramp120.log`).

## Per-body follow-up (2026-11-28, static reading)

Basis: the runtime counts above (0x40ACF0, 0x253C70 and 0x377230 run on every
frame body, so R times a second). Same method as before: capstone disassembly
of the exe, plus scans of the whole text section for stores to a given field
offset. "Read" is disassembly I looked at; "scan" is a search over all
functions that I did not read line by line.

### 1. 0x40ACF0: GAP (phase accumulators in its own body)

0x40ACF0 is the per-object update that 0x3DFFE0 tail-jumps to (0x3E00A9) after
0x40EE70. It is called twice per body, once per object. Two phases accumulate
in the object itself, once per call, with no dt (all read):

| Phase | Instructions | What it does per call |
|---|---|---|
| float [rdi+0x30] | 0x40ADCA `movss xmm0,1.0`, 0x40ADD2 `mulss xmm0,[rdi+0x34]`, 0x40ADD7 `addss xmm0,[rdi+0x30]`, store at 0x40ADDF | adds 1.0 x rate [rdi+0x34]; wraps at 2 pi (constant 6.28318 loaded at 0x40ADB7); gated by byte [rdi+0x3e] |
| float [rdi+0x20] | 0x40AE57 `movss xmm0,1.0`, 0x40AE5F `mulss xmm0,[rdi+0x24]`, 0x40AE64 `addss xmm0,[rdi+0x20]`, store at 0x40AE6C | same, with rate [rdi+0x24]; gated by the global byte compared at 0x40AE4E |

On each wrap the code sets bit 2 (or 1) of [rdi+0x3f] and re-rolls the rate with
the random function 0x3D8E50 (0x40ADF3..0x40AE49, 0x40AE80..0x40AEBC). The two
phases feed the geometry builders 0x40FF30 (reads [rdi+0x20] at 0x410038 and
[rdi+0x30] at 0x410251), 0x413C80 and 0x411650. So an object's wobble or sway
runs R/60 times as fast at R fps, and its random re-rolls come R/60 times as
often. The constant is exactly 1.0 per call, so it is a 60 fps frame step, not
a 30 Hz one (no 0x1EDDA0 test here).

Fix, in the style of the existing hooks: scale the step by 60/R.
- Hook 0x40ADD2: `xmm0 *= 60/R` (xmm0 holds the 1.0 loaded at 0x40ADCA).
- Hook 0x40AE5F: the same (xmm0 holds the 1.0 loaded at 0x40AE57).
Gating on `FrameAdvance60()` would also work, but the scale keeps the motion
smooth. The wrap tests (`comiss` against 2 pi) already handle a fractional phase.

Same pattern, found by searching for `addss [reg+0x20]` after `1.0 x [reg+0x24]`:
0x40AA20 (hook at 0x40AA3A for the same scale), called from 0x54B339 and
0x54B34E. It is not in the runtime counts, and I did not check how often it runs.

Callees (0x40FF30, 0x413C80, 0x411650, 0x416FB0, plus 0x416AD0, 0x413340,
0x415EE0, 0x40B780, 0x40DBB0, 0x46FAE0, 0x1ED0D0): no per-call counter found.
- Scan of every store with an object or entry base register (not rsp, rbp, rip):
  the only object-field writes are flag bits ([rdi+0x3e], [rdi+0x3f] in
  0x40FF30 at 0x41023F/0x410243 and in 0x40DBB0) and vertex or snapshot data
  (stores at 16-byte-aligned offsets). No `inc`, `add` or `sub` of a memory
  field, and no float accumulate-to-memory, outside 0x40ACF0's two phases. The
  scan is not an instruction-by-instruction read of those 2 KB functions.
- 0x46FAE0 is a table lookup (index = progress x table size), stateless (read).
- 0x416FB0 blends two vertex sets with a constant weight from 0x1ED0D0, which
  returns 0 or a constant depending on an area-name lookup (read), not time.
- 0x40EE70 (called by 0x3DFFE0 on every call) adds 0x10 to the high nibble of
  [obj+0x3f], a 4-bit call counter. 0x40AFE3 tests its low bit (`test [rdi+0x3f],
  0x10`). So on the 60 fps branch, outside areas that 0x1EDCD0 whitelists, the
  mesh is rebuilt and snapshotted (0x415EE0) on even calls and blended
  (0x416FB0) on odd calls. At R fps that alternation gives R/2 rebuilds a
  second. The rebuild depends only on the phases above, so once they are scaled
  this is visual only: OK (inferred from the control flow, not observed).
- The per-entry progress [rbx+0x20] is only read in this loop (0x40B0B7). I did
  not find which code advances it (a scan shows stores at 0x3F36AC, 0x41B303 and
  0x41D1EF, not read). If it advances once per call it is a second gap of the
  same kind. UNSURE until that writer is read.

Verdict for 0x40AF1D: GAP in the containing function, via 0x40ADD2 and
0x40AE5F. The 60 fps branch at 0x40AF1D itself only selects the mesh-update
path and is not a rate error.

### 2. 0x253C70 / 0x253D8F: OK

Edge-triggered (read, plus a scan of the pad words). The words it tests are
[0x2F97368] (ebp, button state) and [0x2F9736A] (r14, pressed mask). The combos
compare both against the same value (0x253D61..0x253D6C and 0x253DEC..0x253DFE:
`ebp == X and r14 == X`), so a held button alone does not fire. The pressed
word is cleared inside the function at 0x253F70, 0x253FE9, 0x2540C5, 0x25415F
and 0x2541BC (`mov word [0x2F9736A], 0`), so a press is consumed once, however
many bodies pass.

The latch 0x209E5B4 (0x253D82, 0x253D98, 0x253E45, 0x253E5D) is read and
written only in this function (scan). On the 60 fps branch it makes the call
after an action skip the combo tests once. With the press already consumed and
edge-based, one skipped call behaves the same at 60 and R fps.

Per-call counters in 0x253C70 (every `inc`, `dec`, `add`, `sub` in its 0x63E
bytes): none on memory. The counter-like items are `dec al` at 0x253E8E (on a
loaded byte, then compared) and the loop indexes at 0x25409C and 0x2540A3. Its
callees (0x2B6260, 0x2E1B10, 0x3BFDF0 and others) were not read.

### 3. 0x377230: OK (scan-based)

Per entry it calls 0x2F3860 (stores the entry pointer, tail-jumps to 0x24ED80),
0x24C060, 0x24D4E0 and 0x24D770, then dispatches on the entry type to 0x46EDD0,
0x465690, 0x47BD30, 0x464BD0 or 0x4640A0, after setting a dirty bit in
[rbx+0x232], [+0x238], [+0x23C] or [+0x248] (read, 0x3772D1..0x377336).
- Scan of stores with a non-stack, non-rip base in the five handlers and the
  four helpers: no integer or float counter. 0x47BD30 clears a word, 0x4640A0
  initializes a transition record, and 0x464BD0 runs its body only when bit 0 of
  [rcx+0x23C] is set and clears it first (0x464BEF..0x464C33): event-driven.
- One multiply in place at 0x464D24 (`[rdi+0x2C] = [rdi+0x2C] x byte x 0.0078`)
  sits inside that event-driven body, and 0x464E92 zeroes the field after it, so
  it is a one-shot scale, not a decay per call (inferred).
- 0x465690 (0x614 bytes) was only scanned, not read in full.

Nothing found that runs R/60 times as fast beyond what the entries' own
handlers do.

### 4. 0x24B9B0: divider confirmed; one GAP and one unknown outside the 0x1EDDA0 tests

**Divider (0x24BBC0..0x24BBDD, read).** With N = b[rbx+0x366] nonzero, each call
increments b[rbx+0x367] and returns early (`jbe 0x24BE4B`) while the counter is
<= N; on the next call it resets the counter and runs the timeline step. So the
step runs every N+1 calls. The step passes dt = 2 x [0x1DFE0BC] = 60/R to
0x3A7050 once per executed step, and skipped calls add nothing. The timeline
therefore advances 60/R ticks per N+1 frames, which is 60/(N+1) ticks a second
at every R: the same 1/(N+1) speed as at 60 fps. So the divider is correct,
provided it means "slow down by N+1" (the arithmetic is read; the meaning is
inferred). No code in the exe writes +0x366 or +0x367 except the divider's own
counter (scan), so they come from object initialization or data. 0x258B90 reads
both (0x258BFA, 0x258C05).

**GAP: integer countdown by trunc(dt) in 0x3A7050.** 0x24BC16 and 0x24BE28 call
0x3A7050 with dt in xmm0. At 0x3A7089 and again at 0x3A7139 it runs
`cvttss2si eax, xmm6` and `sub word [rcx+0x35A], ax` (read). At 60 fps dt is 1.0,
so the counter drops by 1 per call. At R > 60, dt = 60/R < 1 and `cvttss2si`
gives 0, so the counter never decrements. The two blocks are guarded by bits
0x1000 and 0x2000 of w[mgr+0x368]. When the counter reaches 0 they run the
per-slot finish calls 0x3334B0 / 0x333740 and clear the bit. With the counter
frozen those fades never finish and the flag stays set, which is worse than a
speed error. It is the same family as the `2 / [0x1DFE0B4]` truncation fixed by
the `fps_div` hooks. It runs on every call of 0x24B9B0, which is reached at both
rates (4,200 per 600 bodies). I did not see bits 0x1000 or 0x2000 set in
practice, so whether normal play sets them is unknown.
Fix: hook 0x3A7089 and 0x3A7139 and set eax = `FrameAdvance60() ? 1 : 0` when
the rate is above 60. That equals the unscaled 1 at 60 fps, where
FrameAdvance60() is true on every body. Alternative: keep a float remainder and
subtract the integer part.

**Other state in 0x24B9B0 and its callees outside the 0x1EDDA0 tests:**
- 0x24BCF5 `w[rbx+0x364] -= 2`: fixed by the lead (`par_delay_24b9b0`).
- 0x24BDEA nibble decrement: one-shot per state entry (see the table above).
- 0x3A71F2 `[mgr+0x84] += dt`: float accumulate with dt (read): OK.
- 0x3A8390 (called from 0x3A71D3 with dt): `add [counter], 2 / [0x1DFE0B4]` at
  0x3A83AE..0x3A83BB. That `div [0x1DFE0B4]` should already be covered by the
  `fps_div` hook list (not re-checked here). Its `sub word [rdx+6], 1` at
  0x3A8483 runs only when an object is retired (after 0x43EF40 returns 0), once
  per retirement.
- 0x43EF40 (per object, dt in xmm1): float accumulate `[rdi+0x2C] += dt`
  (0x43EFF1), integer frame = trunc of that sum: OK. It has the same
  pending-word early return as 0x33277F (word [rdi+0x1B0]) and two more 0x1EDDA0
  calls (0x43EF7A, 0x43F1A8); the second was not read.
- 0x332750 (called at 0x3A7213): float accumulate `[rdi+0x8C] += dt`: OK.
- **Unknown dt at 0x24BE16 (UNSURE).** On the path through 0x24BE11 the code
  computes `xmm6 = xmm7 + xmm7` and calls 0x3A7EE0 and 0x3A7050 without setting
  xmm7 itself. xmm7 holds either the value set at 0x24BBF2 or 0x24BBFC earlier in
  the same call, or the entry-time load `movss xmm7,[rsp+0x88]` (0x24BA2D), which
  is the caller's second home slot (the callers pass only ecx and edx, so it is
  not an argument). If it is the stale entry value, dt there is arbitrary. A
  one-line log of xmm7 at 0x24BE16 would settle it. 0x24BD0D calls 0x3A7EE0 with
  xmm0 = 0 (read), which is harmless.

### The 0x3E2xxx ramp setters

Not reached in the runtime script (0 counts), so the earlier UNSURE verdicts
stand. I did not find their consumers; see "UNSURE sites" above.

### Verdicts

- 0x40AF1D / 0x40ACF0: GAP. Hook 0x40ADD2 and 0x40AE5F with `xmm0 *= 60/R`; sibling 0x40AA20 at 0x40AA3A. Unread: the writer of entry [rbx+0x20].
- 0x253D8F / 0x253C70: OK (edge-triggered, no per-call counter).
- 0x37726E / 0x377230: OK (no per-call counter found; 0x465690 only scanned).
- 0x24B9B0 divider (0x24BBC0..0x24BBDD): OK, confirmed.
- 0x24B9B0 via 0x3A7050 (0x3A7089, 0x3A7139): GAP, `cvttss2si` of dt truncates to 0 above 60 fps.
- 0x24BE16 (dt source): UNSURE.
- 0x3E286C, 0x3E2948, 0x3E2F9C, 0x3E3061, 0x3E32E6: UNSURE (not reached in the script).
- GAP count: 2 (0x40ACF0 phases; 0x3A7050 counter), with 4 hook VAs plus the 0x40AA20 sibling.

## Lead review of the per-body follow-up (2026-11-28)

- 0x40ACF0 phases (0x40ADD2, 0x40AE5F): not a gap. Both adds multiply by [0x1DFE0BC] first (`movss xmm0, [0x1DFE0BC]` at 0x40ADCA and 0x40AE57), and the recomp sets that to 30/R, so the phase advances the same per second at any R. The follow-up misread the step as a fixed 1.0.
- 0x3A7050 fade word (0x3A7089, 0x3A7139): gap, fixed; ran in game on save 017 (sweep of 12 saves with `countmods2/fadeprobe`): a 20-step fade under bit 0x1000 counted down once per 1/60 s, 20 updates at 60 fps (`win-fade017-60.log`) and 40 at 120 (`win-fade017.log`), and cleared the bit at both rates. dt from 0x24BC16 is 2 x [0x1DFE0BC] = 60/R, so `cvttss2si` gave 0 above 60 fps and `sub [mgr+0x35A], ax` never moved; the fades under bits 0x1000/0x2000 of +0x368 could not end. Hooks at 0x3A708D and 0x3A713D (`par_fade_3a7050`) keep the fraction in one accumulator per site and pass whole steps. `ffxii_recomp-par4.exe`: no fatal at 60 and 120 fps, rates held. A Luau probe on 0x3A7050 saw neither bit set in `fight7-x.txt` (`win-pf120.log`, `win-pf60.log`), so the fix has not run in game yet.
- 0x40AA20 (sibling, hook site 0x40AA3A): OK, read 2026-11-29. Its step is `movss xmm0, [0x1DFE0BC]` at 0x40AA32 (rip+0x19F3682), times rate [rcx+0x24], added to [rcx+0x20] and wrapped, the same time-scaled form as 0x40ACF0, so the phase advances the same per second at any R. Corrected 2026-12-03: 0x40AA20 is reached only from 0x54B1F0, an age-gated body that runs 60 times a second, so the time-scaled step made it run at 60/R speed; fixed (`par_age_bc_xmm0`, see "Age-gated effect bodies").
- 0x40ACF0 entry progress [rbx+0x20]: OK. The three stores the follow-up listed are setup copies, not per-call adds: 0x3F36AC stores a vector computed by 0x271140, and 0x41B303 and 0x41D1EF copy a default block from 0x2CA43D0..0x2CA43F8 field by field. So no 0x40ACF0 rate gap is left.
- 0x24BE16 and 0x3A7EE0 -> 0x4FF0D0: settled OK in `analysis/dt-truncation-sites.md` (0x24BE16 gets dt from the state-1 path of the same loop; 0x4FF0D0 never reads the incoming xmm1).

## Flag-1 census (2026-11-28)

A Luau mod (`A:/AI/ffxii-win/lab/countmods4/flag1`) counted calls of 0x1EDDA0, 0x1EDE70, 0x1EDE80 and 0x1EDEC0 made while the step flag 0x1DFE0C0 was set and neither driver (0x250540, 0x2507C0) was running, by return address, per 600 frame bodies at 120 fps (`win-flag1-120.log`, `fight7-x.txt`). Flag-1 bodies occur only in the boot handler 0x22B6E0 (166 bodies) and the loading handler 0x22B8C0 (all its bodies); field bodies in 0x22A770 had the flag clear.

| site | function | per 600 bodies in loading | verdict |
|---|---|---|---|
| 0x1868AE, 0x1868B7, 0x186852, 0x18685B | 0x1868A0, 0x186840 | 1,665 each | none: the helper result is discarded, both return a table pointer either way |
| 0x32E049 | 0x32E040 (calls 0x32E070 on nonzero, or when map-jump test 0x17D930 is set) | 600 | gap: fixed (`par_flag1_32e040` at 0x32E049 and 0x32E052) |
| 0x37498F | 0x374950 slot counter, from 0x22B952 | 600 | gap: the 0x3749A2 hook skipped flag-1 frames (`Path60()`); now also gated by `Flag1Outside()` |
| 0x2F4050 | 0x2F4020 blink | 23 | no gap seen: `countmods11/blink` in `fight7-x.txt` counted 22 flag-1 calls at both 60 and 120 fps (`win-blink60.log`, `win-blink120.log`), and none changed the bit. The 30 Hz toggle at 0x2F40C6 (`not` on every call) would run R times a second; `par_blink_2f4020` there keeps the bit on bodies that start no 1/60 s frame (not yet reached in game) |
| 0x24674F, 0x2521E8, 0x2BE4B3, 0x248049, 0x32AE79, 0x184977 | 0x2465F0, 0x252030, 0x2BE490, the task runner 0x248030, 0x32AE70, 0x184960 | 1-166, boot handler mostly | gap in the boot handler 0x22B6E0, fixed: its mode-0 driver 0x250730 (task runner 0x248049, 0x2BE4B3, boot state machine 0x252030) ran on every body; now it runs only on tick updates while the step flag is set (`win-bootB120.log`: 85 calls in 169 bodies, against 151 in 151 at 60). Boot states 1 to 5 take 0.2 s at both rates. The rest of boot waits for the file-load queue to empty (0x32E520(1): [0x22C51C0] or 0x46DFE0), which is wall-time bound and ended sooner at 120 (0.33 s against about 1 s); that is load speed, not game speed |

Skipping whole handlers on in-between bodies does not work: 0x22B8C0 calls the main driver 0x250540 (0x22BA45) and 0x22B6E0 calls 0x250730, and both drivers predict tick updates from their own update count, so with the handler skipped every other body the driver lost its ticks and loading never finished (`win-flag1h-120.log`: 300 s in 0x22B8C0).

## Shake pattern 0x472970 (fixed 2026-11-28)

0x472970 (called from 0x3E00C0 at 0x3E02E0) reads signed bytes from the tables 0x1F24160 + k*0x710 at `((3 - B4) * [0x1E064A8 + k] * row + [rbx+0xC]) * 3 + axis`. B4 is 1 at 30 fps and 2 at 60, so the row stride is 2x or 1x the row length. Above 90 fps 3 - B4 is negative and the 32-bit index wraps: save 003 at 120 fps faulted at guest 0x101F24618 (`win-r003-blink.log`, also with `FFXII_NO_PARITY=1`). `par_shake_472970` at 0x472B00/0x472B37/0x472B6E keeps the 60 fps stride, and at 0x472BE8 steps the pattern counter [rbx+0xC] back on bodies that start no 1/60 s frame, so the pattern plays at 60 a second. The duration byte [rbx+3] was already scaled by the `fps_scale_edx` hook at 0x472C82. Save 003 ran 330 s at 120 fps and 240 s at 60 fps with no fatal (`win-sh003-120.log`, `win-sh003-60.log`).

## 0x40AF1D settled: pose oscillators (fixed 2026-11-28)

The 60 fps path of 0x40ACF0 (animation pose evaluator) runs 0x40FF30, 0x413C80, 0x411650 and 0x416FB0. A static read found two per-call accumulators: 0x410BD5 (`phase [rbx-0xC] += step [rbx-0x4]`) and 0x4146B2 (`phase [rbx-0x34] += freq [rbx-0x30] x [rbx]`), each redrawing amplitude and offset from the RNG 0x3D8E50 on wrap. Everything else there is per-call pose math. A Luau count showed 0x40ACF0 runs 10 times per frame body at 120 fps (save 009), so both stepped R/60 times too fast. `par_osc_40ff30` (0x410BDA) and `par_osc_413c80` (0x4146BB) scale the step by 60/R. Check: RNG draws per second on save 009 are 45-52 at 60 fps and 45-47 at 120 (`win-q60.log`, `win-q120.log`).

Static scan of all 212 reads of [0x1DFE0B4] (2026-11-28): the three `3 - B4` index sites in 0x472970 were the only ones that could go negative; the other unhooked reads are compares and adds already listed as accepted in `frame-timing.md`.

## 0x3E2810/0x3E28F0 ramps and 0x253D8F (settled 2026-11-28, static reading)

**Ramps (fixed, not seen in game).** The consumer of [obj+0x2C] is 0x5188C0 (called from 0x3E019B), not 0x5131C0. Each call: when +0x2C is negative (the setters' 60 fps branch), flip it and use K = [0x1CEBC08] = 2.0 for that call, else K = 1.0; add [0x1DFE0BC] x K x delta to +0x14 and +0x18 (clamped by +0x24/+0x28), then +0x2C -= 1.0 (0x5189C0). The step is time-scaled but the countdown is per call, so at R fps the ramp runs d bodies and covers 60/R of its 60 fps travel (halfway at 120). `par_ramp_5188c0` (0x5189C4) counts down by 60/R instead: d x R/60 bodies, the same travel and the same time as at 60 fps. A probe on save 009 saw no ramp start at 60 or 120 fps (`win-r60.log`, `win-r120.log`), so the fix has not run in game.

**Ramps completed (2026-11-29).** Two more gaps, both found by reading the code. (1) The flip call's K = 2.0 ([0x1CEBC08]): at 60 fps a ramp ends at (d + 1)/2 x delta (1.0 x delta, then 0.5 x delta for d - 1 calls), but with the 60/R countdown the first call gives only 30/R x 2 x delta, so 120 fps ended 0.25 x delta short. `par_ramp_5188c0` at 0x51893F sets K = 1 + R/60, which matches 60 fps at every 1/60 s point for integer d. (2) A duration below 1.0 falls back to [0x1DFE0B8], 2.0 at 60 fps but round(R/30) above, so short ramps ran R/60 times longer. `par_ramp_3e2810` records at the jbe (0x3E285E, 0x3E293A) whether the fallback is taken, from xmm7 > xmm6 rather than the flags (the lifter may not compute dead flags at the join), and sets xmm6 = 2.0 at the join (0x3E2868, 0x3E2944). In normal play the ramp needs descriptor bit 27/28 in 0x3E37F0 and an active record (+0x08 nonzero) on an object updated by 0x3E00C0; none occurred in the test runs. Checked with `countmods23/rampv` (Luau: starts ramps on the first object with a record and calls 0x5188C0 once per updater call): a 20-frame ramp ends at 5.25 after 20 calls at 60 fps and 40 at 120, and every second 120 fps value equals the 60 fps one; the old exe at 120 ended at 5.125. A 0.5 ramp ends at 7.5 in 2 calls at 60 fps and 4 at 120 (old exe: 8 calls, 5.625). No fatal (`win-rv60.log`, `win-rv120.log`, `win-rvold120.log`). At 165 fps two overshoots remained: float leftovers ran a 56th step on the 20-frame ramp (5.34) and the short ramp needs 2 x 165/60 = 5.5 steps (7.95). `par_ramp_5188c0` at 0x518957 now scales the last step by the countdown left over one step, and 0x51893F starts the countdown at ceil(d), the 60 fps call count. At 165 fps both now end at 5.25 and 7.5; 120 fps is unchanged (`win-rw165.log`, `win-rw120.log`, no fatal).

**0x253D8F (settled OK 2026-11-29; first read below, game check at the end).** The combos test the pad words [0x2F97368] (held) and [0x2F9736A] (pressed), and fire only when both equal the same mask; [0x2F9736A] is cleared after use (0x253F70, 0x253FE9, ...). The latch skips one call after a mode toggle, which is the same at every rate. Open risk: if the pad updater 0x2498B0 refreshes the pressed word only on tick updates, a press would last R/60 bodies and the toggle could fire twice at 120 fps. Not seen; fix only if a double toggle shows up. Checked 2026-11-29: the pad updater 0x2498B0 runs on every frame body (from 0x22A7F6 in the field handler, 0x22B908 and 0x22BC50), not only on tick updates. A Luau probe on it at 120 fps (`fight7-x.txt`, `win-pad120.log`, `countmods17/pad`) saw each of 38 presses set the pressed word for exactly one call and clear it on the next, so a press cannot satisfy the combo test on two bodies. The script's taps also lasted one call, so a long hold was not observed (the pressed word is probably the edge against the previous call, but that is not checked).

## Pad block 0x2F97360: held words at 120 fps (fixed 2026-11-29)

0x2498B0 (called every frame body from 0x22A7F6, 0x22B908 and 0x22BC50) rebuilds the pad block at 0x2F97360: two pads of 0x14 bytes, each with level words +0 and +8 (held), edge words +2, +4, +6, +A, +C, +E (press, release and a 60 Hz key repeat at +4/+C) and analog bytes +0x10..+0x13. The words OR the ring samples (0x22CAE90, 16 samples per pad) that 0x35FF90 drained this update; the count is at ring +8 (0x22CAE98). The project lets 0x35FF90 take one sample per tick (0x184950 gives 0 on in-between frames), and the producer 0x35FCA0 queues one per 1/60 s (`ring120`: head +1 every second call). So at 120 fps half the updates drain nothing, and the held words read 0 there. A 2 s Return hold set +8 on 120 consecutive calls at 60 fps (`win-holdc60.log`) but on alternate calls at 120 (`win-holdb120.log`). Tick updates can drain nothing too, when the sample lands after the drain (`win-holdd120.log`: two-call gaps). The main pad words at 0x2AD9E04 (0x36FDF0, same ring) already keep held on skipped drains.

Fix: `par_padheld_2498b0` (hook 0x249A57, after the pad loop and before the tail copies the words to 0x2F97388): when a pad's drain count is 0, its held words are kept from the last update that drained a sample. Edge words stay 0 there, so a press still counts once, and the analog bytes come from the newest sample. Verified at 120 fps (`hold2.txt`, `countmods17/pad`): 2 s holds now give one run of 232-246 calls (`win-holde120.log`, `win-holdg/h/i120.log`), and a 2 s hold gives one press at both rates.

Stale held after short presses (fixed 2026-11-29): about 20 calls after a short (0.15 s) Return press at 120 fps, the held bit came back for 2-4 calls with no press edge, in 3 of 4 runs (`win-holdh120.log` calls 5781-5784, `win-holdi120.log` 5855-5858). The producer 0x35FCA0 runs on another thread than the drain 0x35FF90 and its readers: every one of 18,816 0x2498B0 calls ran on a different thread, and 359 of them while 0x35FCA0 was running (`win-tid120.log`). 0x35FCA0 advances the write head (0x35FCEE) before it fills the new slot, so a drain in that window took the slot's old sample, written 16 samples earlier. The race is in the original game; 120 fps only made it easier to hit. `g_pad_ring_lock` in `src/frame_rate.cpp` (entry hooks on 0x35FCA0 and 0x35FF90, at every rate; `FFXII_PAD_NO_LOCK=1` turns it off) keeps the drain out while a sample is written. Checked with `countmods17/pad`, no fatal: at 120 fps short presses gave 14-20 calls and 2 s holds 238 (`win-lock120.log`); at 60 fps 9-10 and 120-121 (`win-lock60.log`). The blip was not seen in those runs, but it also did not show in two probe runs without the lock, so the fix rests on the mechanism.

## Battle condition rolls run per frame body (settled, 2026-11-29)

The battle RNG is the LCG drawn through 0x328370 (state 0x22C256C; see
`analysis/retail-compare.md`, C3). In battle most draws come from 0x301944 in
the condition check 0x301830: `rand % 100 < chance`, where the 16-bit condition
id (0x4000-0x4166) and the chance come from the record at rdx. A chance of 0
returns true without drawing, and a chance of 100 always passes.

Call chain: 0x314020 -> 0x234520 (5 calls per frame body) -> 0x313CD0 (once
per frame body; it takes up to 8 actors from a 64-entry queue and re-evaluates
each actor whose flag bit 0x20 is set) -> 0x305AB0 -> 0x305CC0 -> 0x3014C0 ->
0x301830. 0x233F70 -> 0x308610 -> 0x305AB0 is a second path.

Census with a Luau hook (`fight7.txt` from the Inner Ward save, 330 s, 20 s
windows; `win-chain60.log`, `win-chain120.log`): 0x313CD0 ran 1,200 times per
window at 60 fps and 2,400 at 120. 0x234520 ran 6,000 and 12,000 times. The
0x301944 draws were 13,161 and 26,229 over the whole run (`win-rngcensus*.log`).
So conditions are re-evaluated twice as often at 120 fps. Rolls below 100 seen
in these fights: 4024/2, 414A/2, 4021/4-6, 4118/50, 411A/80, 4154/31-32,
414F/2-3, 4156/1-2 (id/chance). If a roll's result acts as soon as it passes
(for example, an enemy action with a 2% chance per evaluation), it happens about
twice as often per second at 120 fps. Not yet known: which part of the result
is used on every evaluation and which only when the actor is ready to act. Fix
options: re-evaluate only on tick updates (as the flag-1 driver fix does), or
make the chance per tick. Decide after reading 0x305AB0's use of the result.

Settled the same day. 0x301830 draws only for ids 0x4051-0x4121 other than
0x4091; ids 0x4000-0x4050, 0x4091 and 0x4122 and up take other branches, so
4021, 4024, 414A, 414F and 4154 above never roll (they passed every time in
the probe). Almost every draw is a chance-100 check, which always passes. A
second probe (`win-commit60.log`, `win-commit120.log`) counted action commits
through 0x30F760 and passed rolls below 100: 23-42 commits per 20 s at both
rates, and the real rolls (4118/50, 411A/80) ran 2-4 times per window at both
rates, so they follow action decisions, not frames. At 120 fps the LCG only
advances faster; the odds per action are unchanged. No fix needed.

## Age-gated effect bodies (fixed 2026-12-03)

Effect objects run a type wrapper that first calls the age preamble 0x2F2530: it adds dt = 2 x [0x1DFE0BC] = 60/R (passed by 0x442310) to the float age +0x3C, stores the whole age in 1/60 s frames at +0x40 and returns the number of new whole frames since +0x44 (0 or 1 at R >= 60). The type body runs only on a nonzero return, so it runs once per 1/60 s frame, 60 times a second at any rate from 60 up. 55 wrappers call it (0x442760, 0x45BF10, 0x526970, 0x52ADB0, ...); 0x2F2D60 is the one-shot spawn twin.

That is rate-correct by itself, but bodies that also read the frame globals mixed two clocks: their cadence is 60 a second while B4 (0x1DFE0B4) and BC (0x1DFE0BC) hold the values for R. A static scan of every function reachable from the 55 wrappers (depth 7, 499 frame-global reads and 0x1EDE80/0x1EDEC0 calls) found these, all GAP:

| Site | Function (gated caller) | What it does | At R fps before the fix |
|---|---|---|---|
| 0x45C82A, 0x45C870; 0x45D19A, 0x45D1E0; 0x45DBAA, 0x45DBF0; 0x45E79E, 0x45E7DA; 0x45F51E, 0x45F55A | 0x45C450, 0x45CDC0, 0x45D7D0, 0x45E3C0, 0x45F140 (update wrappers xxx10, spawn wrappers xxx50) | word countdowns +0x24C/+0x24E, -1 per call; on 0 they draw 0x44B960 and reload N x B4 | reload N x R/30 calls at 60 calls a second: the interval was R/60 times as long |
| 0x526DD2, 0x528F4A | 0x526D80, 0x528F00 | call counter +0x230; fires when N <= counter x edx, edx = B4 on the 60 fps path | fired R/60 times as often |
| 0x442C6A | 0x4428F0 (from 0x442760; 0x4427A0 at spawn), the row 0x442C59 in the table above | offset +0x240 = +0x80 + curve(age & ~1) x BC (0x3A2B20 scales by xmm1) | offset shrank to 60/R |
| 0x40AA3A | 0x40AA20, reached only from 0x54B1F0 (effect body 0x52B5E0 and its 32-step spawn warm-up 0x52BBD0) | phase += BC x rate [rcx+0x24] | phase ran at 60/R speed. The lead review called 0x40AA20 OK because the step is time-scaled; that holds for a per-body caller, not this age-gated one |
| 0x54B374 / 0x54B379 | 0x54B1F0 calls 0x40FEF0, which runs the pose oscillators 0x40FF30 and 0x413C80 | the `par_osc` hooks scale their step by 60/R, which is right under 0x40ACF0 (every body) and wrong here | oscillators under this body ran at 60/R speed |

Fix (manifest `par_age_*`, `ParityHook`): at the imul sites the B4 register is set to 2 (the 60 fps value; at 0x526DD2/0x528F4A only when edx holds B4, not the 30 Hz path's 1); at 0x442C6A and 0x40AA3A the BC register is set to 0.5; and a thread-local flag set at 0x54B374 and cleared at 0x54B379 (also the skip path's join, cleared at every rate) turns off the `par_osc` scaling inside 0x40FEF0. `tools/gen_fps_scale_hooks.py` leaves these B4 loads to the parity hooks (`PARITY_OWNED`), which removed six generated `fps_scale`/`fps_pre`/`fps_cscale` lines (0x45C82D, 0x45C874, 0x526DD2, 0x526DD5, 0x528F4A, 0x528F4D) that rescaled the same reloads by R/60 in the wrong direction.

## Particle emitter 0x43EF40 (fixed 2026-12-03)

0x43EF40 (per emitter, dt in xmm1; called from 0x3A8390 in 0x24B9B0's chain, not age-gated) adds dt = 60/R to the float time +0x2C, takes ebx = trunc(time) in 1/60 s frames, and on the 60 fps path emits when time - last [rdi+0x34] >= interval (0x4314E0 on the +0x10 track) and the frame is even (`test bl, 1` at 0x43F1B1). It then stores last = time (0x43F1C2) and emits 0x4314E0(base) particles (0x441B30 loop). At 60 fps each frame is one call. At R fps R/60 calls share a frame; with interval 0 every call of an even frame emitted, so the emitter put out R/60 times the particles, and with a fractional stored time an interval of c frames was measured from a fraction of a frame.

Fix (`par_emit_43ef40`): at 0x43F1B1 the call skips when its frame equals the frame of the last emission; at 0x43F1C2 the stored time is the whole frame. Each even frame emits at most once, on its first call, as at 60 fps. Init (0x43F210) zeroes +0x2C and +0x34, so the first frame matches too.

In game (2026-12-03, lane exe, `fight7.txt` from the Inner Ward save, Luau counter `parity-run/mods/parcount2`, per 600 game ticks; logs `win-age60/120/120np.log` and `win-iv60/120/120np.log` under `A:/AI/ffxii-win/lanes/parity-run/r60`, `r120`, `r120np`; no fatal in any of the six runs). The timer bodies ran in the corridor fights. Draws of 0x44B960 per timer-body call: 1.21-1.23 at 60 fps (five windows, 527-2,544 calls each), 1.20-1.23 at 120 fps (three windows), and 0.78-0.79 at 120 fps with `FFXII_NO_PARITY=1` (three windows). Per object, the interval between draws was mostly 0 and 2 ticks at 60 fps and 0 and 4 ticks with parity off, the doubled reload interval. The emitter: the same scene gave 350 emission events with intervals 2:300, 20:30, 30:20 at 60, at 120 and at 120 with parity off, so the fix changes nothing where interval 0 does not occur; interval 0 (`iv0`) never occurred in this script, so the double-emission case is fixed by reading only. Odd tick intervals at 120 fps in both 120 runs come from ticks with 1 or 3 frame bodies instead of 2, not from the emitter. Not reached by this script (0 calls at every rate): 0x4428F0, 0x52B5E0 and 0x40FEF0, so the 0x442C6A, 0x40AA3A and 0x54B374 fixes rest on the reading. Machine load from other lanes was high, so no frame rate is quoted.

## Status of every site (2026-12-03)

| Site | Verdict | Evidence |
|---|---|---|
| 0x24BDBD, 0x258C36, 0x2A7CAF, 0x2A990D, 0x33277F, 0x37D451, 0x3D96B9, 0x46E9C4, 0x46EBA3, 0x46ED3B | OK | read (first table) |
| 0x25DFCA, 0x3D9171 | OK (inferred) | read; the branch ends or skips one pass, no counter |
| 0x37726E / 0x377230 | OK | per-body follow-up, section 3; 0x465690 only scanned |
| 0x442C59 / 0x442C6A | FIXED 2026-12-03 | `par_age_bc_xmm1`, "Age-gated effect bodies" |
| 0x253D8F | OK | pad probe, `win-pad120.log` |
| 0x3E286C, 0x3E2948 (ramp consumer 0x5188C0) | FIXED 2026-11-28/29 | `par_ramp_*`, `win-rw165.log`, `win-rw120.log` |
| 0x3E2F9C, 0x3E3061, 0x3E32E6 | OK | consumer 0x5131C0 is rate-correct (save 011 probe); 0x3E2FD0 and 0x3E3200 share it and were not reached |
| 0x40AF1D / 0x40ACF0 phases (0x40ADD2, 0x40AE5F) | OK | time-scaled by [0x1DFE0BC], lead review |
| 0x40ACF0 pose oscillators (0x410BDA, 0x4146BB) | FIXED 2026-11-28 | `par_osc_*`, `win-q60.log`, `win-q120.log`; off under 0x54B1F0 since 2026-12-03 |
| 0x40AA20 (0x40AA3A) | FIXED 2026-12-03 | `par_age_bc_xmm0` (was called OK on 2026-11-29) |
| 0x24BCE2 / 0x24BCF5 start delay | FIXED 2026-11-28 | `par_delay_24b9b0` |
| 0x3A7050 fade word (0x3A7089, 0x3A7139) | FIXED 2026-11-28 | `par_fade_3a7050`, `win-fade017.log` |
| 0x24BE16 dt source | OK | `analysis/dt-truncation-sites.md` |
| 0x24B9B0 divider 0x24BBC0..0x24BBDD | OK | read |
| 0x43F1B1 (0x43EF40 emitter) | FIXED 2026-12-03 | `par_emit_43ef40`, "Particle emitter 0x43EF40" |
| 0x54B360 (0x54B1F0 body) | FIXED 2026-12-03 | age-gated; `par_age_osc_*`, `par_age_bc_xmm0` |
| 0x45C450 family, 0x526D80, 0x528F00 timers | FIXED 2026-12-03 | `par_age_b4_*` |
| Boot handler 0x22B6E0 flag-1 sites | FIXED 2026-11-29 | 0x250730 on tick updates, `win-bootB120.log` |
| 0x2F4020 blink (flag-1, 0x2F40C6) | FIXED, not reached in game | `par_blink_2f4020`; 22 flag-1 calls at both rates changed no bit |
| Whole-P sites at 144/165 (0x26C330, 0x26C1B2, 0x2F18DC, 0x472B00/37/6E, 0x422457) | OK | one-time or within one frame (`frame-timing.md`, item 3) |
| 0x374950 slot callers | OK | `frame-timing.md`, item 1 |

Open, not a site in this list: the field load after the refinery cutscene took 316 ticks at 60 fps against 1,072 at 120 (`analysis/retail-compare.md`, B3), but the 120 fps run was under heavy machine load. It needs a rerun at low load; the cutscene lane owns those runs.
