# Temporal upscaling and anti-aliasing (FSR 2/3, DLSS, DLAA): status 2026-12-17

Not implemented. None of these can run correctly yet, because two of their inputs do not exist.

| Input | State |
|---|---|
| Depth | Available (main scene depth, read by the new effects) |
| Camera motion | Derivable from the view and projection in the game's constant buffers |
| Object and bone motion | **Missing.** The game writes no motion target. Without it, walking characters, cloth, hair and effects smear |
| Sub-pixel jitter | **Missing.** Must be added to the projection in every world draw, while culling, shadows and the HUD keep the unjittered one |
| Colour input before the HUD | Available: the input of the first YEBIS post pass (where the new effects also draw) |

## What would unblock it

1. A motion-vector target: patch the world vertex shaders (or their constant uploads) to also output
   the previous frame's position. The frame-interpolation code already pairs this frame's constant
   buffers with the last frame's (by upload order), which can fail when objects appear.
2. Jitter through the same upload patch.
3. A resolve that replaces the game's upscale: today's render scale (0.5-1.0) is done inside YEBIS
   (`SetRenderSceneViewportScale`), which gives no hook between scene and upscale for an
   external upscaler. A spatial upscaler (FSR 1) needs that same hook, so it is not a shortcut.

The exe has a temporal AA switch in YEBIS (`SetTemporalAntialiasEnable`, 0x70AB80), but its motion
input is camera-only, so it is not a substitute.

## Licenses

FSR 2/3.1 (analytical) is published under MIT and could be vendored. The DLSS SDK license lets
binaries ship inside an application with notices, but forbids use that would put the SDK under an
open source license, so it could only be loaded at run time from files the player supplies, never
committed. See `next-gen-graphics-plan.md`, "Upscaling and denoising"; recheck the exact SDK
version before shipping either.
