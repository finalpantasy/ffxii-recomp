# Damage formula, static RE (2026-12-10)

Static read of FFXII_TZA.exe (re/bin dis64, xref64, llvm-objdump for .data/.rdata). No builds, no game runs.
Addresses are image VAs (base 0x120000). .rdata file offset = VA - 0x121200.

## 1. Where it lives

- Executor compute 0x385F60 -> sub_386242 dispatch at 0x3863D0:
  `call [0x120000 + step*8 + 0x1DDA5C0]`, i.e. step table at VA 0x1EFA5C0 (u64 fn ptrs).
- Formula id (ebp) indexes a pointer table at VA 0x1EF96C0. Each entry points to two
  -1-terminated u32 lists: part 1 (hit/eligibility steps, skipped at this call site) and
  part 2 (damage steps, run in order). After the list, 0x390F20 finalizes (9999 cap).
- Scratch globals: 0x2AEE058 = power (float), 0x2AEE05C = defense (float),
  0x2AEE054 = multiplier (float), 0x2AEE004/0x2AEE008 = int damage, 0x2AEE014 = capped damage.
- Battle actor = party record + 8 (same pointer 0x2FEF30 gets). So actor +0x2E is record +0x36
  (cached Attack): this is where the audit's poked byte is consumed.

Actor fields used (actor offset / save-record offset):

| actor | record | meaning |
|---|---|---|
| +0x2A | +0x32 | Strength |
| +0x2B | +0x33 | Magick Power |
| +0x2C | +0x34 | Vitality |
| +0x2D | +0x35 | Speed |
| +0x2E | +0x36 | Attack (cached weapon + off-hand) |
| +0x2F | +0x37 | Defense (target) |
| +0x30 | +0x38 | Magick Resist (target) |
| +0x1C2 | +0x1CA | Level |
| action +0x10 | - | ability power (magicks, technicks, skills) |

## 2. Formula step lists (decoded from 0x1EF96C0)

