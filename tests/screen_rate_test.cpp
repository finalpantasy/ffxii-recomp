// Match Screen: which rate a screen gets, and when a slow PC steps down.
#include <cstdio>

#include "../src/screen_rate.h"

using namespace ffxii::screen_rate;

static int g_failed = 0;
#define CHECK(x) \
  do { if (!(x)) { std::printf("FAILED line %d: %s\n", __LINE__, #x); ++g_failed; } } while (0)

// Runs `seconds` at `per_s` updates a second; returns what the guard reported, or 0.
static double Run(SlowGuard& g, uint64_t& now, double per_s, double seconds, int rate) {
  for (int i = 0; i < int(per_s * seconds); i++) {
    now += uint64_t(1e9 / per_s);
    if (const double r = g.Update(now, rate); r > 0) return r;
  }
  return 0;
}

int main() {
  CHECK(RateFor(0) == 60 && RateFor(30) == 60 && RateFor(59) == 60 && RateFor(60) == 60);
  CHECK(RateFor(75) == 75 && RateFor(120) == 120 && RateFor(144) == 144 && RateFor(165) == 165);
  CHECK(RateFor(240) == 240 && RateFor(280) == 140 && RateFor(360) == 180 && RateFor(480) == 240);
  CHECK(RateFor(500) == 167 && RateFor(540) == 180);

  CHECK(LowerRate(144, 144, 100) == 72 && LowerRate(144, 72, 66) == 60);
  CHECK(LowerRate(240, 240, 200) == 120 && LowerRate(240, 240, 116) == 80 && LowerRate(240, 240, 70) == 60);
  CHECK(LowerRate(165, 165, 150) == 83 && LowerRate(120, 120, 110) == 60 && LowerRate(75, 75, 40) == 60);
  CHECK(LowerRate(360, 180, 150) == 120);

  uint64_t now = 5000000000ull;
  SlowGuard g;
  CHECK(Run(g, now, 144, 20, 144) == 0);   // full speed
  CHECK(Run(g, now, 137, 20, 144) == 0);   // 95%: not worth a switch
  const double slow = Run(g, now, 100, 20, 144);
  CHECK(slow > 99 && slow < 101);
  CHECK(Run(g, now, 100, 1.9, 144) == 0);  // a short dip
  CHECK(Run(g, now, 144, 5, 144) == 0);
  // Slow for two seconds, a load, slow again: starts over at the load.
  CHECK(Run(g, now, 100, 2.5, 144) == 0);
  now += 2000000000ull;
  CHECK(Run(g, now, 100, 2.5, 144) == 0);
  g.Reset();
  CHECK(Run(g, now, 100, 2.5, 144) == 0);

  std::printf(g_failed ? "screen_rate: %d FAILED\n" : "screen_rate: all passed\n", g_failed);
  return g_failed != 0;
}
