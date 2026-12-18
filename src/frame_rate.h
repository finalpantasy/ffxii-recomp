// Live frame-rate switching (src/frame_rate.cpp).
#pragma once

namespace ffxii::frame_rate {

// Asks for a new frame rate: 30, or any rate from 60 up. Any thread; the game
// thread switches at the start of its next frame body (analysis/frame-timing.md,
// "Live rate switch"). Returns false for a rate it does not take.
bool RequestRate(int fps);

// The rate the game runs at now: 30, or 60 and up.
int CurrentRate();

}  // namespace ffxii::frame_rate
