# 0x616EA8-0x616EF4: vcall thunks, not jump-table cases

Static only (re64 dis64/xref64/callers64 on FFXII_TZA.exe, 2026-12-10). No build, no run.

## Verdict
Neither switch cases nor ordinary stubs: they are **MSVC virtual-call thunks** (`[thunk]: vcall{off}`, the code a
pointer-to-member-function to a virtual method points at). Each is a complete 2-instruction function padded with int3:

    mov rax, [rcx]          ; 48 8B 01        load vtable
    jmp qword ptr [rax+K]   ; FF 60 K / FF A0 K32   tail-jump to vtable slot K

There is **no dispatching jump and no jump table**, so there are no table bounds. Adding these to `p.jumptables` or
`RecoverJumpTable64` would be wrong. Item #3 in `static-1210/recompiler-perf.md` (and `hook-points.md`) mislabels them.

## The 9 census targets
| VA | slot K | static pointer to it |
|---|---|---|
| 616EA8 | 0x38 | none found |
| 616EB0 | 0x40 | none found |
| 616EB8 | 0x48 | .data 1F2DEA0 |
| 616EC0 | 0x50 | none found |
| 616EC8 | 0x58 | .data 1F2DE90 |
| 616ED0 | 0x80 | none found |
| 616EDC | 0x88 | .data 1F2DF00 |
| 616EE8 | 0xB0 | none found |
| 616EF4 | 0xB8 | .data 1F2DEB0 |

The same thunk run continues both ways (616E24 ... 616E9C with K up to 0x238, 616F00/0C/18/24 with K 0xC0-0xF8).
Spacing is 8 bytes for disp8 forms and 12 bytes for disp32 forms, which explains the "4- and 8-byte" run.

## How they are reached
- `.data 1F2DE90..1F2DF00` holds 16-byte `{fnptr, armed}` pairs (member-function-pointer callbacks). `sub_61C2B0+0x11D..`
  and `sub_6CA8D0+0xF7..` do `if (armed) { armed = 0; call [fnptr](rbx, 0, 0, 0) }` - one-shot callbacks, cold.
- callers64: 0 direct call/jmp sites for all 9. 616EA8/EB0/EC0/ED0/EE8 have no rip/abs/aligned-pointer reference at all,
  so their pointers are built at runtime (member pointers copied into objects or a 32-bit RVA table). The 11.6M dispatches
  come from such runtime member-pointer calls; the hot call sites are not identifiable statically. Get them from
  `DISPATCH_STATS` (call site, target) pairs.
- No .pdata entry covers them (Ghidra's nearest entry 616E84 ends at 616E8C), which is why they show as "non-entry".

## Cost
Every call through one of these is **two** dispatches: caller -> thunk (indirect), thunk -> vtable slot (indirect).
So the 11.6M thunk dispatches imply about 11.6M more at the real targets.

## Fix for the lifter
1. **Seed entries**: scan .text for `48 8B 01 FF 60 xx` / `48 8B 01 FF A0 xx xx xx xx` followed by `CC` padding and add
   each as a function entry (covers the whole run, not just these 9; same scan finds other thunk blocks).
2. **Lift as a tail dispatch**: emit `c.rax = R64(c.rcx); TailDispatch(c, R64(c.rax + K));` with no spill (rcx/rdx/r8/r9 pass
   through unchanged, flags untouched).
3. **Collapse the double hop in `Dispatch`** (biggest gain): mark thunk targets in the dispatch table with their K; when the
   target is a thunk, load `[[rcx]+K]` in the runtime and dispatch straight to the vtable target. That removes 11.6M of the
   ~23M dispatches in this group (about 12.5% of all dispatches in the census) without needing to know call sites.
4. Then rank by item #4 (guarded direct calls) using the per-site census to find the hot member-pointer call sites.

Not checked: the remaining 255 non-entry targets in the census (some may be real jump tables or more thunks); the run-time
writers of the unreferenced thunk pointers.
