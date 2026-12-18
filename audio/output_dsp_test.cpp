// Host test for audio/output_dsp.h.
#include <cmath>
#include <cstdio>
#include <vector>

#include "output_dsp.h"

namespace {
int failures = 0;
void Check(bool ok, const char* what) {
  if (!ok) std::printf("FAIL %s\n", what), failures++;
}

struct Ears {
  double left = 0, right = 0;
  int left_first = -1, right_first = -1;
};

// Renders white-ish noise on one speaker and measures each ear.
Ears Render(int speaker) {
  constexpr int kRate = 48000, kFrames = 4800;
  ffxii::audio::Headphones hp(kRate);
  std::vector<float> in(kFrames * 8, 0.0f), out(kFrames * 2, 0.0f);
  unsigned seed = 1;
  for (int i = 0; i < kFrames; i++) {
    seed = seed * 1103515245u + 12345u;
    in[size_t(i) * 8 + speaker] = float(int(seed >> 16 & 0x7fff) - 16384) / 65536.0f;
  }
  hp.Process(in.data(), out.data(), kFrames);
  Ears e;
  for (int i = 0; i < kFrames; i++) {
    const float l = out[2 * size_t(i)], r = out[2 * size_t(i) + 1];
    e.left += double(l) * l;
    e.right += double(r) * r;
    if (e.left_first < 0 && std::fabs(l) > 1e-4f) e.left_first = i;
    if (e.right_first < 0 && std::fabs(r) > 1e-4f) e.right_first = i;
  }
  return e;
}
}  // namespace

int main() {
  enum { FL, FR, FC, LFE, BL, BR, SL, SR };
  const Ears sr = Render(SR), sl = Render(SL), fc = Render(FC), br = Render(BR), fr = Render(FR);
  Check(sr.right > 2 * sr.left, "side right is louder on the right ear");
  Check(sr.left_first - sr.right_first >= 25 && sr.left_first - sr.right_first <= 35,
        "side right reaches the left ear about 0.65 ms later");
  Check(std::fabs(sl.left - sr.right) < 1e-3 * sr.right, "left and right mirror");
  Check(std::fabs(fc.left - fc.right) < 1e-3 * fc.right, "center is equal on both ears");
  Check(br.right > br.left, "back right is on the right");
  Check(br.right + br.left < fr.right + fr.left, "rear speakers are duller than front ones");

  // Night mode: brings a quiet tone up, keeps a full-scale one under the ceiling,
  // and scales every channel alike.
  const auto run = [](float amp) {
    ffxii::audio::NightMode night(48000);
    std::vector<float> buf(48000 * 2);
    for (int i = 0; i < 48000; i++) {
      const float s = amp * std::sin(i * 0.05f);
      buf[2 * size_t(i)] = s;
      buf[2 * size_t(i) + 1] = s / 2;
    }
    night.Process(buf.data(), 48000, 2);
    float peak = 0, other = 0;
    for (int i = 24000; i < 48000; i++) {
      peak = std::max(peak, std::fabs(buf[2 * size_t(i)]));
      other = std::max(other, std::fabs(buf[2 * size_t(i) + 1]));
    }
    Check(std::fabs(peak - 2 * other) < 1e-3f * peak, "night mode keeps the channel balance");
    return peak;
  };
  Check(run(0.01f) > 0.02f, "quiet tone is louder");
  const float loud = run(1.0f);
  Check(loud <= 0.892f && loud > 0.1f, "loud tone stays under the ceiling");

  if (failures == 0) std::printf("output_dsp: ok\n");
  return failures != 0;
}
