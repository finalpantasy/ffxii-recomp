# Hot guest functions and native-override candidates (static, 2026-12-10)

Static work only: no runs, no builds, no edits outside this file. Inputs: every existing hotprof `.tsv` under lanes/coverage-run, `dis64` / `callers64` / `xstr64` on the retail exe, `src/overrides.cpp`, `analysis/routine-overrides.md`, `analysis/guest-heap-fast-path.md`, `reports/perf.md`.

## Method
- Share = a function's `leaf` samples / all `leaf` samples of that profile (all threads, busy only), then the mean over the profiles in the scene. Leaf = own body only (lifted callees are separate host functions).
- Field (13 profiles): agent-perf/{field, hp2-field, hp2-f122, com-3600..3602, battle, battle2 (both are Giza idle field per perf.md)}, agent-perf2/bat-3610/3611 (Ozmone, no fight reached), agent-sync2/r4620, r4621, r4623 (0x213 + map load + talk). r4622 dropped (84 samples).
- Battle (1 profile): agent-perf/battle-real (the only capture with a real fight). One profile, so +-0.3 points is noise.
- Movie (2 profiles): agent-slow/m4470a/b (pre-rendered CG, libvpx 1.6 VP8 on the game main thread).
- Shapes come from a linear `dis64` of each function up to the first int3 (instruction counts are upper bounds when no int3 pad follows).

## Totals
- Field: all guest leaves 55.9% of busy leaf samples, spread over 2,670 functions; top 40 = 27.4%. Largest single guest leaf 2.3%. Host-side cost (NVIDIA driver, `ZwSetInformationThread`, memmove, `recomp::com::LookupRaw`, D3DKMT, `__dynamic_cast`, RtlFreeHeap/RtlSizeHeap, CallThunk) is larger than any guest function.
- Battle: guest 46.9% over 743 functions; top 40 = 22.4%. Same shape as field (no battle-only hot spot; perf.md agrees).
- Movie: guest 89.8% over 90 functions; top 40 = 86.8%. libvpx x86 asm (0x126xxx-0x14Cxxx) 51.1%, bool decoder / detokenize (0x17xxxx) 37.2%.
- Existing overrides still show as leaves: Body628B40 1.77% field / 1.49% battle, Body217150 0.79% / 0.37%, Body1E25F0 under 0.1%.

## What the hot functions are

Thread ids in battle-real: 93664 game, 94860 render, 88956 sound (6% of a core), 47960 other.

