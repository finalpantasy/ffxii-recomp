# Float-to-int truncation of the time scale (static pass, 2026-11-28)

Question: where does a value derived from the time scale 0x1DFE0BC (30/R) go through a float-to-int conversion and then feed a counter or a compare, so that it truncates to 0 above 60 fps? Result: no new GAP. The one known site, 0x3A7050 (dt from 0x24B9B0), is already hooked (0x3A708D and 0x3A713D in `lifter.manifest`, `par_fade_3a7050`). Two sites are UNSURE.

## Method (read versus inferred)

Read: every function in `generated/full/gen_*.cpp` (43,287 functions) was parsed from the `// <VA> <instruction>` comments. A linear taint pass marked xmm registers loaded from 0x1DFE0BC (and, in a second run, 0x1DFE0B8), followed them through moves, arithmetic, stack and field stores, and into `cvt(t)ss2si`, `cvt(t)sd2si`, `cvt(t)ps2dq`. It also recorded every `call` with a tainted xmm0..xmm3, and, for every callee, which incoming xmm argument reaches a conversion (also when the argument is first copied to another register, as xmm6 in 0x3A7050). Constants were read from the owner's `FFXII_TZA.exe` 1.0.4.0. Every site below was then read by hand.

Inferred: what each integer is used for comes from the surrounding instructions, not from a running game. Nothing was run.

Limits: the pass is linear (it ignores branches), follows memory only by operand text inside one function, and follows calls one level. A dt stored in an object field and converted by another function later is not covered. x87 `fistp` was not searched. Taint through float state gives false positives (for example 0x519B60 -> 0x46FAE0, a table lookup on an accumulated float position).

## Table

BC = 0.5 at 60 fps and 0.25 at 120. B8 = round(R/30), so 2 and 4.

| Conversion | Function | What the int is | At 60 / at 120 | Verdict |
|---|---|---|---|---|
| 0x3A7089, 0x3A7139 | 0x3A7050 (dt = 2 x BC from 0x24B9B0 at 0x24BC16, 0x24BE28) | subtracted from word [rcx+0x35A] | 1 / 0 | Fixed already (hooks) |
| 0x35AF44 | 0x35AF20 | BC x 10000.0, added to the dword accumulator [0x22C8050], which wraps at 10000 | 5000 / 2500 | OK |
| 0x3FC56E, 0x3FC5BC, 0x3FC5F2 | 0x3FC510 | BC x (2730.67, 512, 1365.33, -2048) added to words [+0x28C], [+0x270] each update | 1365, 256, 682 / 682, 128, 341 | OK |
| 0x3FAA44 .. 0x3FAA94 (6) | 0x3FAA10 | table of BC x (4096, 2730.67, 2048, 1638.4, 1365.33, 1170.29); one entry goes into word [r8+0x288] | 2048 .. 585 / 1024 .. 292 | OK |
| 0x26AC3E, 0x26ACAE, 0x26D66E | 0x26AC00, 0x26AC70, 0x26D630 (0x26AAD0 has the same pattern without BC) | quotient of a float time against 2 pi, used to wrap the time (t -= n x 2 pi) | not a counter | OK |
| 0x26C343 | 0x26C330 | edx / BC, added to B4 and stored in words [+0x68], [+0x66] | 2 x edx / 4 x edx | Fixed for 144/165 (`par_delay_26c330`) |
| 0x2EC3B3 | 0x2EC380 | xmm2 / BC stored in word [+0x60] (a duration) | 2 x d / 4 x d | OK |
| 0x3E950D, 0x3E96CF | 0x3E94D0, 0x3E9690 | int / BC passed on the stack to 0x2A2650, 0x2A26A0 (a duration) | 2 x n / 4 x n | OK |
| 0x5122C6, 0x5122CC | 0x5121A0 | float angle state x table scale (sine table index) | not a step | OK |
| 0x51773F, 0x517759 | 0x517650 | same, angle from a float timer | not a step | OK |
| 0x514639, 0x5147B6.. | 0x5131C0 and its chunks 0x5139FE..0x514285 | duration x table; BC only multiplies the float step afterward (0x51465B) | not derived from BC | OK |
| 0x51DFE2.., 0x51E2F4.., 0x5159xx, 0x5181xx, 0x5190xx, 0x51A1xx, 0x46D5A0.. | 0x51DE30, 0x51E170, 0x515660, 0x517D74, 0x518F50, 0x519B60, 0x46D560 | angle to sine-table index or to 16-bit angle | not a step | OK |
| 0x3EBC70 | 0x3EBC50 (from 0x303FBE: xmm1 = B8 x 10.0) | one-time start value of a ramp | 20 / 40 | OK |
| 0x2337F6, 0x2357F5, 0x236011, 0x291418, 0x2FE81C, 0x30081C, 0x3012CF, 0x307F6E, 0x307F96, 0x30821F, 0x30AF60, 0x30AFA0, 0x317687, 0x319219, 0x319670, 0x319706, 0x321594, 0x3333E0 | B8 x constant (30.0, -30.0, 20.0), then multiplied or divided by integers | ticks to frames, exact | B8 is a whole number | OK |
| 0x3A7267 | 0x3A7050 | `cvttss2si ecx, [rdx+0x84]` stored to [rdx+0x80] | whole part of an accumulated float timer | OK |

