# Classic (PS2) play profile: code-side rules plan

Source: The Insurgent's Past scripts (third-party, read only; addresses equal our guest VAs). Scope: the code rules only. Data diffs (battle_pack 014/016, boards, text, EBP) are a separate lane.

## Mechanisms in short

| Id | Mechanism | Cost | Fits |
|----|-----------|------|------|
| a | Luau entry hook (`ffxii.hook`) | no relift, 60-136 ns/call | rule is at a function boundary |
| b | Manifest `hook <VA> classic_<rule>` probe, handled in C++ (new `ClassicHook`, dispatched by the `classic_` prefix from `FpsHook` in `src/frame_rate.cpp`, same as `par_`/`fps_`) | one relift (about 1 hour) | constants or stores inside big functions |
| c | Whole-function override (`src/overrides.cpp`) | verified C++ rewrite | only small hot functions; none needed here |
| d | Memory write at profile enable | free | pointer tables, data |

Facts that shape the plan:
- A probe runs before the instruction at its VA, with read and write access to `c.rax`..`c.r15` and guest memory. It cannot change an immediate or a branch target by itself.
- Open question to settle first (read SwARc `::recomp::Probe`): `FpsHook` returns bool and the movie51 hook returns "handled". If true means "skip the instruction", a probe can emulate any replaced instruction (stores, cmp+jcc, mulss). If not, use the register-pre-adjust tricks below.
- Every `cmp`/`and`/`mulss` site is in generated, not hot-loop, code. Per-hit and per-UI cost is negligible.
- Nearly all sites sit in one huge Ghidra chunked function (0x290940-0x3F704E in functions.tsv), so the table below uses the lifted functions (`f_XXXXXXXX` in `generated/full`) instead.
- Gate: one global `g_classic` (from `ffxii.mod` setting / ini `Profile=classic`, set before the game starts; guest-side rules that depend on saves also check it). Every probe starts with `if (!g_classic) return false;`. Each rule also has its own sub-toggle bit so the launcher can show them.
- Mod packaging: one mod `classic-rules` with `profiles = classic` (new mod.ini key to add) bundling the data diffs and a Luau script for the (a)/(d) rules; the probes live in C++ because they need the relift.

## Per-rule table

Site notation: VA, original -> classic. Function = lifted function containing the VA.

