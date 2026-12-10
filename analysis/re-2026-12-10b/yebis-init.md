# YEBIS init decode (static, 2026-12-10b)

Exe: `A:/AI/ffxii-win/re/orig/FFXII_TZA.exe` (image base 0x120000, VA = image VA). Tools: re64 dis64 + od on raw bytes.
Tags: [seen] read in disassembly; [inferred] meaning guessed from flow. Nothing built or launched.

## 1. Call chain [seen]

`sub_6cbd20` (game wrapper) -> `sub_6daa70(handle, devDesc, 3, 5, flags=0x20001, &params)` at 0x6cbe0a
-> `CPostEffect::Initialize` `sub_6ff900(obj=[0x2EA0B70], devDesc, 3, 5, 0x20001, &params)` at 0x6dad2a.

- `devDesc` (rsp+0x30 in the wrapper): {[rdi+0x110] (D3D device / context from the game renderer), 0, 0}.
- `sub_6daa70` also allocates `CPostEffect` (0xd40 bytes, ctor `sub_6ff5d0`) if `[0x2EA0B70]` is null, and around the
  re-init it saves/restores per-slot values (count = obj+0x328 = params+0x00) via `sub_7068c0` / `sub_706900`,
  clamping bad ones to (1.0, 0.18) (0x6dacad). This is the re-init path (resize / device reset).

## 2. Arguments

| arg | value | stored | use [seen] | meaning |
|---|---|---|---|---|
| r8d | 3 | rbp-0x38 | clamped to <= 7 (0x7003a2); indexes 8-byte table `0x1E1C5B0 + i*8`: +0 float scale (0x701ee7), +4 dword (0x701f6f -> r11d) | glare/bloom quality level [inferred]. +4 is likely the glare level/iteration count; overridable by params+0x54 (obj+0x37c) |
| r9d | 5 | rbp-0x48 | clamped to <= 10, or <= 19 when byte `0xD9F05E` != 0 (it is 1 in the file) (0x7003b4); `>= 0` sets obj+0x130 (enables a block at 0x70252e that uses the aspect and `pow`); indexes 0x1c-byte table `0x1E1C5F0`: +0 float, +8 dword (overridden by params+0x88), +0xc dword (overridden by params+0xcc) | second quality level, probably lens / DoF / tonemap-reduction quality [inferred] |
| flags | 0x20001 | obj+0x208 and obj+0x20c | see section 4 | |
| params | rsp+0x50 in wrapper, 0x118 bytes | copied twice: obj+0x210 and obj+0x328 (0x6ffa80, 0x6ffb20) | | params field X = obj+0x210+X (working copy) and obj+0x328+X (kept copy) |

The two tables `0x1E1C5B0` / `0x1E1C5F0` are in .data. Their bytes in the file look like pointers (0x00ba8cb8, 0x00ba9c68, ...),
not float/int pairs, so either they are filled at startup or the file values are not what the code reads. Read them in memory
at runtime to get the real level counts. NOT resolved statically.

## 3. Init params struct (defaults from `sub_6cbbc0`, game overrides from `sub_6cbd20`) [seen]

| off | default | game sets | consumer in Initialize | meaning |
|---|---|---|---|---|
| +0x00 | qword 1 | | obj+0x328 read as slot count in `sub_6daa70` | number of views / slots [inferred] |
| +0x10 / +0x14 | 0 | | 0x700352 / 0x700361: if nonzero override width / height | output width / height override (0 = take from back buffer `[obj+0x38]+8/+0xc`) |
| +0x18 / +0x1c | 0 | | 0x700370 / 0x70037e | second size override pair |
| +0x20 | 0.0 | **1.7777778** (0x8c5b38, set at 0x6cbdd7) | 0x7007ab: aspect = w/h, but if params+0x20 > 0 aspect = params+0x20; stored to obj+0x348 | **forced aspect** |
| +0x28, +0x2c | 0 | | obj+0x350 (0x701f02), obj+0x34c (0x7021b8, 0x702991) | aspect divisors (reference aspect for glare scale; 0x34c used for an aspect ratio passed to the shader params) |
| +0x30 | byte 1 | | | |
| +0x34 | -1 | | | |
| +0x38 | dword 1 | **0** (0x6cbde8) | obj+0x248 -> edi, passed with +0x3c to `sub_71bb00` (0x700491) | a format / mode pair; game sets 0 [inferred: scene/RT format id] |
| +0x48 | 0 | **0x780 = 1920** (0x6cbdf3) | 0x7006fc: refW = back-buffer width; flag 0x200 -> 1280; params+0x48 != 0 -> params+0x48 | **glare reference width** |
| +0x4c | 0 | | obj+0x374 -> xmm7: overrides the quality-table scale if > 0 (0x701ef1) | glare scale override |
| +0x50 | 0 | | obj+0x378: overrides final glare width if nonzero (0x701f64) | |
| +0x54 | 0 | | obj+0x37c: overrides table +4 (level count) if nonzero (0x701f77) | **glare level count override** [inferred] |
| +0x60, +0x70 | 0.25 (0x3e800000) | | | |
| +0x68 | word 0x0101 | | | |
| +0x6c | 8 | | | |
| +0x78 | 1 | | | |
| +0x88 | -1 | **2** (0x6cbddd) | obj+0x3b0: if > -1 replaces r9-table dword +8 (0x7007e1) | second-level mode; game forces 2 |
| +0x90..+0xc8 | 7 x qword -1 | (wrapper also writes -1) | | |
| +0xcc | -1 | | obj+0x3f4: replaces r9-table dword +0xc | |
| +0xd0..+0xe0 | 0.85, 0.75, 0, 1.0, 1.0 | | | |
| +0x10c | 0x100 | | | |