Not derived from the time scale (checked, nothing to do): 0x2E28E0 (cvts 0x2E2F1A, 0x2E2F2F, 0x2E2F48 convert database floats; BC only scales a float at 0x2E2CE6), 0x3E3200 (cvts convert an angle; BC is stored as a float step), 0x418880 (cvt 0x41961F floors a float animation time; BC is subtracted as a float), 0x41C7C0 (BC stored as a float; cvt 0x41C802 rounds a stored frame), 0x4713A0 (float timer; cvts are angle table indices), 0x28CD10 (ease result), 0x3F6370 (table position).

Call level: 77 calls carry a BC-tainted xmm argument, to 62 callees. Only 0x3A7050 converts the dt argument to a counter. 0x3A7EE0 (dt in xmm0, calls 0x4FF0D0 per object with dt in xmm1) is OK: 0x4FF0D0 only jumps to 0x537BA0, 0x537CC0, 0x537FF0 and 0x5383B0, and none of them reads the incoming xmm1 (the xmm6 in them holds other values). The other external tail targets (0x3FA160, 0x255C50, 0x43EAB0, 0x2A7C70) contain no float-to-int conversion.

## UNSURE sites

0x26C343, function 0x26C330, called from 0x3425FD, 0x34D1DA, 0x34D9DD, 0x34E077, 0x34E397 with edx = the return of 0x267E10. Read: edx > 0 becomes `cvttss2si(edx / BC)`; the result is added to B4 and stored as words at [obj+0x66] and [obj+0x68], and B4 also goes into a float at +0x78. Inferred: edx is a delay in 30 Hz ticks and the words are countdown frames. The division scales up (2 x edx at 60, 4 x edx at 120, exact for powers of two), so it does not truncate to 0. At 144 and 165 the quotient loses its fraction: edx = 1 gives 4 instead of 4.8 and 5 instead of 5.5, up to 9% short for small delays (this adds to the whole-P error in open item 3 of `frame-timing.md`). What would settle it: log edx at the five callers; if it is usually 1 to 3, carry the fraction per site. Hook point if needed: 0x26C348, the instruction after the conversion (r8d replaced by the accumulated whole steps).

0x3A7267, function 0x3A7050 (the already-fixed fade function), near its end: `cvttss2si ecx, [rdx+0x84]` into [rdx+0x80], with rdx = [0x2EBEFB0]. Read: the source is a float field, not the xmm0 argument. Not read: who writes [rdx+0x84], so it is unknown whether that float is an accumulated dt. What would settle it: list the writers of that field of the 0x2EBEFB0 object and check whether any adds BC.

Settled (2026-11-29): 0x26C343 now goes through a hook at 0x26C348 that sets r8d so the stored count B4 + r8w is round((edx + 1) x R/30); at 60 and 120 fps that is the old integer, at 144 and 165 it no longer rounds down twice. In game (save 011, 144 fps, 240 s, `win-delay144.log`) the function ran 6 times, all with edx = 0 (count 5 = B4, the hook path not taken), with no fatal; the edx > 0 path has not run yet. Its callers (0x3425D0, 0x34D1B0 and the others) are event-script commands: edx comes from 0x267E10, which pops the script VM's argument stack (type 1 int, type 2 float truncated). A 144 fps final-boss checkpoint (`win-ck-bhm144.log`) and the dgl_g01 event checkpoint (`win-ck-dgl144.log`) logged no call with edx > 0 either, so few scripts pass a nonzero delay. Verified by forcing it instead: a Luau hook set edx = 1 on the first real call at 144 fps (save 011, `win-delayf144.log`), and the stored count was 10 (exact 9.6; the old code gave 4 + 5 = 9), no fatal. 0x3A7267 is OK: the only writer of [obj+0x84] besides the resets to 0 at 0x3A72D1 and 0x3A751D is 0x3A71EA, `addss xmm0, [rax+0x84]` with xmm0 = xmm6, the function's dt. So +0x84 is a float timer summed per update (rate-correct) and +0x80 its whole part; truncating an accumulated sum loses nothing per frame.

## Other notes

- 0x3FAA10 and 0x3FC510 are the only sites where a BC product itself is truncated and used as a per-update step. The constants are large (hundreds to thousands), so the error is at most 0.1% at 120 and 165 fps and 0.4% at 240 (170.67 becomes 170). At 60 fps the original already truncates (1365.33 to 1365). The "step" reading is inferred from 0x3FC61E..0x3FC661 (word +0x288 added to or subtracted from +0x28A, capped at 0x4000).
- 0x35AF20 loses at most 0.02% per update (2083.33 to 2083 at 144, 1818.18 to 1818 at 165), so the 10000-unit clock runs that much slow. Exact at 60, 120 and 240.
- The "duration / BC" setups (0x2EC3B3, 0x3E950D, 0x3E96CF) lose under one update at 144 and 165; same fix as 0x26C343 if a test shows a difference.

## Lead follow-up (2026-11-28)

- 0x3A7267: OK. 0x3A71EA adds dt to the float [[0x2EBEFB0]+0x84] (cleared with +0x80 by 0x3A72A0), and 0x3A7267 stores its truncation in +0x80. The float total grows by the same amount per second at any rate, so +0x80 counts elapsed 1/60 s frames correctly.
- 0x24BE16 (from `parity-open-sites.md`): OK. xmm7 is set on the state-1 path of the same per-object loop (0x24BBF2: 1.0, or 0x24BBFC: [0x1DFE0BC]), so dt = 2 x xmm7 is 60/R as at 0x24BC16. Before any state-1 object it holds the caller's home slot for rdx ([rsp+0x88], never written by 0x24B9B0), as in retail. 0x3A7050 on this path goes through the fade fix.
- 0x26C343: one-time delay setup (B4 + edx x R/30 into [+0x68]); off by less than one frame at 144 and 165, not a rate error.
