# missing-imports (static, 2026-12-10)

Patch: missing-imports.patch (apply with `patch -p1` from lanes/coverage-swarc; CRLF kept; not compiled).

Observed order in every run log (e.g. agent-bossB/port-dev.log): RegOpenKeyExW NULL (line 6) -> LoadLibraryW(.\xinput1_3.dll) "not provided" -> GetProcAddress ordinal 100 NULL -> later (c3) OpenDesktopA/CloseDesktop/SwitchDesktop NULL.

| Item | Cause | What game does with NULL | Matters? | Fix |
|---|---|---|---|---|
| RegOpenKeyExW (advapi32) | only the A-suffix, 32-bit Reg* handlers exist (advapi32.cpp:130-215); no x64/W | skips registry lookup; no later Reg* calls seen in logs (so no read of options/save path) | no | HLE64 RegOpenKeyExW (8-byte HKEY out) on the existing registry store; RegCloseKey promoted to HLE64. Returns FILE_NOT_FOUND until a key exists, i.e. same outcome as NULL but safe if a later Reg* call appears |
| OpenDesktopA/CloseDesktop/SwitchDesktop (user32) | no handlers | calls are resolved and tolerated; purpose inferred (secure-desktop/lock-screen probe, not confirmed) | no | HLE64 stubs: fake handle, TRUE, TRUE. Risk: if the game treats "desktop open" as a trigger for something, behavior changes; NULL is the already-tested path, so this is optional |
| ordinal 100 (XInputGetStateEx) | kernel32.cpp GetProcAddress rejects every ordinal on non-lifted modules; xinput1_3.dll is not in KnownDlls (hle.cpp:28-34) so `LoadLibraryW(.\xinput1_3.dll)` fails first. The ordinal call likely runs on that NULL/failed handle (unconfirmed: exe not disassembled) | falls back to the xinput9_1_0 IAT path; only the Guide button lost | low | see below |

Root of the stale list: KnownDlls is 16 fixed names; handlers for xinput1_3/xinput9_1_0 exist but are unreachable by LoadLibrary/GetProcAddress.

Patch contents:
1. hle.cpp: append xinput1_3.dll, xinput9_1_0.dll to KnownDlls (appended, so existing HMODULE values do not move); name aliases XInputGetState/SetState/GetCapabilities/GetStateEx -> "#2/#3/#4/#100".
2. kernel32.cpp: GetProcAddress by ordinal on a known HLE DLL looks up "#N"; sets ERROR_PROC_NOT_FOUND on miss (previously only warned).
3. xinput.cpp: new "#100" XInputGetStateEx = hle_XInputGetState + 0x0400 Guide bit from SDL_GAMEPAD_BUTTON_GUIDE; #2/#3/#4 marked x64-audited (struct layouts are identical on x64; the 9_1_0 twins already call them with x64=true).
4. advapi32.cpp, user32_input.cpp: items above.

Behavior change to know about: with xinput1_3 now loadable, the game's pad goes through the 1_3 path instead of the 9_1_0 IAT fallback. Same handlers underneath, but untested here (no builds/launches allowed). Verify with: pad input in the c1/start run, and the three warnings gone from the log. xinput1_4 and shell32 etc. (hle-audit-io row 11) are not added; no handlers for them exist.
