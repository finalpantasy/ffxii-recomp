# Character PBR and parallax plan

Goal: give the main characters PBR shading (albedo, normal, roughness, metallic, AO) and parallax/height mapping by replacing the game's character pixel shaders at runtime in the D3D11 layer. Research only; nothing here has been run in game. Evidence comes from disassembling the shipped shader archive with `D3DDisassemble` (scratch tool and output under `A:/AI/ffxii-win/shader-research/`).

## 1. What the game ships

### Files and counts

- Source: 17 files `gamedata/d3d11/artdata/shaders/phyrechrshader.fx#<hash>.phyre` (2.5 MB each, DXBC inside, SM 5.0).
- Each file holds 108 DXBC blobs: 36 vertex, 36 geometry, 36 pixel shaders.
- 29 unique pixel shaders in total (by DXBC checksum). Ten of them are the main character uber-shaders. The rest are small (27 to 377 lines): pass-through, refraction (RefractionSampler at t0), and an irradiance/reflection-only path (Ref sampler plus cubes t1-t4).
- The ten main pixel shaders are 1,640 to 1,645 disassembly lines each, about 62 texture samples, about 1,205 instruction slots:

| Checksum (DXBC header bytes 4..20) | Lines |
|---|---|
| 2000707ff1227e2c2b477c7ab30881be | 1644 |
| 20674a94dfdffeeed919a0af08cb8c22 | 1645 |
| 2d5ced5ed9ec369da1ed695ad648f580 | 1641 |
| 60451867a669d5450618ffef22c20b69 | 1645 |
| 80c8c249de795b541a3304411dbe26c9 | 1643 |
| 8c127b0c1a0f1f6e9bc4020e7bf76113 | 1645 |
| 936b31eff693009ee82154c8b46bb321 | 1640 |
| 97021acfc0309175a1b2ddd989f75a84 | 1644 |
| 998b3c7c7fdb9d1581ac4d3b6c7d803a | 1644 |
| c747cae0d0ce10d7e7868d647d76aacf | 1644 |

- Two families, five variants each:
  - Non-skinned (about 2.51 MB files): `$Globals` is `CB0[74]`.
  - Skinned (about 2.59 MB files): `$Globals` has `float4x4 BoneTransforms[120]` at offset 336, so it is `CB0[554]`, and every PS field after it shifts by +480 registers (`cb0[57]` becomes `cb0[537]`, `cb0[73].x` becomes `cb0[553].x`). Characters are skinned, so the skinned family is the one that matters; the replacement must be compiled once per family with the right offsets.
- The five variants per family (file index 001, 002, 007, 008, 009 inside each .phyre):
  - 001: base.
  - 002: adds alpha test (`max r1.w, cb0[39].w, 0.001961 ... discard_nz`).
  - 007, 008, 009: the final color goes to a temp, then `lt r0.x, l(1.0), r7.w; discard_nz r0.x`, then `mov o0.xyzw, r7.xyzw`. Alpha and blend flavors.
  - Which game material uses which variant is not mapped yet (see risks).

### Inputs, outputs, slots (big pixel shaders)

Pixel inputs (same in all ten):

| Reg | Semantic | Meaning |
|---|---|---|
| v0 | COLOR | vertex color |
| v2.xy | TEXCOORD0 | UV |
| v3.xyz | TEXCOORD1 | world position |
| v5.xyz | TEXCOORD2 | world normal (N) |
| v6.xyz | TEXCOORD3 | world tangent (T) |
| v7.xyz | TEXCOORD6 | world bitangent (B) |
| v9.xyz | TEXCOORD7 | view-space normal for the G-buffer write |

Outputs: `SV_TARGET0` is the lit color. `SV_TARGET1` is a G-buffer-like target: view-space normal xy times a mask, z = 1.0 when specular `.z` > 0.99 else 0.6, w = mask.

Samplers: s0 TextureSampler, s1 NormalMapSampler, s2 g_samShadow (comparison), s3 g_ChrAlphaSampler, s4 SpecularSampler, s5 cubeMapSampler, s6 AnimSampler.

Textures:

