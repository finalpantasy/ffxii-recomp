# Save path data-safety audit (static, 2026-12-10)

Verdict: the game already writes saves through a temp file, but its commit step is a non-atomic `CopyFileW` over the slot, and the SwARc HLE `CopyFile` truncates the slot in place without fsync. A crash, kill or full disk during that copy leaves a truncated `FFXII_nnn`. If the copy fails and no `sav_org` backup was taken in that session, the game itself deletes the slot. `save-safety.patch` (coverage-swarc, `git apply --check` passes) makes the HLE commit atomic and keeps one `.bak`.

Sources: disassembly of `re/orig/FFXII_TZA.exe` (llvm-objdump, IAT names from llvm-readobj), `lanes/coverage-swarc/platforms/win32/src/win32/kernel32_file.cpp`, `ucrt_stdio.cpp`, `host_compat.h`, `lanes/coverage/src/save_{runtime,state}.cpp`, `analysis/formats/save.md`, `analysis/re-2026-12-09/hle-audit-io.md`, `reports/steam-usage.md`, `reports/static-1210/steam-fixes.md`.

## 1. How the game writes a save (writer 0x866200)

The exe imports none of CreateFileW, MoveFileExW, ReplaceFileW or FlushFileBuffers. Its save I/O uses only `_wfopen_s`/`_wfopen`, `fwrite`, `fclose`, `CopyFileW`, `_wremove` and `SetFileAttributesW`.

1. `GetTempPathW` (86626c). Builds `%TEMP%\sav_tmp` (r13, string 0x1ccfd70) and `%TEMP%\sav_org` (r12, 0x1ccfd80).
2. `SetFileAttributesW(x, 0)` on the slot, sav_tmp and sav_org (86636b-866381).
3. `_wfopen_s(sav_tmp, L"wb")` (866396). On failure it returns an error.
4. `fwrite` of the 12-byte header `SAFH`, size and `rand()&31` (8663fb). The header write's return value is ignored. Then zlib level 9 (0x87af40), RC4 through CryptEncrypt (0x865ae0), and `fwrite` of the body (866547). A short body write sets the error.
5. `fclose(sav_tmp)` (866562). Its return value is ignored, so a buffered ENOSPC that only shows up at close is lost.
6. `_wfopen(slot, L"rb")` checks whether the slot exists (86657d). If it exists and flag 0x2b40e04 is set, `CopyFileW(slot -> sav_org)` makes a backup (8665c7) and the flag is cleared. The flag is set at 3baee4/3bb915, so the backup happens only once per arming, not on every save.
7. Commit: `CopyFileW(sav_tmp -> slot, overwrite)` (8665e9).
8. If the commit fails:
   - with a sav_org backup from this arming: `CopyFileW(sav_org -> slot)` restores the old save (866605);
   - without one: `_wremove(slot)` (866611) deletes the old save. Error returned.
9. On success nothing cleans up: sav_tmp and sav_org stay in %TEMP%. Nothing at startup reads them back (no other xrefs to 0x1ccfd70/80), so they are no recovery path after a crash.

Error to UI: caller 0x8620e0 turns a nonzero writer result into status -3 at 0x2eaf8e0 (8620f9-86210b). The save menu at 0x3ba8cc polls that status. The step from -3 to the "save failed" text is inferred and was not traced to the string. Caller 0x8624f0 (862508) discards the writer result.

## 2. HLE behavior under that sequence (coverage-swarc, current)

