# VP8 movie decode: guest libvpx 1.6.0 API map and host-libvpx HLE review (static, 2026-12-10)

Answer: vpx_codec_decode = f_0016DFE0, vpx_codec_get_frame = f_0016E040, vpx_codec_dec_init_ver = f_0016DEC0,
vpx_codec_destroy = f_0016DDD0. f_0016E4A0 is NOT the API: it is the VP8 iface's internal `vp8_decode`
(iface vtable slot +0x38), reached only indirectly from f_0016DFE0. The worktree attempt
(lanes/coverage-vp8, src/vp8_host.cpp) hooks the right three functions with the right layouts; it was never
linked (agent-vp8/build.out ends "moved to the slow lane ... exit 1", link.log has no "link exit" line, no
ffxii_recomp-vp8.exe exists). Shortest path: build it as is, run `FFXII_VP8_HOST=verify`, then `=1`.

Method: re/bin dis64/callers64/xref64/xstr64 on the Steam exe; generated table.cpp checked for lifted entries.

## 1. Guest libvpx public API (all verified by disassembly)

| VA | function | evidence |
|---|---|---|
| 0x16DEC0 | vpx_codec_dec_init_ver(ctx, iface, cfg, flags, ver) | `cmp [rsp+0x50],0xA` (VPX_DECODER_ABI_VERSION 10 = 1.6), `cmp [iface+8],5` (internal ABI 5), caps checks 0x40000/0x80000/0x100000, fills ctx, `call [iface+0x10]` (init), on failure calls 0x16DDD0 |
| 0x16DFE0 | vpx_codec_decode(ctx, data, data_sz, user_priv, deadline) | NULL/size checks -> err 8 (INVALID_PARAM), `call [iface+0x38]` with rcx=ctx->priv, deadline from [entry rsp+0x28]; stores result in ctx+0x10 |
| 0x16E040 | vpx_codec_get_frame(ctx, iter) | leaf, no .pdata; `jmp [iface+0x40]` with rcx=priv, rdx=iter; returns 0 on bad args. Lifted entry exists (table.cpp: f_0016E040) |
| 0x16DDD0 | vpx_codec_destroy(ctx) | `call [iface+0x18]` (destroy priv), zeroes ctx->name/iface/priv/err |
| 0x16F070 | vpx_codec_vp8_dx() | `lea rax,[0x1CDB290]; ret` |
| 0x16E070 | vp8_init (iface+0x10) | allocs 0x347, aligns 16, ctx->priv = alg_priv (0x330 bytes) |
| 0x16E4A0 | vp8_decode (iface+0x38) | no direct callers; tests alg_priv+0x2B8 (fragments.enabled) and data/size==0 flush path |

Call sites: one each, all in the movie object: init at 0x67A57D (open f_0067A480), decode at 0x67A091,
get_frame at 0x67A0AF and 0x67A1C5 (step f_0067A010), destroy at 0x67AAAB (close f_0067A9D0).
The end credits use the same player (only one decode call site in the exe).

## 2. Struct layouts (x64, libvpx 1.6)

vpx_codec_ctx_t at movie+0x2A8 (0x38 bytes): +0x00 name, +0x08 iface (0x1CDB290), +0x10 err (u32),
+0x18 err_detail, +0x20 init_flags (u32), +0x28 config.dec (cfg ptr, rewritten by vp8_init to a copy at
priv+0xD8), +0x30 priv (alg_priv).

vpx_codec_dec_cfg_t passed by the open (stack, rbp-0x20): threads = popcount(process affinity mask)
(GetProcessAffinityMask, fallback GetSystemInfo), w = 0x780, h = 0x438. flags = 0.

vpx_image_t (0x88 bytes): +0x00 fmt, +0x04 cs, +0x08 range, +0x0C w, +0x10 h, +0x14 bit_depth, +0x18 d_w,
+0x1C d_h, +0x20 r_w, +0x24 r_h, +0x28 x_chroma_shift, +0x2C y_chroma_shift, +0x30 planes[4],
+0x50 stride[4] (int32), +0x60 bps, +0x68 user_priv, +0x70 img_data, +0x78 img_data_owner, +0x7C self_allocd,
+0x80 fb_priv. The attempt's GuestImage() writes exactly this layout.

## 3. How the movie step consumes frames (f_0067A010, runs on its own guest thread)

