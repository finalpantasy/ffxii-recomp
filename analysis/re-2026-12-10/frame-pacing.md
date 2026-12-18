# Frame pacing and input latency (static, 2026-12-10)

Static reading only: no runs, no builds. Sources: `coverage/src/frame_rate.cpp`, `coverage/analysis/frame-timing.md`,
lifted limiter `parity-gen/gen_273.cpp:34803` (f_006234A0), SwARc HLE `coverage-swarc/platforms/win32/src/win32/`
(dxgi.cpp, d3d11.cpp, dxvk.cpp, kernel32.cpp, xinput.cpp, user32_window.cpp), `coverage-swarc/src/runtime/platform_win.cpp`,
and the unmerged present lane `coverage-swarc-present/.../dxgi.cpp`. "Inference" marks claims not proven by code or log.

## Summary

- The limiter (0x6234A0) sleeps **before** Present, on the thread that owns the swap chain. Its coarse sleep is `Sleep(n)`
  with n = remaining ms rounded down to the timer period, minus 1. The HLE turns that into a high-resolution waitable timer
  (about 0.5 ms wake accuracy). The rest is a `Sleep(0)` + QPC spin; Sleep(0) is `std::this_thread::yield()`.
- Default renderer is the system d3d11/dxgi (dxvk.cpp:125). The swap chain is the game's own desc passed through
  unchanged. It is almost certainly made by `D3D11CreateDeviceAndSwapChain` (d3d11.cpp:1257), not by the logged factory
  path: run logs carry `[dxgi] Present interval` WarnF lines but no `[dxgi] CreateSwapChain` lines (dxgi.cpp:267).
  So the swap effect, buffer count and flags are **not known statically** (inference: a legacy blit effect, DISCARD or
  SEQUENTIAL; the game uses no flip-only features). No code calls SetMaximumFrameLatency, so DXGI's default of 3 applies.
- Windowed and borderless always take the limiter path and call `Present(0, flags)`. The recomp hook turns that into
  interval 1 when VSync=On (frame_rate.cpp:71-80).
- Estimated input-to-photon latency at 60 fps: about 3 frames (50 ms) with VSync Off windowed, and up to 5 to 6 frames
  (83-100 ms) with VSync On and a full queue. This is an estimate; it needs the measurement below.
- VRR/tearing is **not possible today**. A blit swap chain has no ALLOW_TEARING. The present lane's FLIP/TEARING patch is
  only on `IDXGIFactory::CreateSwapChain`, so it likely never applies to this game (see Gap 1).

## One frame, end to end

| # | Step | Thread | Site |
|---|---|---|---|
| 1 | OS and SDL events pumped: `PeekMessage` -> `PumpHostEvents` -> `SDL_PollEvent` loop. SDL3 updates gamepad state here | main (OnMainThread gate) | user32_window.cpp:1371, 2127-2141 |
| 2 | Frame body: framework slot 4 0x17CCD0 -> 0x17D6E0 -> 0x22A490 -> 0x22A580. At k*60 the wrapper paces the game thread with `SleepUntilNs` to 1/(60k) s, up to 4 steps behind | game | frame_rate.cpp:1629-1668 |
| 3 | Pad read: per-frame callback 0x35EC90 -> 0x35FCA0 -> 0x35F420 -> `XInputGetState`. That reads SDL's cached state from the last pump (step 1), not a fresh device read. The sample goes into a 16-entry ring (0x22CAE90) | game | xinput.cpp:140-166; frame-timing.md "Pad input" |
| 4 | Drain 0x35FF90/0x36FDF0 (on tick frames at k>1, `PadSampleHook`), then update 0x184960(n) and the task lists 0x248030 build the draw packets | game | frame-timing.md "Render side" |
| 5 | Packets go to the render thread through a 256-slot command ring (renderer+0x40). The render thread runs 0x6106A0 -> 0x60A410, about 5.4 commands per frame, and consumes **the other buffer**: one frame of pipelining | render | frame-timing.md "Render thread" |
| 6 | Limiter 0x6234A0 (called from the framework loop 0x607588) waits, then calls Present. The caller seen in logs is always 0x6237D8, which is the limiter's own Present | see note | gen_273.cpp; dxgi.cpp:827 |
| 7 | `IDXGISwapChain::Present` HLE -> host `swap->Present(interval, flags)` (the presenter thread instead when `FFXII_D3D_INTERP`) | same as 6 | dxgi.cpp:764-834 |

Note on the thread at step 6: frame-timing.md calls it "the render-thread limiter". The comment at frame_rate.cpp:110 says
"f_006234A0 calls it each frame on the game thread". The two disagree. Settle it with one thread-id log in `f_006234A0`
before placing the waitable wait (design step 3).

