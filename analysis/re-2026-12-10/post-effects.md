# Post-effects inventory (static, 2026-12-10)

Scope: FFXII_TZA.exe x64, static only (re64 dis64/xref64/xstr64/callers64, objdump section map). Nothing launched.
Confidence tags: [seen] = read in disassembly; [inferred] = from names/flow, not traced to the end.

## 1. Two post stacks

| Stack | Where | Owns |
|---|---|---|
| Game / Phyre post (singleton `sub_193d50` -> ctor `sub_18cd90`, object "PP") | `sub_18d850` (RT alloc, shader load), `sub_18f510` (AO dispatch), `sub_193da0` (per-frame YEBIS params) | HBAO / SAO, FXAA / SMAA, PS2 DoF, Gaussian filter, unsharp mask, SSS blur, depth mask, brightness |
| YEBIS (Silicon Studio, `YEBIS_D3D11`), `CPostEffect` at 0x6f0000-0x712000, thin API thunks at 0x6da000-0x6dd000, game wrapper 0x65e5a0-0x65e6c0 / 0x6cbd20-0x6cc300 | init `sub_6cbd20`, per-frame `sub_193da0` | glare/bloom (`CRenderGlare`, `sub_760700`), lens DoF, tonemap / color matrix / gamma, vignette, light shafts |

Phyre shader table at `0x1df0900` (qword ptrs): +0x10 SAO, +0x18 UnSharpMask, +0x20 HBAO, +0x28 PS2DepthOfField, +0x30 SeparableSSS, +0x38 GaussianFilter, +0x40 PhyreFXAA, +0x48 SMAA, +0x60 depthmask, +0x68 BrightnessShader. Loaded by `sub_18d850` (`lea rdi,[0x1df0910]` at 0x18d89e). [seen]

## 2. Settings struct S (`*0x1F82D20`, dword array, field i at +4*i) [seen]

| idx | off | name | consumer |
|---|---|---|---|
| 8 | +0x20 | MSAA | `sub_1d5120` 0x1d51a8, options 0x1d4a44 |
| 9 | +0x24 | PostAA (0 FXAA, 1 SMAA_1x) | `sub_18d850` 0x18e42e: `PP[0x4a3] = (PostAA==1)`; options 0x1d4a98 also writes `PP[0x4a3]` |
| 10 | +0x28 | HDAO (0 Off, 1 Half, 2 Full) | `sub_18f510` 0x18f5a3 |
| 12 | +0x30 | DepthofField | `sub_193da0` 0x193ec0 |
| 13 | +0x34 | Glare | `sub_193da0` 0x193e42 |
| 14 | +0x38 | SoftParticle | 0x1d5206, 0x6ca5ea |

Setter used by the options menu: `sub_1df340(S, idx, value)` (menu cases 0x1d4a8a..0x1d4b60). Quality preset applier: `sub_1d5120`.

## 3. Render targets (`sub_18d850(PP, w, h, flag)`, called once from `sub_17cf30` 0x17cf72; w/h from `sub_182eb0` / `sub_182e80`) [seen]

w,h stored at PP+0x2e0 / PP+0x2e4 (0x18d876). Allocator `sub_1ee040(w, h, fmt, ...)`.

| PP field | size | fmt ptr | note |
|---|---|---|---|
| +0x278 | **3840 x 2160 fixed** (0xF00 x 0x870, 0x18de74) | 0x2cf7480 | hard-coded 4K target, independent of render res. Purpose not traced. Above 4K render res this is smaller than the scene: check its use before raising res. |
| +0x280, +0x288 | full (w x h) | 0x2cf76e8 if flag else 0x2cf7480 | AO result pair (default target in `sub_18f510`) |
| +0x290, +0x298 | full | 0x2cf7480 | |
| +0x2a0, +0x2a8, +0x2b0 | **half: ((w/2) & ~15) + 16 by ((h/2) & ~15) + 16** (0x18df47..0x18e00c) | 0x2cf7480 | half-res AO pair (+0x2a0/+0x2a8) and a half-res work RT (+0x2b0, cleared in `sub_18f510`, used by HBAO at 0x1907e1) |
| +0x2b8, +0x2c0, +0x2c8 | full | 0x2cf7480 | |

