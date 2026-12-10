# cutscene-fps: event-scene timing at 120+ fps (static, 2026-12-10)

Answer: the event-script layer converts script durations to update frames with the game's own
frame globals (B4 = 0x1DFE0B4, B8 = 0x1DFE0B8, BC = 0x1DFE0BC), so event commands run on real
time at every menu rate once those globals hold the right values. The recomp writes B8 = R/30
and BC = 30/R as exact floats (frame_rate.cpp f_001EDDC0, lines 230-234), and every B4 product
found in the syscall range has an fps_scale hook. I found no new unscaled per-frame step that
event mode alone reaches. The one open risk is script-side counting loops (below). Not run live.

## Event-mode bit
- "Bit 4" is mask 0x04 of byte [*0x2099D70]+0x200. 0x2099D70 is the current script object
  (saved and restored around every script call, 50 sites 0x25AFC6..0x26E0B7).
  Set by syscall 0x599 (handler 0x34AD70, `or byte [rax+0x200],4`, table slot 0x1EF8A40); cleared by
  0x59A (0x34B1C0) and at 0x262DAC and 0x26C950. Bit 0x02 (waiting on REQ, tested at
  0x25DC2C/0x25DCF2) and bit 0x01 (cleared at 0x360224) share the byte.
- No native code reads mask 4 through a direct `test byte [reg+0x200],4` (searched text.dis).
  Event mode is not a separate timing path: event scenes use the same field update, drivers
  and hooks as free play. Confidence: high for "no direct test"; medium that no indirect read
  (dword load then test) gates timing.

## Script layer timing sites (syscall handlers 0x330000-0x358FFF, VM 0x25D000-0x264FFF)
| VA | Form | Status at 120 / 144 / 165 / 240 |
|---|---|---|
| 0x337A00, 0x337A1A, 0x337B75, 0x337F2B, 0x337FD9, 0x3399B0, 0x33E05D | `imul reg,[B4],30/240/90` (duration in frames) | hooked (fps_scale at +7: 0x337A07, 0x337A24, 0x337B7C, 0x337F32, 0x337FE0, 0x3399BD, 0x33E064); exact at all rates |
| 0x337FF6, 0x338014, 0x338023, 0x341B80 | B4 loaded as a count | 0x338014/0x338023 in fps_scale_manual; 0x337FF6, 0x341B80 not in manifest (see Open 2) |
| 0x26C330..0x26C3A0 | script delay -> actor motion counts w[+0x66], w[+0x68] = B4 + d*R/30 | fixed (0x26C348 hook) |
| 0x3333D0, 0x33DA7D, 0x33DAA3, 0x343DED, 0x344317, 0x349D3F, 0x349FE6, 0x358D1E | script float duration (0x267DB0 pop) x B8 | rate-exact: B8 = R/30 float |
| 0x341F40, 0x358A73, 0x25DF67, 0x263419, 0x263602, 0x2644EA | x BC (per-update dt) | rate-exact |
| 0x25DFA9 | 0x25DF00 calls parity 0x1EDE80 | gated by the 0x22A655 hook (0x25DF00 is in its caller list) |

Already-fixed sites that event scenes use (from frame_rate.cpp, dt-truncation-sites.md):
fade 0x3A7050 (par_fade_3a7050), timed transitions 0x3B41D1, timer slots 0x3749A2/0x393D0D,
movie player 0x67AC19, blink 0x2F40B9, pose oscillators 0x410BDA/0x4146BB, ramps 0x5188C0,
actor turn 0x266166/0x2692C4, scene camera 0x3820C0 (runs each update, steps via BC paths).

## Per-site breakage at 120 fps
None confirmed. Anything that counted plain updates would run 2x at 120 fps (4x at 240):
camera paths ending early, mouths finishing before the voice line, fades halving. The
static evidence above says the script layer does not do that.

## Open (not settled in 22 min)
1. Script-side frame counting: EBP scripts can loop `v = v + 1; yield` (REQWAIT/the VM's
   per-update instruction budget, loop 0x25E570, budget in ecx at 0x25E570/0x25E572). A script that
   counts its own updates in a variable runs R/60 times faster. Static check: scan the 708
   decoded scripts (agent-ebpdis) for a backward JMP whose body increments a work variable
   and compares it with a constant, with no wait syscall in the body. Fix if found: hook the
   VM yield so such scripts resume on FrameAdvance60() bodies only (same gate as 0x22A655),
   or rescale the constant.
2. 0x337FF6 (`movzx eax, word [B4]`) and 0x341B80 (`mov edx,[B4]`) load B4 as a count with
   no product: exact at 60/120/240, round(R/30) at 144/165 (5 vs 4.8, 6 vs 5.5: 4% / 9%
   long). Fix: fps_scale hook at the consumer, as for 0x26C348.
3. Lip sync: not traced. Mouth shapes usually come from the voice stream position (real
   time); if they come from a per-update keyframe step, they would lead the voice at 120 fps.
   Static check: find the facial-anim reader of the voice/ADX position (xref the stream
   position global) versus an update-count index.
4. Indirect readers of mask 4 at +0x200 (dword loads then `test al,4`): not searched.

## Live check (one run, 120 fps vs 60 fps)
Pick an event with voice and a scripted camera (data-s1650 on map 0x215 plays story
1650 -> 1658). At 60 and 120 fps log, per update, `[*0x2099D70]+0x200 & 4`, the camera
position at 0x20975A0 row 3, and the guest 1/60 s tick 0x208F570. Pass: the time from
bit 4 set (0x34AD70) to bit 4 clear (0x34B1C0), measured in 0x208F570 ticks, matches within
2%, and the camera position at equal tick counts matches within 1%. Then repeat at 165 fps
for Open 2.
