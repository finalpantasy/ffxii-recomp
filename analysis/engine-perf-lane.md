# Engine performance lane (2026-12-17/18)

Four roadmap items: general-purpose registers in host locals, thread overlap,
area-load speed, shader warm-up. Build tree `A:/AI/ffxii-win/lanes/engine-perf-build`
(SwARc `lanes/engine-perf-swarc`, branch `engine-perf`), run scripts and logs in
`A:/AI/ffxii-win/lanes/engine-perf-run`. Hardware: Ryzen 9 9950X3D2 (32 threads),
RTX 4090, 256 GB RAM, the archive on an NVMe drive.

## 1. General-purpose registers in host locals: already done, not repeated

The lifter already keeps all 16 general-purpose registers and the unpacked
flags in function locals. `LIFT_ENTER` (SwARc `x86/lifted.h`) copies them out
of `Ctx` at entry, and `LIFT_SPILL`/`LIFT_RELOAD` write them back only around
calls, dispatch, import thunks and returns. That is the same scheme
`Emitter::CacheXmm` later brought to the XMM registers, so there is nothing to
add with an off switch. What is left of the idea, and why it was not pursued:

- Partial spill at calls (store only what the callee reads, reload only what
  it writes). The reload half was measured on 2026-11-29 (`nvkeep.md` in the
  lifter lab) and came out within run noise: clang already keeps most
  callee-saved values in host registers across the call, and stores to `Ctx`
  are cheap (they retire through the store buffer). The store half needs an
  interprocedural "may read before write" set over 35,000 functions with
  indirect calls (dispatch has to assume every register), for at most 16
  stores per call.
- The host instruction counts in `analysis/lifter-gpr-locals.md` show where
  lifted code actually spent its time: inlined not-lazy SSE paths and split
  XMM locals, not `Ctx` traffic. Those were fixed by SwARc 0046.
- Dead flags at rets and tail calls are also already implemented (0041) but
  off by two conservative assumptions; enabling them is a separate relift and
  runtime check (`analysis/lifter-gpr-locals.md`, last section).

Conclusion: no lifter change in this lane.

## 2. Thread overlap: no avoidable serialization found

`tools/hotprof --overlap` (new) logs, for every sample tick, which of the three
busiest threads was running, and ranks where each thread waits (first frame
outside ntdll/kernelbase/kernel32, plus three lifted callers). Run: field in
Golmore at `--fps 240`, base exe, 30 s window (`engine-perf-run/profbench.sh`,
run `pb1`). Machine load was 78% from other work, so the frame rate (about 40)
is not a valid speed number; the shape of the overlap is what counts.

| thread | busy | where it waits |
|---|---|---|
| game (field handler 0x22A770) | 47% | 94% in `WaitForMultipleObjects` <- 0x5CD840 (render ring slot events) |
| render (loop 0x6106A0) | 37% | 97.6% in <- 0x863650 (waits for the game's next frame) |
| NVIDIA driver thread | low | always waiting |

Pairwise: game and render both busy 12.4% of ticks, both waiting 28%; all three
top threads waiting in 26% of ticks. The two main threads hand frames over the
game's own ring (one frame in flight each way), which is the retail design and
already lets them overlap. Both waiting at once with no busy driver thread
points at wake-up latency and the frame limiter under a loaded machine, not at a
lock the recomp adds. Nothing in the recomp's own code (COM lookup, heap, HLE)
showed up as a wait site. Gap: not re-measured at low machine load; repeat
`profbench.sh` when the PC is quiet before deciding about deeper ring changes
(a second frame in flight would add a frame of input latency).

## 3. Area loads: frame-paced when the archive is cached, prefetch would not pay

`engine-perf-run/loadbench.sh` quick-starts into Golmore (save 029,
`--map 1BF:2`) and warps through five maps (0x122, 0xD1, 0x31D, 0xEC, 0xB8)
twice with `ffxii-dev warp`, timing each warp to the next field frame.

- Repeat warps: 3.3-3.6 s at 60 fps, 2.0-2.7 s at 240 fps. First visits
  4-10 s (one outlier at 19 s under heavy load).
- Profile during warps (`warpprof.sh`, 3.5 s windows): no thread above about
  50% busy. The loader thread (entry 0x1A1240) spends 97% of its samples in
  `Sleep(1)` polling (stub 0x5CCB80 while `[rbx+0x68]` is set); the render
  thread sleeps in the frame limiter 0x6234A0; the game thread waits in
  0x5CD8B0. VBF reads and zlib inflate (0x215110, 0x80C5A0) are a few percent.

So a warm load is paced by game frames and the loader's 1 ms polls, not by disk
or CPU. That is also why loads get shorter at higher frame rates. Prefetching
the next area's archive data cannot help while the 31 GB archive sits in the OS
file cache (256 GB RAM). Cold loads (archive not cached) could not be measured:
flushing the standby list needs administrator rights and a system change. No
code change; a later step could replace the loader's poll with an event or make
load-screen frames skip the limiter, which needs a parity check of what the
load handler counts per frame (`analysis/parity-open-sites.md`, "Flag-1 census").

## 4. Shader stutter: repeat creates now reuse the driver shader (SwARc 0130)

SwARc patch 0130 adds two things to the D3D11 forwarder
(`platforms/win32/src/win32/d3d11.cpp`):

- Shader create stats: `FFXII_D3D_SHADER_STATS=1` times every
  vertex/geometry/pixel shader create, logs creates over
  `FFXII_D3D_SHADER_SLOW_MS` (default 2) with stage, DXBC hash, size and time,
  and prints totals every 64 creates.
- Dedupe (on by default): a create with the same bytes on the same device and
  stage as an earlier one returns the kept host shader (AddRef'd) instead of
  calling the driver again. Keyed by device, stage, size and the DXBC checksum,
  confirmed by a full byte compare; class linkage creates are not reused. Off
  with `--shader-dedupe off`, `ShaderDedupe = 0` in `ffxii_recomp.ini`, or
  `FFXII_D3D_SHADER_DEDUPE=0`. It is an engine switch with no visible effect,
  so it has no menu row.

Findings: a Golmore boot plus five area loads makes about 3,300 shader creates
of only 231-243 distinct blobs (93% repeats). The driver's own cache makes most
repeats cheap, but some repeats of large pixel shaders still took tens to
hundreds of ms during area loads. A/B (`dd*` runs, same exe, dedupe on/off):

| run | load | creates reused / created | slow (>2 ms) repeat creates | warp times |
|---|---|---|---|---|
| ddon1 | 76% | 3,072 / 243 | 0 | 3.5-4.2 s (first visit 6.4 s), pass 2 3.5-3.7 s |
| ddoff1 | 39% | 0 / 3,315 | 27, 690 ms total | 3.5-32 s with outliers |

Both runs: no fatal, and character shading compiled the same 12 shaders.
Total create time is not lower, because the first create of each blob (the
real compile) dominates; the gain is that repeat creates during area loads no
longer stall. One earlier run under heavy load had two 56 KB pixel shaders take
12 s each on first create; that did not happen again and is driver-side.

Dropped: a warm-up that recorded the blobs to a file and created them early on
worker threads with their own device. Those creates took almost no time on the
worker device and did not make the game's own creates faster (the driver cache
is per device and per process state), and under contention repeats got slower.
The code was removed.

Gaps: the A/B ran at 39% and 76% machine load, not at low load, and frame time
in the field was not A/B'd with `ffxii-dev bench` (the dedupe only touches
create calls, which do not happen in steady field frames).