| fn | field / battle / movie % | thread | what it is (evidence) | overridden? |
|---|---|---|---|---|
| 0x5FD5F0 | 2.31 / 1.49 / - | game | byte classifier: `[rcx+2]-0x12`, byte table 0x6DD62C + jump table 0x6DD624, returns 0/1 (perf.md) | no; XMM-clean, rules forbid an entry hook |
| 0x1E2AF0 | 1.87 / 1.39 / - | game | per-object update, ~1,100 insns, 77 calls, xmm6-15 frame (perf.md: no inner loop) | no; not pure |
| 0x62A0A0 | 1.47 / 1.61 / - | render | draw-record walk issuing 25 render helper calls | no; not pure |
| 0x60B980 | 1.37 / 0.84 / - | game | 58 callers, 14 calls (2 indirect), pointer walking | no |
| 0x185100 | 1.27 / 0.84 / - | game | 4x3 affine matrix compose: 36 mulss + 27 addss + 34 shufps, reads [rcx] and [r8] (4 rows each), writes 64 B to [rdx] after all reads, xmm6-10 saved; 19 callers | no |
| 0x6238E0 | 1.15 / 0.90 / - | render | ring/array range walk on [rcx+0x9A8/0x9AC], 3 calls | no; XMM-clean |
| 0x60A010, 0x60A410 | 1.13+0.92 / 0.94+0.90 / - | game | two entries of one routine (shared tail 0x60AB06), 30 calls, loops | no |
| 0x2F4520, 0x2F5550 | 1.02, 0.44 / 0.39 / - | game | large logic (51 / 75 calls) | no |
| 0x80EDE0 | 1.02 (5 of 13 profiles) / - / - | stream | zlib 1.2.11 `inflate_fast` ("inflate 1.2.11" string; avail_in-5, out-257, lencode/distcode [r12+0x60/0x68], lenbits/distbits [+0x70/+0x74]); no calls, no xmm | no; XMM-clean |
| 0x5F08E0 | 0.95 / 0.87 / - | game | bitset / list scan (`and 0x7fffffff`, btr), embedded jump table | no; XMM-clean |
| 0x60C020 | 0.93 / 0.58 / - | game | pointer-chasing search, 2 calls | no |
| 0x6272C0, 0x629E50, 0x629970, 0x629CD0, 0x6224E0 | 0.90, 0.82, 0.31 / 0.74, 0.95, 0.23 | render | thin D3D/COM forwarding wrappers (perf.md: own code is a small part) | no |
| 0x7E0B60 | 0.57 / 1.02 / - | sound | sead audio voice/mixer update: 622 xmm ops, 169 float + 16 double, 18 indirect calls incl. imports 0x8C20B8/0x8C20C0 (CS enter/leave) | no; not pure |
| 0x40FF30, 0x418880 | 0.57, 0.46 / -, 0.55 | game | large float logic (226 / 65 float ops, 70 / 84 calls) | no |
| 0x1FAD50 | 0.42 / 0.48 / - | game | conditional struct copy: 51 movups gated by 13 tests | no |
| 0x46D380 | 0.42 / 0.48 / - | game | 3D grid hash / noise lookup: x,y,z in xmm1-3 divided by a constant, cvttss2si, masks, table at 0x1F004E0 (.data), 12 callers | no |
| 0x1854C0 | 0.40 / 0.23 / - | game | affine x 4x4 product: 48 mulss + 36 addss, [rdx] affine (translation at +0x30..0x38), [r8] matrix, writes 64 B to [rcx] | no |
| 0x1945B0 | 0.42 / 0.19 / - | game | 53 callers, small lookup with 2 calls | no |
| 0x217060 | - / 0.23 / - | game | vec4 x 4x4 (16 mulss + 12 addss), next to the 0x217150 override | no |
| 0x125420, 0x125260, 0x1223D0 | 0.35, -, 0.28 / 0.65, 0.36, 0.32 | sound | Vorbis-style MDCT butterflies (complex multiply a*c-b*d / a*d+b*c in an unrolled loop), dispatcher 0x125710; 0x1223D0 integer-heavy decode step | no |
| 0x671B10, 0x20E600, 0x1F49E0, 0x1D50D0, 0x202B70 | 0.39, 0.31, 0.29 / 0.55, 0.29 | game | 2-3 instruction getters (e.g. `mov eax,[rcx+0x74]; and eax,1`); cost is call/entry overhead | no; needs lifter inlining, an override cannot help |
| 0x808C40 | - / - / 0.39 | all | `__security_check_cookie` (2,390 callers) | no; lifter inlining |
| 0x174470 | - / - / 9.99 | movie | `vp8dx_decode_bool` (split = 1 + ((range-1)*prob >> 8)), calls fill 0x179ED0; 38 callers | no; XMM-clean |
| 0x1789B0, 0x178C70, 0x179FE0, 0x1790A0, 0x17B010, 0x174790 | - / - / 9.60, 2.02, 4.13, 1.78, 1.39, 2.59 | movie | detokenize (calls 0x174470 14x) and its parents/helpers; mb mode decode | no; XMM-clean tree |
| 0x129312, 0x1297DE | - / - / 9.06, 0.76 | movie | `vp8_dequant_idct_add_mmx` (pmullw by dq then IDCT) and DC-only IDCT add (paddw 4, psraw 3); no emms | no |
| 0x149DC0, 0x14A48A | - / - / 6.73, 5.35 | movie | libvpx SSE2 asm, 5+ args ([rbp+0x30]), xmm6-11 saved: loop filter class | no |
| 0x126550 + entries 1266C9, 1267FA, 12696A, 126B8B, 126CF9 | - / - / 5.32+2.92+1.25+1.57+1.10+0.52 = 12.7 | movie | one libvpx asm routine (shared tail 0x1274CC), MMX + SSE2, loops: subpixel predict class | no |
| 0x1275A0, 127887, 127BB3, 127F4D, 1283A6, 128905 | - / - / 1.02+2.68+1.17+1.49+2.17+1.52 = 10.0 | movie | one unrolled SSE2 routine (1,200 xmm ops, no loops), several lifted entries | no |
| 0x14C160 / 0x14C221 | - / - / 0.84 + 3.07 | movie | SSE2 dequantize (movd/pinsrw/pmullw), 6 callers | no |

