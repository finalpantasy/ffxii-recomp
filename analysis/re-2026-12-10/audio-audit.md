# Audio path audit (static, 2026-12-10)

Answer: FFXII TZA (Square Enix "sead" sound driver, `SQEX::Sd::Driver::WASAPI`) uses WASAPI shared mode, event-driven, float32. The HLE (`mmdevapi.cpp`) implements it on SDL3 with a ring of 8 x 10 ms periods drained by a host thread paced by the wall clock, not by the device. Two problems matter most: (1) FMV video is paced by render-frame count, not by any clock, so every dropped frame leaves video permanently behind the audio; (2) the HLE pump is open-loop against the device clock, so the SDL queue drifts between empty (crackle) and its 250 ms cap (late audio).

Method: static only. Disassembly via `re/bin/dis64`, `xstr64`, `callers64` on `FFXII_TZA.exe`; source read in `lanes/coverage-swarc/platforms/win32/src/win32` and `lanes/coverage/src`. Nothing was built or run, and no fix has been tested.

## 1. What the game does (from the exe)

| Piece | Address | Finding |
|---|---|---|
| Device init | `sub_7de4c2` | `GetMixFormat` -> forces float32 (`KSDATAFORMAT_SUBTYPE_IEEE_FLOAT` if EXTENSIBLE, else tag 3), 32-bit, rate = sead's rate `[r15]`. If the rate differs from the mix rate it calls `IsFormatSupported` and takes the closest match on S_FALSE. `Initialize(SHARED, 0xC0000 = EVENTCALLBACK|NOPERSIST, hnsBufferDuration=0, period=0)`, then `GetDevicePeriod`, `GetBufferSize`, `GetService(IAudioRenderClient)`. |
| Mixer thread | `sub_7de8d0` (create), `sub_7de120` (MockDevice fallback) | "AudioSampleThread" is created, `SetThreadPriority(h, [cfg+0x1C])`, and waits on the event given to `SetEventHandle` (`sub_7dd9f0`). If no device exists, a MockDeviceThread replaces it. |
| Sound update thread | `sub_7a5400` | Loop: lock `[0x2eacf98]`, dt = QPC delta / QPF (`0x7ad630`/`0x7ad670`), run about 14 sead subsystem updates with dt, unlock, `Sleep(10)` (`[0x8c21b0]`), exit when `[0x2eacf8c]` is set. sead time follows the wall clock, not the frame rate. |
| Device change | `sub_7af5c2` | Logs "Device Changed! [%d][Channel][SamplingRate]"; reached from IMMNotificationClient. |
| FMV | `PVideoPlaybackWin32` threads: `_ReadingThread`, `_VideoDecodingThread` (`sub_67a03f`), `_AudioDecodingThread` (`sub_67a7c6`) | Audio is Vorbis, decoded on its own thread and queued to a sead `ExternalSourceVoice` (`QueueBuffer`, overflow error at `0x7b9440`). |
| FMV present | `sub_67abf0` (called from `0x1b8522`/`0x1b8591`) | Counts calls in `[obj+0x530]`; in 60 fps mode it takes a frame only on odd counts. After a prebuffer gate (`[+0x4f4]`, waits until queue count >= `[+0x2ec]`) it pops exactly one decoded frame per accepted call and increments `[+0x278]`. **No audio-position or time comparison anywhere in the path.** The decode side (`0x67a0e8..0x67a12b`) only throttles on queue depth. |

## 2. What the HLE does

`lanes/coverage-swarc/platforms/win32/src/win32/mmdevapi.cpp`

- Mix format: float32, 48 kHz (`kMixRate`, :69), channels = SDL default device folded to 2/6/8 (:86-96). `IsFormatSupported` returns S_OK for float32 at any rate (:389-399), so sead keeps its own rate and SDL's stream converter resamples to the device rate. One conversion, done by SDL; no other resampling in the path.
- Buffer: always 8 x 10 ms = 80 ms (`kBufferPeriods`, :71; :352). Windows, with event mode and duration 0, gives about 1 to 2 device periods (about 10 to 22 ms). sead refills `buffer - padding` on every event, so it stays up to 80 ms ahead.
- `GetStreamLatency` reports 10 ms (:369-375). The real latency is ring (up to 80 ms) + SDL queue (0 to 250 ms) + SDL device buffer (about 10 to 20 ms).
- Pump (:143-175): host `std::thread`, `sleep_until(next += 10 ms)` on the steady clock; takes `min(count, period)` frames, pads the rest with silence, `SDL_PutAudioStreamData`, then signals the guest event from the host thread. The only feedback is "skip if SDL queue > 250 ms" (:161). If it falls more than 100 ms behind, it resets `next` (:151).
- Callback thread: correct. The game waits on its own event in its own guest thread, and the host only signals that event, so no guest code runs on a host thread.
- Notifications: `IMMNotificationClient`/`IAudioSessionEvents` are stored nowhere (header :18-21). SDL3's default-device stream migrates by itself, so a device change keeps playing at the startup channel count (SDL converts). sead's own "Device Changed" path never runs.
- Priorities: `SetThreadPriority` now maps to the host (`kernel32_sync.cpp:776-791`, clamped to +/-2). The host Pump thread is never raised.
- Sleep: guest `Sleep` uses a high-resolution waitable timer (`kernel32.cpp:1369-1381`, `platform_win.cpp:88`), so the 0x7A5400 loop really runs at about 10 ms. The Pump uses `std::this_thread::sleep_until`, which the `kernel32.cpp:1372` comment says rounds up to the system tick. Host `timeBeginPeriod(1)` (`platform_win.cpp:33`) keeps that to about 1 to 2 ms of jitter.

