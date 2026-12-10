# Syscalls 0x2b8, 0x2f3, 0xfe: static decode (2026-12-10)

Source: re/bin/dis64, callers64, xref64 on FFXII_TZA.exe (image VA = guest VA). Static only, no run traces.

## Shared conventions (from the code)
- Handler ABI: rdx = calling actor/work object, r9 = script VM value stack.
- 0x267e10 = pop int (dec count at [stk]; type byte [stk+4+i]: 1 int, 2 float -> cvttss2si; empty -> error 0x8620c0, returns 0).
- 0x267f90 = push int (type 1, tag 6, value at [stk+0x184+i*4]). 0x267db0 = pop float.
- Actor record = qword[0x22C6F28] + slot*0x740, slot = word at [obj+0xC0] (skip if ptr null, slot -1/0xFFFF, or [rec+0x284]==0).
- None of the three pushes a result onto the VM stack. rax on return is whatever the tail-called helper leaves (junk); CALLPOPA discards it.

## 0x2b8 -> 0x352370: `actor_set_flag304_bit6(on)`
- Args: 1 int popped (on).
- Tail-calls 0x2E8570(obj, on): on the caller's own actor record: [rec+0x640]=0; on!=0 -> [rec+0x304] |= 0x40, else &= ~0x40; then [rec+0x290] |= 0x2000 (dirty bit for this group).
- Only caller of 0x2E8570 is this handler. The engine clears the same bit itself in sub_2e314b (+0xfb: and 0xffffffbf, [0x640]=0, |0x2000), likely on actor reset/spawn.
- Return: none. Side effect: one actor-record display/behavior flag + a timer/counter at +0x640 zeroed.

## 0x2f3 -> 0x3528A0: `actor_set_flag304_bit7(on)`
- Args: 1 int popped (on).
- Tail-calls 0x2E8B60 -> 0x2EE0D0(slot, on): [rec+0x644]=0; on!=0 -> [rec+0x304] |= 0x80, else &= ~0x80; [rec+0x290] |= 0x4000.
- Exact sibling of 0x2b8 (bit 0x80 / counter +0x644 / dirty 0x4000). Engine also clears it in sub_2e314b (+0x129, call 0x2EE0D0 with 0).
- 0x2b8 and 0x2f3 are near-paired in the same maps (byu_a01, byu_a03, rbn_a02; 240 maps each) -> almost certainly an on/off pair set at actor init in those scripts.
- Return: none.

## 0xfe -> 0x343E60: `set_object_attr_override(obj_id, kind, value)`
- Pushes -1 then pops it straight back (no-op compiler artifact), then pops 3 ints. Script push order: obj_id, kind, value (value is on top).
- Calls 0x3792E0(ecx=obj_id, edx=kind, r8d=value). kind 0..9 through two jump tables (0x3793D8, 0x379400):
  kind 0->bit 0x17, 1->0x19, 2->0x1A, 3->0x1B, 7->0x18, 9->0x0C; kinds 4,5,6,8 and >9 are no-ops.
- Table 0x209A3E0, 8 bytes per obj_id: {dword override_mask, dword value_bits}.
  - value >= 0 (0x26E880): mask |= 1<<bit; value_bits bit = (value == 0) (stored inverted: script 0 sets the bit).
  - value < 0 (0x26E850): mask &= ~(1<<bit) -> drop the override, back to default.
- Then 0x3278D0: walks the actor list (count dword[0x208E6A0], 0x236820 get) and, for actors with flag 0x10, resets cached ids at [actor+0x20C..0x20F] to 0xFFFF (0x3839C0) and refreshes (0x3839F0) -> forces re-evaluation.
- Readers of the table: sub_22f8dd (walks ids 0x4000..0x4FFF -> map object/event ids), sub_26e150 (clears mask for a range = reset), sub_26e992.
- 388 maps, gil_i01..03 1050 sites each: per-object visibility/interaction-style toggles in town interiors.
- Return: none.

## Unverified / next checks
- Meaning of bits 0x40/0x80 in [rec+0x304] and of the 0x209A3E0 bit numbers: need readers of [rec+0x304] (xref64 on disp 0x304 is noisy) or a live hook.
- The handler rcx/r8 roles were not used by these three.
- Parity test: hook 0x2E8570 / 0x2EE0D0 / 0x3792E0 args in byu_a01 and gil_i01 loads.