Assumption behind every gain figure: lifted scalar SSE runs about 2-4x slower than the native equivalent and lifted MMX/SSE2 integer code (Ctx register file, per-op helpers) about 5-10x slower. Neither ratio is measured in this repo yet; Body217150 has a VERIFY count but no timing. Gains are % of the named thread's busy samples, before second-order effects.

## Top 10 override candidates (ranked by expected gain x feasibility)

| rank | VA (entry) | what | expected gain | convention / ABI notes | risk |
|---|---|---|---|---|---|
| 1 | 0x16DFE0 (VP8 decode, called from movie step 0x67A010; decoder ctx at movie object +0x2A8); alt 0x16E4A0 | whole-frame VP8 decode via host libvpx 1.6 (same version: identical output) | movie phase: ~90% of the main thread's busy time becomes ~5-10% (VP8 native with SIMD). Fixes the ~1 fps CG phases | Win64 entry; must write the decoded YV12 planes into the guest frame buffers and update the guest `vpx_codec_ctx`/frame list exactly as retail. The call tree touches XMM, so an entry hook is allowed | High: guest-visible decoder state (ref frames, frame-buffer pool, error fields). Check: VERIFY byte-compare of output planes for N frames, plus frame hashes against the lifted path |
| 2 | 0x126550 (internal entries 0x1266C9, 0x1267FA, 0x12696A, 0x126B8B, 0x126CF9) | libvpx subpixel predict asm (MMX + SSE2) | ~11% of movie main thread (12.7% x ~0.85) | x86_abi_support prologue: push rbp, args spilled to home space [rbp+0x10..0x28] (home-space writes are exempt), xmm6-7 saved; each internal entry needs its own hook or a hook on the true entry only if the inner ones are reached by jump | Medium: exact rounding of integer filters is easy (integer); several entries |
| 3 | 0x1275A0 (+ entries 0x127887, 0x127BB3, 0x127F4D, 0x1283A6, 0x128905) | unrolled SSE2 block routine | ~9% movie | same yasm prologue; rsp realigned (`and rsp,-16`); integer SIMD, bit-exact by construction | Medium |
| 4 | 0x149DC0 (+0x14A48A) | SSE2 loop filter | ~10% movie | 5+ args, 5th at [rbp+0x30]; saves xmm6-11 to stack (restore exactly) | Medium |
| 5 | 0x129312 (+0x1297DE) | MMX dequant + IDCT add, DC-only add | ~9% movie | MMX regs alias x87: no emms in retail, so the override must leave mm0-7 and the x87 tag word as retail does (or as the lifted Ctx expects) | Medium: MMX state is the trap |
| 6 | 0x185100 | 4x3 affine compose (out = [rdx], inputs [rcx], [r8]) | ~0.6-0.9% of game thread (1.27% field leaf x ~0.6) plus call overhead | XMM-using, so hookable; retail reads both inputs before the first store (alias-safe; keep that). Round like the scalar order (copy the Body217150 pattern: no FMA, NaN and non-default MXCSR fall back to the lifted body); leave xmm0 and rax as retail | Low: same template as 0x217150, VERIFY + C2 --abi exist |
| 7 | Body628B40 (existing override, 0x628B40) | rewrite the 4x3->3x4 and 4x4 transposes with `_mm_shuffle_ps` / `_MM_TRANSPOSE4_PS` instead of per-float integer copies | ~0.8% of render thread (1.77% field leaf, about half recoverable) | no ABI change; keep the 0xFFFFFFFF end marker and rax flow | Low: VERIFY harness already covers it |
| 8 | 0x1854C0 | affine x 4x4 product ([rcx] out, [rdx] affine, [r8] matrix) | ~0.25% game thread | as rank 6 | Low |
| 9 | 0x80EDE0 | zlib 1.2.11 `inflate_fast` -> native zlib 1.2.11 compiled against guest pointers (G(va)) | ~0.5-0.8% overall in map-load/streaming windows only | XMM-clean leaf: an entry hook breaks the XMM-clean fast path, so this needs a manifest-level substitution like the `crt 008C2FF8 strncmp` line, not SetEntryHook. Pointers in `z_stream`/`inflate_state` are guest VAs: translate on every load | Medium: must leave strm/state fields (hold, bits, next_in/out, mode) byte-identical |
| 10 | 0x46D380 | 3D grid hash / noise lookup (xmm1-3 in, table 0x1F004E0) | ~0.25% game thread | XMM-using; table is in .data, so confirm it is written only at init (xref64 on 0x1F004E0) before treating it as constant | Low-medium |