## 3. Issues, ranked

| # | Issue | Effect | Where | Fix |
|---|---|---|---|---|
| 1 | FMV video is paced by present-call count, audio by the wall clock | Any frame under the target rate (hitch, shader compile, VSync off, GPU downclock, fps below `Rate()`) delays video for the rest of the movie; desync only grows. Matches backlog #9/#13 (Steam reports). At `Rate()==60` the game's own parity logic has the same flaw. | exe `0x67abf0`; hook `lanes/coverage/src/frame_rate.cpp:794-803` (`StepAt(count)` counts calls, not time) | In the 0x67AC19 hook, decide from time, not count: when the prebuffer gate clears, record a movie start time (QPC); accept a frame while `[rdi+0x278] < floor((now - start) * 30)`. Apply it at every rate, not only `HighRate()`. To catch up, also accept on even counts while behind by 1 or more frames (frames are only popped, so this drops nothing and shows the backlog fast). Better clock (optional): the ExternalSourceVoice's played-sample count, or wall time minus the HLE's real latency (see #3). |
| 2 | Pump is open-loop against the device clock | Device faster than QPC: SDL queue sits near 0 and underruns on every 1 to 2 ms sleep jitter (crackle, backlog #16). Device slower: queue climbs to the 250 ms cap (about 80 min at 50 ppm), so audio is up to 250 ms late against FMV lip sync. | `mmdevapi.cpp:143-175`, cap `:74`/`:161` | Pull model: `SDL_SetAudioStreamGetCallback` on the stream. In the callback, copy `additional_amount` from the ring (silence on underrun) and signal the event when the ring is at or below about 2 periods. The device clock then drives sead, as on Windows; SDL's dummy driver also pulls at real time, so headless runs still work. Minimal alternative: keep the thread but steer the SDL queue to about 30 ms (feed 2 periods when below 20 ms, skip when above 40 ms) and prefill 2 periods on `Start`. |
| 3 | Latency far above native | Ring 80 ms + SDL queue + device buffer: about 100 to 350 ms, against about 20 to 30 ms native, and the game is told 10 ms. Sound effects lag input and visuals; FMV audio is late by the same amount. | `:71` (`kBufferPeriods`), `:352`, `:369-375` | `kBufferPeriods` = 2 (20 ms) once #2's pull model is in, with SDL device sample frames set to about 480 (`SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES`). Report the real latency (ring + target queue) from `GetStreamLatency`. |
| 4 | Pump thread at default priority, Sleep-based | On a loaded host (BelowNormal test runs plus workers), Pump lateness turns straight into SDL underruns, because the queue has no cushion. | `mmdevapi.cpp:357` (`std::thread`) | Raise the Pump (or SDL's own device thread, which pulls in the #2 model) with `SetThreadPriority(+2)` or MMCSS `AvSetMmThreadCharacteristicsW(L"Pro Audio")`; use `platform::SleepUntilNs` instead of `std::this_thread::sleep_until`. |
| 5 | Stop pauses but does not flush the SDL queue | After `Stop`/`Start` without `Reset`, up to 250 ms of stale audio plays (pause menu, FMV boundaries). | `:427-439` | Keep the ring as is (Windows keeps its buffer until Reset), but bound the extra SDL queue to about 30 ms (#2) so a resume replays no more stale audio than native does. |
| 6 | `THREAD_PRIORITY_TIME_CRITICAL` (15) clamps to HIGHEST (+2) | AudioSampleThread (priority from `[cfg+0x1C]`) may sit level with other HIGHEST threads. Low impact. | `kernel32_sync.cpp:782` | Map 15 to host 15 for the guest thread waiting on the audio event (or apply MMCSS to it), keeping the class-relative rule for the rest. |
| 7 | Device-change callbacks never fire | sead's "Device Changed" path (`0x7af5c2`) never runs, so channel count and rate stay at the startup device; SDL converts. Hot-unplug should be fine through SDL. Not verified. | header `:18-21` | Low priority; call the stored `IMMNotificationClient::OnDefaultDeviceChanged` on `SDL_EVENT_AUDIO_DEVICE_*` if 5.1-to-stereo switching shows downmix issues. |
| 8 | Ring underrun pads silence and advances | Same as Windows glitch behavior: late game data plays after the gap, so each underrun shifts audio later by the gap. Under #2's cap this can build up to 250 ms. | `:163-168` | Covered by #2 (target-fill keeps the total bounded). |

Not issues (checked): no guest code on host threads; sead's sound-update dt comes from QPC (frame-rate independent); guest `Sleep(10)` has about 1 ms resolution; `GetCurrentPadding` = ring frames (correct meaning); command pool (`0x7AB460`) exhaustion ("Action exhausted") logged 0 times in the 12-09 robustness runs (`analysis/re-2026-12-09/robustness.md:26`).

## 4. Suggested order

1. #1 FMV clock in the `frame_rate.cpp` hook (largest visible bug, small change). Check: play the opening FMV with a forced 50 ms hitch every 2 s, then compare `[obj+0x278]` with elapsed time x 30 at the end (target: within 1 frame).
2. #2 + #3 + #4 together in `mmdevapi.cpp` (pull model, 2-period ring, raised thread). Check: `RECOMP_TRACE_AUDIO` log of SDL queued frames and underrun count over 30 min (target: queue steady at 20 to 40 ms, 0 underruns idle).
3. #5 to #7 as follow-ups.

Not done (static scope): `_AudioDecodingThread` -> `ExternalSourceVoice` (vtable `[rax+0x18]` at `0x67a9a1`) was not traced to the sample-position getter, and the command-pool consumer at `0x7AB460` was not read.
