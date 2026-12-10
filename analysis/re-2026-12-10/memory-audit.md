# Memory audit, static (2026-12-10)

Scope: guest address space, `recomp::GuestHeap`, host-side cost per guest object, growth across map loads. Static reading only: nothing built or run. Sources: SwARc `src/runtime/guest_memory.*`, `guest_alloc.*` (lane coverage-swarc), `platforms/win32/src/win32/{kernel32,kernel32_sync,process,com,dxvk,d3d11}.cpp`, `coverage/analysis/guest-heap-fast-path.md`, `reports/perf.md` rows 38 and 41, `agent-soak/soak.tsv`, `agent-leak2/leak-ab.clean.csv`.

## What the run logs show

| Run | Start WS / private / handles | End | Shape |
|---|---|---|---|
| Soak c1120, 480 s sampled, warps 213 -> 122 -> 213 -> 0FD -> 122 | 1472 / 7906 MB / 715 | 2678 / 9304 MB / 858 | Flat between loads, steps at loads: +702 MB WS at the first warp (t131), +188 (t246), +156 (t363), +92 (t480). Private never drops. |
| A<->B 0x215/0x213 (3450) | 1225 / 7686 / 768 | 1755 / 8214 / 859 after 4 warps | WS +239, +218 on first visits, +21, +52 on repeats. Private flat after w2 (8171 -> 8140 -> 8214). |

Reading: a bounded per-map cache plus a heap that never gives pages back, not a linear leak. Repeat visits still add 20-50 MB WS, which fits fragmentation (new blocks not fitting old holes) better than a true leak; 4 cycles are too few to tell. `leak-six.csv` (six-map run) does not exist yet. No log has heap-internal numbers (used, free, largest free block, segments, chunks), so the split between guest heap, D3D shadows and host DXVK memory is unknown: see "Instrumentation" below.

Private bytes are about 5x WS from the first sample (7.9 GB vs 1.5 GB): most committed memory is never touched. See issue 2.

## Address space layout and limits

- One host reservation: 4 GiB for x86 guests, 64 GiB plus an equal inaccessible guard for x64 guests (`GuestMemory::Reserve`, preferred bases 0x10_0000_0000 / 0x200_0000_0000). Guest address = base + va.
- x86: allocator range 0x10000 .. kThunkBase; module region 0x70000000 (2 MiB); TEBs grow down from 0x7FFDE000; PEB 0x7FFDF000. x64: allocator from the image's user low bound to kTebLo64 (kTebTop64 - 16 MiB), everything above 4 GiB.
- Per-guest-page table `pages_`: 1 byte per 4 KiB page, 1 MiB for x86, 16 MiB for x64. Not locked: `GuestMemory::Commit/Decommit` callers serialize through `GuestAllocator::mu_`, but `GuestHeap::NewChunk` and `Grow` call into it under different locks only via `vm_` (which takes `mu_`), so this holds today; any direct `mem.Commit` from HLE code would race.
- Host VM: `VmSetAccess` = `VirtualAlloc(MEM_COMMIT)`, `VmDiscard` = `VirtualFree(MEM_DECOMMIT)`. Every guest commit is charged to host commit (private bytes) immediately, touched or not.
- `GlobalMemoryStatusEx` (x64) reports fixed 16 GiB total / 12 GiB free physical and the whole arena as free virtual. Not tied to the host.

## Ranked issues

### 1. Guest heap never returns memory (WS ratchet). High.
- General path (blocks > 1 KiB): `GuestHeap::Free` coalesces into `free_` but never discards pages; segments are never released until `HeapDestroy`. Once touched, a freed 8 MiB texture staging block stays in WS forever.
- Small path: each size class keeps its peak (documented limit); per-shard bump chunks leave up to 8 shards x 64 classes x 64 KiB = 32 MiB of partly used chunks.
- This alone explains "WS never drops after loads" and the step shape in both runs.
- Fix: in `Free`, after coalescing, if the merged free block covers whole host pages beyond a threshold (say 256 KiB), `VirtualAlloc(MEM_RESET)` or `DiscardVirtualMemory` the interior pages (drops WS, keeps commit, contents may be lost, which `Alloc(zero)` already handles by memset). Optionally `VmDiscard` + recommit to also drop commit. Release a non-first segment when it becomes one free block. Small path: when a chunk's live count reaches 0 and the class free list exceeds N chunks, return the chunk (needs a per-chunk live counter and removing its slots from the free list; do it at a quiet point such as map load).

### 2. Commit charge 5x WS (private 7.9-9.3 GB). High on 16 GB machines.
- `GuestHeap::Grow` commits a whole segment (>= 16 MiB) up front: comment says "committing is cheap", true on Linux overcommit, not on Windows where MEM_COMMIT charges the pagefile.
- Guest `VirtualAlloc(MEM_COMMIT)` of big pools maps 1:1 to host commits.
- The fake 12 GiB free physical in `GlobalMemoryStatusEx` may let the game size pools larger than the host can back (unverified: check whether FFXII reads ullAvailPhys).
- Fix: heap segments: reserve host-side and commit host pages on demand in `Alloc` (track a per-segment high-water mark; commit in 1 MiB steps), keeping guest-side bookkeeping "committed". Report real `GlobalMemoryStatusEx` numbers capped at the arena. Measure: log private bytes before and after the first heap segment and after each `VirtualAlloc` > 16 MiB.

