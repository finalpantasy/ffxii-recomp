// Quick start (--quick, --map): boot straight into the field. See quickstart.cpp.
#pragma once

namespace ffxii::quickstart {
void Install();  // before the game's entry point
void Frame();    // once per frame, game thread (frame limiter)
}  // namespace ffxii::quickstart