| # | Rule | Sites (VA original -> classic) | Function | Mechanism | Test |
|---|------|-------------------------------|----------|-----------|------|
| 1 | Effect capacity 24 -> 8 | and 0x1F -> 0x0F at 2FC4F9, 2FC513, 2FC9E7, 2FCB0D, 2FCB22 (+add), 2FCD6D; cmp eax,0x18 -> 8 at 2FC519 (jnle) and 3B0385 (jl) | f_002FC4A0, f_002FC9B0, f_002FCAC0, f_003B02A0 | (b) 9 probes. For `and`: pre-mask reg with 0x0F (the following `and 0x1F` is then a no-op). For cmp: signed jumps; set eax to 0x19 when eax>8 (2FC519) and to 0x18 when eax>=8 (3B0385) if eax is dead on the taken path (verify in generated code), plus one probe at the instruction after the 2FCB22 add (the Past compares the sum to 8 at 2FCB2B). If probes can skip, emulate cmp directly. | Cast 9 different buffs on one unit; the 9th must fail or replace the oldest, as in the PS2 limit. |
| 2 | Unique Quickening nodes | 323E71 `cmovnl edi,ecx; mov eax,edi` -> call 324280(ebx), `neg eax; sbb eax,eax; and eax,3`, jump 323EA7 | f_00323D10 | (b) 1 probe: set edi/eax from the result of `ffxii.call` equivalent (`CallGuest 0x324280`), then return handled. | Open a board with duplicate quickening; second copy cannot be bought. |
| 3 | Forced jobs | 55DC6E (call, nop'd), 560CE8 `mov rcx,[rbx+0xC0]`, 561137 `mov rcx,rax; mov rdi,rax` -> stubs reading [0x209AC30]+0xDE0, calling 282DF0, 2C1A80, 2D45C0, 320A40, clearing record +0x1C3/+0x1C5 when 0xFFFF | f_0055DBD0, f_00560910, f_00561100 | (b) 3 probes (all license UI; not hot). | Start new game, check characters begin with a fixed job and the board shows it. |
| 4 | Classic shops | 2FAABD `jnz 2FAAD2` -> target 2FAAC4 | f_002FA920 | (b) 1 probe that sets the branch outcome (needs flag write or skip support; else (a) entry hook on the shop-list builder if the choice can be made at the function boundary). | Visit a shop; stock list shows the PS2 set. |
| 5 | Treasure Hunter augment 0x5F -> 0x5A | 2FB0ED `cmp esi,0x5F; jnl` | f_002FAFD0 | (b) 1 probe: if esi>=0x5A set esi=0x5F, else if esi==0x5F cannot occur... use esi = esi>=0x5A ? 0x5F : 0x5E. Or data if the comparand is a table (it is an immediate, so no). | Set chest rate roll (RNG hook) to 0x5C; chest must show the better item. |
| 6 | Offering x10 -> x50 | 2F97FF `lea eax,[rax+rax*4]; add eax,eax` -> `mov ecx,0x32; mul ecx`, return 2F9808 | f_002F95D0 | (b) 1 probe: eax *= 50, advance past the two instructions (needs skip) or pre-set rax = rax*5 so lea*5 and add*2 give x50 (rax*5 pre-multiplied: rax -> rax*5, then lea gives *25, add gives *50). Works without skip. | Read the Offering price formula result for item cost 100: expect 5000. |
| 7 | Ability constants (Spellbreaker, Serenity, Adrenaline, Focus, Souleater) | mulss xmm0,[const] swapped to 0x8FCC90 or 0x901B38 at 38B18C, 38B1DD (+ `test al,7; jz` removed), 38BC44, 38BC95, 38E7F3, 38E837 | f_0038B150, f_0038BC00, f_0038E7C0 | (b) 6 probes: write xmm0 *= classic/retail constant ratio before the mulss, or set xmm0 to the product and let mulss... prefer (d) when the constants live in a table: the mulss reads a rip constant; change that guest data? The constants are shared with other code, so use probes. Remove the `test al,7` condition by setting al to 0 / flags via skip. | Hit a target with Souleater at known HP; damage matches the 0x901B38 multiplier. |
| 8 | Shades of Black word list | 387AD9 `call 387130` -> RNG 379CD0, `% 100 < 0x58` picks list 0x12-0x1A or 0x1B-0x23, then `list[rng%8]` | f_00387A50 | (b) 1 probe replaces the call (skip needed), or set rax to the picked id after calling. A Luau hook on the callee 0x387130 would also catch other callers; probe is safer. | Seed RNG via dev port; compare 100 results with the formula. |
| 9 | Horology and Charge | 38E758 `imul eax,r8d; imul eax,r8d` -> float `eax/[0x1CEBC08]*r8d^2`; 38E77D `cmp bl,2; jae` -> `if bl<=2 store bl else ((rng%bl)%3)+bl` to 0x2AEE010 | f_0038E720, f_0038E770 | (b) 2 probes. Frame-rate neutral: formula only. | Unit-test the formula in the host; in game check Charge multiplier distribution over 200 casts. |
| 10 | Wither, Addle, Numerology | 38E886 and 38E8C6 `movd xmm0,eax` -> `shr eax,1; jmp 38E89A / 38E8DA`; list pointers at 0x1EF9830, 0x1EF9838, 0x1EF9880 -> new dword lists | f_0038E870 | (d) pointer writes at enable (lists in a guest scratch block) + (b) 2 probes (eax >>= 1 before the movd). | Read the three pointers back; cast Wither, check the effect list. |
| 11 | ClassicMist (34 sites) | Load of max MP replaced by maxMP*[reg+0x37] at 300CB6, 300D69, 300E04, 30570D, 30C5B2, 30D5E3, 30D87A, 30DC1F, 30E0B5, 30F5AE, 31050B, 329C37 (64-bit), 3116AA, 389BF9, 38E103, 38E1B6, 38E282, 38EFCE, 38EFE9, 38F096, 38F136, 38F1D0, 38F4D9, 38F55E, 38F578, 390A23, 30200E, 302F5F, 302F9E, 3084D3, 308CD1, 29AC3A, 29AC4A (bar colour byte [rcx+0x45] 0x2F/0x04 + call 225580), 329430. Also a save-load conversion (bars = min(MP/maxMP, maxbars), zero s16 at +0x06) for all 40 records | f_00300C90, f_00305640, f_0030C470, f_0030D810, f_0030F5A0, f_0030FED0, f_00329BD0, f_003112F0, f_00389BE0, f_0038E080, f_0038EFB0, f_0038F060, f_0038F4C0, f_003908A0, f_00301AD0, f_003083B0, f_00308C20, f_00329220, f_0029A930 | (b) 34 probes sharing one handler keyed by VA. Most are `movsx reg,word [reg+0x28]`: the probe runs before it, so it cannot change the loaded value. Use per-site recipe: probe after load is not available, so the probe pre-writes `[reg+0x28]`? No: that changes saved data. Best recipe: the probe loads the product into the destination register and skips (needs skip), or the lifter gets a "probe after instruction" form. Decide with the Probe question above; this rule is the strongest reason to add `hook_after <VA>`. Save conversion: Luau `ffxii.save.on_load` (runs the setMistBars loop) with the `cm_state` flag stored through `ffxii.save.set`; keep a reverse pass for switching profiles. Data: battle_pack 016. | Give a character 3 bars (maxMP x3), cast, check MP and bars drop together; save, reload, check conversion ran once. |
| 12 | Damage cap 9999 (27 sites) | 388E1A `mov eax,0x2710` -> 0x270F; `mov [0x2AEE004/008/00C/010/014],reg` clamp to 0x270F at 38CB5E, 38CBC9, 38CE2F, 38CF0F, 38CFEF, 38D0CF, 38D11B (cvttss2si), 38D2DB (cvttss2si), 38D493, 38D584, 38D5CC, 38D739, 38D7AA, 38D9CA, 38DC4C, 38DCD6, 38DE51 (cvttss2si), 38E504, 38E560, 38E803, 38E847, 38EA4D, 38EE24, 38F8B8, 38F8CA, 38F960. Register is eax, ecx or r9d by site | f_00388D50, f_0038CB00, f_0038CD60, f_0038D000, f_0038D400, f_0038D6B0, f_0038DB50, f_0038E480, f_0038E7C0, f_0038E9D0, f_0038EE10, f_0038F890, f_0038F8E0 | (b) 27 probes, one handler: clamp the named register to 9999 before the store (works without skip). cvttss2si sites: clamp the source xmm to 9999.0f before the instruction. Alternative with far fewer sites: one filter hook on the code that reads 0x2AEE004 after the formula; rejected because the stores are the commit points and five globals are used. Data: battle_pack 014. Lowest-risk first rule to ship. | Dev port: write attack 255 and huge stats on a character, hit a dummy, assert damage <= 9999. Also a heal, a MP-damage hit and Gil Toss. |
| 13 | Classic treasure respawn | 2FAEF2 `call 379CD0` (RNG) -> stub reading table 0x2EC3E60 (12-byte entries, count at +0x28): respawn only after 3 new locations | f_002FAED0 | (b) 1 probe, or (a) an entry hook on the RNG caller is wrong (RNG is shared). Probe sets rax to the stub result. State in the mod save sidecar (`ffxii.save`). | Open a chest 3 times at different places; the 4th visit respawns. |
| 14 | Shared Treasure Hunter | 2FB03F and 2FB0C3 `call` -> party loop: `0x31B9F0(slot,1)`, `0x2367A0(id)`, `[char+0x698]`, flags `[state+0x64]|[state+0x3C]` 0x80000003, bit 2 of `[state+0x6B]`/`[state+0x7B]` | f_002FAFD0 | (b) 2 probes (both sit with rule 5). | Only the guest of party slot 3 has the augment; chest still gets the bonus. |
| 15 | Hide non-adjacent license nodes | 559F56 (10-byte nop run), 559FBB `test r14d,r14d; je` -> flag 0x1000 on node +0x18, text id 0x2714 via 2F9920 | f_00559E30 | (b) 2 probes. | Open a board, only reachable squares show names. |
| 16 | No configurable guest/Esper gambits | 285083 `mov ecx,2`, 285D10 `mov ecx,0xCED` (text 0xCED via 2F9860), 56958E `mov dword [rsp+0x40],8` -> 0 | f_00284EC0, f_00285CB0, f_005691E0 | (b) 3 probes. Check Gambits Plus (below). | Open Gambits for a guest; menu is locked, message shows. |
| 17 | No Esper MP requirement | 303C0E `movzx edx,di; mov rcx,rbx`: if `[[rbx+0x698]+4]` is 7..0x1A skip the MP check (jump 303C38) | f_00303BD0 | (b) 1 probe. | Summon an Esper with 0 MP. |
| 18 | No guest experience | 2C114B `test rbx,rbx; jne` -> stub writing [rdi+0x18/0x20/0x24], text 0x3EB; 2F8BF6 and 2F8CC5 `sub al,0x1B; cmp al,0x0C` -> `sub al,7; cmp al,0x20` | f_002C1000, f_002F8BB0 | (b) 3 probes (range checks: pre-adjust al so the old compare gives the new result: al -= 0x14 first). | Finish a fight with a guest; EXP and LP unchanged. |
| 19 | Uncontrollable guests and Esper | 277027 `test byte [r12],9` -> 3; 27C30B `test byte [rax],9` -> 3; 299C4E `test al,1` -> `test al,7`; 31F770 `mov ecx,[rax+0x64]; or ecx,[rax+0x3C]` -> skip for class byte `[rax+4]` > 6 | f_00276D30, f_0027C280, f_00299BD0, f_0031EB20 | (b) 4 probes (mask the byte in memory view, or clear the tested bits in a register copy). | Guest and Esper do not take commands; party leader switch skips them. |
| 20 | Free items for guests and Espers | 3037C2 `movzx eax,byte [rax+5]` -> test class byte `[rax+4]` <= 6; 30EF89 `movzx eax,word [rdi+0x22]` -> class byte test | f_003037A0, f_0030EF20 | (b) 2 probes. | Use an item as a guest; stock does not drop. |

## Frame-rate notes

- None of the rules uses time. Rules 1-8, 10-20 are state, UI or one-shot formulas; 9 and 12 run per hit. They are safe at any fps and at the 60 ticks/s simulation.
- Rule 11's bar logic (regen, MP drain) rides the existing per-tick MP code, which the parity hooks already scale; the probes only change the MP maximum, so they add no per-frame work. Verify with `win-par` style checks at 120 fps: MP regen per second must match 60 fps.
- Rule 12 clamps a value at the store, so it cannot interact with `fps_div` hooks (those divide per-tick amounts at `div [0x1DFE0B4]` sites). Check that none of the 27 VAs coincides with a `fps_*`/`par_*` hook line: if a VA already has a hook, merge handlers (the manifest holds one name per VA).

## Interactions

- `entry_hooks` is on, so Luau hooks on these functions work; a probe on an XMM-clean function turns the XMM-clean fast path off globally (`g_xmm_clean_unsafe`). Rules 7, 9 and 12 touch SSE code: check each containing function against the XMM-clean list. If many are clean, prefer clamping in a caller that is not.
- Gambits Plus (`examples/luau-gambits-plus`) hooks only 0x248030 (walker) and the evaluator, and edits the saved gambit sets for all 40 characters. It does not touch the UI sites of rule 16 (0x285083, 0x285D10, 0x56958E), so it coexists. When a character is locked by rule 16, Gambits Plus' bank swap should skip guests and Espers (class byte <= 0x1A), or it will silently rewrite sets the player cannot see.
- Parity hooks in `frame_rate.cpp` use `par_`/`fps_` prefixes; add `classic_` before the generic fallthrough. Only one probe is registered, so no second `SetProbeHook`.
- Modding: the profile must be reversible. Rule 11 changes saves, so write the `cm_state` flag in the mod save sidecar and refuse to switch profile with converted saves unless the reverse pass runs.
- Retail mod compatibility is not required (project decision), so no check for the Past's own patch bytes is needed; our probes never rewrite code bytes.

## Ordered implementation

1. Decide the probe semantics (skip, or add `hook_after`). Everything else depends on it. About one hour of reading SwARc.
2. Rule 12 damage cap (27 probes plus battle_pack 014). Most visible, clamp-only, easy to test.
3. Rules 5, 6, 14 (treasure and Offering; 4 probes, same function area).
4. Rules 16 to 20 guest and Esper policy as one switch (13 probes).
5. Rule 1 effect capacity and rule 10 lists (9 + 2 probes, plus pointer writes).
6. Rules 7, 8, 9 ability constants and formulas (9 probes).
7. Rules 2, 3, 4, 13, 15 (8 probes: quickening, forced jobs, shops, treasure respawn, license node hiding).
8. Rule 11 ClassicMist last: 34 probes, save conversion, data 016, bar colour; highest risk.

## Relift estimate

About 106 probe lines in one relift: rules 1: 9, 2: 1, 3: 3, 4: 1, 5: 1, 6: 1, 7: 6, 8: 1, 9: 2, 10: 2, 11: 34, 12: 27, 13: 1, 14: 2, 15: 2, 16: 3, 17: 1, 18: 3, 19: 4, 20: 2. Current manifest has 282 `hook` lines, so about +38%. Probes do not split functions; the cost is one full lift and build (about 1 hour lift plus the long generated-code compile). Batch all of them into one relift; ship rules gated by `g_classic` so the exe stays vanilla when the profile is off. Verify with `ffxii_c2_test`/oracles unchanged (probes are no-ops with the gate off), then the dev-port tests above.

## Unverified

Instruction-level choices for rules 1, 4, 7, 11 depend on the Probe semantics and on whether registers are dead on the taken path; confirm in `generated/full/gen_*.cpp` at each VA before writing handlers. Per-site registers for rule 12 were read for 25 of 27 sites (eax or ecx); 38CFEF and 38D0CF were not read.