| Slot | Name | Holds |
|---|---|---|
| t0 | TextureSampler | base color (albedo) |
| t1 | NormalMapSampler | tangent-space normal, two channels (DXT5nm style) |
| t2 | g_txShadow | cascaded shadow atlas, comparison sampled |
| t3 | g_txChrAlpha | character alpha mask |
| t4 | SpecularSampler | packed spec map, see below |
| t5-t8 | cubeMapSampler0-3 | specular IBL cubes, `sample_l` with a roughness LOD |
| t9-t12 | irrCubeMap0-3 | irradiance cubes |
| t13-t16 | AnimSampler1-4 | texture animation color |
| t17-t20 | AnimNormalSampler1-4 | texture animation normal |
| t21-t24 | AnimSpecularSampler1-4 | texture animation spec |
| t25 | indexTex | float, `gather4` (palette index) |
| t26 | palette | `ld` palette |

Slots t27 and up are free. D3D11 allows 128 pixel shader resource slots, so extra maps fit without removing any.

Constant buffers: cb0 = `$Globals` (material and lights), cb1 = SceneWideParameterConstantBuffer (`CB1[93]` in these shaders).

### Key `$Globals` fields (non-skinned offsets; register = offset / 16; add 480 registers for skinned)

| Offset | Name | Register |
|---|---|---|
| 576 | NormalMapEnabled | cb0[36].x |
| 580 | iDebugMode | |
| 616 / 620 / 624 | fresnelRefEnabled / eCameraLightEnabled / eTp | |
| 636 | AlphaThreshold | cb0[39].w |
| 640 | sunIndex | |
| 656 to 736 | lichtDir1..6 (light directions) | cb0[41..46] |
| 752 to 832 | lichtColor1..6 (light colors) | cb0[47..52] |
| 848 | lichtAmbient (.w is an alpha scale) | cb0[53] |
| 864 | PS2FogVec (xyz fog/tint color, w amount) | cb0[54] |
| 880 / 884 | specularEnabled / cubeMapEnabled | cb0[55].xy |
| 888 to 900 | cubeMapWeight0..3 | |
| 904 | irrCubeMapEnabled | cb0[56].z |
| 912 to 944 | texAnim color/normal/spec enabled | |
| 960 to 1144 | origTexBBox1-4, animTexBBox1-4, animUvMin/Max | |
| 1152 / 1168 / 1176 | clutBank / paletteEnabled / m_chrObjHeight | |

### Key scene fields (cb1)

- EyePosition at offset 320 (`cb1[20].xyz`). View matrix at offset 64. Time at 384.
- Rim/fresnel: `cb1[35].zw`, `cb1[36].xy`.
- Spec/IBL tuning: `cb1[44].z` (ambient spec occlusion strength), `cb1[45].x` (IBL scale), `cb1[45].y` (debug: 1 = irradiance preview, 2 = spec preview), `cb1[45].z` (roughness exponent for cube LOD).
- Shadow matrices `cb1[47-49]`, cascade splits and shadow params `cb1[79-92]`, sun direction for skin `cb1[89]`.

### Lighting model, with evidence

The game is already a gloss-roughness specular model with image-based lighting, not a plain Blinn-Phong. That makes a PBR upgrade a refinement, not a rewrite.

1. Normal decode. Two channels from t1, rebuilt z, tangent-space to world with per-pixel normalized TBN:
   ```
   mad r4.xy, r4.xyxx, l(2,2,0,0), l(-1,-1,0,0)
   (z = sqrt(max(1 - x*x - y*y, 0)))
   mul r4.yzw, r4.yyyy, r6.xxyz      ; y * B-ish
   mad r4.xyz, r4.xxxx, r5.xyzx, r4.yzwy
   mad r4.xyz, r1.wwww, r3.xyzx, r4.xyzx   ; + z * N
   ```
   When `NormalMapEnabled` is 0 it uses N.
2. Diffuse: six directional lights plus ambient. Each is one pair:
   ```
   dp3_sat r1.w, cb0[41].xyzx, r4.xyzx
   mad r5.xyz, r1.wwww, cb0[47].xyzx, r5.xyzx
   ```
   Ambient is `cb0[53]`, optionally replaced or modulated by irradiance cubes t9-t12 (weights `cb0[55].w`, `cb0[55].z`, `cb0[56].xy`, enabled by `cb0[56].z`).
