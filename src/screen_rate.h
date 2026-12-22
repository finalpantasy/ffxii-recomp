// Match Screen: the Frame Rate Limit choice that follows the monitor.
#pragma once

#include <cstdint>

namespace ffxii::screen_rate {

// The highest rate the game is tested at.
inline constexpr int kMaxRate = 240;

// The rate for a screen of `hz`: the refresh rate itself up to 240, else the
// largest whole division of it (360 Hz -> 180), so every game frame stays on
// screen for the same number of refreshes. Never below 60.
constexpr int RateFor(int hz) {
  if (hz <= 60) return 60;
  const int k = (hz + kMaxRate - 1) / kMaxRate;
  const int r = (hz + k / 2) / k;
  return r < 60 ? 60 : r;
}

// The next division of `hz` below `cur` that is at most `sustained` (the updates a
// second the PC managed), or 60: 144 -> 72 -> 60, 240 -> 120 -> 80 -> 60.
constexpr int LowerRate(int hz, int cur, double sustained) {
  for (int k = 2; k <= 1000; k++) {
    const int r = (hz + k / 2) / k;
    if (r < 60) break;
    if (r < cur && r <= sustained) return r;
  }
  return 60;
}

// Watches whether the game keeps up with its rate. Above 60 fps the game has to
// run `rate` updates a second; a PC that cannot makes it play in slow motion.
class SlowGuard {
 public:
  static constexpr uint64_t kWindow = 1000000000ull, kGap = 250000000ull;
  static constexpr int kSlowWindows = 3;  // seconds in a row
  static constexpr double kSlow = 0.92;   // share of full speed

  // Starts over: after a rate switch, or while an area loads.
  void Reset() { start_ = last_ = 0, slow_ = 0; }

  // Call at every update. Returns the updates a second the PC managed once it was
  // too slow for three seconds in a row, else 0. A gap (a hitch, a load, a
  // dragged window) starts over instead of counting as slow.
  double Update(uint64_t now_ns, int rate) {
    if (!start_ || now_ns - last_ > kGap) {
      Reset();
      start_ = last_ = now_ns;
      updates_ = 0;
      return 0;
    }
    last_ = now_ns;
    ++updates_;
    if (now_ns - start_ < kWindow) return 0;
    const double per_s = double(updates_) * 1e9 / double(now_ns - start_);
    start_ = now_ns;
    updates_ = 0;
    slow_ = per_s < rate * kSlow ? slow_ + 1 : 0;
    if (slow_ < kSlowWindows) return 0;
    Reset();
    return per_s;
  }

 private:
  uint64_t start_ = 0, last_ = 0, updates_ = 0;
  int slow_ = 0;
};

// Refresh rate of the screen the game's window is on (the main screen before there
// is a window), rounded: 143.98 Hz is 144. 0 when Windows does not say.
// FFXII_SCREEN_RATE=<hz> replaces it in tests.
int RefreshHz();

}  // namespace ffxii::screen_rate