Not ranked, with reasons:
- 0x5FD5F0 (2.3%, the single hottest guest leaf in field): XMM-clean, rules forbid an entry hook. The cheap fix is lifter-side: resolve its jump table into a 256-entry 0/1 LUT at relift (only 0x5FD61B returns 1, per perf.md), or add a manifest native substitution.
- 0x174470 / 0x1789B0 / 0x179FE0 (bool decoder + detokenize, ~27% of movie): integer-only (XMM-clean) tree, so no entry hook. Rank 1 covers them; without rank 1 they need manifest substitution.
- Tiny getters (0x671B10, 0x20E600, 0x1F49E0) and `__security_check_cookie` 0x808C40: the cost is call and entry-hook-check overhead; an override adds a call. Lifter inlining of leaf functions under ~4 instructions is the fix.
- 0x1E2AF0, 0x62A0A0, 0x60A010/0x60A410, 0x2F4520, 0x7E0B60, 0x40FF30, 0x418880: large, impure, many callees (agrees with perf.md assessment).
- Sound thread (0x125420, 0x125260, 0x1223D0, 0x7E0B60): about 6% of one core, off the frame path; low frame-rate value.

## Bottom line
Field and battle are flat: no guest function is over 2.3% and the top 10 guest overrides add up to roughly 2-3% of the game thread. The host layer (driver, COM `LookupRaw` + `__dynamic_cast` + CallThunk, memmove, heap, sync) is the larger field/battle target. Movies are the one place a native override changes the experience: HLE the VP8 decode (rank 1), or as a smaller step, ranks 2-5 (about 40% of movie time).