3. Specular map t4 (SpecularSampler) channels:
   - `.x` = specular strength. It scales the IBL result and, through `mad r2.y, -r2.x, cb1[44].z, 1`, darkens ambient.
   - `.y` = gloss. `add_sat r1.w, -r2.y, 1 ; mad r1.w, r1.w, 0.99, 0.01` gives roughness = 1 - gloss, clamped to [0.01, 1].
   - `.z` = skin/flag channel. `add_sat ..., -0.501961` times 1.992 feeds a skin transmission term (sun dir `cb1[89]`, a sum of exponentials with constants 225.42, 29.81, 7.71, 2.54 and RGB weights near 0.233, 0.455, 0.649). A value above 0.99 marks a pixel in the G-buffer (`o1.z`).
4. IBL specular: a Karis-style analytic environment BRDF is already in the shader:
   ```
   mad r11.xyzw, r1.wwww, l(-1,-0.0275,-0.572,0.022), l(1,0.0425,1.04,-0.04)
   (exp2 of -9.28 * NoV)
   ```
   The reflection vector samples cubes t5-t8 with `sample_l` at LOD `pow(rough, cb1[45].z) * 6`, scaled by `cb1[45].x` and the BRDF scale and bias.
5. Rim: power `cb1[35].w`, gain `cb1[35].z`, threshold `cb1[36].x`, scale `cb1[36].y` on spec `.x`.
6. Shadows: cascade chosen by compares against `cb1[79..80]`, PCF `sample_c_lz` on t2 with a Poisson `icb` table, optional t3 alpha.
7. Final: color is doubled (`mul r1, r1, (2,2,2,1)`), multiplied by albedo, vertex color applied, fog/tint `lerp(cb0[54].xyz, color, cb0[54].w)`, spec added through a `movc` on `cb0[38].z`.
8. Texture animation: when `dp4(cb0[58], cb0[58]) > 0.1` the color, normal and spec are blended with t13-t24 through bounding boxes.

What the vertex side supplies: world-space T, B, N, world position and UV arrive as interpolants (table above). The view vector is `normalize(cb1[20].xyz - v3)`. So **parallax needs no vertex shader change**. The geometry shaders in the family (36 per file) are pass-through with COLOR, SV_POSITION, TEXCOORD1, TEXCOORD0 (they use `CB0[36]`, `CB1[12]`, probably the PS2 z-bias); they stay as they are. The vertex shader blobs were not read; this only matters if a check shows T/B are not already unit length and orthogonal at the vertex (the PS renormalizes all three, so it is fine for a first pass).

## 2. Replacement design

### (a) Recognize character draws

- The D3D layer already sees every pixel shader creation: `CreatePixelShader` calls `passlog::OnShader` and `letterbox::OnShader` (d3d11.cpp, about line 1314). Add a third hook, `charpbr::OnShader(host, code, size)`, that reads the DXBC checksum from header bytes 4..20 and, when it matches one of the ten big checksums, records `host -> {variant, skinned}` and compiles (or fetches) the replacement for that variant.
- At `PSSetShader` (the `D3D11_SET_SHADER` macro, which already calls `passlog::OnSetShader`), look the bound shader up in that small table and keep a "current is character PBR" flag. A pointer compare is the whole per-draw cost for other shaders.
- Skinned vs non-skinned: decide from the `$Globals` size in the DXBC reflection (RDEF) of the PS, or simply from which checksum matched (the two families have distinct checksums).
- Handy existing switches for confirming at run time: `FFXII_D3D_DUMP_SHADERS=1` and `FFXII_D3D_PASSLOG=<frames>`.

### (b) Extra textures on free slots