## 4. Per-effect inventory

### HDAO (really HBAO, with an SAO fallback)
- Setup: `sub_18f510` (0x18f59c). S[10]: 0 -> skip; 1 -> run, half-res (r8b=0); 2 -> run, full-res (r8b=1). Also needs `PP[0x198]` != 0. [seen]
- Half-res path: when `PP[0x1e8]==0` and r8b==0 the AO output pair is swapped from +0x280/+0x288 (full) to +0x2a0/+0x2a8 (half) (0x18f5e9..0x18f60c). [seen]
- Algorithm pick: `PP[0x344]==1` -> HBAO `sub_190760`, else SAO `sub_191e90`; then composite `sub_18e4a0`. Ctor sets `PP[0x344]=1` (0x18cfbd), so HBAO is the live path. [seen]
- Knobs (ctor `sub_18cd90`): `PP[0x1e0]` g_NumSteps = **3**, `PP[0x1e4]` g_NumDir = **8**, `PP[0x1dc]` g_fadeoutScale = 1.0, `PP[0x1e8]`=0 / `PP[0x1e9]`=1 (byte toggles; the debug menu `sub_1d0390` labels them among "HBAO Full Resolution", "HBAO Depth Full Res", "early AO"), `PP[0x1ec]`=0.6. Uniforms written in `sub_190760` 0x1908c5 / 0x190914 / 0x19096b. [seen]
- Per-map knobs from the area param loader `sub_1c3d50`/`sub_1c7993`: mHBAORadiusChr/Sce, mHBAOBiasChr/Sce, mHBAOIntensityChr/Sce, mHBAOFadeoutScale (and mSAO* equivalents). [seen names]
- Resolution scaling: g_FocalLen built from PP+0x2e0/0x2e4 (0x190a0c), g_HBAOResolution from the AO target's own size (r12+0x28/+0x2c, 0x190a8f). So the radius is in view space and is projected through the current resolution: it scales correctly with render resolution. [seen, inferred meaning]
- Safe raises: NumSteps 3 -> 6..8 and NumDir 8 -> 12/16 (patch the two `mov dword` imm at 0x18cf28 / 0x18cf32 or write PP+0x1e0/+0x1e4 at runtime). Cost is linear in steps x dirs per pixel. Not checked: whether the HBAO shader has a compile-time loop cap; verify output in-game before shipping.
- Half to full: HDAO=HalfResolution is the one effect rendered at half res that clearly benefits from full res (thin-geometry halos, AO bleeding at silhouettes). Forcing S[10]=2 or `PP[0x1e8]=1` gives full res with no code change.

### Bloom / glare (YEBIS CRenderGlare)
- Per-frame: `sub_193da0` 0x193e3b. Glare on -> `SetGlareParameters` (`sub_707560`, via 0x65e670 -> 0x6cc1e0 -> 0x6db9a0) with per-map mGlareLuminance / mGlareThreshold (obj+0x18/+0x1c). Glare off -> args (1.0, 0.0). [seen]
- Generation: `sub_760700` builds `m_ppBloomGeneration[]` and `m_pBloomResult` (0x760b5f, 0x760c22) as a downsample pyramid inside YEBIS. Level count and sizing not traced.
- YEBIS init `sub_6cbd20` -> `sub_6daa70` (Initialize) with flags 0x20001, aspect field = **1.7777778 (16:9 hard-coded, 0x8c5b38)**, and a field = **0x780 (1920)** at init-params+0x48 (0x6cbdf3). The 1920 is most likely YEBIS's reference width for size-relative filters [inferred]. If so, glare radius is in screen fraction and stays the same on screen at higher resolution, while the pyramid base gets finer. **Not confirmed**: trace how `sub_6daa70` uses init+0x48 before relying on it.
- Light shafts (lightShaft* per-map params, `SetLightShaftEnable` `sub_707880`) feed glare via lightShaftGlareRatio.
- 16:9 constant: on ultrawide aspects, YEBIS optics (vignette, DoF CoC) may be computed for 16:9. Worth checking against SetRenderScenePerspective calls.