| API | Behavior | Data-loss effect |
|---|---|---|
| `CopyFile` (kernel32_file.cpp:600) | Opens `to` with O_TRUNC, writes in a loop, closes, no fsync, ignores close() errors | Commit is in place: the old save is truncated before any new byte lands. A kill or power loss mid-copy leaves a short or empty slot. A short write sets an error, but errno can be stale |
| `fwrite`/`fclose` (ucrt_stdio.cpp:1111) | Host stdio. fclose returns host fclose's result | The game ignores it. ENOSPC at flush means a truncated sav_tmp gets committed. RC4 plus zlib then fails on load |
| `FlushFileBuffers` (:512) | fsync, always returns 1 | Not imported by FFXII; latent wrong success |
| `MoveFile`/`MoveFileExW` (:633) | Host `rename()` | On a Windows host (MinGW UCRT) `rename` fails if the target exists, so MOVEFILE_REPLACE_EXISTING always fails there. The comment "host renames are durable once they return" is also not true without a dir fsync on POSIX. Not imported by FFXII, but a latent bug for other guests. hle-audit-io.md listed MoveFile(Ex) as clean |
| `SetFileAttributesW` | No-op, returns 1 (hle-audit-io #9) | Harmless here: the game only clears attributes |
| `GetTempPathW` | `C:\TEMP\` mapped to `<data>/TEMP` | sav_tmp/sav_org sit in the per-user tree, on the same volume as saves |

Recomp-side sidecar (`save_state.cpp` Store): writes `<slot>.mods.tmp`, copies the old `.mods` to `.mods.bak`, then calls `MoveFileExW(REPLACE_EXISTING|WRITE_THROUGH)`. That is atomic, but the tmp is only `ofstream::flush`ed, never fsynced. Also, coverage-swarc never calls `GameConfig::file_closed`/`file_sync`: they are declared in runtime.h:33-34 and called only in `kimi-swarc-current`. Builds against coverage-swarc (coverage-build, coverage-shadow-build) therefore never store mod sidecars. `FileClosed` also re-reads the slot right after the guest's `CopyFileW`, and with the current HLE a crash between those two steps can catch a half-written file. `ValidVanilla` rejects it, so the sidecar is skipped and stays intact.

## 3. SteamID folder

This is a recap of steam-usage.md and steam-fixes.md, not re-derived. sub_862a40 builds `...\My Games\FINAL FANTASY XII THE ZODIAC AGE\<steamid64>\`. The offline `GetSteamID` never wrote the hidden return pointer, so the id was stack residue (0 by luck). `save_runtime.cpp` SlotPath hardcodes `/0/`, so any other id breaks mod-state load matching. `steam-fixes.patch` (step 3) writes a fixed id (default 0, `FFXII_STEAMID` override). Two items are still open:
- (a) SlotPath must use the same id as the patch, or derive the folder from the closed file path. `FileClosed` already gets the full host path.
- (b) Real Steam saves must be copied into `<data>/drive_c/Documents and Settings/Player/My Documents/My Games/FINAL FANTASY XII THE ZODIAC AGE/<id>/`.

## 4. Patch (`save-safety.patch`, applies to lanes/coverage-swarc)

- `CopyFile` writes to `<to>.tmp` with a full-write loop, fsyncs and checks close(). It copies the existing `<to>` to `<to>.bak` (best effort, warns on failure), replaces `<to>` with one `std::filesystem::rename` (MoveFileExW REPLACE_EXISTING on Windows hosts, rename(2) on POSIX), and fsyncs the parent dir on POSIX. On any error it unlinks the tmp, sets a real Win32 error and leaves `<to>` untouched.
- `MoveFile` uses the same replace-capable rename, which fixes MOVEFILE_REPLACE_EXISTING on Windows hosts.
- `FlushFileBuffers` reports fsync failure and invalid handles.

What this buys for FFXII:
- A kill or disk-full during the commit can no longer truncate the slot.
- When the commit fails, the game's own `_wremove(slot)` still runs and deletes the intact old save. `FFXII_nnn.bak` survives that and holds the previous good save.

The `.bak` also appears for the sav_org copy (`TEMP\sav_org.bak`). That is harmless; filter on the save folder if unwanted.

Not covered:
- a truncated sav_tmp from an ignored fclose ENOSPC. Fix option: make HLE `fclose` on a write stream fflush+fsync and keep a per-path "dirty/failed" mark that CopyFile refuses to commit, or verify `SAFH` plus size before committing.
- The sidecar tmp fsync in save_state.cpp, which is lane source and needs a one-line `fsync`/`_commit` before ReplacePath.

## 5. Checks done / not done

- Done:
  - Import names from the exe IAT.
  - Disassembly of 0x866200-0x86668a and of callers 0x8620e0/0x8624f0.
  - Wide strings `sav_tmp`, `sav_org`, `rb`, `wb` read from the exe bytes.
  - `git apply --check save-safety.patch` in lanes/coverage-swarc: OK.
- Not done (rules: no builds or runs):
  - Compiling the patch.
  - A kill-during-save test. Suggested: set `turn run` and a breakpoint or delay in HLE CopyFile after the tmp write, kill by PID, then confirm `FFXII_nnn` still decodes with `ffxii-story inspect`.
  - Confirming that libc++ `filesystem::rename` maps to MoveFileExW REPLACE_EXISTING in this llvm-mingw toolchain.
- Residual risk: HLE `open()` calls pass no O_BINARY on Windows hosts. Saves work today, so presumably `_fmode` is binary somewhere, but this was not verified.