## The limiter, instruction level (0x6234A0)

- 0x6234EF: `r14 = 0x17ECE0()` is the frames per present (1 or 2). It is `[0x1DF08F8]`, sent by the update.
- 0x623517: `DwmIsCompositionEnabled(&b)` (import 0x8C3118; the HLE returns TRUE, iphlpapi.cpp:171).
  `dil` ("VSync present path") = (fullscreen `[rbx+0x1890]` or composition off) and VSync `[rbx+0x1848]`.
  On Win8+ windowed, `dil` is always 0.
- 0x623564-0x6235F9 (fullscreen and VSync only): a 30-frame running mean of 0x17D880 against thresholds 0xD56048/0xD56050,
  plus 0x22A040/0x181DD0/0x182780. When frames run late it drops to the sleep path (adaptive VSync).
- **Path A, exclusive fullscreen with VSync** (0x62361D-0x62362C): `Present(SyncInterval = r14 or 1, Flags = TEST if
  occluded)`. If not occluded it jumps to 0x62380A: `timeEndPeriod` (0x8C2AA0) and **no sleep**. DXGI's vblank wait
  paces the frame.
- **Path B, windowed or borderless (or VSync off)**:
  1. 0x62368A-0x6236A4: interval = 1/60 (0x9010A0), or 1.001/60 (0x900378) when the refresh is not a multiple of 10.
     Then xmm6 = r14 * interval. The FPS hook at 0x62369C divides it by k (frame_rate.cpp:1376).
  2. 0x6236C0: `timeBeginPeriod([0x2CF2540])` (import 0x8C2A98), once, latched in 0x2CF2544. The HLE accepts and does
     nothing (kernel32.cpp:1353). The host is already at 1 ms from `timeBeginPeriod(1)` plus
     `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION` (platform_win.cpp:27-35). `timeGetDevCaps` reports
     wPeriodMin = 1 (kernel32.cpp:1345), so the period is 1 ms.
  3. 0x6236D9: `now = 0x5CC930()` (QPC seconds; the HLE QPC runs at 10 MHz). `remaining = now - [0x2CB60E8] -
     [0x1F2DF10] - xmm6`.
  4. 0x62372E-0x62374F: `ms = trunc(remaining * 0xD56058)`, rounded down to the period, minus 1, then **`Sleep(ms)`**
     (import 0x8C21B0). The HLE Sleep is `SleepUntilNs`: a `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` timer to 0.5 ms
     before the deadline, then `SwitchToThread` (kernel32.cpp:1369, platform_win.cpp:87-110).
  5. 0x623780-0x6237AB: **spin** on `Sleep(0)` (HLE: `yield`) and 0x5CC930 until the deadline passes. This is about
     300k calls a second in combat (frame-timing.md), roughly 1-2 ms of one core per frame.
  6. 0x6237AD-0x6237B5: `last += min(interval, overshoot)` lets late frames catch up.
  7. 0x6237C6-0x6237D5: **`Present(0, r15)`**. r15 = DXGI_PRESENT_TEST while the last result was
     DXGI_STATUS_OCCLUDED (0x087A0001). The recomp maps interval 0 to 1 when VSync=On (`PresentInterval`). Logs show
     interval 0 with flags 0x0/0x1 (about 1340 each) and interval 1 (about 60).
- Timer resolution in effect: the coarse sleep is accurate to about 0.5 ms (high-res waitable timer) and the spin is
  exact to QPC. **Pacing precision is not the problem. Where the sleep sits is**: it runs after the frame is fully
  submitted and before Present, so a finished frame waits up to one interval with stale input.

## Swap chain mode

| Property | Today | Evidence |
|---|---|---|
| Creation path | `D3D11CreateDeviceAndSwapChain` HLE, desc copied from guest (`GuestDxgiSwapChainDesc`, dxvk.cpp:217) | no CreateSwapChain WarnF in any coverage-run log, while Present WarnF lines exist (inference) |
| Swap effect | game's choice, not logged; inference: blit (DISCARD/SEQUENTIAL) | no flip-only code paths; uses DXGI_PRESENT_TEST occlusion handling |
| Buffer count | game's choice, not logged | none |
| Sync interval | windowed: 0 from the game, 1 if VSync=On (recomp hook). Exclusive FS + VSync: r14 (1 or 2) | gen_273 0x623627, 0x6237D0; frame_rate.cpp:74-79 |
| Max frame latency | DXGI default 3 (no SetMaximumFrameLatency anywhere) | rg across HLE and src: zero hits |
| Tearing flag | none (present lane adds it only on the factory path, env `FFXII_TEARING`) | coverage-swarc-present dxgi.cpp |
| Win11 auto-flip | "Optimizations for windowed games" can promote a blit DX11 swap chain to flip at the OS level; unknown on this PC | OS setting, not code |

