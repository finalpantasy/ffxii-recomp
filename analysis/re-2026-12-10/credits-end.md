# credits-end: what ends the staff-credits movie, and how to fast-forward it (static, 2026-12-10)

Tools: re/bin dis64/callers64/xref64 on FFXII_TZA.exe (VA = image VA), od on .data (file off = VA - 0x1DF0000 + 0x1CCE600).
No runs. Script: lanes/coverage-run/agent-bossmap/dis/ttl_b01.txt.

## 1. The movie manager state machine (sub 0x1B8400, called once per game tick from 0x17D7E3) -- confidence high

mgr = qword [0x1F81218] (getter 0x1B7F20). player = mgr+0x678.

| field | meaning | evidence |
|---|---|---|
| dword mgr+4 | state: 0 idle, 1 first frame, 3 playing, 4 tail, 5 stop, 6 fade-out | 0x1B842E..0x1B85DE |
| qword mgr+0x18 | position = 0x67A2F0(player) = (u32[player+0x278] + 1) * f64[player+0x280] | 0x67A2F0..0x67A334 |
| qword mgr+0x20 | total = 0x67A340(player) = qword [player+0x270]; copied once in state 1 | 0x1B85AC..0x1B85B4 |
| f32 mgr+0x10 | fade timer for state 6 (counts down by dt; <0 -> state 5) | 0x1B8445..0x1B845E |
| u32 player+0x278 | displayed-frame counter, +1 per presented frame (0x67ACB9), zeroed at open (0x67A4E1) | |
| f64 player+0x280 | duration of one frame (same unit as +0x270) | 0x67A308 |
| u64 player+0x270 | movie length (same unit) -> total frames = [+0x270] / [+0x280] | |
| u8 player+0x2E8, queue at player+0xA8 | "still has frames": 0x67A410 returns 1 if +0x2E8 != 0 or queue count (0x6CC580) != 0 | 0x67A410 |

End conditions:
- state 3 -> 4 when mgr+0x18 >= mgr+0x20 - 0xE9 (0x1B8548..0x1B855C). Frames keep decoding and showing in state 4.
- state 3 or 4 -> 5 when 0x67A410(player) == 0 (decoder drained), then immediately calls 0x1B7690 (0x1B85D4..0x1B85DE).
- state 5 (next tick) runs the same body as 0x1B7690: mgr+0=-1, +0x18=+0x20=0, +4=0, +9=0, 0x67A9B0(player) (close),
  0x17D960(1), 0x2E1CA0(1,0x15) (clears bit 0x15 in dword [0x215F1C4]), 0x229AE0(1) = dword [0x1FD4954] = 1.

## 2. Who sees the end -- confidence high for the syscalls, medium for the meaning of the consumer

- Script movie status 0x35B740 (via 0x184860 = mgr+4) returns 1 for state 1, 2 for state 2, 3 for state 3, and 0 for 0/4/5/6.
  So a script waiting on the movie already sees "done" when state 4 (last 0xE9 units) starts.
  It sits in syscall table entries 0x368 slot 2 (0x356810) and 0x36A slot 2 (0x357300, slot 0 0x356D20 -> 0x35B7D0 stop/cleanup),
  0x36F slot 0 (0x340870). (Entry N = 0x1EED720 + N*0x20, slots {0x0,0x8,0x10} handlers; slot 2 looks like the wait-poll.)
- 0x37DDD0 (called from 0x22AEE1, 0x22BBE8, 0x22BDE0) also polls mgr+4 for state 3 / <=2.
- The end flag dword [0x1FD4954] is read only by sub 0x22974E at 0x229906 (state [rbp+0xC0] == the movie-wait state):
  clears it, calls 0x2CCD40({3, r14, 0x64, 0}) (looks like a fade, 100 frames), sets [rbp+0xC0]=1, [rbp+0xC8]=1.
  0x22974E is the engine's event/movie-mode state machine (states 1..5), not title code. What it hands control to after
  state 1 (title vs "The End" vs field) was not traced (time cap).

## 3. ttl_b01 script -- confidence medium

ttl_b01 has no story store, no save-flag compare, no map jump and none of the movie syscalls 0x368..0x36F.
fn1 main: wait 1, 0xE7(429), 0xE9/0xEB/0xED, wait 30, 0x5BB, 0x15A(0..2), 0xD2(0,0), 0x3B7(0), 0x0E,
then CALL 0x1FF(0, 0x1000000, 960, 540, 4, 0) -> v0, 0x12(0), 0x11(0,1); if v0 == 0: 0x308A, 0x705D (operands above 0x1000:
probably flag bits plus syscall 0x8A / 0x5D, or mis-decoded data; not resolved) else wait 10, 0x3E2. Then RET.
So nothing in the script runs after the movie: the title return (or "The End") is engine-driven through 0x1FD4954 / 0x22974E,
consistent with story.md:180. The movie start path (0x1B82F0 <- 0x1848A0 <- 0x35B840, which has no direct callers or table
pointer) was not linked to CALL 0x1FF; open.

## 4. Fast-forward (exact writes)

Option A (recommended, equals the natural end): while the credits play (dword [mgr+4] == 3):
    mgr = qword [0x1F81218]
    write dword [mgr+4] = 5
Next tick 0x1B8485 runs the stop body (same code as 0x1B7690), sets [0x1FD4954]=1, and 0x22974E takes over.
Optional softer version: write f32 [mgr+0x10] = 0.5 (any small positive, plus [mgr+0x2D] must be nonzero for an audio
fade) and dword [mgr+4] = 6 -> fades for 0.5 s then state 5.

Option B (counter only, not a real skip): write dword [player+0x278] = floor((qword[player+0x270] - 0xE9) / f64[player+0x280]).
This flips state 3 -> 4 next frame (script status turns 0) but the decoder still runs to the real end of the stream,
because state 4 -> 5 needs the decoder drained (0x67A410), not the counter. At 0.1-0.7 fps that is still the full movie.

No patch proposed for the exe or lanes source.

## 5. The one live check

On the story-7150 ttl_b01 save once flags = 339F43: read mgr=[0x1F81218], log dword[mgr+4] (expect 3), qword[mgr+0x20],
qword[mgr+0x18], qword[player+0x270], f64[player+0x280]; write dword[mgr+4]=5; within 2 ticks expect dword[mgr+4]=0,
dword[0x1FD4954] going 1 then 0, then a flags/map change and a shot of what follows (title, "The End", or save prompt).
Pass = mgr+4 reaches 0 and the screen leaves the credits without FATAL.
