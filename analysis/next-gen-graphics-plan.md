# Next-generation graphics plan (2026-12-17)

Research only. No code was changed and the game was not run for this. Covers sky, ray tracing, upscaling, textures, models and lighting.

**How to read it.** Claims about the game name a file, shader checksum or capture. **[guess]** marks anything inferred. "Estimate" marks arithmetic or engineering judgment, including every effort and GPU cost below; none of those were measured. Pixel-shader checksums are shortened to the part needed to find them in a dump.

**Main evidence**

- Frame capture C: `A:/AI/ffxii-win/lanes/coverage-run/c6631/dev-7931.log`, read with `ffxii-dev passes <log> --frame 3` (105 passes, 1,165 draws). Four other captures in that folder have 85-98 passes and 869-1,558 draws.
- Archive list A: `A:/AI/ffxii-win/run/vbf-list.txt` (89,414 entries with sizes).
- Preload lists P: `prefetchdata/us/maps/*.txt` inside the archive (709 maps, each listing the textures, models and shaders it loads).
- Map scene file S: `gamedata/d3d11/artdata/map/sav01/sav0101/sav0101.dae.phyre` (Giza Plains).

## Answer in short

1. Replace the sky first. It has the largest visible effect for its cost, needs no ray tracing, and the parts are already identifiable.
2. Then upgrade the environment shader and its textures. Characters already have better highlights; the world around them does not.
3. Then motion vectors and temporal upscaling, because ray tracing is unusable without them.
4. Then ray-traced shadows, AO and reflections, then a path-traced photo mode.
5. Better models run alongside all of this, one character or object at a time.

## What a frame looks like today

| Passes in C | What happens | Evidence |
|---|---|---|
| p00-01 | Sun shadow atlas, 1536x512, three 512 cascades, 121 draws | PS `E193F0C9A939E944` |
| p04-05 | Main scene: 576 draws into two targets plus depth. Target 0 is the finished lit color; target 1 holds view-space normals and a mask | PS `73D7B3005C23B574` and others; target 1 layout in `character-pbr-plan.md` |
| p07, p10, p14 | Copies of the scene and depth for effects that read behind themselves | PS `0911FBE5ABFE2913`, `7A7A8DFC47A144D3` |
| p08, p12 | 240 more draws: transparent surfaces, water, effects **[guess]** | PS `BE57F9956CC1A311`, `AE43FA70CE2BFC30` |
| p15-18 | Half-resolution AO (HBAO **[guess]**), blur, then multiplied over the finished scene | PS `6266DDC7A09FA1C7`, `AEDB495E4F27B80E`, `32D1DDA80FD3C7E8` |
| p26-52 | YEBIS post effects: depth of field, bloom, tone mapping | PS `526C11076835A665` to `571FB6560A9E66B6` |
| p60-62 | SMAA **[guess]** | PS `602BFFC8FF9353E4` |
| p64 on | HUD and text, then the final copy | text PS `4C43BCEB6B5D5EE2` |

What this means:

- It is a **forward renderer**. Light is added while each object is drawn, and the frame keeps depth and normals but no surface color, roughness or motion. Ray-traced lighting cannot simply be added at the end; some of it has to enter the object shaders.
- Scene targets are **8-bit and clamped**. Floating point exists only inside YEBIS (`re-2026-12-10/hdr.md`). Bright skies, sun reflections and true HDR all hit this limit.
- AO darkens sunlit areas too, because it is applied after lighting.
- All maps name only two surface shader families: `PhyreDefaultLitShader` (world) and `PhyreChrShader` (P). Water is a switch inside the world shader (`IS_WATER` in the 63 `phyredefaultlitshader` archives). So few shader families need upgrading, though each has many compiled variants.

## Ranked options

Effort: S = days, M = one to three weeks, L = a month or more. GPU cost is for 1440p on a mid-range card. All estimates.

