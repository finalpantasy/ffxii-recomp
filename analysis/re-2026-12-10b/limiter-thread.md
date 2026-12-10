# Limiter 0x6234A0 thread: render thread (static, 2026-12-10)

**Answer: the frame limiter 0x6234A0 and its Present call run on the render thread, not the game thread.**
frame-timing.md ("the render-thread limiter") is right; the comment at frame_rate.cpp:110 ("on the game thread") is wrong.
Step 6/7 in static-1210/frame-pacing.md should say "render". In its plan item, take the render-thread branch.

Tools: `re/bin/callers64`, `xref64`, `dis64` on the shipped FFXII_TZA.exe (image VA = guest VA), `llvm-readobj --coff-imports`
for IAT slots. No builds, no runs.

## Call chain, limiter up to the thread entry

| Level | Site | Evidence |
|---|---|---|
| Present | 0x6237D5 `call [rax+0x40]` in 0x6234A0 (rcx = swap chain, vtable slot 8 = `IDXGISwapChain::Present`); return address 0x6237D8 is the caller seen in logs | dis64 |
| Limiter 0x6234A0 | 1 direct caller: 0x607588 in 0x607410 | callers64 |
| 0x607410 (render command execute) | 1 caller: 0x60A9D4 in 0x60A410, inside the per-command loop (`rsi += 0x80` until r15) | callers64, dis64 |
| 0x60A410 (command ring consumer) | 1 caller: 0x610753 in 0x6106A0 | callers64 |
| 0x6106A0 (render thread body) | no direct callers or pointers; only reached through thunk 0x5FE1F0 `jmp 0x6106A0` | xref64, dis64 |
| Thunk 0x5FE1F0 | one reference: `lea rdx, [0x5FE1F0]` at 0x607DA8 in 0x607D20, stored as the function pointer of a thread descriptor (0x5CC8C0 fills it; stack 0x10000) | xref64, dis64 |
| 0x607D20 (renderer init) | calls 0x5CD1E0 at 0x607DEF; 0x607D20 itself is called from 0x79F54E | callers64 |
| 0x5CD1E0 (thread create wrapper) | copies desc fn to obj+8, param to obj+0x10, then `CreateThread(NULL, stack, 0x5CCBA0, obj, ...)` at 0x5CD228 (IAT slot 0x8C21C8 = KERNEL32!CreateThread) | dis64, readobj |
| Start routine 0x5CCBA0 | loads obj+8 / obj+0x10 and `call rdi` (= 0x5FE1F0 -> 0x6106A0) | dis64 |

Every link from 0x6234A0 to CreateThread has exactly one static caller, so there is no second (game-thread) path
through direct calls. Indirect calls are not found by callers64; the profile below covers that gap.

## Game thread side (f_0022A580)

0x22A580 has 1 caller: 0x22A49A in 0x22A490 <- 0x17D7ED in 0x17D6E0 <- 0x17CD42 (two sites) <- framework vtable
slot at 0x8C5780 (-> 0x17CCD0). It does not reach 0x6234A0 by a direct call; it hands packets to the ring that 0x60A410
drains. Present is not called from f_0022A580; it is called only from the limiter, on the render thread.

## Runtime cross-check (existing profile)

`agent-sync2/r4623/prof.txt` (hotprof, per-thread, 120 s):
- thread 82648 (game): incl `f_0022A580` 33.46%; `f_006234A0` absent from all three of its tables.
- thread 3056 (render): incl `f_006106A0` 52.18%, `f_0060A410` 54.18%, `f_006234A0` 0.74% (also in its owner and leaf tables).

Static chain and the thread-tagged profile agree.

## Consequence for the latency plan

Put the frame-latency wait at the entry of f_006234A0 (frame_rate.cpp:1420), on the render thread, not before
f_0022A580_lifted. The game thread is paced separately (SleepUntilNs in the f_0022A580 wrapper) and is one frame ahead
through the double buffer, so a wait there only stalls the ring producer. Fix the frame_rate.cpp:110 comment.

Not done: no thread-id log run (not needed given the profile); the `FFXII_D3D_INTERP` presenter-thread path was not traced.
