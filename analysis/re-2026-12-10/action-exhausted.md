# Action exhausted (sead sound command pool), static RE 2026-12-10

Verdict: pool is 1024 entries, set by an immediate in the game's sound-init config (not a leak). The dispatcher already drains the entire pending queue on each pass, so the only way to exhaust 1024 entries is for the sound thread to stall for a long time (far beyond its 10 ms Sleep) while the game thread keeps posting. Best fix: enlarge the pool with one immediate patch (lowest risk). "Drain more" is moot, and "wake on enqueue" does not address a stalled thread.

## Findings (guest VA = image VA, base 0x120000; file offset = VA - 0x120A00 for .text, checked on the patch bytes)

| Item | Where | Confidence |
|---|---|---|
| Capacity 0x400 (1024) | `210855 mov dword ptr [rbp-0x80], 0x400` in sub_210760 (the only caller of sound init 7a4d50, call at 210889). The config struct is at rsp+0x50 (rbp = rsp+0x100), so [rbp-0x80] = cfg+0x30. Other cfg fields: +0x00 alloc fn 210ec0, +0x08 free fn 210eb0, +0x18 0x400, +0x1c 1, +0x20 0x60, +0x24 0x20, +0x2c 0x40, +0x38 config text, +0x40 0xf, +0x48/+0x4c 0x7c, +0x50 byte 0 | high (matches live agent-actexh/out.txt `cap=1024`) |
| Pool init | `7a4fad mov ecx,[rbx+0x30]` -> `call 7ab390`. 7ab390 stores cap at 2ead098, allocates cap*0x28 bytes of action bodies via 7ad550 (wraps the fn pointer at 2ead0b0 = cfg alloc, operator new 210ec0, so plain heap), stores it at 2ead0a0, builds two node lists of cap entries with 7ab240 (holder list 2ead010/020, pending node list 2ead040/050), then links every body onto the free list (head 2ead028, tail 2ead030, count 2ead03c) | high |
| Alloc | 7ab460: EnterCS(2ead070); if free head 2ead028 is null: *out = 0, LeaveCS, print "[sead][!!error!!]Action exhausted!!" (one print per failed call), return 0x80000001. On success it pops the body, moves the holder node to 2ead020, decrements 2ead03c and **returns with the CS still held**; the matching enqueue 7ab550 releases it | high |
| Enqueue | 7ab550: pops a node from 2ead050, appends to pending (head 2ead058, tail 2ead060, count 2ead06c), LeaveCS. If the node list is empty it returns 0xff000001 and the body would leak, but node usage is never above body usage (same cap, nodes are freed first), so this cannot happen | high |
| Producers | 34 sites of 7ab460, each in a small wrapper that does alloc -> write type/args -> 7ab550: 7a4390..7a46f0 (types 2,8,7,4,3,1,0x2e), 7a5300/7a5380 (0x30,0x32), 7a78b0..7a8590 (0xa..0x1c, 5), 7a8fe0..7a9650 (9,0x28,0x23,0x1c/6,0x21,0x1d,0x27,0x26). Busiest: 7a84a0 (type 0xa, 20 callers), 7a7a20 (type 0x10, 8 callers), 7a78b0 (7 callers). Type values come from the first `mov dword ptr [rax], imm` in each wrapper | high for sites, medium for type labels (the types were not mapped to play/stop/volume) |
| Consumer | Sound thread 7a5400 (SetThreadPriority from 7ad680, then a loop): QPC dt -> 7b1380, 7b6b00, **7ab5c0 (dispatcher)**, 7aaea0, 7b2920, 7b4a70, 7b52b0, 7b5ad0, 7b7d60, (7b82d0), 7b6050, 7b99b0, 7ad310([2ead0a8]) -> Sleep(10) -> until 2eacf8c | high |
| Dispatcher drains all | 7ab5c0: pops one pending node (frees the node at 7ab64c), LeaveCS, jump table `[0x120000 + type*4 + 0x68c080]` (types 0..0x35, the rest go to free). All 53 handler exits jump to 7abfac; 7abfac-7abffb returns the body to the free list; 7ac00f-7ac026 re-locks and **loops while pending head 2ead058 != 0**. No `ret` inside the handler body, so every popped action is recycled | high (scan of 7ab680..7abfc0: 53 `jmp 7abfac`, no other exits) |

