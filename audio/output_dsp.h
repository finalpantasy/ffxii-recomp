// Output processing for the game's mix (src/audio_options.cpp): a headphone
// renderer for its 7.1 mix and a night mode. Float32, no allocation after
// construction, one thread.
#pragma once

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>

namespace ffxii::audio {

// Binaural rendering of a 7.1 mix (WAVE order FL FR FC LFE BL BR SL SR).
// The game pans each 3D source between these speakers by its angle to the
// camera (measured: right 90 degrees plays on SR only, 135 on BR only), so
// each speaker becomes a fixed virtual source around the listener. The head is
// a rigid sphere (Brown and Duda, 1998): an interaural time delay plus a
// head-shadow shelf per ear, and a gentle high cut for rear speakers, which a
// sphere alone cannot tell from front ones. It is not a measured HRTF: there
// is no elevation and front/back is weaker than with a fitted one.
class Headphones {
 public:
  static constexpr int kInputs = 8;

  explicit Headphones(int rate) {
    // Speaker azimuths in degrees, positive to the right. LFE has none.
    static constexpr std::array<double, kInputs> kAzimuth = {-30, 30, 0, 0, -135, 135, -90, 90};
    for (int ch = 0; ch < kInputs; ch++) {
      for (int ear = 0; ear < 2; ear++) {
        Path& p = paths_[ch][ear];
        const double az = kAzimuth[ch] * kPi / 180;
        const double ear_az = ear == 0 ? -kPi / 2 : kPi / 2;
        // Angle between the source and the ear's axis, 0 to pi.
        const double inc = std::acos(std::clamp(std::cos(az - ear_az), -1.0, 1.0));
        const double a = kHeadRadius / kSound;
        const double delay = inc < kPi / 2 ? a * (1 - std::cos(inc)) : a * (1 + inc - kPi / 2);
        p.delay = delay * rate;
        // H(s) = (1 + alpha s / 2w0) / (1 + s / 2w0), bilinear transform.
        const double alpha = 1.05 + 0.95 * std::cos(inc * 180.0 / 150.0);
        const double k = rate / (kSound / kHeadRadius);  // 2 fs / 2 w0
        p.b0 = float((1 + alpha * k) / (1 + k));
        p.b1 = float((1 - alpha * k) / (1 + k));
        p.a1 = float((1 - k) / (1 + k));
      }
      rear_[ch] = std::abs(kAzimuth[ch]) > 100;
    }
    rear_coef_ = float(1 - std::exp(-2 * kPi * 5000.0 / rate));
  }

  // in: frames x 8, out: frames x 2.
  void Process(const float* in, float* out, uint32_t frames) {
    for (uint32_t i = 0; i < frames; i++) {
      float ear[2] = {0, 0};
      for (int ch = 0; ch < kInputs; ch++) {
        float x = in[size_t(i) * kInputs + ch];
        if (ch == 3) {  // LFE: no direction
          ear[0] += 0.5f * x;
          ear[1] += 0.5f * x;
          continue;
        }
        if (rear_[ch]) {
          rear_state_[ch] += rear_coef_ * (x - rear_state_[ch]);
          x = 0.6f * rear_state_[ch] + 0.4f * x;
        }
        line_[ch][pos_] = x;
        for (int e = 0; e < 2; e++) {
          Path& p = paths_[ch][e];
          const uint32_t whole = uint32_t(p.delay);
          const float frac = float(p.delay - whole);
          const float d = line_[ch][(pos_ - whole) & kMask] * (1 - frac) +
                          line_[ch][(pos_ - whole - 1) & kMask] * frac;
          const float y = p.b0 * d + p.b1 * p.x1 - p.a1 * p.y1;
          p.x1 = d;
          p.y1 = y;
          ear[e] += y;
        }
      }
      // Headroom for several speakers summing on one ear.
      out[2 * size_t(i)] = 0.7f * ear[0];
      out[2 * size_t(i) + 1] = 0.7f * ear[1];
      pos_ = (pos_ + 1) & kMask;
    }
  }

 private:
  static constexpr double kPi = 3.14159265358979323846;
  static constexpr double kHeadRadius = 0.0875;  // m
  static constexpr double kSound = 343.0;        // m/s
  static constexpr uint32_t kMask = 255;         // 0.66 ms is 127 frames at 192 kHz

  struct Path {
    double delay = 0;
    float b0 = 1, b1 = 0, a1 = 0, x1 = 0, y1 = 0;
  };

  std::array<std::array<Path, 2>, kInputs> paths_{};
  std::array<std::array<float, kMask + 1>, kInputs> line_{};
  std::array<bool, kInputs> rear_{};
  std::array<float, kInputs> rear_state_{};
  float rear_coef_ = 0;
  uint32_t pos_ = 0;
};

// Night mode: a linked compressor (all channels share one gain, so positions
// do not move) with make-up gain, so quiet sounds come up and loud ones stay
// down: 3:1 above -30 dBFS, +9 dB, ceiling -1 dBFS.
class NightMode {
 public:
  explicit NightMode(int rate)
      : attack_(float(std::exp(-1.0 / (0.005 * rate)))), release_(float(std::exp(-1.0 / (0.3 * rate)))) {}

  void Process(float* buf, uint32_t frames, int channels) {
    for (uint32_t i = 0; i < frames; i++) {
      float* s = buf + size_t(i) * channels;
      float peak = 0;
      for (int c = 0; c < channels; c++) peak = std::max(peak, std::fabs(s[c]));
      env_ = peak + (peak > env_ ? attack_ : release_) * (env_ - peak);
      const float db = 20 * std::log10(env_ + 1e-9f);
      const float gain_db = 9.0f - std::max(0.0f, db - (-30.0f)) * (1 - 1.0f / 3);
      float gain = std::pow(10.0f, gain_db / 20);
      if (peak * gain > kCeiling) gain = kCeiling / peak;
      for (int c = 0; c < channels; c++) s[c] *= gain;
    }
  }

 private:
  static constexpr float kCeiling = 0.891f;  // -1 dBFS
  float attack_, release_, env_ = 0;
};

}  // namespace ffxii::audio