- The texture loader (`texture_override.*`) already hashes every 2D texture at creation and swaps a replacement DDS at bind time through `TexBindSrv`. A replacement file may be `<hash>.dds` or `<hash>_<anything>.dds`.
- Proposed companion naming, keyed by the hash of the character's **base color** (the texture bound on t0 for that draw): `<hash>_rough.dds`, `<hash>_metal.dds`, `<hash>_ao.dds`, `<hash>_height.dds`. Pack them in the file set as separate DDS, or accept one packed `<hash>_orm.dds` (R = AO, G = roughness, B = metal, A = height) as the cheap path: one extra bind instead of four. Recommend packed ORM first.
- **Decided names and layout (`ffxii-dev pbrmaps`, 2026-12-16):** two files per base color, both in a mod's `textures/` folder and keyed by the base color's hash: `<HASH>_orm.dds` (BC7, linear, R = AO, G = roughness, B = metal, A = 255, full mips; bind on t27) and `<HASH>_h.dds` (BC4, linear, height with 0.5 = mean surface, full mips; bind on t28). Height is kept out of the ORM alpha so BC7 stays opaque and a half set works. Roughness is `1 - spec.G` rescaled as the shader does (`(1-g)*0.99+0.01`). **Loader caveat:** `texture_override` accepts `<hash>_<anything>.dds` as a replacement, so it must skip stems `_orm` and `_h` (otherwise they replace the base color); `ffxii-dev texcheck` already treats them as companions. The per-channel sources (generated, master or heuristic) are in `<mod>/pbrmaps.tsv`.
- Binding: at the draw call, when the current shader is a character PBR shader and the t0 view's hash has companions, bind the companion SRV(s) on **t27** (ORM) and **t28** (height, if separate) with a linear wrap sampler on **s7**. Because these slots are above everything the original shader uses, binding them cannot disturb the original path. They must be cleared (or left, harmlessly) afterward; unbinding at the next non-character draw is not needed, since no other shader reads t27 and up.
- Finding the t0 hash at draw time: `PSSetShaderResources` is hooked (`D3dPsSetSrv`); keep a shadow copy of the bound views for slots 0 to 4 and ask `texture_override` for the base hash of the t0 view. A small exported function `TexHashOfView(view)` would be added next to `TexBindSrv`.
- Companion file lookup uses the same directory list as the existing replacements (`D3d11AddTextureDir`, per-mod `textures/` folders), so mods can ship PBR packs.
- Albedo and normal map replacements already work through the same loader.

### (c) HLSL replacement pixel shader

- Source: an HLSL file embedded in the exe, compiled at startup with `D3DCompile` from the system `d3dcompiler_47.dll` (loaded dynamically; if missing, feature is off). Compile cost: one shader per variant per family, about 10 shaders; do it lazily on first use and cache the bytecode next to the exe in the portable folder (keyed by HLSL hash plus checksum).
- Do not hand-write from scratch. Start from the **disassembly turned back into HLSL one block at a time**, or more practically, write the new shader as a wrapper that keeps the game's whole lighting block and only changes three things:
  1. Inputs, `cbuffer`s and registers declared exactly like the original (same `cb0`/`cb1` layout per family, same t0-t26, same semantics, same two outputs). The cbuffer layouts are listed above and can be read from the DXBC reflection, so the HLSL can be generated from RDEF at runtime and the match is exact.
  2. Parallax: before any texture fetch, offset the UV.
     ```
     float3 V = normalize(EyePosition - worldPos);
     float3 Vt = float3(dot(V, T), dot(V, B), dot(V, N));   // tangent space
     uv = ParallaxOcclusion(uv, Vt, height);                // 8 to 16 steps, linear search plus one refine
     ```
     Every `t0`, `t1`, `t4` and anim fetch then uses the shifted uv. Fade the effect out with distance and with grazing angle to hide stepping.
  3. Specular: replace the existing IBL-gloss block with Cook-Torrance GGX using the same inputs:
     - roughness = companion R when present, else `1 - spec.y` as today;
     - metalness = companion B, `F0 = lerp(0.04, albedo, metal)`, diffuse scaled by `(1 - metal)`;
     - AO = companion R multiplies ambient and IBL;
     - per light (the six `lichtDir`/`lichtColor` pairs): `D_GGX * G_Smith * F_Schlick / (4 NoL NoV)` times NoL times light color;
     - IBL: keep the game's cube fetch and its LOD formula and the existing environment BRDF (`F0 * A + B`), so image-based lighting stays tuned to the game's cubes;
     - keep the shadow cascade, SSS/skin term, rim, tint/fog, color doubling, the alpha-test lines and the SV_TARGET1 write byte-for-byte equivalent.
- Per variant: the five variants differ only in the alpha code at the end. Generate them from one HLSL file with `#define VARIANT_x`.
- Output must stay linear HDR in the same space as the original (the scene is tone-mapped later), so lights and cubes are not rescaled.

### (d) Fall back

- The replacement runs only when the draw's companion set exists (ORM and/or height for that base hash) and the feature is on. Otherwise the original pixel shader stays bound. This means a game with no PBR pack looks exactly like vanilla, which keeps the vanilla baseline as the reference.
- Half-sets work: with only height present, the replacement runs parallax plus the game's own specular; with only ORM, no parallax. Implement by a small `PbrFlags` constant (bit 0 = ORM bound, bit 1 = height bound) in an added constant buffer slot (see below) and `if` branches that are uniform per draw.
- Any failure (D3DCompile error, device lacks SM 5.0, SetShader mismatch) logs once and disables the feature.