- F04 magick damage: `3c 5a 5b 6e`.
- F14-F18, F1C, F1D, F40 weapon attacks: `1c <power step> 60 61 62 63 7d a5 ab b0 b6`
  with power steps 41, 42, 43, 44, 45, 47, 48, 4C. F19-F1B use prep `1d` (ranged family)
  with power steps 42, 41, 46 (46 = gun; F1B's part 1 has no defense-related hit step).
- Step 1C is the null stub 0x16D6A0.
- Full list for all formulas: scratch `formulas.txt` (regenerable with the awk in section 6).

## 3. Decoded power steps (all single-precision SSE)

Common random term, R(x) = x + (rand() mod trunc(x*0.125*100)) / 100, i.e. x*U[1, 1.125)
quantized to 0.01, with the remainder skipped when x*0.125 < 0.01. RNG is 0x379CD0.

| step | fn | power (058) | defense (05C) | multiplier (054) | community family |
|---|---|---|---|---|---|
| 3C | 0x389F80 | R(action pow) | (MRes, later steps 5A/5B) | 2 + MAG*(Lv+MAG)/256 | magick: matches |
| 41/4C | 0x38AAF0 | R(ATK) | DEF | 1 + STR*(Lv+STR)/256 | sword, greatsword, spear, crossbow: matches |
| 42 | 0x38A110 | R(ATK) | DEF | 1 + STR*(Lv+SPD)/218 | dagger, ninja sword, bow: matches (218 confirmed at 0xD112D0) |
| 43 | 0x38A1F0 | R(ATK) | DEF | 1 + STR*(Lv+MAG)/256 | katana, staff: matches |
| 44 | 0x38A2D0 | R(ATK)? | DEF | STR*(Lv+VIT)/128 (x/256 doubled, no +1) | axe, hammer, hand-bomb: see 4.1 |
| 45 | 0x38A3A0 | R(ATK) | target MRes (+0x30) | 1 + STR*(Lv+STR)/256 | pole: matches |
| 46 | 0x38A470 | R(ATK) | 0 | R(ATK) | gun: ATK^2 * U[1,1.125)^2, ignores DEF: matches |
| 47 | 0x38A590 | mixes Lv+STR and Lv+STR+ATK terms | DEF | 1 + STR*(Lv+STR)/256 | not fully decoded (unarmed or measure) |
| 48 | 0x38A680 | reads ammo id at actor +0x52 (+0x1000 table), x0.5 term | DEF | STR*(Lv+STR)/256 | not fully decoded (measure/hand-bomb ammo path) |
| 49 | 0x38A820 | action power +0x10 | DEF | STR*Lv-based /256 | physical technick |

Apply step 7D (0x38D280): diff = power - defense; if diff <= 0 the damage is 0; else
damage = cvttss2si(diff * multiplier) (truncation, not rounding).

Modifier steps on the multiplier (constants read from .rdata):
- 60 (0x38B950): x (int/10) twice (affinity/element-style tenths factor, hypothesis), x1.5 on
  status bit 0x1B, x1.3 on bit 0x15, x1.5 on a 0x10 flag, x0.75 on target bit 0x12, then a
  x3 path keyed by action +0x11 == 0x17/0x1A and byte +0x1E. Bravery 1.3 and Berserk 1.5
  match the community; the community's Protect/Shell value should be checked against 0.75.
- 61 (0x38BC00): augment checks through 0x2F8E90: x2*1.7, x1.5*1.4, x0.5/3, x0.125.
- 62 (0x38BE00): x2 (critical or combo candidate; not confirmed).
- Finalizer 0x390F20: signed /8 adjustments (sar 3 with sign fix) then `cmp ecx, 9999;
  cmovg` -> 0x2AEE014. Also 0x38DB10: rand mod 20000 capped at 9999 (random-damage action).

Critical-hit chance and the element-weak x2 / absorb paths were not traced (likely in the
part-1 hit lists or steps A5/AB/B0); left open.

## 4. Community comparison

Community (StrategyWiki damage-formula page, FF wiki weapon families): swords/greatswords/
spears/crossbows use STR*(Lv+STR)/256; daggers/ninja swords/bows STR*(Lv+SPD)/218;
katanas/staves add Magick; maces MAG*(Lv+MAG)/256; poles subtract Magick Defense; guns
ignore Defense; magick [Pow*U(1,1.125) - MRes] * [2 + MAG*(Lv+MAG)/256]; random 1-1.125.
The exe agrees on every family it was checked for (table above).

4.1 Open differences:
- Axe step 44: the exe multiplier has no "+1" (STR*(Lv+VIT)/128). The community axe range
  is often quoted as U(0, 1.111); the random part of 0x38A2D0 decoded as `(bad)` at 0x38A32F
  (overlapping decode), so the axe random range is not confirmed here.
- Mace family (MAG*(Lv+MAG)/256 with ATK) was not mapped to a step number; 3C has the
  same multiplier but with "+2" and action power, so it is the magick one.

## 5. Live data points (coverage audit, save.md)

Reks, prologue, sword step 41: damage = trunc((R(ATK) - DEF) * (1 + STR*(Lv+STR)/256)).
- With ATK 250: hits 883 / 949 / 904. Spread 949/883 = 1.075, inside the 1.125 maximum
  random ratio. Consistent.
- Two-point fit with ATK 250 (mid 916) and vanilla (39-43, mid 41): with DEF 10 the
  multiplier is 3.58 and vanilla ATK about 20; with DEF 5, M = 3.44 and ATK about 16.
  M of 3.4-3.6 fits e.g. STR 24, Lv 3 (1 + 24*27/256 = 3.53). Plausible for prologue Reks,
  but Reks's STR/Lv and the soldier's DEF were not read in the audit, so this is a
  consistency check, not a proof. A one-frame read of actor +0x2A/+0x1C2 and the foe's
  +0x2F at the hit would close it.
- Plain Attack 928 and Cataclysm 2420 (coverage-audit c81) went through the same executor;
  not checkable without stats.

## 6. Recompiler-sensitive spots

1. Truncation: cvttss2si at 0x38D2DB and in R(). Any rounding (cvtss2si, roundf, x87 or
   double promotion) moves damage by 1 on many hits. Keep single precision and order:
   (power - def) then * mult; mult built as int product -> cvtdq2ps -> *1/256 -> +1.
2. No FMA contraction: mul then add in float must stay two roundings (mulss/addss).
3. Overflow: cvttss2si returns 0x80000000 for out-of-range floats; the 9999 cap is a signed
   `cmovg`, so the original yields a negative int for huge products; a C cast (UB, or
   saturating on ARM/wasm) gives a different value. Gun ATK^2 at ATK 255 = 65025 x1.27 x
   modifiers stays in range, so this only shows with extreme mods.
4. 32-bit unsigned `div ecx` by trunc(ATK*12.5): ATK 0 gives divisor 0. The guard is the
   `comiss 0.01` branch; jmp lines were filtered in this read, so confirm the branch skips
   the div when ATK is 0 (a recomp must raise or skip the same way).
5. RNG 0x379CD0 is called once per R() (twice for guns); call count/order must match or
   the RNG stream drifts and later hits differ.
6. Finalizer signed /8 (sar 3 + sign bit add) and magic-number /5 (0x66666667) must stay
   signed integer ops.

Regenerate the step lists: llvm-objdump -s -j .data on the exe, then pick rows
0x1EF9A20-0x1EFA5C0 and follow the pointer table at 0x1EF96C0.
Source: https://strategywiki.org/wiki/Final_Fantasy_XII/Damage_Formula (403 to the fetcher;
read via search snippet), https://finalfantasy.fandom.com/wiki/Final_Fantasy_XII_stats.