## Input latency implied (estimate, 60 fps, in frames of 16.7 ms)

| Stage | VSync Off, windowed blit | VSync On, windowed blit |
|---|---|---|
| Pump to pad read (SDL state from the last pump; up to 1 frame old) | 0-1 | 0-1 |
| Game update to render thread (double buffer, step 5) | 1 | 1 |
| Limiter sleep before Present (frame done early, waits) | 0-1 | 0-1 |
| Present queue (max latency 3; the limiter at exactly the refresh rate drifts until the queue fills) | 0 | 0-2 |
| DWM composition of a blit present (+1 vblank) | 1 | 1 |
| **Total** | **about 2-4 (33-67 ms)** | **about 2-6 (33-100 ms)** |

At k*60 the pad is sampled only on tick frames (`PadSampleHook`), so input waits up to k-1 render frames more. In wall
time that is less than 1/60 s, and it is correct for game logic.

## VRR

- Needs a flip-model swap chain created with `DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING` (factory5
  `CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING)`), `Present(0, DXGI_PRESENT_ALLOW_TEARING)` in windowed or
  borderless, and the same flag on every `ResizeBuffers`.
- Today: not possible on the d3d11 path (blit, no flag). The game already presents interval 0 in borderless, and
  `--fps N` already supports any cap of 60 or more ("Any rate from 60 up"). So VRR needs only the swap-chain change plus
  a cap below refresh (for example 141 at 144 Hz).
- `RENDERER=vulkan` (DXVK): DXVK owns the swap chain and maps interval 0 to MAILBOX/IMMEDIATE. VRR there is a dxvk.conf
  setting (`dxgi.maxFrameLatency`, `dxgi.syncInterval`), not this design.

## Gaps found

1. **The present lane misses the game's creation path.** `coverage-swarc-present` rewrites the desc in
   `IDXGIFactory::CreateSwapChain` only. The game (inference above) uses `D3D11CreateDeviceAndSwapChain`, so
   `FFXII_FLIP`/`FFXII_TEARING` would do nothing. The rewrite must also go into d3d11.cpp:1260-1265.
2. `D3D11CreateDeviceAndSwapChain` does not log its desc. Add the same WarnF there; it settles the swap-chain row
   above in one run.
3. `IDXGISwapChain::ResizeBuffers` (dxgi.cpp:873) must carry every creation flag (tearing **and** waitable). The present
   lane carries tearing only.

## Proposed low-latency pacing design

All switches start off behind env vars for A/B, like the present lane (`FFXII_FLIP`, `FFXII_TEARING`, new
`FFXII_LOWLAT`).

1. **One desc rewrite for both creation paths.** Factor the present lane's rewrite into `RewriteSwapDesc(desc, factory)`
   in dxgi.cpp. Call it from `DxgiFactoryCreateSwapChain` (dxgi.cpp:260) and from `D3D11CreateDeviceAndSwapChain`
   (d3d11.cpp:1263, after `GuestDxgiSwapChainDesc`; get the factory with `CreateDXGIFactory1` for the tearing check).
   - `SwapEffect = FLIP_DISCARD`, `BufferCount = max(2, n)` (3 when VSync On, so the GPU never stalls on a held buffer).
   - `Flags |= DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT` (0x40), plus `ALLOW_TEARING` (0x800) when supported.
   - Guard: flip needs SampleDesc.Count 1 and a non-sRGB UNORM/FP16 back-buffer format (the present lane checks this).
     Otherwise keep the game's desc and log why. Retry with the game's desc on failure (present lane pattern).
   - Hand the guest the original BufferCount/SwapEffect in `GetDesc` (dxgi.cpp:864) if any code reads them back.
2. **Latency 1 and the wait handle.** After creation: QI `IDXGISwapChain2`, `SetMaximumFrameLatency(1)`,
   `h = GetFrameLatencyWaitableObject()`. Keep `h` in a per-swap table next to `g_tear_swaps`. Export
   `bool DxgiWaitFrameLatency(uint32_t timeout_ms)` from dxgi.cpp (a `g_*` hook pointer like `g_dxgi_present_interval`).
   Do the first wait right after creation, as Microsoft's sample does.
3. **Wait at the top of the frame, then read input.**
   - First confirm the step 6 thread (thread-id log in `f_006234A0`, frame_rate.cpp:1420).
   - If the limiter runs on the game thread: in `f_0022A580` (frame_rate.cpp:1629), call `DxgiWaitFrameLatency(100)`
     **before** `f_0022A580_lifted`. The frame then starts just after a buffer frees, and its pad read (step 3) sees the
     freshest input.
   - If it runs on the render thread: wait there at the entry of `f_006234A0` (frame_rate.cpp:1420). The game thread is
     then held by the ring's back-pressure, and late input (4) matters more.
   - Skip the wait while `PacingOn()` (`FFXII_D3D_INTERP`): its presenter thread presents twice a frame.
