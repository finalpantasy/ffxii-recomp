# Kimi: instruction lifter coverage

Date: 2026-12-08. Lane: `kimi-lane`.

## Scope and result

This audit covers the statically decoded, Ghidra-known FFXII TZA 1.0.4.0 program. It does not claim discovery of code absent from Ghidra and lifter discovery, unresolved indirect targets, or dynamically generated code.

The existing differential oracles pass all 35,949 integer and 6,589 SSE forms in plain, soft-SSE, and lazy-SSE modes. Independently, the current generated tree contains 691 `recomp::Unimplemented` calls and `analysis/lift-classification.json` classifies every one as discovered-only. Zero are in Ghidra-known functions. Thus every Ghidra-known instruction accepted by the current lift has a non-trapping emitted path, subject to the oracle exclusions below.

This is generation and semantic coverage, not proof that every emitted path has run in a game scenario.

## Remaining unimplemented sites

| Origin | Sites | Interpretation |
|---|---:|---|
| Discovered-only candidates | 691 | Wrong-offset decoding from data/immediates or data inside `.text` |
| Ghidra-known entries | 0 | No trapping instruction path in the known program |

The 691 sites comprise 384 undecodable byte sequences, 84 `enter`, 42 `out`, 41 `in`, 38 `iretd`, 22 `insb`, 17 `cli`, 15 `outsb`, 11 `outsd`, 9 `cvttps2pi`, 8 `cvtpi2ps`, 8 `insd`, 6 `sti`, 3 `fbstp`, 2 `sldt`, and 1 `iretq`. Privileged and port-I/O forms in these wrong-offset candidates corroborate the data interpretation. `analysis/coverage-audit.md` also records no hit in the exercised runs.

The sole emitted `AddSub` occurrence at guest `0x787017` is another false-code example: discovered-only `f_0078700D` contains an unimplemented `fbstp` at `0x78700D` and undecodable bytes nearby.

## Slow generic paths with call sites

The significant generic gap found by this audit was float-to-integer conversion. Before the later `0053` lane patch, these helpers always used SoftFloat, even under lazy SSE flags:

| Helper | Raw emitted calls | Hot owning function and exact guest sites |
|---|---:|---|
| `sse::CvtToI32` | 11,409 | `f_004D7BF0`: `cvttss2si` at `0x4D8E71`, `0x4D8E7F`, `0x4D8E89`, `0x4D8E93`, `0x4D8E9D`, `0x4D8EAF`, `0x4DA00E`, `0x4DA033`, `0x4DA044`, `0x4DA04E`, `0x4DA058`, `0x4DA062` |
| `sse::CvtToI64` | 2,186 | `f_0020F3E0`: `cvttss2si` at `0x20F596` and `0x20F9E0` |
| `sse::CvtToDq` | 3,063 | `f_004D7BF0`: `cvttps2dq` at `0x4D8881`, `0x4D8895`, `0x4D9A1E`, `0x4D9A31`; `f_0048AF70`: `0x48CAD0` |

Raw call counts include duplicate and discovered-only candidates; they are not execution frequencies. Implementations are in `ref/SwARc/src/x86/sse.cpp` (`CvtToI32Ool`, `CvtToI64Ool`, and `CvtToDqOol`), with unconditional calls from `ref/SwARc/src/x86/sse.h`. By contrast, `CvtFloat`, `CvtIntToF`, and `Cvtdq2ps` already have lazy host-instruction paths.

In the existing `prof-ab-generic.txt`, `f_004D7BF0` owns 20.02% and `f_0048AF70` 7.21% of game-thread busy samples. Conversion-related leaves total 12.10%: `CvtToI32Ool` 3.46%, `CvtToDqOol` 1.99%, `softfloat_roundToI32` 4.25%, and `f32_to_i32` 2.40%. On the render thread, `f_0020F3E0` owns 8.04% and `CvtToI64Ool` is 0.77%. Owner and leaf rankings are separate, so this does not attribute every conversion sample to a particular instruction. The machine was loaded; use these shares, not its FPS.

