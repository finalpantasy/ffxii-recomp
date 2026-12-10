# Robustness: focus loss and window state changes (agent-focus, 2026-12-09)

Exe `ffxii_recomp-srw.exe`, hidden desktop, port 7763, runs c4940 (data-c22, Ozmone Plain 0x213) and c4941
(agent-story4/data-byu, map 0x326). Helper: `agent-focus/target/release/wmsend.exe <pid> <action>` (Rust, finds the
SDL window of the game PID on the EmberGhost desktop). Driver `agent-focus/run.sh`, raw output `out-4940.txt`, `out-4941.txt`,
first pass `out-4940-pass1.txt`. Rates are game frames per 2.5 s (normal 75-105; the frame counter never stopped).

Method limit: `ffxii-dev launch` forces FFXII_BACKGROUND=1, and background runs drop SDL focus events
(`user32_window.cpp:1331`), so host WM_ACTIVATEAPP / WM_KILLFOCUS / WM_SETFOCUS never reach the guest. The guest
deactivation path was exercised with the game's own hook, a TEST_INPUT `focus 0` / `focus 1` line (`user32_window.cpp:1103`,
`ActivateApp` at :437), one pair per launch at a fixed time.

| State change | Scene | Result | FATAL | Notes |
|---|---|---|---|---|
| guest focus lost (+5 s gained) | field 0x213 (c4940) | game opened its own pause menu: flags 0 -> 100203 at the loss, stayed 100203 after focus returned until A was tapped (100203 -> 0). Frames kept advancing (35/s) | 0 | stick input ignored while the menu was up (expected) |
| guest focus lost (+5 s gained) | field 0x326 (c4941, flags 400) | flags 400 -> 100603 at the loss, stayed after regain, tap A -> 400 | 0 | same behavior, different menu id |
| host WM_ACTIVATEAPP 0/1, WM_ACTIVATE, WM_KILLFOCUS, WM_SETFOCUS | field, menu, field 0x326 | ignored (background drop): no state change, frames 82-140 per 2.5 s, input still works | 0 | not a test of the guest path |
| ShowWindow minimize / restore | field (pass 1 + c4940), menu, field 0x326 | IsIconic 1 then 0; frames 83-90 per 2.5 s while minimized; shot still returns; stick moves player (pass 1) | 0 | game opens no pause on host minimize in background mode |
| resize 1024x768 and back | field, menu, 0x326 | window rect stays 0,0,548,437 (it snaps back or the size is DPI-scaled); render and input continue | 0 | no resize event reaches a visible change |
| WM_DISPLAYCHANGE (1920x1080x32) | field, menu, 0x326 | ret 0, no change, frames normal | 0 | |
| Alt+Enter (SYSKEY messages, twice) | field, menu, 0x326 | no window change (rect constant), frames normal | 0 | no fullscreen toggle found in this build |
| all of the above | battle | NOT TESTED: the party never met foes (walkto 385 175 from 403,177 gave flags 0 -> 41 -> 0 on tap B, no battle) | - | rerun with the foes in agent-antidote or `act` setup |
| all of the above | movie / cutscene | NOT TESTED: data-byu starts in the free field (flags 400), not a scene | - | needs a save inside a scene |
| guest focus lost | menu | NOT CAPTURED: sampler started 15 s after the scripted loss (line timings drift against my sampler) | 0 | the field result shows the loss opens the menu anyway |

Audio / "Action exhausted": 0 occurrences in both logs (grep count 0 before and after every change); FATAL 0 in both logs.
Crashes: none. No HLE code path implicated.

## Retail pause on inactive
Static (FFXII_TZA.exe): `sub_7df1f0` logs `[sead][info]onStateChagned Inactive/Active/Expired` only (vtable at 1cb7c60,
no direct callers); `sub_8655a0` logs `Steam overlay now active/inactive` and stores the flag at `[singleton(796e20)+0x1d]`.
The `user32_window.cpp` comment (about line 463) says the game minimizes itself on deactivation and keeps its pause up until
the window is restored. Our run matches: deactivation opens the game's menu (100203 / 100603) without a hang; the HLE only
posts WM_ACTIVATEAPP/WM_ACTIVATE/WM_SETFOCUS (:437-439). Not checked: a real minimize on deactivation (background mode
suppresses it), and the Steam overlay flag at +0x1d.
