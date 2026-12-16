// Performance mode: render the 3D scene at 0.5-1.0 of the screen size
// (CPostEffect::SetRenderSceneViewportScale), HUD and menus stay full size.
#pragma once

#include <string>

namespace ffxii::render_scale {

// Reads FFXII_RENDER_SCALE (--render-scale) or `RenderScale` in
// ffxii_recomp.ini. Hooks BeginPostEffectScene only when the scale is
// below 1.0; at 1.0 (the default) nothing is installed.
void Install();
void ResolveSupersample();

// Config > Graphics Settings > Render Scale: the retired Display Buffer row.
// Steps the choice (50, 75, 100, 125, 150, 200 percent); down steps back.
void MenuStep(bool down);
// Label of the current choice, such as "75%".
std::string MenuLabel();

}  // namespace ffxii::render_scale