Patch `0053` now adds lazy native paths while retaining SoftFloat for exact MXCSR behavior. All integer/SSE oracle modes pass and the full lazy oracle is 2.71% faster, but one C2 owner regresses and live validation is unavailable. See `analysis/kimi-conversion-fast-path.md`; this is a reviewable patch, not an FPS claim.

## Generic names that do not imply a slow path

- `Arith`, `Comi`, `MinMax`, `Sqrt`, `CvtFloat`, `CvtIntToF`, and `Cvtdq2ps` have native lazy paths.
- Integer `Add`, `Sub`, `Rd`, `Wr`, shifts, and similar helpers are inline C++ templates, not runtime instruction dispatch.
- `HorizOp` has 186 raw emitted occurrences and `Round` three, but neither appears in the examined profiles. Real `Round` sites are `0x809D70`, `0x80A044`, and `0x80A0C3`.
- `Cpuid` and `Xgetbv` intentionally implement guest semantics. Example sites are `0x179BA0`, `0x179BC6`, `0x179C57`, and `0x179C36`.

## Per-site route auditor

`tools/lift-route-audit` independently reads `tza.asm`, `functions.tsv`, and every generated `gen_*.cpp`. It merges Ghidra range bounds, finds instruction comments, and tracks `Unimplemented` provenance by the current generated function's entry. It returns 1 when missing or known-trapping sites remain. Its two parser/range tests pass.

```bash
R=A:/AI/ffxii-win/cargo-target-kimi/release/lift-route-audit.exe
$R --functions analysis/maps/functions.tsv --asm path/to/tza.asm \
  --generated generated/full --out lift-route-audit.txt
```

Full result:

| Metric | Count |
|---|---:|
| Ghidra functions | 35,183 |
| Multi-chunk functions | 280 |
| Merged known ranges | 18,378 |
| Generated files / lines | 360 / 18,464,432 |
| Instruction addresses in known ranges | 1,879,714 |
| Sites without an emitted comment | 110,388 |
| Unimplemented in Ghidra-entry functions | **0** |
| Distinct discovered-only Unimplemented addresses | 688 (691 calls) |

The missing-address count is **not** 110,388 demonstrated instruction bugs. It includes 100,629 `int3` entries from padding/data and 9,759 other linear-disassembly sites, including unreachable bytes and apparent data. Multi-chunk bounds can include unrelated gaps. A clean emission proof needs exact Ghidra chunks plus control-flow reachability, not just the bounding ranges available here.

This mechanically confirms the zero-known-trap classification and provides a concrete missing-site census, but does not replace the semantic oracles or close the full-proof gap.

## Proof boundary and remaining work

The two form-oracle counts exclude control flow, system instructions, RSP/segment shapes, MMX, `LDMXCSR`, approximate reciprocals, and some x87 environment forms. Their coverage comes from dedicated x87/MMX fixtures, C2 control-flow tests, special `LDMXCSR` and RCP/RSQRT tests, and the zero-unimplemented emitted-path check. The oracle totals alone must not be described as including every form.

For a mechanically complete per-site proof, export each exact Ghidra instruction chunk and have the compiled lifter emit a route TSV from `InsnEmitter::Emit`: guest VA, encoding and operand shape, emitter route, emitted helper, and trap status. Fail the lift for any known site routed to `Unimplemented` or undecodable. Match the TSV to generated output and bind the report to target, maps, manifest, lifter revision, and generated-tree hashes.

## Inspection commands

Run from the source checkout, with `SWARC` and `RUN` set to the SwARc checkout and local run-artifact directory:

```bash
rg -n 'CvtToI32|CvtToI64|CvtToDq' "$SWARC/src/x86/sse.h" "$SWARC/src/x86/sse.cpp"
rg -n 'f_004D7BF0|f_0048AF70|CvtToI32Ool|CvtToDqOol' "$RUN/prof-ab-generic.txt"
rg -n 'Unimplemented|Emit64|EmitSse|EmitAvx|EmitMmx|EmitX87' "$SWARC/tools/lifter_x86/emit.cpp"
```

Static audit only: no retail process, game run, relift, or generated source modification was performed.