Thread entry f_0067A230 (address taken at 0x67A85C in f_0067A7C6) calls f_0067A010, which loops until
movie+0x260 == 1:
1. pkt = f_006CC4F0(movie): returns a record in an in-memory packet buffer; size = pkt+4, data = pkt+0x10.
2. vpx_codec_decode(movie+0x2A8, data, size, NULL, 0); f_006CC550(movie) releases the packet.
3. iter = 0 (rsp+0x60) once per packet, then `while (img = get_frame(ctx,&iter))`:
   - buf = f_006CC6A0(movie+0xA8, [movie+0x52C]) acquires a slot in the frame ring; spins on f_006CC920 while
     ring free count < 3 (movie+0x2F0 = ring size).
   - three f_00679570(dst, dst_stride, src, src_stride, width, height) plane copies:
     Y: dst=buf+0x10, stride=width=[+0x2E0], h=[+0x2E4], src=img+0x30, src_stride=img+0x50;
     U: dst=buf+0x10+[+0x524] (w*h), w/h=[+0x51C]/[+0x520] (w>>1, h>>1), src=img+0x38, stride img+0x54;
     V: dst=that+[+0x528], src=img+0x40, stride img+0x58.
   - f_006CC710 commits the slot.
   f_00679570 does a single memcpy(stride*h) when src_stride == dst_stride, else a row loop.
Only planes[0..2] and stride[0..2] are read. Frame size [+0x2E0]/[+0x2E4] comes from the container
(mkvparser VideoTrack getters 0x802A00/0x802500 in f_0067A6BA), not from the image.

## 4. Review of the worktree attempt (branch vp8-hle-local, uncommitted)

Right:
- Correct addresses for decode/get_frame/destroy and iface; entry hooks via recomp::SetEntryHook (generated
  table is built with kLiftedEntryHooks = true, all three VAs are lifted entries); return by `c.rsp += 8`
  matches overrides.cpp Ret().
- Guest init still runs, so ctx->priv is valid and the guest destroy frees it. vp8 1.6 destroy with no
  decoder instance is safe. Because the guest decode never runs in =1 mode, libvpx's guest worker threads
  (created on the first decoded frame) are never spawned: a side win.
- iter handling matches the caller (reset when *iter == 0, writes 1 after a frame).
- Strides: Y 1920 (32-aligned) and chroma 960 (16-aligned) equal the movie's dst strides, so f_00679570 takes
  the single-memcpy path. Guest image memory comes from vm.Reserve/Commit (same API as mods.cpp).
- verify mode decodes with both and diffs every plane; VP8 output is bit-exact across libvpx versions, so any
  diff is a hook bug.

Missing / risks:
1. Never built or run. The build got starved in the turn queue (slow lane) and exited 1 before linking.
   Link line adds ${RECOMP_LLVM_ROOT}/lib/libvpx.a (A:/msys64/ucrt64/lib/libvpx.a, present, plus
   include/vpx headers). libvpx on mingw uses native win32 threads, so no -lpthread expected, but confirm
   at link.
2. Host cfg ignores the guest cfg (threads=4, no w/h). Fine for VP8; could copy threads from
   Rd<u32>(Rd<u64>(ctx+0x28)) if wanted. VP8 MT only helps when the stream has >1 token partition.
3. vm.Reserve is called from the movie thread on the first frame; confirm GuestAllocator is locked
   (guest_alloc.cpp). Cheap fix if not: reserve in a hook on 0x16DEC0 (main thread at open).
4. Odd sizes: the consumer uses w>>1, the hook copies (w+1)>>1; harmless for 1920x1080 (and the read stays
   inside the allocation either way).
5. A decode error leaves get_frame returning NULL (skipped frame), same as the guest.
6. kInit hook is declared but unused: fine.

## 5. Shortest path to a working replacement

1. Build coverage-vp8 (agent-vp8/build.sh) as a `turn run` job when a slot is free; check link.log for
   "link exit 0" and the "[vp8host] 3 of 3 hooks installed" stderr line at start.
2. `run.sh <id> verify`: expect "verify frame N 1920x1080: 0 bytes differ" lines and "0 bad frames".
3. `run.sh <id> 1`: expect the "[vp8host] frame N ... host decode X ms/frame" line (1080p VP8 single-thread
   is a few ms/frame natively) and movie fps against the 0.85 fps baseline (`run.sh <id> off`).
No further functions need overriding: decode + get_frame + destroy cover all four call sites; the hot guest
functions (f_00174470 bool decoder, f_001789B0 tokens, f_00129312 MMX IDCT, f_00149DC0 SSE2) are only reached
through vp8_decode (f_0016E4A0), which no longer runs.

## 6. Webm demux

The container is libwebm mkvparser (RTTI .?AVIMkvReader@mkvparser@@, SimpleBlock, Track; file name format
"%s%s.webm" at 0x8F8D70 used by f_001B7FA9, which also calls the movie open). The decode thread does not
parse Matroska itself: f_006CC4F0 walks length-prefixed records in a preloaded buffer (via f_006CC7C0), also
used at 0x6796CA and 0x67AC77 (likely the audio side). It was not a listed hotspot; HLE of the demux is not
needed for speed. If ever wanted, the cut point is the mkvparser reader feeding that buffer, not f_006CC4F0.

Not done: no runtime check (static task); GuestAllocator thread safety not read.