Unverified: the speed ratios above; exact libvpx symbol names (inferred from code shape and the "WebM Project VP8 Decoder v1.6.0" string); the role of 0x16DFE0 versus 0x16E4A0 as the right HLE entry (taken from perf.md's call chain, not re-disassembled).

## Per-scene top-40 guest leaves
### field (guest leaf, % of all-thread busy leaf samples, mean over profiles; samples; profiles)

| # | fn | share | samples (n) |
|---|---|---|---|
| 1 | f_005FD5F0 | 2.310 | 1558 (13) |
| 2 | f_001E2AF0 | 1.874 | 1352 (13) |
| 3 | f_0062A0A0 | 1.473 | 1749 (13) |
| 4 | f_0060B980 | 1.370 | 770 (12) |
| 5 | f_00185100 | 1.267 | 793 (13) |
| 6 | f_006238E0 | 1.146 | 1202 (12) |
| 7 | f_0060A010 | 1.132 | 1007 (13) |
| 8 | f_002F4520 | 1.022 | 439 (12) |
| 9 | f_0080EDE0 | 1.019 | 313 (5) |
| 10 | f_005F08E0 | 0.952 | 750 (13) |
| 11 | f_0060C020 | 0.930 | 675 (13) |
| 12 | f_0060A410 | 0.919 | 1020 (12) |
| 13 | f_006272C0 | 0.895 | 795 (13) |
| 14 | f_00629E50 | 0.823 | 1076 (13) |
| 15 | f_00602A40 | 0.718 | 591 (12) |
| 16 | f_001F8D10 | 0.698 | 594 (13) |
| 17 | f_007E0B60 | 0.573 | 77 (5) |
| 18 | f_0040FF30 | 0.565 | 206 (11) |
| 19 | f_00418880 | 0.455 | 296 (12) |
| 20 | f_002F5550 | 0.444 | 245 (13) |
| 21 | f_001945B0 | 0.424 | 254 (12) |
| 22 | f_001FAD50 | 0.424 | 355 (12) |
| 23 | f_0046D380 | 0.420 | 344 (11) |
| 24 | f_0053AB50 | 0.401 | 308 (13) |
| 25 | f_001854C0 | 0.400 | 312 (13) |
| 26 | f_00671B10 | 0.392 | 561 (12) |
| 27 | f_005EB370 | 0.391 | 329 (12) |
| 28 | f_00125420 | 0.352 | 53 (6) |
| 29 | f_001E6400 | 0.343 | 262 (13) |
| 30 | f_0041BC40 | 0.338 | 80 (10) |
| 31 | f_00602EA0 | 0.332 | 282 (12) |
| 32 | f_00629970 | 0.308 | 256 (12) |
| 33 | f_0020E600 | 0.305 | 208 (13) |
| 34 | f_00202FE0 | 0.296 | 186 (13) |
| 35 | f_001F8C00 | 0.294 | 39 (7) |
| 36 | f_001F49E0 | 0.290 | 53 (9) |
| 37 | f_0061DE20 | 0.287 | 156 (10) |
| 38 | f_001223D0 | 0.282 | 36 (6) |
| 39 | f_005FDEA0 | 0.281 | 341 (12) |
| 40 | f_0042C410 | 0.281 | 50 (9) |

### battle (guest leaf, % of all-thread busy leaf samples, mean over profiles; samples; profiles)

| # | fn | share | samples (n) |
|---|---|---|---|
| 1 | f_0062A0A0 | 1.614 | 100 (1) |
| 2 | f_005FD5F0 | 1.485 | 92 (1) |
| 3 | f_001E2AF0 | 1.388 | 86 (1) |
| 4 | f_007E0B60 | 1.017 | 63 (1) |
| 5 | f_00629E50 | 0.952 | 59 (1) |
| 6 | f_0060A010 | 0.936 | 58 (1) |
| 7 | f_0060A410 | 0.904 | 56 (1) |
| 8 | f_006238E0 | 0.904 | 56 (1) |
| 9 | f_005F08E0 | 0.872 | 54 (1) |
| 10 | f_00185100 | 0.839 | 52 (1) |
| 11 | f_0060B980 | 0.839 | 52 (1) |
| 12 | f_001F8D10 | 0.742 | 46 (1) |
| 13 | f_006272C0 | 0.742 | 46 (1) |
| 14 | f_00125420 | 0.646 | 40 (1) |
| 15 | f_0060C020 | 0.581 | 36 (1) |
| 16 | f_00418880 | 0.549 | 34 (1) |
| 17 | f_00671B10 | 0.549 | 34 (1) |
| 18 | f_001FAD50 | 0.484 | 30 (1) |
| 19 | f_0046D380 | 0.484 | 30 (1) |
| 20 | f_00602A40 | 0.436 | 27 (1) |
| 21 | f_005EB370 | 0.403 | 25 (1) |
| 22 | f_002F4520 | 0.387 | 24 (1) |
| 23 | f_0061E6B0 | 0.371 | 23 (1) |
| 24 | f_00125260 | 0.355 | 22 (1) |
| 25 | f_001AC720 | 0.355 | 22 (1) |
| 26 | f_001223D0 | 0.323 | 20 (1) |
| 27 | f_0020E600 | 0.291 | 18 (1) |
| 28 | f_00202B70 | 0.274 | 17 (1) |
| 29 | f_00602EA0 | 0.274 | 17 (1) |
| 30 | f_006224E0 | 0.274 | 17 (1) |
| 31 | f_001D50D0 | 0.242 | 15 (1) |
| 32 | f_001854C0 | 0.226 | 14 (1) |
| 33 | f_00217060 | 0.226 | 14 (1) |
| 34 | f_00608DD0 | 0.226 | 14 (1) |
| 35 | f_00629970 | 0.226 | 14 (1) |
| 36 | f_007D9770 | 0.226 | 14 (1) |
| 37 | f_005FDEA0 | 0.210 | 13 (1) |
| 38 | f_00629CD0 | 0.210 | 13 (1) |
| 39 | f_0018B1B0 | 0.194 | 12 (1) |
| 40 | f_001945B0 | 0.194 | 12 (1) |

### movie (guest leaf, % of all-thread busy leaf samples, mean over profiles; samples; profiles)

| # | fn | share | samples (n) |
|---|---|---|---|
| 1 | f_00174470 | 9.991 | 515 (2) |
| 2 | f_001789B0 | 9.601 | 488 (2) |
| 3 | f_00129312 | 9.062 | 471 (2) |
| 4 | f_00149DC0 | 6.727 | 343 (2) |
| 5 | f_0014A48A | 5.346 | 269 (2) |
| 6 | f_00126550 | 5.324 | 261 (2) |
| 7 | f_00179FE0 | 4.127 | 213 (2) |
| 8 | f_0014C221 | 3.072 | 160 (2) |
| 9 | f_001266C9 | 2.920 | 142 (2) |
| 10 | f_00127887 | 2.675 | 136 (2) |
| 11 | f_00174790 | 2.589 | 132 (2) |
| 12 | f_001283A6 | 2.168 | 107 (2) |
| 13 | f_00178C70 | 2.019 | 103 (2) |
| 14 | f_001790A0 | 1.781 | 92 (2) |
| 15 | f_0012696A | 1.568 | 76 (2) |
| 16 | f_00128905 | 1.518 | 78 (2) |
| 17 | f_00127F4D | 1.491 | 76 (2) |
| 18 | f_0017B010 | 1.387 | 69 (2) |
| 19 | f_001267FA | 1.250 | 60 (2) |
| 20 | f_00127BB3 | 1.165 | 59 (2) |
| 21 | f_00126B8B | 1.097 | 54 (2) |
| 22 | f_00179ED0 | 1.094 | 56 (2) |
| 23 | f_001275A0 | 1.019 | 52 (2) |
| 24 | f_0014C160 | 0.835 | 40 (2) |
| 25 | f_001738B0 | 0.791 | 39 (2) |
| 26 | f_001297DE | 0.763 | 39 (2) |
| 27 | f_00149370 | 0.693 | 36 (2) |
| 28 | f_00175070 | 0.582 | 29 (2) |
| 29 | f_00126CF9 | 0.517 | 25 (2) |
| 30 | f_00148B70 | 0.485 | 24 (2) |
| 31 | f_00808C40 | 0.387 | 19 (2) |
| 32 | f_001742D0 | 0.347 | 18 (2) |
| 33 | f_0017A0B0 | 0.344 | 18 (2) |
| 34 | f_0017A250 | 0.334 | 18 (1) |
| 35 | f_00133B40 | 0.298 | 15 (2) |
| 36 | f_00148C40 | 0.298 | 15 (2) |
| 37 | f_00173270 | 0.294 | 14 (1) |
| 38 | f_00174200 | 0.294 | 14 (1) |
| 39 | f_001294D0 | 0.273 | 13 (1) |
| 40 | f_00179460 | 0.254 | 13 (2) |

