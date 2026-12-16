# Shadow distance (cascade split depths) - partial, 2026-12-16

Status: reader found, CPU writer NOT found, no visual two-shot proof.

## Where the range lives
The shadow pixel shaders (modified MS CascadedShadowMaps11) read `SceneWideParameterConstantBuffer` (cb1, 0x5F0 bytes):
- +0x4F0 (cb1[79]) `m_fShadowCascadeFrustumsEyeSpaceDepthsFloat4_1`, live: 8.0992, 16.0984, 35.0965, 0
- +0x500 (cb1[80]) `..._2`, live: 338.411, 675.223, 1475.18, 1
- Shaders do `lt depth, cb1[79]` and `lt depth, cb1[80].yzw` to pick the cascade. Set 2 is about 42x set 1; which set serves characters vs. map is unconfirmed.
- Related: +0x548 blend area (0.1), +0x550 partition size (0.333), +0x564 shadowLevel (4), +0x568 cascade selection, +0x56C blend between cascades. Cascade projections are at the block start (to +0x4B0).
- Shader disassembly used: scratchpad `c6691asm/sh-2-07aa8b0f32007007.asm`.

## Guest copies
Many 0x5F0-byte copies hold identical values (stride 0x5F0 groups, e.g. 0x1f9dc130, 0x22d7e570, 0x23388fb0, 0x28282110, 0x2914e9d0, 0x2c268fa0, 0x35e3ffd0, 0x362978b0, 0x383e8ae0, 0x38f8b4c0; full lone block 0x35edf720). Writing x0.15 over them was partly reverted within seconds, so copies are rewritten by some path.

## Not the path
- 0x628B40 (data-driven cb fill) never targets a 1520-byte buffer (sizes seen: 928, 608, 8864, 16-112), so it does not fill this cb.
- `mCascadePartition0/1/2` strings (.rdata ~0x9032d8-0x9033a8) xref only to debug-menu vtable setup (0x1f191e, 0x1f21aa).
- Constant search for float 8.0/16.0/35.0 triple in the exe: none. hwwatch on copies: 0 hits.

## Next steps
1. Fast proof on the SwARc side: `FFXII_SHARPEN=1 FFXII_D3D_SHADOW_POKE="1264f<v>,1268f<v>,1272f<v>,1280f..."` (PatchConstants, d3d11.cpp ~1040) in a scene with distant shadows (the test scene was grass close-up, so shots matched).
2. Find the writer: hook the D3D upload (UpdateSubresource/Map of the 1520-byte buffer) and trace the source pointer back, or a hardware watch on the live per-frame copy.
3. Menu option: scale +0x4F0/+0x500 depths (and matching cascade projection extents) in PatchConstants, driven by a `--shadow-distance` flag + ini + Config row (main page).

## Lead's read (2026-12-16)
The receiving shaders pick the cascade by comparing view depth against all eight floats
(`lt r, depth, cb1[79]` and `cb1[80].yzw`, e.g. `sh-2-07aa8b0f32007007`), so the split list is
8.1, 16.1, 35.1, 338, 675, 1475 (+0x50C = 1 is a flag, not a depth). The last cascade already ends
about 1475 units out, far past the near field, so a Shadow Distance option would gain little
unless shadows are seen to pop in. Scaling these constants alone would only change which cascade a
pixel reads, not what the cascades cover: the cascade projections are built on the CPU, whose
writer is still unknown (the 0x628B40 fill never targets this 0x5F0 buffer). Parked; resume only
if a scene shows distant shadows missing, starting from a hook on the Map/Unmap of the 0x5F0
buffer to find the guest code that fills it.
