# setLodBias / LOD / actor draw radius (static, 2026-12-10b)

Scope: trace `setLodBias` (0xD4A8A0, ref 0x5E79AC in sub_5E7070), find model LOD switch distances, NPC/foe draw radius, hook for a draw-distance multiplier. Static only (re64 dis64/xref64/callers64/xstr64), 20-call cap.

## Headline
`setLodBias` is NOT model LOD. It is the Phyre **sampler-state texture mip LOD bias** (script binding). Model LOD lives in Phyre `PLODGroup`/`PLODLevel` asset data (per-level min/max thresholds). The actor draw radius was not found; the "draw clip" phase entry point is located.

## 1. setLodBias = sampler mip bias (high confidence)
sub_5E7070 is the reflection/script registration for class descriptor 0x2CB77A0 (a Phyre sampler state). Fields registered in order (name string, offset where seen):
`m_minFilter` = 0xD4A7C8; `m_magFilter` = 0xD4A7D8; `m_wrapS/T/R` 0xD4A7E8/F0/F8, `m_lodBias` 0xD4A800 (+0x8, float), `m_maxAnisotropy` 0xD4A810 (+0xC), `m_borderColor` 0xD4A820 (+0x10), `m_baseLevel` 0xD4A830 (+0x14), `m_maxLevel` 0xD4A840 (+0x18), `m_flags` 0xD4A370 (+0x1C).
Methods: `setMinFilter/setMagFilter/setWrapS/T/R/setLodBias` (0xD4A850..0xD4A8A0). The setLodBias method record lives at 0x2CE76F0 {name ptr, fn 0x60DEE0}, linked via 0x2CE76E8 (written at 0x5E7A2D..0x5E7A49).
Setter 0x60DEE0: `if ([rcx+0x1C] & 0x80) return 0x16 /*locked*/; [rcx+8] = xmm1; return 0`. Neighbors 0x60DF00/0x60DF30 are the same pattern for the other setters (bit 7 of m_flags = state locked/baked).
Use: a texture-sharpness knob (negative bias = sharper distant textures, pairs with anisotropy), not geometry distance. Patch option: after sampler creation, force `m_lodBias` (+8) to e.g. -0.5 and `m_maxAnisotropy` (+0xC) to 16; locked states (flag 0x80) must be written directly, not via the setter. Creation site of sampler objects not traced (find via xref64 on the 0x2CB77A0 descriptor / its vtable).

## 2. Model LOD switch distances = PLODGroup/PLODLevel data (medium confidence on offsets)
Reflection (offset immediate is the `[rsp+0x20]` arg before each name, same convention as m_lodBias=+8 verified by the setter):
- `PLODGroup` (descriptor 0x2E5AE00, registration sub_6C5A50): `m_levels` (PArray<PLODLevel,8>), `m_minBounds`, `m_maxBounds` (+0x10), `m_blendRange` +0x30, `m_shaderLODLevelDistance` +0x34 (string 0xD85F38, ref 0x6C5CAE), `m_lodMetricType` +0x40, `m_lodBlendType` +0x48, `m_isEnabled` +0x60. (m_levels likely +0x50; m_minBounds +0x0; unverified.)
- `PLODLevel` (descriptor 0x2E5AD00, registration sub_6C5FF0): `m_lodGroup`, `m_meshInstances`, `m_minimumThreshold` +0x18, `m_maximumThreshold` +0x1C.
- Mesh instance class 0x2CB6E80 has `m_lodLevel` (PLODLevel*) at +0x40 (0x5E57BD..0x5E57DA).
So switch distances are per-asset floats (m_min/maximumThreshold, metric chosen by m_lodMetricType: distance vs screen size), not a global constant. No stock values statically; they are in the .phyre/.dae.phyre model files.
Candidate setter block at 0x6C0520..0x6C0605 (no direct callers; vtable/script-bound): 0x6C0540/0x6C0580 store `0.5*a`, `0.5*a+0.5*b` into +0x28/+0x2C (ordered min/max, constant 0.5 at 0x1CEBB70), 0x6C05D0 -> +0x30, 0x6C05F0 -> +0x34/+0x38, 0x6C0600 -> +0x3C. Matches a PLODGroup-like layout (+0x30 blendRange, +0x34 shaderLODLevelDistance) but the field set differs from the reflection list; owner unconfirmed.
LOD evaluation consumer (reader of PLODLevel +0x18/+0x1C) NOT found: no comiss/sqrtss against those offsets in 0x6C0000..0x6D0000.
Open question: whether FFXII models use PLOD at all (the game may use its own PS2-port LOD). Live check before any patch: break/log on reads of a PLODLevel +0x18 after map load; if never hit, PLOD is unused.
Proposed multiplier hook (if PLOD is live): after asset fixup, walk each PLODGroup's m_levels and scale m_minimumThreshold/m_maximumThreshold by k for distance metrics (and divide for screen-size metrics). Cheaper alternative: hook the evaluator and scale the measured metric by 1/k once it is found.

## 3. NPC/foe draw radius (not found; entry located)
Character render phases (debug labels used by 0x332440, pushed via 0x1EB150): "draw clip" 0xD10A18 -> **0x426500**, "draw objects" 0xD10A80 -> 0x41E4D0, "after emission" 0xD10AA8 -> 0x425DC0, "shadow" 0xD10A60 -> 0x428E40, "preprocessing" 0xD10A38 -> 0x4264A0. Character list base 0x22C6F28/0x22C6F20.
0x426500 iterates the character list and calls 0x4232D0, 0x422D50, 0x427320; none show float compares or distance constants in the first 0x300..0x400 bytes. 0x427320 calls 0x3E55F0/0x3E7D10/0x3E57D0/0x3E1610/0x2ED570 (next to trace; the 0x3E xxxx family is the likely per-actor visibility test). Spawn/AI-activation radius (separate from draw clip) not searched.

## Next steps (ranked)
1. Live: log reads of PLODLevel +0x18/+0x1C (confirms PLOD use) and of 0x2AED564 far plane (from static-1210).
2. Static: dis 0x3E55F0/0x3E1610 for distance-vs-constant compares (actor clip radius).
3. Texture sharpness: find sampler creation via xref on 0x2CB77A0 vtable, force lodBias/aniso.
