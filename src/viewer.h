// In-engine model viewer: an orbit camera around a character or a world
// point, with the HUD hidden on request (analysis/model-viewer.md).
#pragma once

#include <string>

namespace ffxii::viewer {

// Runs one viewer command and returns its reply text; `ok` is false for a
// malformed command. Must run on the game thread (the dev port's OnGame).
//   on | off                     orbit camera on or back to the game's camera
//   set yaw=D pitch=D dist=M height=M   (any subset; degrees and metres)
//   target player | <actor hex> | x,y,z
//   hud on | off                 show or hide the 2D HUD
//   state                        current settings, one line
std::string Command(const std::string& args, bool& ok);

}  // namespace ffxii::viewer
