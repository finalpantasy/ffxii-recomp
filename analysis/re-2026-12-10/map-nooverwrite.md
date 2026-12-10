# Map/Unmap shadow copies: trim to the bytes the game wrote

Patch: `A:/AI/ffxii-win/lanes/coverage-run/reports/static-1210/map-nooverwrite.patch` (against the coverage-swarc working tree; `git apply --check` passes; not compiled, no run: static task).

## Finding: NO_OVERWRITE is the small part; DISCARD is the cost

Measured map mix from `A:/AI/ffxii-win/run/win-mapstat.log` (RECOMP_D3D_MAP_STATS, 1.52M maps, run reached frame 3024 at 66.7 s, so about 500 maps per frame). Type 4 = WRITE_DISCARD, 5 = NO_OVERWRITE:

| Buffer | Map type | Maps | Per frame | Bytes Unmap copies per frame today |
|---|---|---|---|---|
| VB 32,736 B | DISCARD | 533,554 | ~176 | ~5.78 MB |
| IB 32,768 B | DISCARD | 533,554 | ~176 | ~5.78 MB |
| CB 4,096 B | DISCARD | 169,309 | ~56 | ~229 KB |
| VB 192 B | NO_OVERWRITE | 169,227 | ~56 | ~10.8 KB written + ~10.8 KB read back from host memory |
| CB 1,520 B | DISCARD | 44,563 | ~15 | ~22 KB |
| CB 32 B | DISCARD | 69,652 | ~23 | ~0.7 KB |

Total today: about 11.8 MB per frame written into host-visible (write-combined on DXVK/driver) memory, plus about 350 guest-heap alloc/free pairs per frame. The only NO_OVERWRITE buffer is 192 bytes, so the read-back the task names costs about 10.8 KB per frame. The real cost is Unmap copying the full 32 KB shadow after every DISCARD of the VB/IB pair, whatever the game wrote.

## Scheme (default path only: no recording, buffers, subresource 0, DISCARD or NO_OVERWRITE)

1. Each `DxvkObject` keeps one guest shadow across maps (`shadow`, `shadow_size`), no alloc/free per map.
2. Each shadow has a random 32-bit `poison` word (splitmix64, never 0 or 0xFFFFFFFF). Invariant: bytes from `shadow_end` on hold poison; bytes before it are what the game last wrote.
3. DISCARD map: refill only `[0, shadow_end)` with poison (cost scales with the last write, not the buffer), set `shadow_end = 0`. No read-back.
4. NO_OVERWRITE map: no read-back; the shadow already holds the buffer's defined contents. Read back once only when `shadow_stale` (first map of a buffer created with initial data, after a GPU copy into it, or after a map that went through the old path).
5. Unmap: `n = max(shadow_end, PoisonEnd(shadow))`, where `PoisonEnd` scans from the back 32 bytes at a time for the last non-poison word. Copy `[0, n)` to the host, set `shadow_end = n`.
6. Recording path (`g_rec.deferred`), textures, READ/WRITE/READ_WRITE maps and sizes not a multiple of 4 keep the old code. `RECOMP_D3D_MAP_FULL=1` turns the scheme off. `RECOMP_D3D_MAP_STATS=1` now also logs copied vs full bytes every 20,000 unmaps.

Per-map CPU cost added: poison refill of the last written length (cached guest memory) plus a backward scan of the untouched tail (at most 32 KB in L1/L2, about 1k iterations of four 64-bit XORs). Both run on cached memory and replace a 32 KB write into write-combined memory plus a heap alloc/free.

## Correctness argument

- DISCARD: D3D11 leaves the whole buffer undefined after a DISCARD map, so a draw can only rely on bytes written in this map. Every word the game wrote that differs from poison is below `n` and gets copied. The only way to lose a write is for the game's last written words to equal poison exactly. Poison is random and independent of game data, so the chance per buffer is 2^-32 per distinct trailing value. Even then the lost words must also be read by a draw.
- NO_OVERWRITE: dynamic buffers are GPU read-only, and Map is the only CPU write path, so the shadow equals the host buffer on every byte a draw may use. The exceptions are covered: initial data (stale on creation), Copy*Resource into the buffer (`MarkShadowStale` in both handlers), and old-path maps (mark stale). `[0, n)` includes everything defined before, so in-flight regions get identical values, the same race the current full copy already has. Bytes above the previous end that the game did not write get poison, which is no worse than the undefined contents they had.
- Ownership: a persistent shadow is never handed to `g_dyn`, never freed at Unmap (`DxvkMapping::persistent`), and is freed once in `~DxvkObject`, which also skips persistent mappings so nothing is freed twice.
- `g_buffer_upload_hook` now gets `n` instead of the full size. The tail it no longer sees was garbage before too.

## Risks

1. Hidden reliance on DISCARD keeping contents. The old path allocated and freed a same-size shadow every map, so the heap likely handed back the previous block and the "garbage" tail was often last map's data. If the game (wrongly) draws bytes it did not rewrite after a DISCARD, the old HLE hid that and this patch would show it as flicker or missing geometry. Native D3D11 drivers do not keep contents either, so this is unlikely for a shipped PC build. The A/B below would catch it.
2. Guest code that writes through a mapped pointer after Unmap now writes into the kept shadow. Those bytes count as written on the next Unmap, so the cost is extra copying, not corruption.
3. Concurrency is unchanged: kept-shadow fields are touched only in Map/Unmap of the same object, with the same (lack of) locking as `mappings`.
4. Compile is unverified (no builds allowed in this task). Uses `<atomic>`, `<chrono>` and `<algorithm>`, already included in d3d11.cpp.

## Bytes saved per frame (estimate)

- NO_OVERWRITE (the task's case): ~10.8 KB per frame of host-memory read-back removed. The 192-byte write stays.
- DISCARD trim: depends on how much of each 32 KB VB/IB the game fills, which no log records. With ~176 VB+IB pairs per frame, a typical immediate-mode draw likely writes a few hundred bytes to a few KB. At 2 KB average per map, copies drop from ~11.6 MB to ~0.7 MB per frame (~10.9 MB saved, ~94%). At 8 KB average, ~2.9 MB remain (~8.7 MB saved). Plus ~350 heap alloc/free pairs per frame removed.
- The new stats line gives the real number on the first run.

## A/B plan

1. Build once with the patch (BelowNormal, through `turn run`). Same save, same scripted input, same frame count (e.g. the 3024-frame route behind win-mapstat.log).
2. Run A: `RECOMP_D3D_MAP_FULL=1 RECOMP_D3D_MAP_STATS=1`. Run B: `RECOMP_D3D_MAP_STATS=1` only. Capture frame dumps (`frame-NNNNNN.ppm`) at the same frame indices.
3. Correctness: hash or diff every dumped frame A vs B. They should match bit for bit. Any differing frame means risk 1 (or a missed write path); bisect by forcing full copy for IB or VB only.
4. Bytes: B's `[d3d11] unmaps N: copied X of Y bytes` line gives the copied/full ratio; A's line gives the baseline (X = Y).
5. Time: frame-time median and p99 over the same span (hyperfine across 3 runs each, or the existing frame-timing log). Also check that guest-heap working set stays flat.