| # | Option | Visible impact | Effort | GPU cost | Needs | Main risk |
|---|---|---|---|---|---|---|
| 1 | Physical sky and volumetric clouds | Very high outdoors | M | 1-2.5 ms; ladder down to 0.2 ms | Sky draw detection | Fog and painted horizon no longer match; loses art style |
| 2 | Environment texture pack with roughness and height | Very high | L (art time) | Under 0.5 ms; much more memory | Nothing to start; #3 for roughness and height | Graphics memory; download size |
| 3 | World shader upgrade (GGX highlights, roughness, parallax) | High | M | 0.3-1 ms | Method already proven on characters | Many shader variants |
| 4 | Temporal AA and upscaling (FSR, XeSS, DLSS) | High at 4K and on weak PCs | L | Saves time overall | Motion vectors, jitter | Ghosting on cloth, effects and HUD markers |
| 5 | Better water (reflections, waves, foam) | High where present | M | 0.5-1 ms | Screen-space pass inputs | Screen-space reflections vanish at edges |
| 6 | Better AO, contact shadows | Medium | S-M | 0.5-1 ms | Depth, normals, sun direction | Double darkening over the game's AO |
| 7 | HDR output | High on HDR screens | M, then L | 0.1 ms | Present path | Clamped 8-bit scene limits highlights |
| 8 | Ray-traced sun shadows, then AO, then reflections | High | L | 2-6 ms | #4, scene capture, a ray tracing backend | Scene capture misses or duplicates objects |
| 9 | Higher-detail models | High close up | L (per model) | Low | Import tool exists | Skinning and joint limits |
| 10 | Path-traced photo mode | Very high | Very large | Seconds per still | #8 with materials and lights | Game lights are placed for looks, not realism |
| 11 | Denser grass, more shadow casters, longer draw distance | Medium | S-M each | 0.5-2 ms, plus CPU | Finding the controls | CPU cost; pop-in moves rather than goes |
| 12 | Smoothing or tessellation | Low | M | 0.3-1 ms | Hull and domain shaders | Cracks, puffy shapes |

## 1. Sky

### How it is drawn now

- The sky is **ordinary map geometry**, not an engine sky feature. S contains materials named `sav0100_sky01_hare`, `sky01_kumo`, `sky02_hare` and `sky02_kumo`. "Hare" means clear and "kumo" means cloud, so there are two sets of a clear dome plus a cloud layer. `pla0104.dae.phyre` likewise has `sky1` and `sky2`.
- It is a small low-polygon dome. Exporting S with the existing `tools/phyre-model` gives first meshes that are ten-sided rings and caps of radius 200. That these are the four sky meshes is **[guess]** from their shape and order. A radius-190 ring up to height 30 follows, probably painted distant scenery **[guess]**; it should stay.
- S references one painted texture per season: `sav0100_kanki_sky` (dry) and `sav0100_uki_sky` (rains). The desert maps (`dst`, parts of `enw`, `ene`, `wdl`) use `dst0100_sky01` or `sky02` from `shared/map`.
- It uses the normal world shader, since maps name no other one that fits (P). **A shader checksum alone cannot find the sky.** The bound texture can: our texture override already computes a content hash for each texture.
- Weather data exists (`gramap_weatherinfo.bin`, `Weather Slot:%d` in the exe). What selects the set, the cloud layer and the sun value at run time is **unknown**. The exe also has sky box and Phyre atmosphere strings; whether the game uses them is unverified.

### Which maps have one

312 of 709 preload lists name a sky or cloud texture; 397 do not. This is by name only, and some lists include neighboring maps, so treat it as a first pass.

- Nearly all: `sav` (Giza) 17/17, `dst` 11/11, `enw` 9/9, `ene` 9/9, `pla` 12/12, `rbn` 20/20, `fon` 12/12.
- Few or none: `dor` 6/71, `gil` 3/81, `grm` 1/28, `bds` 0/8, `vic` 0/3.

Maps without one stay untouched automatically, because nothing binds a sky texture.

### What to build

- **Atmosphere:** Hillaire's lookup-table method. The author's sample is MIT licensed and built on D3D11: <https://github.com/sebh/UnrealEngineSkyAtmosphere>. It also ships a path-traced reference to check against.
- **Clouds:** ray-marched noise volumes at quarter resolution, rebuilt over several frames. A lower setting uses a slowly updated sky panorama instead of marching per pixel.
- **Sun:** the direction the world is already lit with. Character shaders read it at `cb1[89]`, and the cascade code has `m_shadowLightDir`. Never invent a second sun; shadows would disagree.
- **Weather:** start with presets per sky texture (dry, rains, desert). Replace them with the real weather value once it is found.
- **Cloud shadows:** later, as a soft multiplier in the world shader.