## What a dropped command does
- The wrapper sees a negative result and returns -1 (for example 7a43bc `or eax,-1`). Nothing retries or queues it, so the command is gone.
- Effect depends on the type: a dropped play/trigger = missing sound; a dropped stop/release/fade = the voice keeps playing (a looping voice or BGM fade can stick until the next command for the same handle); a dropped volume/param = the old value stays. Which of the 54 types are stop-class was not mapped (the next step: read the jump-table targets at 0x7ac080).
- The log line is printed once per failed call. That is why c280 shows 99,536 lines: the print is spam proportional to post rate, and the pool does recover (bursts end).

## Why it exhausts
Draining everything every pass means 1024 posts must land within one stalled pass. At a healthy 10 ms pass that is about 100k posts/s, which does not happen. So each burst is a sound-thread stall: either a handler doing long work inside the dispatcher (bank/stream load at map load, device re-init on "Device Changed!"), one of the other per-pass updates (7ad310 stream service, 7b99b0), or the thread not being scheduled (host load; the sync fixes 4620-4623 already made this rarer: 0 exhausted in every run since, and agent-actexh/out.txt shows free=1024 pend<=7 at t=169..218 s).

## Fixes ranked by risk (lowest first)
1. **Enlarge the pool at init (recommended).** One 4-byte immediate, no code-shape change. Memory: 4096 x 0x28 = 160 KiB of bodies plus two 4096-entry node lists, all from the normal heap via 210ec0.
   - Guest memory/exe patch: VA 0x210858 (file 0xEFE58), dword `00 04 00 00` -> `00 10 00 00` (4096). Full instruction at VA 0x210855 / file 0xEFE55: `C7 45 80 00 04 00 00` -> `C7 45 80 00 10 00 00` (unique byte pattern in the exe, with the following `88 5D A0`).
   - For the recomp (lifted code, where patching the exe bytes does nothing): same value in the lifted body of sub_210760 at 210855, or a direct hook on entry to 7ab390 that sets ecx = max(ecx, 0x1000). Sketch:
     ```
     // direct_hooks: before guest 0x7ab390 (pool init, single caller 7a4fb0)
     if (ctx.rcx32 < 0x1000) ctx.rcx32 = 0x1000;
     ```
   - The patch must apply before sound init (sub_210760 runs once at boot). The 7ab390 hook is safer for the recomp because it does not touch the shared cfg that 7a4d50 reads for other fields (+0x30 is used only at 7a4fad; the static scan of 7a4d50..7a506b finds no other reader).
   - Limit: this only buys headroom (4x). A stall long enough to overflow 1024 posts can still overflow 4096.
2. **Rate-limit the log (cosmetic, zero risk to behavior).** In the HLE that receives the sead print (the 7a5570 log sink / OutputDebugString path), collapse repeats of "Action exhausted!!" to one line per burst with a count. This reduces I/O during the stall, which may shorten the stall itself.
3. **Drain more per loop: not needed.** 7ab5c0 already drains to empty (loop at 7ac026). No change.
4. **Wake the sound thread on enqueue (HLE side): not recommended.** The thread is not sleeping during a burst, it is stalled. A wake only cuts the 10 ms latency, and it adds a host event plus a hook on 7ab550 and a change to Sleep for one thread (medium risk, no gain on this failure).
5. **Fix the stall at its source (highest value, needs a live trace first).** Find which call in the 7a5400 loop is long during a burst (see live check), then fix that HLE (file/stream read, device change, CS wait).

## Live check (one)
With fix 1 applied, run the c280 scenario (talk target + map load + device change) and sample every 50 ms: u32 2ead098 (cap, expect 4096), 2ead03c (free), 2ead06c (pending), plus the sound thread's current guest RIP. Pass = 0 "Action exhausted" lines and min free > 0. Whatever RIP the sound thread sits on while pending climbs is the stall to fix (item 5). The previous sampler, agent-actexh/run.sh (2 s period), is too coarse to catch this.

Not done: mapping the 54 action types to play/stop (jump table 0x7ac080); LayAction pool (string 1cb57a8, xref 7bada7) not examined.
