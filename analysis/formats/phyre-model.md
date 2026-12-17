# PhyreEngine character model clusters (`*.dae.phyre`, DX11)

Read-only exporter: `tools/phyre-model` (Rust, std only). `phyre-model info <file>` prints the decoded layout; `phyre-model export <file> <out.glb>` writes glTF 2.0 (positions, normals, tangents, UV0, joints and weights, skin with inverse-bind matrices, node tree, one material per segment). Inputs are the owner's own files; never commit them or the output.

## Layout (little-endian, "RYHP" header, platform "11XD")
- Header: +8 packed namespace size, +0x10 instance list count, +0x38 total data size, +0x48 index buffer size, +0x4C vertex buffer size, +0x54 endian marker 0x01020304, +0x5C/0x60/0x64 type, class and member counts. Classes are 36 bytes at `0x74 + 4*types`, members 24 bytes, then the string table.
- Instance lists (36 byte headers at `0x54 + namespace size`): class id (1-based), count, object size, objects area size, arrays area size. Data follows contiguously, each list as objects then arrays. The list sizes sum to the total data size (checked on all files).
- The u16 index buffer, then the vertex buffer, are the last `ib + vb` bytes of the file.
- Packed classes: PMeshSegment 61 B (material index @0, skin bone count @8, primitive type @13 = 2 triangle list, vertex block count @29, index block @34: min, max, count, type 12 = u16, offset in IB @+19). PDataBlock 27 B (stride @0, element count @4, stream count @8, offset in VB @19, size @23). PVertexStream 7 B. PSkinBoneRemap 4 B (hierarchy index u16, skeleton matrix index u16). PSkeletonJointBounds 32 B (hierarchy index is the u32 at +12). PMatrix4 64 B row-major, row-vector. PNode 69 B (local matrix at +4). Segments consume blocks, streams and remaps sequentially.
- Per-segment vertex blocks, in order: position (12), normal (12), UV float2 (8), tangent (12), binormal (12), vertex color float4 (16), weights float4 (16, sums to 1.00), joint indices ubyte4 (4, index into the segment's skin remap).
- Matrices: the first N (skeleton count) are inverse-bind, then one local pose per hierarchy node at `N + k`, then a second copy of the pose (role of that third group unknown).
- Imports: two `.dds` texture names and four `PhyreChrShader.fx#hash` entries per file.

## Verified
- All 47 files in the 17 character folders parse and export with no error, no NaN, UVs in range, max index below vertex count, header min/max matching the data, weights summing to 1.00, joint indices below the remap size.
- Skeleton chain check (world pose x inverse-bind = identity): 1e-6 on all but one file (hc1044_02, error 2; not investigated).
- Blender 5.1 imports hc1004_01, hc1004_02, hc1005_02 and hc1006_01 (one skinned mesh plus an armature) and renders the head and hands of hc1004_02 correctly shaded (winding is right).

## Unknown
- Pointer fixups: material to texture binding is not decoded, so every material lists the model's two `.dds` names in glTF `extras.modelTextures`, with no texture embedded.
- Joint names: names carry `sN_` prefixes, sorted alphabetically, and in body files the prefix does not match hierarchy index. The exporter matches named nodes to hierarchy nodes by pose matrix; unmatched joints get generic names, so many joints are unnamed.
- Role of the third PMatrix4 group, LOD lists, shader parameter values, the hc1044_02 chain error.

## Writing models back would need
Rebuilding the fixup tables and pointer arrays, the arrays areas (names, remaps, matrix arrays), list sizes and header totals, index and vertex buffer offsets and sizes (and the header size fields), segment index and vertex block descriptors, and the material to texture pointers. Easiest path: keep the original file and patch vertex and index data in place for same-count edits; changed counts need the full rebuild.

## Import (write-back), 2026-12-17

`phyre-model import <orig.dae.phyre> <edited.glb> <out.dae.phyre>` rewrites the cluster: the front part is the original
with descriptor fields patched, then IB and VB rebuilt. Per segment the glTF primitive is matched by `_segN_` in the
material name (else by order). A vertex whose position, normal, UV and tangent equal the original keeps every original
byte (including binormal, colour, weights, joints), so export then import unchanged is byte-identical (checked on
`chr/chara/c10/c1004/mws/c1004.dae.phyre`, 568,758 bytes, and `chr/high/.../hc1004_02.dae.phyre`). Changed or new
vertices are encoded afresh: binormal = cross(n, t) with the original handedness, joints are glTF skeleton indices mapped
back through the segment's skin remap (a bone missing from the segment's remap is an error: a segment can only use the
bones it lists), weights renormalized. Vertex counts may change per segment (max 65,535): PDataBlock elems (+4), offset
(+19), size (+23), the segment index block min/max/count/offset/size and header +0x48/+0x4C are patched, and original gap
bytes between blocks are kept. Triangle lists only.

Verified: unchanged round trip identical; x-scaled copy (106 vertices of the first segment changed) re-parses and
re-exports; 10 triangles removed gives a re-parseable model with a 60-byte smaller IB; the scaled field model served
from a mod's `files/` loaded in game (field at 17.9 s, 0 FATAL, size line in the mods log). Not verified: growing the
vertex count (same layout code as trimming indices; no in-game run), and visual correctness of an edit by eye.

The field party model is `chr/chara/c10/cNNNN/mws/cNNNN.dae.phyre` (also `chr_shadow/...`); `chr/high/...` is a separate
set (not opened in the Golmore field). `phyre-model mutate in.glb out.glb scale|trim` is a test helper;
`ffxii-dev vbf-extract <archive path> <out> [vbf]` pulls one file from the archive.

Material-to-texture binding (partial): the cluster lists its textures in PAssetReferenceImport, in order
(`tex_0_clut_0_..`, `tex_1_..face`, `tex_2_..hair`, `tex_3_..` for c1004), followed by the shader variants
(`PhyreChrShader.fx#<hash>`, four for c1004); segments carry a PMaterial index (25 segments, 76 PMaterial entries of
8 bytes, one PParameterBuffer of 2008 bytes each). The per-segment parameter values that name a texture slot are not
decoded yet.
