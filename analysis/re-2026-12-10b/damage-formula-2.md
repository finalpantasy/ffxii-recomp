# Damage formula, gap fill (static, 2026-12-10b)

Follows static-1210/damage-formula.md. Static read only (llvm-objdump .data/.rdata, re/bin dis64,
existing full .text disassembly). No builds, no game runs. Addresses are image VAs (base 0x120000).

## Step table entries used (0x1EFA5C0, u64 ptrs)

1C 0x16D6A0 (null) | 1D 0x389140 | 3C 0x389F80 | 3D/40/4B 0x38AA90 | 3E 0x389DD0 | 4A 0x38A9D0 |
4D 0x38ABC0 | 4E 0x38AD70 | 4F 0x38AE50 | 5A 0x38AF50 | 5B 0x38AF90 | 60 0x38B950 | 61 0x38BC00 |
62 0x38BE00 | 63 0x38BE30 | 7D 0x38D280 | A5 0x38F890 | AB 0x38F9D0 | B0 0x38FBC0 | B6 0x38FCD0.

Constants read from .rdata: 0x1CEBC08 = 2.0; 0x8FCC90 = 1.2; 0x8F3134 = 100.0;
0x901B34 = 1.3; 0x901B38 = 1.4; 0x901B3C = 1.5.

## 1. Critical hit: chance and multiplier (confirmed)

- Roll is step 1D (0x389140), the prep step of formulas F19-F1B (not the 1C null prep of F14-F18,
  F1C, F1D, F40). It looks up the attacker's weapon: item id = actor +0x50 (word), entry =
  table base (0x2EBF0F8 -> 0x20E600) + (id - 0x1000) * stride; crit% = entry byte +0x1C.
  r = rand() mod 100 (RNG 0x379CD0, magic 0x51EB851F /100); if crit% > r, set bit 0 of
  [ctx+0x10]+0x18 (crit flag). One RNG call per hit, even when the item id is out of range
  (then crit% = 0 and the roll still consumes RNG).
- Multiplier is step 62 (0x38BE00): if that bit 0 is set, multiplier(0x2AEE054) *= 2.0.
  So crit = x2.0 on the multiplier, before 7D's truncation; it applies only to formulas whose
  list carries 1D (crit-capable weapon families). F14-F18 run 62 too, but nothing in 1C sets the
  bit, so they never crit through this path.
- Other bits of the same word: bit 1 set at 0x38887A, bit 3 at 0x389741..0x389AA2 (several
  steps, likely miss/evade results); not decoded.

## 2. Element weakness / half (partial)

- Step A5 (0x38F890) works on the int damage 0x2AEE004 after 7D: flag byte ctx+0x20 bit 2 ->
  dmg = trunc(dmg * 1.2) (float); bit 4 -> dmg = dmg * 2 (integer add). Both skip when dmg = -1
  (the "no damage" sentinel). Result also copied to 0x2AEE014.
  The x2 (bit 4) fits element weakness. The x1.2 (bit 2) does not match a community element value;
  it may be an element-boost equipment or a different modifier. Hypothesis, not confirmed.
- No writer of ctx+0x20 bits 2/4 was found by immediate-or patterns in 0x380000-0x39FFFF, so the
  setter (and the absorb/null/half paths) lives elsewhere (likely part-1 hit steps or the
  element-affinity resolver before the executor). Absorb was not found in the step functions read.
  Next: xref64 on writes to [reg+0x20] with byte register sources, or a one-frame watch.

## 3. Protect / Shell, Faith, Berserk

- Step 60 (0x38B950): `bt eax, 0x12` -> mult *= [0x9155D8] (0.75 per the 1210 read). Status
  index 0x12 = 18 = Protect in the FFXII status order (0x15 = Bravery x1.3 and 0x1B = Berserk x1.5
  sit in the same step and match the community, which supports this index mapping).
  So Protect = x0.75 on the multiplier in this build (the community often quotes ~0.7; check
  0x9155D8 bytes directly if it matters).
- Magick steps: 5A (0x38AF50): target status word +4 bit 22 (index 22 = Faith) -> mult *= 1.5;
  word +8 bit 16 -> mult = 0 (immunity-style zero). 5B (0x38AF90): x1.5 when ctx byte +0x1B bit0
  and word +4 bit 29, plus a second x1.5 keyed on a HP-related compare (actor +0x48 vs +0x24).
  0x38B010 (another step): x1.3 on +4 bit 22, x1.5 on +8 bit 4, then a `bt 0x13` check
  (index 0x13 = 19 = Shell); its constant was not read in the time box. Shell value: open.

## 4. Which step is maces (likely)

- Step 4F (0x38AE50) reads attacker ATK (+0x2E, twice: R(ATK) random path), target DEF (+0x2F),
  attacker MAG (+0x2B) and Level (+0x1C2), with the same 1/256 and 100.0 constants as 41.
  That is the community mace shape: [R(ATK) - DEF] * [1 + MAG*(Lv+MAG)/256]. Likely maces.
- For contrast: 4E (0x38AD70) = ATK/STR/Lv/DEF plus a 1.5 constant; 4D (0x38ABC0) = action
  power with STR/Lv vs DEF (physical technick variant); 3E (0x389DD0) = action power with
  MAG/Lv vs target MRes (magick variant); 4A/4B are power-only stubs on action +0x10.
- Not confirmed: which formula id lists 4F (check the 0x1EF96C0 lists for a `1c 4f 60 ...` row),
  and the exact +1 / divisor in 4F's multiplier.

## 5. Other steps decoded

- AB (0x38F9D0): on-hit status chance -> 0x2AEDFE8 = weapon entry byte +0x1F; for action
  +0x11 in 0x17..0x1A (ammo weapons) it uses the ammo entry (actor +0x52) instead.
- B0 (0x38FBC0): rand mod 100 < chance -> [ctx+0x10]+0x140 |= 0x1000 (inflict status), else
  0x2AEDFB8 = 1. The sibling at 0x38FB80 does the same roll into 0x2AEDFB8 only.
- 0x38F8E0: dmg += dmg * (entry byte +0x15) / 100 (percent bonus from the action/item table).

## Recomp notes added

1. Crit and on-hit-status rolls are extra RNG calls in step order (1D before the power step's
   R(); B0 after 7D). Skipping a roll when chance is 0 would drift the RNG stream.
2. A5 mixes float (x1.2, cvttss2si) and int (x2) paths on the int damage; keep the order
   (1.2 first, then x2) since truncation differs if swapped.