### Depth of field
- Two DoF systems: YEBIS lens DoF (per frame `sub_193da0` 0x193eb9 -> 0x65e610 -> `sub_6cc090`), and Phyre "PS2 DOF" (shader table +0x28, menu string at `sub_22b52a`, uniform `dofShift` in `sub_191560`). [seen]
- Toggle S[12]. On: enable byte obj+0x20, obj+0x21, focus params obj+0x24/+0x28/+0x30/+0x34 (mDofFocusDistance, mDofApertureFnumber, mDofSpecialApertureFnumber), focal length 35 (0x8f312c). Off: enable 0, values 0.5 / 1.0 / 0, focal 24 (0x8f3128). [seen]
- YEBIS aperture filter: string "GaussianFilterMax29x29_2Pass() level >= m_dofParam.m_nApertureFilterLevels - 2" shows a level-based pyramid for the bokeh blur; edge quality via `SetDepthOfFieldEdgeQuality` (`sub_711350`). CoC is from physical camera params (F-number, focal length, 35 mm-style), so it is resolution-independent in screen fraction [inferred]. Raising edge quality is the safe knob; not traced which value the game passes.
- `sub_6cc090` also calls `sub_6dc700` with 0.1 / 100 (near/far, 0x8c5f6c / 0x8f3134) and divides by 1000 (0x8c5f78, mm -> m).

### FXAA / PostAA
- S[9]: FXAA (PhyreFXAA.fx) or SMAA_1x (SMAA.fx). Flag `PP[0x4a3]` = (PostAA==1). Both run on the full-size final buffer [inferred: no half-size RT tied to them]. Debug menu shows "Post AA enable", "SMAA level", "Mask Border" (g_maskBorder uniform). Safe upgrade: SMAA level (preset) if the field is exposed; not traced.

### Color grading / tonemap
- YEBIS tonemap pass (techniques tech_MadLumGammaTn, tech_MaxColorLumGammaTn, vignette variants; `sub_72a320`), gamma fParam_GammaCorrection. Per-map params: mGammaValue, mColorR/G/B, mContrastR, mUseLinearTonemap, EnableYebis. `SetColorGradingLutEnable` exists (`sub_70dc10`) but needs PFXINIT_COLORGRADINGLUT; init flags 0x20001 make that unlikely. No resolution knobs.
- Phyre side: UnSharpMask (mUSMBlur/Intensity/Threshold), GaussianFilter (debug: "big kernel 15x15 or 7x7", factor, blend), BrightnessShader.

### Motion blur
- Per-map flag mMotionBlurEnabled + mNearRatio / mFarRatio / mBlurFactor (Phyre PMotionBlurD3D11, RenderCameraMotionBlur). No user setting. YEBIS motion blur needs PFXINIT_MOTIONBLUR; not set at init [inferred].

### Heat haze
- No game-side heat-haze or distortion post found (no "haze"/"HeatHaze" strings). YEBIS has `SetHeatShimmerParticleEnable` (`sub_70a350`), which requires PFXINIT_HEATSHIMMER_PARTICLE; given flags 0x20001 it is most likely off. Any heat shimmer in-game is a particle/VFX shader, not this chain [inferred].

## 5. Answers in short
1. Effect at reduced res that would gain from full res: **HBAO at HalfResolution** (RTs PP+0x2a0/+0x2a8, half rounded to 16). Full-res path already exists (S[10]=2 / `PP[0x1e8]=1`).
2. HBAO radius scales with resolution (focal length and AO resolution from the live RT sizes).
3. YEBIS bloom/DoF: sized relative to the screen [inferred]; two hard-coded values to check at non-16:9 / >1080p: aspect 1.7777778 and the 1920 field in YEBIS init.
4. Hard-coded 3840x2160 RT at PP+0x278: will be smaller than the scene above 4K.
5. Safe quality raises: HBAO NumSteps 3 -> 6-8, NumDir 8 -> 12-16 (0x18cf28 / 0x18cf32 or runtime PP fields).

## 6. Not done
- `sub_6daa70` init-struct field meanings (the 1920 and 0x20001 flag bits).
- Bloom pyramid level count in `sub_760700`; DoF edge quality value; SMAA level field.
- Purpose of the 4K RT at PP+0x278 (consumers not traced).
