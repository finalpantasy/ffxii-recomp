# Surround, headphones and night mode

## What the game already does

The sound driver (Square Enix sead) has a 3D layer, `SQEX::Sd::Lay` (Listener, PointSound, PolygonSound,
AmbientSound, DirectionSound, DynamicSound). Each update moves the source into listener space
(`0x7F1850` for point sounds; listener from `0x7BB610`) and calls `0x7F0320`, which writes:

| output (entry register) | meaning |
|---|---|
| `rcx` | volume: 1 inside the minimum distance, then `(max - d) / (max - min)` |
| `rdx` | angle: `atan2(x, z) / pi` with the front at 0, right positive, behind at +-1 |
| `r8` | spread |
| `r9` | always 0 |

Stack arguments: listener-space position pointer, maximum distance, minimum distance, a spread factor, a byte.

The driver pans that angle into whatever channel count `GetMixFormat` reports. **5.1 and 7.1 therefore need no
new mixing code**: a recomp on a 5.1 or 7.1 device already gets positional surround from the game. Music stays on
the front pair; no 3D sound reached FC or LFE.

## Measured (2026-12-17, map 0x2FA from save 029, hidden and muted)

Mix dumps (`RECOMP_AUDIO_DUMP`), RMS per channel over 4 s, dBFS.

Forced angle (Luau hook on `0x7F0320` overwriting the angle), 7.1. About -46.7 is the steady rear floor, -38 the
forced sounds:

| angle | BL | BR | SL | SR |
|---|---|---|---|---|
| 0 (front) | -46.8 | -46.8 | -46.8 | -46.8 |
| 0.5 (right) | -46.7 | -46.7 | -46.7 | **-37.9** |
| 0.75 | -46.7 | **-38.4** | -46.7 | -46.7 |
| 1 (behind) | **-39.7** | **-39.7** | -46.9 | -46.9 |
| -0.75 | **-37.7** | -46.7 | -46.7 | -46.7 |
| -0.5 (left) | -46.7 | -46.7 | **-37.6** | -46.7 |

Camera turn with the game's own positions (orbit camera, two sources in range), 7.1:

| camera yaw | source angles | BL | BR | SL | SR |
|---|---|---|---|---|---|
| 0 | 0.05, -0.74 | -45.7 | -46.7 | -46.7 | -46.7 |
| 135 | -0.35, 0.48 | -46.7 | -46.7 | **-39.7** | -45.8 |
| 180 | -0.55, 0.24 | -43.5 | -47.0 | **-36.1** | -47.0 |
| 225 | 0.49, -0.00 | -46.7 | -46.7 | -46.7 | **-36.7** |
| 270 | 0.33, -0.24 | -46.7 | -46.7 | -46.7 | **-41.1** |

5.1 behaves the same way with BL and BR (the channels WAVE calls back pair for 6 channels).

## Options

`Speakers` = `auto` (default: the device's layout), `stereo`, `5.1`, `7.1`, `headphones`; `NightMode` = `0|1`.
In the launcher (Display > Sound), in `ffxii_recomp.ini`, and `--speakers` / `--night-mode on|off`. Both apply
at the next start. No in-game Config row: the Graphics page is full.

- A layout only changes the mix format given to the game. A device with fewer channels gets SDL's downmix.
- `headphones`: the game mixes 7.1 and `audio/output_dsp.h` renders each speaker as a fixed virtual source
  around a spherical head (Brown and Duda, 1998: arrival-time difference plus head shadow) with a high cut for
  the rear ones. Run on the surround channels of a real capture, the left ear lags for right-hand sources, the
  right ear for left-hand ones, and centered sources arrive together. Level differences were under 0.5 dB
  there, because that field's ambience is low-pitched.
- Night mode: linked 3:1 compressor above -30 dBFS, +9 dB, -1 dBFS ceiling. In a field capture, segments at
  -24 to -31 dBFS came out at -23 to -27 dBFS.

Code: SwARc patch 0110 (`win32/audio_output.h`: mix channel count, post-processing hook, mix dump),
`src/audio_options.cpp`, host test `output_dsp_test`.

## Live changes (2026-12-18)

Speakers and night mode apply while the game runs: launcher/Mods menu rows, the dev port (`ffxii-dev audio`, `audio speakers stereo|5.1|7.1|headphones|auto`, `audio night on|off`) and `audio_options::SetSpeakers/SetNightMode`. SwARc 0160 turns the output options into atomics that the pump reads every tick.

- Night mode, and any layout with fewer channels than the game mixes (downmix, headphones), switch at the next mix buffer. The device stream is reopened when the channel count it needs changes (log: `device stream 2 -> 8 channels`).
- The game reads the mix format once at init. When it must mix more or fewer channels than it opened with, `AudioReopenClients` makes the client return `AUDCLNT_E_DEVICE_INVALIDATED`; the game's sound driver then releases the client and opens a new one with `GetMixFormat` (measured: `client opened: 2 channel mix` -> `8 channel mix` -> `6 channel mix`). The sound stops for a moment while it reopens. The exe has no `IMMNotificationClient`, so this is the only way to change the game's own channel count live.
- Downmix coefficients: centre and rear/side 0.7071 and 0.5, LFE 0.35 (8 to 6, 8 to 2, 6 to 2). Headphones use the HRTF path only when the game mixes 8 channels and the device gets 2.
- Measured (map 0x2FA, hidden, muted, `RECOMP_AUDIO_DUMP`; `<file>.out` is the processed output, the reopen restarts the dump): night mode on raised the output RMS from 0.0187 to 0.0307 within one second (+4.4 dB on that quiet music) and off brought it back to 0.0218; speakers 7.1 to 5.1 reopened the device stream from 8 to 6 channels and the game client from an 8 to a 6 channel mix; stereo gave a 2 channel stream. No fatal.
- Not tested: a real device with a changing channel count, Spatial Sound/Atmos devices, audio drivers other than disk and dummy.

## Limits

- The headphone mode places sounds through eight virtual speakers, not one filter per source, has no
  elevation, and uses a model head rather than a measured HRTF, so front against back is weak.
  Per-source HRTF would need each voice's samples before the game mixes them.
- No Windows Spatial Sound or Atmos output.
- Nobody has listened to it: all checks are on captured samples. No run on a real 5.1 or 7.1 device.