### (e) A/B switch and menu option

- Extra constants: bind one small constant buffer at **b7** (the original uses cb0 and cb1 only): flags, parallax scale, parallax steps, PBR strength (0 to 1, a blend between the original shading and the new one), debug view.
- A/B: `F8` toggles all character replacement (draws the original PS when off), checked at `PSSetShader`. A strength slider blends the two looks without a swap.
- CLI flag: `--char-pbr 0|1` plus `--char-pbr-strength S` and `--char-parallax S` (rules say every option gets a flag).
- Config row: a "Character Shading" row with Original / PBR, saved in `<exe dir>/ffxii_recomp.ini` (for example `CharacterPBR`), as the other rows in `src/config_rows.cpp`. The Graphics page is full (all 24 slots used), so this goes on the **main** Config page with a borrowed id, as the Field of View and Shadow Sharpness rows did (`analysis/config-menu-rows.md`, `analysis/config-main-page.md`). The launcher's Graphics tab gets the same option.
- Mod hook: a Luau setting or mod.ini `setting` can drive strength; not required for the first milestone.

## 3. Risks and unknowns

1. **G-buffer consumers of `SV_TARGET1`.** The shader writes a second target (view-space normal xy, a flag, a mask). With normal-map-only changes this stays consistent. If the replacement changes the normal significantly (parallax shifts UV, so the shifted normal stays valid) check the consumer (likely SSAO/SSS/DOF post pass) and keep the write identical. Not traced yet; find it with `FFXII_D3D_PASSLOG`.
2. **Two cbuffer layouts.** A bug in the offset shift (+480 registers) would silently produce wrong lighting. Generate the HLSL cbuffer from the PS reflection, not by hand, and diff the output against the original with all PBR strength at 0.
3. **Material coverage.** Only the shaders were extracted. Which variant draws which character, how many characters use the 29 smaller shaders (hair, eyes, refraction, cloth) and how many draws per frame go through each is unmeasured. Expect eyes, hair and translucent parts to use other shaders; PBR for them is out of scope for the first milestone.
4. **Companion textures do not exist yet.** Roughness, metal, AO and height must be authored or generated. The original spec map already has strength and gloss; a "roughness only" fallback derived from it (`1 - G`) is free. Normal maps exist (t1). Heights can be derived from the normals (integration) as a stand-in, with weaker quality. The in-repo retex folder `A:/AI/ffxii-win/retex/original/gamedata/d3d11/artdata/chr/high/c10/<model>/` holds the originals; the exact filename pattern (color, `_n`, `_spec`) was not verified for this plan.
5. **Hash stability.** The texture hash is XXH64 over mip 0 data, so it changes when a mod replaces the base color. Companions are keyed on the hash of the **game's** texture, which is what the loader sees before replacement, so this should be stable; verify.
6. **Depth.** Parallax occlusion shifts UVs, not depth. Silhouettes and shadow edges will not move. Use a small scale (about 0.01 to 0.03 UV) and fade with distance. Writing depth from the PS is not worth it (kills early-Z).
7. **Cost.** POM adds 8 to 16 height fetches. The PS already has about 62 samples, mostly branched out. Estimate under 10 percent extra for character pixels; unmeasured. Gate by distance and screen size, and offer a Low setting (parallax off).
8. **Texture animation blending.** Anim samplers t13-t24 use the same UV through bounding boxes. They must use the shifted UV too or the animated parts will swim. Rarely active.
9. **Alpha variants and discard.** Variants 002 and 007-009 discard; the replacement must keep the same discard so shadow and depth passes agree. Parallax must not move the alpha-test UV away from the geometry it clips.
10. **Slot clashes.** t27/t28/s7/b7 are unused by the shipped character shaders; check them against other recomp-side hooks (letterbox, sharpen, interpolation) which also bind resources.
11. **Interpolation (`--interp`) and recording.** The deferred-context recorder replays binds; the new binds must go through the same recorded path so blended frames carry them.
12. **DXVK/Vulkan renderer.** The replacement is D3D11 HLSL, so it works on both the native D3D11 path and DXVK. Not tested.
13. **D3DCompile availability.** The system d3dcompiler_47.dll exists on Windows 10 and 11. On Wine/Linux it may not; the fallback keeps the original shader.
14. **DXBC checksum is not a content hash of the whole file in every case**, but it is stable per compiled blob and was unique across the 29 shaders here. If the game patches differ, match on the checksum list plus resource signature.
15. **Legal and content.** The shader archive and disassembly are game-derived: keep them local and out of source control (they are, under `A:/AI/ffxii-win/shader-research/`). Only the HLSL written for this project goes in the repo.

