# review: steam-fixes.patch + steam-callbacks.patch (static, not compiled, not run)

## Verdict on steam-fixes.patch: correct, keep
- `Arg(c, 1)` is RDX: `src/x86/hle.h:73` `Arg()` on a Win64 (non-sysv) x64 guest maps 0..3 to rcx, rdx, r8, r9; `nargs` is unused for x64 (hle.h:15), so `OfflineGetSteamID, 0` is fine.
- MSVC x64 ABI for a member function returning a non-POD/class struct (CSteamID) by value: `this` in RCX, hidden return pointer in RDX, callee returns the pointer in RAX. The HLE return value goes to RAX (hle.h:15), and the patch returns `out`. Matches the caller in sub_1f3ed0 (buffer at `[rsp+0x20]`).
- `ContextInit` base+16 and per-interface objects: agree. `git apply --check` passes on coverage-swarc (CRLF preserved).
- Gap (as its own md says): SetAchievement/StoreStats unreachable without BLoggedOn=1 and a fired 1101. Fixed by steam-callbacks.patch.

## steam-callbacks.patch (on top of steam-fixes.patch; `git apply --check` passes on the patched file)
Evidence from FFXII_TZA.exe (re/bin/dis64):
- Ctor sub_20c730 builds three CCallback objects at mgr+0x20/+0x40/+0x60: vtables 906360/9063a0/9063e0, `[cb+8]` flags=0, `[cb+0xc]`=0 (filled by Register), `[cb+0x10]`=mgr, `[cb+0x18]`=handler (20c940 / 20cb20 / 20c8c0), then RegisterCallback(cb, 0x44d/0x44e/0x44f). Then GetAppID -> `[mgr]`, then sub_20ccc0: BLoggedOn (user slot 1) gates the tail jump to RequestCurrentStats (stats slot 0).
- Vtable slots (same for all three): slot 0 = 865550 (`jmp [vtbl+8]`, the 3-arg Run), slot 1 = 865540 (`m_Func(m_pObj, param)`, Run(void*)), slot 2 = GetCallbackSizeBytes (20c8a0 returns 0x18). MSVC reverse order of overloads confirmed.
- Handler 20c940: needs `(int64)[mgr] == [param+0]` (m_nGameID = 595520) and `[param+8] == 1`; then sets `[mgr+0x18]=1`, loops records 1..n: GetAchievement(name, &rec+0x190) (slot 6), GetAchievementDisplayAttribute "name"/"desc" (slot 12) formatted with %s into the record; then if all but record 0 are unlocked, grants record 0 via SetAchievement+StoreStats.
- Handler 20cb20 (1102): same game id / result check, logs only.

Design:
1. `RegisterCallback` stores (cb, id), sets `[cb+8] |= 1`, `[cb+0xc] = id`; `UnregisterCallback` removes every entry for cb and clears the flag.
2. `RequestCurrentStats` (stats slot 0) queues one UserStatsReceived {gameid 595520, eResult 1, steamid FFXII_STEAMID} (std::call_once), returns true.
3. `RunCallbacks` (called each frame from 7a312e) swaps the queue out under a mutex, copies the 0x18-byte payload into one guest heap buffer and calls `CallGuest(c, vtbl[1], {cb, param})` for every still-registered matching cb (re-checked per call, so a handler that unregisters is safe). Never fired synchronously from Request.
4. `BLoggedOn` (user slot 1) = 1, `GetAchievement` (slot 6) reports unlocks from the `set <name>` lines of the FFXII_ACH_FILE (persists across runs), `GetAchievementDisplayAttribute` (slot 12) returns "" instead of NULL, `SetAchievement` records the name, `StoreStats` also queues UserStatsStored (1102, logs "Stored stats for Steam").
5. Everything above is installed only when FFXII_ACH_FILE is set; unset = old behavior (BLoggedOn 0, no request, no callbacks fired since nothing is queued).

## Risks / untested
- Not built or run. Assumes the recomp lifted 865540, 865550, 20c940, 20cb20 (reached only through rdata vtables / member pointers); if not, the first RunCallbacks hits a missing-function fault, which names it.
- RunCallbacks is skipped while `[state+0x69]` is set, so the 1101 arrives some frames later; fine.
- If FFXII_ACH_FILE=1 and the save folder does not exist yet, reads/writes fail silently (unlocks still held in memory for the session).
- Test: FFXII_ACH_FILE=1, boot to title; log should show "Received stats and achievements from Steam"; trigger an unlock and see `set <name>` + `store` lines and "Stored stats for Steam"; restart and confirm GetAchievement reports it (no duplicate set on re-sync).
