// See audio_options.h. The game's sound driver pans each 3D source by its angle
// to the camera into whatever speaker count the device reports (stereo, 5.1 or
// 7.1), so a layout is only the mix format it is given. Headphones ask it for
// 7.1 and render that binaurally (audio/output_dsp.h).
#include "audio_options.h"

#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

#include "../audio/output_dsp.h"
#include "config_rows.h"
#include "win32/audio_output.h"

namespace ffxii::audio_options {
namespace {

bool g_headphones = false, g_night = false;

// Runs on the audio pacing thread only.
void Process(const float* in, float* out, uint32_t frames, int channels, int rate) {
  static std::unique_ptr<ffxii::audio::Headphones> headphones;
  static std::unique_ptr<ffxii::audio::NightMode> night;
  static int made_for = 0;
  if (made_for != rate) {
    made_for = rate;
    headphones = std::make_unique<ffxii::audio::Headphones>(rate);
    night = std::make_unique<ffxii::audio::NightMode>(rate);
  }
  int out_channels = channels;
  if (g_headphones && channels == ffxii::audio::Headphones::kInputs) {
    headphones->Process(in, out, frames);
    out_channels = 2;
  } else {
    std::memcpy(out, in, size_t(frames) * channels * sizeof(float));
  }
  if (g_night) night->Process(out, frames, out_channels);
}

std::string Choice(const char* env, const char* key) {
  const char* e = std::getenv(env);
  return e && *e ? std::string(e) : config_rows::IniValue(key);
}

}  // namespace

int FromName(const char* name) {
  for (int i = 0; i < 5; i++)
    if (std::strcmp(name, kSpeakerNames[i]) == 0) return i;
  return -1;
}

void Install() {
  const std::string name = Choice("FFXII_SPEAKERS", "Speakers");
  int choice = name.empty() ? 0 : FromName(name.c_str());
  if (choice < 0) {
    std::fprintf(stderr, "[audio] unknown Speakers '%s'; using auto\n", name.c_str());
    choice = 0;
  }
  const auto speakers = Speakers(choice);
  const std::string night = Choice("FFXII_NIGHT_MODE", "NightMode");
  g_night = night == "1" || night == "on";
  g_headphones = speakers == Speakers::kHeadphones;

  auto& out = recomp::hle::AudioOutputOptions();
  switch (speakers) {
    case Speakers::kAuto: break;
    case Speakers::kStereo: out.mix_channels = 2; break;
    case Speakers::kSurround51: out.mix_channels = 6; break;
    case Speakers::kSurround71: out.mix_channels = 8; break;
    case Speakers::kHeadphones: out.mix_channels = 8; out.out_channels = 2; break;
  }
  if (g_headphones || g_night) out.process = Process;
  if (speakers != Speakers::kAuto || g_night)
    std::fprintf(stderr, "[audio] speakers %s, night mode %s\n", kSpeakerNames[choice], g_night ? "on" : "off");
}

}  // namespace ffxii::audio_options