## 4. Smallest first milestone

"One character, visibly different, original path intact."

1. Add `charpbr::OnShader` (checksum match for the skinned family's 001 variant) and the `PSSetShader` flag. Log a line on first match to confirm the shader is used by a main character in the field (`FFXII_D3D_PASSLOG`).
2. Generate HLSL for that single variant (cbuffers from reflection), compile it at startup, and first prove **identity**: with PBR strength 0 the output must be pixel-identical (or within rounding) to the original on a fixed save and camera. If it is not identical, stop and fix before adding anything.
3. Add GGX specular driven by roughness derived from the existing spec map (`1 - G`), no new textures, plus the F8 A/B toggle. Highlights on armor and hair should visibly tighten and respond to the six lights. This needs no companion files and proves the compile, bind and A/B path.
4. Then add the packed ORM companion on t27 for one character and show metalness and AO, with the fallback when the file is missing.
5. Parallax comes next (height on t28, UV shift before all fetches), then the other four variants, the non-skinned family, the menu row and CLI flags, then a strength slider.

Checks for the milestone: pixel-identity at strength 0 (screenshot diff), A/B toggle in game, fallback with companions removed, no D3D debug-layer errors (`FFXII_D3D_DEBUG=1`), and frame time unchanged within noise at strength 0.

## Milestone 1 status (2026-12-16)

Steps 1-3 landed in the ss-swarc lane as commit 19b9dda (`platforms/win32/src/win32/char_pbr.cpp`).

- **Match.** `FFXII_CHARPBR=<strength>` turns the feature on. With it, the skinned variant 001 (checksum 2d5ced5e...) is matched in the Golmore field from save 029 with `--map 1BF:2`. The log shows "[charpbr] bind 1 of the skinned variant 001 (replacement)" after "in the field". The game creates 24 copies of the variant. The replacement compiles once in about 350-390 ms; the bytecode is cached and reused.
- **Identity at strength 0.**
  - Method: a WARP differential harness. It runs the original and the translated shader on the same draw with randomized cbuffers (zero-biased, so the main lit path runs), textures and samplers, and compares both render targets bit for bit.
  - Result: with D3DCOMPILE_IEEE_STRICTNESS, 4 seeds of 1,000 trials gave 32.8M values each, all bit-exact.
  - Without strictness, fxc reassociates float math. Seed 7 then had 19 far values out of 13.1M, max 0.06.
  - Screenshot A/B cannot prove identity here. The pause menu hides the scene, and the characters keep animating even with the time scale at 1e-6.
- **GGX.** On WARP, strength 1 gives 47,733 far values (max 0.227).
  - In game, `FFXII_CHARPBR_SHOW=1` marks the pixels that run the GGX branch. Only the variant's parts take it: hair, weapons and accessories, not the body cloth. With paused stepping, F8 toggles changed about 32,500 pixels by more than 8 levels, against 6,600 from 4 frames of motion (run cp-show1).
  - At strength 2 in this dark area, the normal-mode toggle diff barely exceeds animation noise: 4,846-6,072 pixels over 8 levels, against 4,425 from motion alone (cp-st4).
- **Fallback.** `FFXII_CHARPBR_BREAK=1` logged "D3DCompile failed ... keeping the original shader" and played on (cp-brk).
- **Other runs.** `FFXII_D3D_DEBUG=1` logged no D3D11 errors (cp-dbg). No run had a FATAL: cp-ab0, cp-ab2, cp-st2/3/4, cp-st20, cp-show1/2, cp-brk and cp-dbg.
- **Open.** Frame time was not measured. The body materials use other variants. The GGX strength still needs tuning in a brighter area.

## Milestone 2 status (2026-12-16)

- **All 10 variants.** ss-swarc 1689390 replaces the five skinned and five non-skinned big variants (001, 002, 007, 008, 009). WARP identity at strength 0 with IEEE strictness: all 10 variants, 300 trials each, seeds 1 and 7, max abs diff 0. The alpha variants keep the original discard. In the desert map dst_a01 (0xE3) every variant compiled (about 300 ms each) with no FATAL (runs pb0, pb5, pb10, pb20).
- **Default strength 1.5** (ss-swarc adf106a). At 1024x768 in that bright desert, strength 1 is subtle; strength 2 adds visible highlights on hair, metal and accessories with no clipped areas. 1.5 sits between them. A higher-resolution look at more maps would refine it.
- **Frame time.** One process at `--fps 240` (CPU-bound near 120-140 fps on this machine), F8 toggled after each 2,048-present window (run pab1): original 7.20, 8.44, 7.20, 8.30, 8.24 ms mean (p50 mean 7.40), replacement 7.92, 7.92, 7.60, 9.14 ms (p50 mean 7.65). The 0.25 ms gap is inside the window-to-window spread (about 1.2 ms), so no cost is measurable at this resolution; the extra GGX math only runs on character pixels. GPU time at 4K is not measured.
- **Option.** Main Config page row "Character Shading" (borrowed id 0x1E, Off/On), `--char-pbr off|on`, `--char-pbr-strength S` (0-4), ini `CharacterPBR` and `CharacterPBRStrength`, CLI over ini (`src/config_rows.cpp`, `src/main.cpp`). Verified in pcf2: the row and its help line render, stepping it logs `[config_rows] character shading on/off` and switches the shaders, and `CharacterPBR = 1` is saved. Bad flag values exit 2. The flags set the same env switches the runs used; a launch with the flags themselves was not run, because the dev launcher passes no arguments. F8 still toggles in game. `FFXII_CHARPBR` remains a test switch that forces the replacement on.
- **Open.** Strength has no menu row (ini or flag only). The launcher's Graphics tab does not show the option yet. Parallax (step 4 of the plan) is not started.

## Milestone 3 status (2026-12-17)

SwARc lane commit c101f63 (ss-swarc): `<hash>_orm.dds` / `<hash>_h.dds` load as companions (log: "96 _orm and 96 _h companion(s)" with the pbrmods test mod), bind to t27/t28 through Rec, and default to 1x1 textures that skip the new code. GGX uses ORM roughness, metal and AO; POM is 8-16 steps at 0.02 UV x `FFXII_CHARPBR_PARALLAX` (default 1, chosen by eye; 0 turns it off), fading out past 8 units and at grazing angles.

- Debug keys: F7 cycles companions (ORM+height, ORM only, none; env `FFXII_CHARPBR_COMPANIONS=1|2|0`), F8 toggles the whole feature. `FFXII_CHARPBR_SHOW=3` colors characters by tangent frame (cyan = mesh T along +u and B along +v).
- Green convention: the game's binormal points +v (image down), so pbrmaps' default `--green down` is right. The shader's screen-derivative cotangent frame had the opposite sign (red in SHOW=3), which inverted parallax; it now divides out the sign of det[N, dPdx, dPdy] (cyan after the fix).
- One-run A/B, front view, 1024x768, mean error/255 and % of pixels over 8: noise 0.47 / 1.6%, POM 0.83 / 3.4%, ORM 0.60 / 2.1%, all vs original 1.46 / 6.1% (`m3ab3`). After the sign fix: noise 0.25 / 0.6%, POM 0.51 / 1.8% (`m3pom`). The differences sit on hair, face and armor.
- Frame rate at 240 fps cap, VSync off, interleaved 5 s samples: median about 99 fps with everything on against about 98 without (CPU-bound, heavily loaded machine; no measurable cost).
- `FFXII_D3D_DEBUG=1` with recording and interpolation: only severity-2 warnings from the retail frame (unbound sampler/RTV slots), no errors; no FATAL in any run.
- Gaps: strength-0 bit-identity holds by construction (no new code is emitted at strength 0), not by a run; the menu row for parallax is not wired yet.

Config row (2026-12-17, SwARc 0080-0081): Character Shading now offers Off, On and High (retail label "High", s 291). On is GGX plus ORM maps from mods; High also binds the height maps for parallax (companion mode 0; F7 still cycles it). `--char-pbr off|on|high`, ini `CharacterPBR = 0|1|2` (old `1` stays On), `--char-pbr-parallax K` (0-4, ini `CharacterPBRParallax`). Run pbrhi (Golmore, pbrmods, `FFXII_CHAR_PBR=2`): `character shading high`, the five main-page rows added, all replacements compiled, no FATAL. Picking High from the menu was not exercised.
