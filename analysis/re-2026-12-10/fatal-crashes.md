# FATAL crashes from the stub census: root causes (static, 2026-12-10)

Sources: `c3/dev-7760.log:5389`, `c27/dev-7760.log:16238`, `c104/dev-7760.log:7` (+ `data-c104/ffxii/crashes/crash-1796746468-122848.txt`),
also `x3/x4/x6/dev7` (dev-7750 logs, Dec 7, outside the census scope), exe disassembly with `re/bin/dis64`, and git history of `lanes/coverage`.

Summary: none of the three is a recomp (lifter) bug. c3 = harness/mod-API bug (fixed 2026-12-07 23:52, 32af98c). c27 = harness forcing
an action the game never allows, landing on a retail null read (harness fixed 2026-12-08 02:17, ea99b74). c104 = host thread creation
failure under machine load, made much likelier by the 256 MB host stack being committed (not just reserved) per guest thread on Windows (open).
No later run hits any of them: `rg -l FATAL -g 'c*/*.log'` over coverage-run returns only c3, c27, c104 (last of them c104; runs go to c3050/cc1060).

One correction to the census: the "caller" line after the fault pc is not a caller. On Windows `ReadFaultContext` sets
`f.caller = *(uintptr_t*)cx->Rsp` (`src/runtime/platform_win.cpp:195`), which is a return address only at function entry. Mid-function it is
whatever the lifted code spilled there. In c27 `?+0x209c058` is a guest data value (near rdi=0x208D580), not code; in x3/x4/x6 it is `0x5`. Use
the guest stack lines instead.

## c3: write fault at guest 0xD3 (run 2026-12-07 23:08, ffxii_recomp-dev.exe)

- Guest chain (from return addresses; `dis64` on each call site): main loop `sub_22a9b6` -> `0x22ac17 call sub_2507c0` (per-frame update)
  -> `0x25082e call sub_248030` with `rcx = [0x208ea28]` (root of an object tree) -> `0x248044 call 0x1edda0` returned (`[rsp-8]=0x248049`).
- Fault instruction: `0x248050 mov [rbx+0xb4], r15d` or `0x248059 inc dword [r14+0xb4]` with rbx = r14 = 0x1F (dumped regs):
  0x1F + 0xB4 = 0xD3, the exact fault address. So `sub_248030` ran with its object argument = 0x1F.
- Cause: a native mod hook on 0x248030 called a guest function (`ffxii.call`) before `original(cpu)`. `CallGuest` loaded rcx/rdx/r8/r9 for
  the called function and did not restore them, so the hooked original ran with the other call's argument (0x1F, a small id/count). Commit
  `32af98c` (2026-12-07 23:52, "native mods: ApiCall keeps the caller's argument registers") describes exactly this and names the 0x248030 hook.
- Class: harness artifact (mod API bug in `CV/src/native_mods.cpp`). Not recomp, not retail. Confidence: high (address arithmetic matches
  exactly; the fix commit names the same hooked function; the crash predates the fix by 42 min and never recurs).
- Same class, likely: x3 (23:21), x4 (23:28), x6 (23:44) all read guest 0x0 on the same build with an identical host pc and guest stack
  (0x2EF2B9, 0x234866, 0x2A38E7, ... 0x22ABDD), all before the 23:52 fix and never after. Confidence: medium (not traced to the instruction).
- Fix: already in tree (`ApiCall` `Keep` struct restores rcx, rdx, r8-r11, xmm1-5). No further diff.
- Repro (only to confirm the fix; needs a game launch, not done here): on a build before 32af98c, install a Luau hook on 0x248030 that calls
  `ffxii.call(<any guest fn>, 0x1F)` and then `original(cpu)`; expect FATAL write at guest 0xD3 on the first frame. On HEAD: no fault.

## c27: read fault at guest 0x32 (run 2026-12-08 01:53, ffxii_recomp-dev.exe)