4. **Late input poll.** In `XInputGetState` (xinput.cpp:140), call `SDL_UpdateGamepads()` before `ReadGamepad` when
   `FFXII_LOWLAT` is set. The device state is then read at the pad read, not at the last main-thread pump (removes the
   0-1 frame row). Check SDL3's thread-safety note for `SDL_UpdateGamepads` off the main thread. If unsafe, pump at the
   top of `f_0022A580` instead when the game thread is the main thread.
5. **Limiter with a waitable swap chain.**
   - VSync On, cap equal to refresh: the waitable object paces. Skip the sleep by forcing the 0x6236A8 branch to
     0x62380A (probe hook at 0x6236A8, `r8b = 0`), so Present happens right after submit.
   - Cap below refresh, or VSync Off: keep the limiter. Replace the `Sleep(ms)` + `Sleep(0)` spin with one
     `SleepUntilNs(deadline)`. Add a probe-hook case at 0x6236D9 that computes
     `deadline = [0x2CB60E8] + [0x1F2DF10] + xmm6` (seconds -> ns on the 0x5CC930 clock) and sleeps to it. The game's
     loop then finds the time reached and spins zero times, which also removes the 1-2 ms of CPU per frame.
   - Better long-term: move this deadline wait to the top of the game frame (step 3 site) so the sleep comes before the
     input read, not after the frame is built (the "sleep then sample" ordering).
6. **VRR mode.** With VSync Off, tearing supported and flip: present `Present(0, ALLOW_TEARING)` (present lane
   `HostPresent`). Default the cap to refresh minus 3 fps when the cap is at or above refresh, so VRR stays in range
   without tearing. In exclusive fullscreen the flag is refused (the present lane already retries without it). Prefer
   borderless.

Expected result: VSync On loses the 0-2 queued frames and the 0-1 limiter wait, and flip removes the DWM copy, so
latency goes from about 2-6 frames to about 2. VSync Off + VRR gets about 2 frames with no tearing in range.

## Measurement plan

Order: the cheapest check first, then one change at a time.

1. **Baseline facts (one run, no code change except Gap 2's WarnF):** the swap desc line, plus
   `FFXII_PRESENT_LOG` (present lane) or `D3D_PACE_STATS=1` for the present-interval p50/p95/p99.
2. **PresentMon 2.x** (Intel, compiled CLI) on the same run:
   `PresentMon --process_name <exe> --output_file pm.csv --v2_metrics`. Read the columns `PresentMode` (target:
   "Hardware: Independent Flip" or "Hardware Composed: Independent Flip"; today expected "Composed: Copy with GPU GDI"),
   `MsBetweenPresents`, `MsUntilDisplayed`, `MsInPresentAPI` and the latency columns. Note: on the hidden ghost desktop
   the window is never scanned out, so `MsUntilDisplayed` and the flip mode need a visible run (`GHOST_SHOW=1` or a
   real desktop). Record the Win11 "Optimizations for windowed games" setting with every result.
3. **Internal input-to-present:** inject a scripted press (dev keys or `FFXII_TEST_INPUT`) and log ns timestamps at
   (a) the injection, (b) `XInputGetState` returning the changed packet, (c) the drain that consumes it
   (`FFXII_INPUT_TRACE`) and (d) the `HostPresent` of that frame (present-log ns). (d)-(a) is input-to-present.
   Add PresentMon's `MsUntilDisplayed` for input-to-photon. Use a menu cursor move (a deterministic one-frame response).
   Take 200 presses per config, report p50/p95.
4. **A/B matrix:** {as-is, FLIP, FLIP+waitable/latency 1, +late poll, +deadline limiter, FLIP+TEARING VSync Off} x
   {60, 120, 144 fps} x {VSync On, Off}. Pass criteria:
   - input-to-present p50 down by 1 frame or more;
   - present-interval p99 no worse than baseline;
   - the overlay's ticks/s stays 59.9-60.2 (game speed unchanged);
   - the `FFXII_IMPORT_STATS` Sleep(0) count falls toward 0 with the deadline limiter;
   - menu input checks from frame-timing.md still pass (7 dpdowns = 7 rows).
5. **Independent ground truth (optional):** a 240 fps phone camera or a photodiode on a visible window, measuring
   press-to-cursor-move on the 60 fps VSync On baseline and the final config. This is the only check that does not
   trust the game's own timestamps.

Not done here: no run confirmed the swap desc, the step 6 thread, or the latency numbers; all three are first in the plan.