### 3. Per-page commit syscalls and memset-before-decommit. Medium (load-time CPU, WS spikes).
- `GuestAllocator::Commit` loops per 4 KiB page and calls `mem_->Commit(p, 4096)` for each: one `VirtualAlloc` and one `watch::Release` per page. A 16 MiB segment = 4,096 syscalls; a 256 MiB guest pool = 65,536.
- `GuestMemory::Decommit(zero=true)` memsets every committed page before `MEM_DECOMMIT`. On Windows host page = guest page, so the decommit already zeroes; the memset only touches (faults in) pages that were never used, then throws them away. `VirtualFree(MEM_RELEASE)` of a large untouched reservation faults in all of it.
- Fix: in `Commit`, collect runs of uncommitted pages and commit each run in one call. In `Decommit`, memset only when `host_page_ > kPageSize` and the host page stays in use; otherwise skip it.

### 4. D3D11 Map shadows churn the large-block heap. Medium.
- `d3d11.cpp:972`: every `Map` takes a guest-heap shadow of the whole mapped size (`HeapAllocProcess`), copies the buffer in for non-DISCARD maps, and `Unmap` copies the whole shadow back. Sizes are > 1 KiB, so each Map/Unmap pair is a mutex plus three tree operations and a free that coalesces.
- `g_dyn` keeps one shadow per dynamic buffer (refs held by the table), swept every 600 lists and only at refcount 1. A guest that keeps a ring buffer alive keeps its shadow; that is bounded by live buffers, not a leak.
- Mixed lifetimes (per-frame shadows between long-lived map data) are the classic fragmentation pattern and fit "repeat visit still +20-50 MB".
- Fix: one persistent shadow per (resource, subresource), allocated on first Map and freed in `~DxvkObject`; skip the alloc/free entirely on later maps. Optionally serve shadows from a separate `GuestHeap` so per-frame churn cannot fragment the game's heap.

### 5. General-path worst cases. Medium-low.
- `EraseFree`: `free_by_size_.equal_range(size)` then a linear scan for the address: O(k) in the number of free blocks of the same size. Many equal frees (e.g. 4 KiB or 64 KiB buffers) make every alloc/free of that size linear. Fix: `std::set<std::pair<size, addr>>`.
- `IsSegmentStart` is a linear scan of `segments_`, called up to twice per `Free` and once per in-place `ReAlloc`. Every request > 16 MiB adds a segment of exactly that size, so the count grows with large allocations. Fix: a sorted vector with binary search, or an `unordered_set`.
- Segments never merge, and a block > 16 MiB gets its own segment that is never released: in an x86 guest this fragments the 2 GiB address space; in the x64 arena it only wastes commit (issue 2).
- `used_`, `free_`, `free_by_size_` are `std::map` nodes: about 3 host allocations per guest block on this path.
- Small-path cap: 8,192 chunks (512 MiB); past that, small requests silently fall back to the slow path. Free lists are host `std::vector<uint64_t>`, 8 bytes per freed slot, kept at peak.

### 6. Host cost per guest COM object. Low.
- Per object: a `g_objects` map node and `shared_ptr` control block (about 100 bytes), the host object (`DxvkObject` and its `mappings` map), a `dxvk Objects()` map node, and a 16/24-byte guest block. Soak: 1,150,658 publishes in 595 s, so allocation churn is real but objects are freed at the final `Release`.
- Static: `g_fast` 2^18 x 16 B = 4 MiB; `g_generation` 16 KiB.
- `As<T>` TLS cache: 4,096 x 24 B = 96 KiB per T per thread that calls it. 18 distinct T in the source; a render thread using 5-6 types holds about 0.5 MiB. Freed at thread exit, thread TEBs are recycled (`g_free_tebs`), so this is bounded by live threads, not map loads.
- Vtables (`g_vtables`) are allocated once per interface name and never freed: bounded.
- Leak risk is guest behaviour: a guest that caches D3D objects per map keeps `g_objects`/`Objects()` entries, which is correct.

### 7. Handles +143 over 4 warps (+20/min), jump +81 inside 0FD. Low until measured.
- `OnGuestThreadFinished` drops `g_thread_objs` but the `ThreadObject` lives while any handle does; if the game creates loader threads per map and never closes them, each keeps a host object. `g_mutexes` (weak_ptr list) is pruned only at thread exit.
- Fix: log a handle census by type at each map load to find which type grows.

### 8. `HeapDestroy` vs concurrent use. Low.
- `FindHeap` returns a raw `GuestHeap*` after dropping `g_heaps_mu`; `HeapDestroy` erases the `unique_ptr` under the same lock, so a concurrent `HeapAlloc` on that heap is a host use-after-free. Only matters if the game destroys a heap another thread still uses (a guest bug too). Fix: `shared_ptr` in `g_heaps`.

## Instrumentation to add before the next leak run

One `[mem]` line per map load (and on demand from the dev console): host WS/private/commit; per `GuestHeap` used bytes, free bytes, largest free block, segment count, small chunks per class; `g_objects.size()`, `Objects().size()`, `g_dyn` count and bytes; handle count by type. With that, the six-map cycle run separates heap fragmentation (free bytes rise, used flat), heap peak (both flat after first visit), and host-side DXVK/driver growth (WS rises, heap flat).

## Order of work

1. Instrumentation line (cheap, decides everything else).
2. Issue 1 discard on free + issue 3 run-batched commit and no memset (small, local to `guest_alloc.cpp` / `guest_memory.cpp`; the existing `guest_alloc` test covers them).
3. Issue 4 persistent Map shadows.
4. Issue 2 lazy host commit for heap segments, only if commit charge is a real limit on target machines.
5. Issues 5, 7, 8 as found by the numbers.