- Guest chain: field `sub_3191b0` -> `sub_307300` -> `0x307577 call sub_385f60` (battle action executor) -> `sub_386242` dispatches through
  `call [rbx+rax*8+0x1dda5c0]` (return 0x3863D7 at `[rsp+0x28]`) -> `sub_390390` (Steal's effect handler) -> `0x3903ad call sub_31b860`
  returned (`[rsp-8]=0x3903B2`, rax=0x13BA1480).
- Fault instruction (retail code, `sub_390390`):
  ```
  3903be mov rcx, [rax+0x698] ; test rcx,rcx ; je 3903d9
  3903ca cmp byte ptr [rcx+5], 1 ; jne 3903d9
  3903d0 mov rdi, [rax+0xe60] ; jmp 3903db
  3903d9 xor edi, edi
  3903db movzx eax, word ptr [rdi+0x32]   ; rdi = 0 -> read guest 0x32
  ```
  `sub_31b860` returns the actor whose `[+0x698]` equals the target argument; the target's byte `+5` was not 1, so rdi = NULL. The fault
  address 0x32 matches exactly.
- Cause: the dev `gambit` command (forced) ran "Ally: any -> Steal": an ally target for an enemy-only ability. The game's own menu refuses that
  pair via the gambit check 0x327A10, so retail never reaches the null path. Commit `ea99b74` (2026-12-08 02:17) records the same analysis
  and makes `gambit` call 0x327A10 first (`tools/ffxii-dev/src/cheat.luau:431,534`, check still present on HEAD).
- Class: harness artifact on top of a latent retail bug (retail has the same unguarded null read; it is unreachable through normal play).
  Not recomp, not HLE. Confidence: high.
- Fix: already in tree. Optional hardening, only if forced gambits must survive: an override on 0x390390 that returns early when
  `[actor+0x698]` is null or `byte [it+5] != 1`. Not recommended: it changes retail behavior for a state the game cannot reach.
- Repro (needs a launch): on HEAD, `gambit` with `force` for "Ally: any -> Steal" on a party member should still FATAL at guest 0x32;
  without `force` it should be refused by 0x327A10.

## c104: FATAL pthread_create failed (run 2026-12-08 11:14, ffxii_recomp-cheat.exe)

- Where: `SW/src/x86/process.cpp:302`, `SpawnHostThread`, called while the main guest thread (0100) creates a guest thread during boot
  (log line 7, after 6 lines of output; guest stack 0x5CD22E, 0x6AA5B2, 0x6BADB2 ...).
- Load evidence: line 2 of the same log is `[dev] cannot listen on 127.0.0.1:7760`, so another game instance already held port 7760 when
  c104 started: at least two games ran at once.
- Why load breaks it here: `kHostStack = 256u << 20` (`process.cpp:67`) is passed with `pthread_attr_setstacksize`. On MinGW the runtime is
  static winpthreads (`CMakeLists.txt:39-43`), whose `pthread_create` hands the size to `_beginthreadex`/`CreateThread` without
  `STACK_SIZE_PARAM_IS_A_RESERVATION`. Windows then treats it as the initial COMMIT size, so every guest thread charges 256 MB of commit
  (pagefile-backed) at creation, even though the comment says "only touched as needed" (true on POSIX, not on Windows). With about 17+ guest
  threads per game (tids 0100..0144 seen) that is several GB of commit per instance; two or more instances plus the rest of the machine can
  reach the system commit limit, and `CreateThread` fails (ERROR_NOT_ENOUGH_MEMORY / ERROR_COMMITMENT_LIMIT).
- Class: environment (resource exhaustion under load), amplified by a host-runtime sizing bug. Not recomp, not guest HLE. Confidence:
  medium-high that load caused it (port clash, single occurrence in 422 runs); medium on the commit mechanism (winpthreads behavior stated
  from its source as I recall it; not re-read here; check below).
- Check without a launch of the game: in any running instance, Task Manager "Commit size" (or `Get-Process -Id <pid>` `PagedMemorySize64`)
  vs working set; a commit far above the working set and near 256 MB x threads confirms it.
- Proposed fix (reserve, do not commit; and log the real error):
  ```diff
  --- a/src/x86/process.cpp
  +++ b/src/x86/process.cpp
  @@ static void SpawnHostThread(void* (*fn)(void*), void* arg) {
  +#ifdef _WIN32
  +  // CreateThread's size is a commit size unless told otherwise; reserve
  +  // the big stack and let it commit on touch, as on POSIX.
  +  struct Start { void* (*fn)(void*); void* arg; };
  +  auto* s = new Start{fn, arg};
  +  uintptr_t h = _beginthreadex(
  +      nullptr, unsigned(kHostStack),
  +      [](void* p) -> unsigned {
  +        Start st = *static_cast<Start*>(p);
  +        delete static_cast<Start*>(p);
  +        st.fn(st.arg);
  +        return 0;
  +      },
  +      s, STACK_SIZE_PARAM_IS_A_RESERVATION, nullptr);
  +  if (!h) {
  +    delete s;
  +    FatalF("_beginthreadex failed (errno %d, GetLastError %lu)", errno, GetLastError());
  +  }
  +  CloseHandle(reinterpret_cast<HANDLE>(h));
  +#else
     pthread_attr_t attr;
     pthread_attr_init(&attr);
     pthread_attr_setstacksize(&attr, kHostStack);
     pthread_t th;
  -  if (pthread_create(&th, &attr, fn, arg) != 0) FatalF("pthread_create failed");
  +  if (int e = pthread_create(&th, &attr, fn, arg); e != 0)
  +    FatalF("pthread_create failed (%d: %s)", e, strerror(e));
     pthread_attr_destroy(&attr);
     pthread_detach(th);
  +#endif
   }
  ```
  Needs `<process.h>`, `<windows.h>` under `_WIN32`. The lambda needs `__stdcall` on 32-bit hosts only (x64 has one convention). Check that
  nothing calls `pthread_self()`/`pthread_join` on these threads (winpthreads handles foreign threads for `pthread_self`; `SpawnHostThread`
  already detaches, so no join).
- Repro: start 3-4 instances together (or one instance with a small pagefile) and watch commit; the failure shows as this FATAL during boot.
  After the fix, commit per instance should drop by roughly 256 MB x guest threads and the FATAL should stop.

## Also worth fixing (diagnostics only)

```diff
--- a/src/x86/dispatch.cpp
+++ b/src/x86/dispatch.cpp
@@ LONG CALLBACK FaultHandler(EXCEPTION_POINTERS* ep) {
-  std::fprintf(stderr, "  pc %p, caller:\n", reinterpret_cast<void*>(fc.pc));
+  // fc.caller is the qword at host rsp: a return address only at function
+  // entry. Label it so it is not read as the faulting guest caller.
+  std::fprintf(stderr, "  pc %p, host [rsp] (return address only at entry):\n",
+               reinterpret_cast<void*>(fc.pc));
```
Better still, record the current lifted function's guest VA in a thread-local on entry and print it: both crashes here had to be located by
matching the fault address to instructions by hand.