## 4. Flags 0x20001 [seen bits, inferred names]

- Low nibble: if bits 0-3 are all 0 they become 0xF (0x6ffcb7). If bit 0 is set, bits 1-3 are cleared (0x6ffcca):
  bits 0-3 are a "which effects / which source" mask and the game picks only bit 0.
- Bit 17 (0x20000) -> byte obj+0x464 (0x7004d6).
- Other bits tested (all clear here): 0x100, 0x200 (glare reference width 1280), 0x400, 0x800, 0x8000, 0x10000
  (combined with `[obj+0x20]+0x8e4` -> obj+0x440), 0x40000, 0x80000, 0x100000, 0x200000, 0x400000, 0x4000000, 0x8000000,
  0x10000000 (bit 28 -> rbp-0x3c), 0x20000000, bits 5/6 (0x7004a9), bit 7 (0x70215c). Names would need the YEBIS
  `PFXINIT_*` enum; only `PFXINIT_RENDERSCENE_EXTERNAL` is confirmed by string (hdr.md).
- Initialize also ORs in 0x400 (0x6ffdb1) and 0x4000 (0x700332) itself.

## 5. Where 1.7777778 and 1920 act [seen]

- Aspect (obj+0x348): every aspect use in Initialize reads this forced value: glare scale `aspect / params+0x28`
  (0x701efa), shader param `aspect / params+0x2c` (0x7021b0, 0x702989), the obj+0x130 block `aspect / obj+0x354`
  with `pow` (0x70255e), and the small reduction buffer height `int(128 / aspect + 0.5)` (0x7032f8, base capped at 128
  wide). So at 21:9 / 32:9 YEBIS sizes its luminance/glare buffers and any aspect-dependent shader constant for 16:9.
  Real back-buffer w/h still drive the full-size targets.
- Reference width 1920: glare work width = `int(refW * qualityScale + 0.5)`, then `min(refW)`, then `min(back-buffer
  width)` (0x701f1c..0x701f62), so the glare pyramid base never exceeds 1920 wide (times the r8 table scale). At 4K
  this caps bloom resolution at the 1080p equivalent; on a 3440 or 5120 ultrawide the base is also 1920 wide, with
  the height from the forced 16:9 aspect.

## 6. Patch points

| goal | patch | bytes |
|---|---|---|
| Ultrawide: use real aspect | params+0x20 = 0.0: change `movss xmm0,[0x8c5b38]` at **0x6cbdbb** to `xorps xmm0,xmm0` + NOPs (8 bytes: `0F 57 C0` + 5 x `90`), or write 0.0 to the constant at **0x8c5b38** only if no other code reads it (xref first). | 0x6cbdbb |
| Ultrawide alt (runtime) | write the real aspect to obj+0x348 after init and before each Initialize re-run; obj = `[0x2EA0B70]` | |
| Glare quality at > 1080p | params+0x48: imm32 at **0x6cbdf3** (`C7 84 24 98 00 00 00 80 07 00 00`, imm at 0x6cbdfe): set 0 (use back-buffer width) or 3840. | 0x6cbdfe |
| Glare / bloom quality level | r8d = 3 at **0x6cbdfe-4**: `lea r8d,[rdi+3]` at **0x6cbdfe**? No: the lea is at **0x6cbdfe** only for r8; check: `lea r9d,[rdi+5]` 0x6cbdef (r9=5), `lea r8d,[rdi+3]` 0x6cbdfe -- see note | 0x6cbdef / 0x6cbdfe |
| Level count | params+0x54 (default 0 = table) via a new store in the wrapper, or runtime write obj+0x37c before re-init | |
| Second level | r9 (max 19), params+0x88 = 2 at 0x6cbddd (imm at 0x6cbde4) | |

Note on addresses: `mov dword ptr [rsp+0x98],0x780` starts at 0x6cbdf3 (11 bytes, imm32 at 0x6cbdfa);
`lea r8d,[rdi+3]` is at 0x6cbdfe (4 bytes, disp8 at 0x6cbe01); `lea r9d,[rdi+5]` at 0x6cbdef (disp8 at 0x6cbdf2).
Use these, not the table row above, which mixes the two up.

## 7. Not resolved

- Real contents of quality tables 0x1E1C5B0 (8 entries) and 0x1E1C5F0 (20 x 0x1c): read in memory at runtime.
- Bloom level count: comes from table +4 (r11d at 0x701f6f) or params+0x54; the value for level 3 is unknown statically.
- Tonemap mode: not set in Initialize args; it is per-scene (`mUseLinearTonemap`, hdr.md). params+0x88 = 2 may be a
  reduction / tonemap mode, unconfirmed.
- Flag names: need the YEBIS `PFXINIT_*` enum; bit 0 and bit 17 meanings are inferred only.
- Whether 0x8c5b38 is shared with other code: run `xref64 8c5b38 8c5b3c` before patching the constant.
