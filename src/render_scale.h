// Performance mode: render the 3D scene at 0.5-1.0 of the screen size
// (CPostEffect::SetRenderSceneViewportScale), HUD and menus stay full size.
#pragma once

namespace ffxii::render_scale {

// Reads FFXII_RENDER_SCALE (--render-scale) or `RenderScale` in
// ffxii_recomp.ini. Hooks BeginPostEffectScene only when the scale is
// below 1.0; at 1.0 (the default) nothing is installed.
void Install();
void ResolveSupersample();

}  // namespace ffxii::render_scale
