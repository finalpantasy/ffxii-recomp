# c104 thread stack: verification (static, 2026-12-10)

Verdict: claim confirmed in our code; the winpthreads half is unverified locally.

- Creation path: `coverage-swarc/src/x86/process.cpp` `SpawnHostThread` (line ~302) does `pthread_attr_setstacksize(&attr, kHostStack)` with
  `kHostStack = 256u << 20` (line 67) then `pthread_create`; failure is `FatalF("pthread_create failed")` with no errno. Callers: guest threads
  (`GuestThreadMain`, line ~326), service threads (~353), `BesideMain` (~406).
- Win32 HLE side (`platforms/win32/src/win32/kernel32_sync.cpp:741` CreateThread, `ucrt.cpp:292` _beginthreadex) funnels into the same spawn;
  it does not call the host CreateThread itself, and nothing in `coverage/src` creates guest threads (only tool threads via std::thread).
- It does NOT use STACK_SIZE_PARAM_IS_A_RESERVATION (grep: the only mention is a comment in ucrt.cpp about guest flags).
- Not confirmed: that winpthreads' `pthread_create` omits the reservation flag. No winpthreads source is on this machine; from memory it calls
  `_beginthreadex(NULL, stack_size, ..., CREATE_SUSPENDED)`, i.e. size = initial commit. Confirm in an instance with the commit check in fatal-crashes.md.
- Also the main guest thread on Windows uses a platform fiber (`stack = nullptr`), so only spawned threads are affected.

Patch (`thread-stack.patch`, `git apply --check` passes against the current working tree of coverage-swarc, which has uncommitted edits to this file):
on `_WIN32`, `SpawnHostThread` calls `_beginthreadex` directly with flag 0x10000 (reserve only), closes the handle (detached), and on failure logs
`errno` and `GetLastError()` before FatalF. POSIX path unchanged. Untested (no build allowed). Risk: threads no longer go through
`pthread_create`, so `pthread_self`/pthread TLS destructors on those threads are not set up; grep for `pthread_` use inside guest/service
thread bodies before merging.

Apply note: the tree file is CRLF while the index is LF (autocrlf off), so use `git apply --check --ignore-whitespace thread-stack.patch` from
`coverage-swarc` (passes); plain `git apply --check` rejects the CRLF context lines.