### Keeping the art direction

- Sample each painted sky once for zenith, horizon and cloud colors, and steer the physical result toward them. Offer "Match original colors", on by default.
- Match the horizon to the game's `FogColor`. Distant terrain fades into that color, so a mismatch shows as a hard line.
- Keep an allow list. Story skies, night skies (`naf0101_sky_night_clouds`) and deliberately strange ones stay original until someone approves a replacement.

**Menu:** Sky: Original, Minimum, Medium, Maximum. `--sky`, ini `Sky`.

## 2. Ray tracing, in steps

### Step A: screen space, no ray tracing hardware

- **AO:** replace `6266DDC7A09FA1C7` with a ground-truth style AO. Depth and normals are there. First version keeps the same place in the frame; a later one feeds the world shader so only ambient light darkens.
- **Contact shadows:** a short march through depth toward the sun. Applied to the finished color, it can also darken surfaces that are already in shadow, so it must be conservative or go into the world shader.
- **Reflections:** water and wet stone only at first. There is no roughness target, so a mask must come from the shader variant.

### Step B: getting a world-space scene

Ray tracing needs everything around the camera, including objects the game culled.

| Part | Best source | State |
|---|---|---|
| Static map geometry | Map files: 456 scene files, 4.82 GB (A) | `phyre-model` parses S without changes: 194 meshes with positions, normals, UVs, tangents and color. I did not view the result. It does not read the 194 `PWorldMatrix` transforms, so object placement is unproven |
| Which objects are visible now | Game scene objects or the draw stream | Not found. Map files do not say which season or event version is active |
| Characters | Draw stream: vertex buffers plus `BoneTransforms[120]` per draw (`character-pbr-plan.md`), skinned in our compute pass | Layout known; the pass is not built. Characters off screen are missing from the main pass, but those casting shadows into view should appear in the shadow pass **[guess]** |
| Materials | Bound textures and constants at the draw, keyed by texture hash | Base, normal and specular exist; roughness has to be derived or supplied |
| Alpha cutouts | `AlphaThreshold` and the base texture | Costly in ray tracing; foliage needs care |
| Lights | Six directional character lights (`cb0[41..52]`), per-draw `PS2PLPos` and `PS2PLColor` point lights | Only lights picked for each draw are visible. A full light list is **unknown** |

Use files for shape, and the live draws to confirm what is present and where. Draws alone lose everything off screen; files alone show objects the game has hidden.

Adding rays in this order gives useful results early:

1. **Sun shadows.** Need shape only, no materials. A trial can also compare with the game's own shadow atlas.
2. **AO.** Also shape only.
3. **Reflections.** Need materials and lighting at the hit point.
4. **Bounce light**, then full path tracing.

### Step C: which ray tracing backend

| Route | For | Against |
|---|---|---|
| D3D12 and DXR beside native D3D11 | Keeps the default renderer. D3D11 can open shared textures and fences from D3D12 (<https://learn.microsoft.com/en-us/windows/win32/api/d3d11_4/nf-d3d11_4-id3d11device5-opensharedfence>). NVIDIA, AMD and Intel tools support D3D12 best | Windows only; every frame crosses two APIs, with sync cost; not the project's Vulkan direction |
| **Vulkan ray tracing beside DXVK (recommended)** | `--renderer vulkan` ships. DXVK's interop interface exposes its device, images and buffer addresses (<https://github.com/doitsujin/dxvk/blob/master/src/dxgi/dxgi_interfaces.h>). Works on Linux. The work carries into our own renderer | DXVK does not turn on the ray tracing device features and cannot adopt a device we create, so our build needs a patch. Only for Vulkan users |
| Own Vulkan renderer first (Stage C in `vulkan-plan.md`) | Cleanest result | Months before anything visible |
| RTX Remix | Full path tracer with tools | Does not work here; see below |

**RTX Remix cannot hook this game.** It targets Direct3D 8 and 9 games with fixed-function pipelines, and NVIDIA's guide says shader-based and newer games generally will not work: <https://docs.omniverse.nvidia.com/kit/docs/rtx_remix/latest/docs/introduction/intro-compatibility.html>. This game is D3D11 with custom shaders. Remix does have an API that accepts meshes, materials, lights and a camera (<https://github.com/NVIDIAGameWorks/dxvk-remix>), but we would have to finish our own scene capture first, and that API may change. The `dxvk-remix` license file is zlib style; its bundled NVIDIA parts have their own terms. Worth a second look only for path tracing.

Design the scene capture without tying it to either API. Then the backend choice can be reversed.

### Step D: path tracing

Begin with a still image: pause (the dev port can), gather samples for a few seconds, show the result. It avoids denoising and frame-rate limits, and gives a reference for judging cheaper effects. Real time comes only if that looks right. The risk is artistic: indoor scenes may rely on baked color and placed lights **[guess]**, so a physically correct picture could be darker and flatter than the original.

## 3. Upscaling and denoising

| Needed | Do we have it? |
|---|---|
| Depth | Yes, in the main scene pass |
| Camera motion | Easy: view and projection sit at known offsets in per-draw buffers (928-byte buffer at 0x50; 8,864-byte at 0x1F80 and 0x1FC0; see `AGENTS.md`) |
| Object and bone motion | No, but the frame interpolation code already pairs this frame's constant buffers with the last frame's. Reuse it to write a motion target. Matching by upload order can fail when objects appear |
| Jitter | No. Add it to the projection in the same upload patch; culling and HUD must use the unjittered one |
| Image before the HUD, and before tone mapping | HUD split is clear at p64. The input should go in before YEBIS |
| Normals | View-space, 8-bit, masked. Usable for a trial; denoisers want world normals |
| Roughness, surface color | No. Needs extra shader outputs (phase 4) |

The exe has a temporal AA switch in YEBIS (`SetTemporalAntialiasEnable`, 0x70AB80), but its motion blur uses camera motion only (`re-2026-12-10/post-effects.md`). It is not a substitute.

**Licenses** (summary, not legal advice; recheck the exact version before shipping)

| Option | Works with | In an open repo |
|---|---|---|
| FSR 2 and 3.1 analytical | Any GPU | MIT with source **[from memory, not rechecked]**. Best first choice: works on every path |
| FSR 4 (SDK 2.4.0) | D3D12 or Vulkan, newer AMD cards | Signed DLLs only. The license appears to allow passing them on. <https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK> |
| XeSS | D3D11, D3D12, Vulkan | Unmodified binaries may be passed on with notices. Whether the D3D11 version needs an Intel GPU is unverified. <https://github.com/intel/xess> |
| DLSS, Ray Reconstruction | NVIDIA only | Binaries inside an application, with notices. The license forbids use that would place the SDK under an open source license. <https://github.com/NVIDIA/DLSS> |
| NRD denoiser | Any GPU, D3D11, D3D12, Vulkan | Source is visible but under NVIDIA's RTX SDK terms, not open source. <https://github.com/NVIDIA-RTX/NRD> |

Rule for the repo: commit no vendor SDK. Keep a small interface of our own and load vendor DLLs at run time when present. A self-written denoiser (SVGF style) keeps a fully open path for ray tracing.

Ray Reconstruction also needs surface color, specular color, normals, roughness and specular motion (<https://github.com/NVIDIA-RTX/Streamline>). It therefore comes after the world shader outputs those.

## 4. Textures

Sizes are from A. Textures there are already block-compressed, so size on disk is close to size in memory.

| Set | Files | Unique | Size, unique |
|---|---|---|---|
| Everything | 33,792 | 27,811 | 16.4 GB |
| Map textures | 24,557 | 19,533 | 11.1 GB |
| Character textures | 8,644 | not counted | 5.2 GB for all files |

- **The existing replacement can cover the whole game.** It is keyed by content hash (SwARc 0063), so one file covers every copy. `ffxii-dev texmap` computes hashes without running the game. Palette-indexed textures (`EnableIndexedTex`) need separate handling.
- **Doubling each side takes four times the memory.** About 65 GB if done for everything. Per map (646 maps, joining P with A):

| Map textures | Today | Doubled |
|---|---|---|
| Median map | 99 MB | 0.4 GB |
| 90th percentile | 223 MB | 0.9 GB |
| Largest (`rbn_a03`) | 961 MB | 3.8 GB |

  So doubling suits 8 GB cards on nearly all maps; a 4x version does not without streaming. Offer Original, Medium and Maximum packs with a memory cap that skips the top mip level.
- **The world already has some detail maps:** 3,376 normal and 3,020 specular maps against 18,161 base textures. It also has a detail-normal system driven by a plain text file per map (`proceduraltextureconfigs.txt`; Giza lists `sav0100_iwa01` with `Rock_roughlittle_01`, strength and tiling). Editing that file is the cheapest texture upgrade available.
- **What new maps add:** roughness separates wet stone, metal, sand and cloth; today highlights look alike. Height gives stone floors and brick real depth through parallax. Both need the world shader change in phase 2; normal maps work now only where the material already has one.
- **How to make them:** upscaling fails on painted shadows and text. Work by area and material family, review by eye, start with Giza and one city.

## 5. Models

- Characters, monsters, weapons and map scenes share one format, `.dae.phyre`: 2,097 files, 5.45 GB. Decoded: positions, normals, UVs, tangents, color, bone weights, skeleton (`formats/phyre-model.md`).
- `tools/phyre-model` exports to glTF; the write-back path reproduces the original byte for byte, and a resized model loaded in game.
- **Missing for higher-detail models:**
  1. A model with *more* vertices has not been run in game.
  2. Each segment holds at most 65,535 vertices and only bones already in its list.
  3. Links from material to texture values, and the level-of-detail lists, are not decoded.
  4. Separate shadow models (`chr_shadow`) must match the new outline.
  5. Faces: mouth and expression data for new shapes is not mapped **[guess]**.
- **Order:** weapons and props, then one main character, then monsters. Map pieces last, since collision is separate and not decoded.
- **Smoothing or tessellation is not a good cheap step.** It rounds outlines but also inflates armor, opens cracks where UVs or normals split, and adds no detail. If wanted, smooth offline in the import tool for selected bare-skin segments, where results can be checked. Height maps give more for less.

## 6. Lighting quick wins

| Item | What we know | Advice |
|---|---|---|
| HDR output | Scene is 8-bit; plan in `re-2026-12-10/hdr.md` | Two stages: expand the finished image at present (M), then replace YEBIS tone mapping with the HUD kept separate (L) |
| Scene precision | Targets created at 0x6200E8 | Try 16-bit float scene targets early. It removes sky banding, but shaders may still clamp and blending may change. Compare against Off |
| Tone mapping, bloom | PS `571FB6560A9E66B6`; per-scene keys such as `mGlareThreshold` | Offer Original and Filmic. Wider bloom only after the scene is float |
| Fog | Per-draw `PS2FogVec`, `FogColor`; hides the end of the world | Do not remove. Color it from the new sky, then add light shafts from the shadow atlas |
| Water | World-shader variant with reflection, refraction and parallax inputs | Add screen-space reflections with the new sky as fallback, finer waves, shore foam |
| Grass | No shader or parameter names found | Find its draws first. Effort unknown |
| Shadow casters | Cascade distances 338, 675, 1475 at cb1 +0x500 (`shadow-distance.md`) | Extend range first; the CPU writer is not found. More casters cost CPU time |
| Draw distance | Far plane hook 0x3822DA; lead on detail bias 0x5E79AC (`re-2026-12-10/draw-distance.md`) | Ship as a ladder with Original as the default |

## Order of work

Each phase ends in something visible, with its own row on the main Config page (the Graphics page is full) or in the F5 menu, an ini key and a CLI flag. Off always gives the original picture. Defaults follow the PC.

| Phase | Work | Visible result and option |
|---|---|---|
| 0 (S) | Shared pass inputs: scene depth, normals, view and projection, sun, fog color; a texture-hash test per draw; GPU timing per effect | Developer view that tints chosen draws |
| 1 (M) | Sky, then clouds, then fog match. Float scene targets if banding shows | **Sky** |
| 1b (M) | New AO, contact shadows, first HDR stage | **Ambient Occlusion**, **HDR Output** |
| 2 (M, plus art) | GGX, roughness and height in the world shader; detail-normal edits; Giza texture pack; water | **World Shading**, **Water Reflections**, texture mods |
| 3 (L) | Motion target, jitter, our own temporal AA, then FSR, then XeSS and DLSS as optional DLLs | **Upscaling** |
| 4 (L) | Scene capture, patched DXVK, then ray-traced sun shadows, AO, reflections | **Ray Tracing**: Off, Shadows, Shadows and AO, Maximum |
| 5 (L) | Path-traced stills, then judge real time | **Photo Mode: Path Traced** |
| Any time | Models one at a time; draw distance; tone mapping choice | Mods and single rows |

The order follows dependencies. The sky supplies light color for fog, water and reflections. World roughness is needed for believable reflections. Motion vectors are needed by every denoiser. Phases 1 to 3 pay off on PCs with no ray tracing hardware, and they work on D3D11 and Vulkan.

One check to run during phase 1, because it decides phase 4: draw the map geometry from S over the live game as a wireframe. If it lines up, ray tracing has a foundation.

## First prototype: a new sky over Giza

**Place:** Giza Plains by day, map 0x0FD entrance 0 (listed in `vulkan-plan.md`). Use a save copy and `ffxii-dev view open --map 0FD:0`. The viewer's default Westersand map (0EC) is the second test.

**Code to start from** (SwARc, `platforms/win32/src/win32/`)

- `texture_override.cpp`: content hash per texture. Add a "sky" tag for a short hash list.
- `d3d11.cpp`: `D3dPsSetSrv` sees textures being bound; `CreatePixelShader` gives the checksum.
- `char_pbr.cpp`: pattern for compiling HLSL at run time, swapping the shader and falling back to the original on failure.

**Steps**

1. Get the hashes of `sav0100_kanki_sky` and `sav0100_uki_sky` (the `shared/map` copies and the per-map copies) with `ffxii-dev texmap hash`. Expect the cloud layers to use these or a separate texture; check at the draw.
2. When a world-shader draw has a tagged texture in its base slot, swap in a pixel shader that returns solid magenta. Keep the depth state, and write the second target as the original does.
3. Take `ffxii-dev view shot` at eight yaw angles. Only the sky should be magenta. Repeat with the other season, in battle, and in one event scene.
4. Log sun direction, `FogColor`, view and projection for those draws. Check that the sun matches the direction of shadows on the ground.
5. Swap magenta for the atmosphere lookup, using the view ray rebuilt from the inverse view-projection. Skip the cloud-layer draws.
6. Add quarter-resolution clouds, then the color match and horizon fog match.

The dome draw only marks where the sky is; the color comes from each pixel's view direction. Expect 1 to 2 weeks to a watchable result (estimate).

**It works when**

- Off is pixel-identical to the current build on a paused frame.
- Terrain, trees and characters hide the sky correctly from all eight angles, with no gap at the horizon.
- The bright spot in the sky agrees with shadow direction.
- `--sky` Medium costs under 1.5 ms at 1440p on a mid-range card, measured with GPU timestamps on an idle PC.
- A run through all 138 stages with `tools/storyrun` adds no crash.

**Stop or change course when**

- Magenta also hits terrain or water and adding mesh size (radius 200) or shader variant does not separate them. Then find the draw from the game's scene object instead.
- The horizon still shows a hard line after the fog match. Then blend the new sky into the painted one near the horizon.
- 8-bit banding stays visible with dithering. Then do float scene targets first.
- The owner prefers the painted sky in side-by-side shots. Then keep only moving clouds in the original colors.

## Biggest unknowns

1. **Can we rebuild the full world scene reliably?** Map shapes load, but transforms, active season, hidden objects and the light list are unproven. All real ray tracing depends on it.
2. **What picks season, cloud layer and sun at run time?** Presets can cover the prototype, not the finished feature.
3. **How many world-shader variants matter?** Each must be matched. A list of variants by screen area across the 138 stages would answer it.
4. **Patching DXVK for ray tracing.** Looks contained from its source; untested.
