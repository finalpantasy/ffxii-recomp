// See audio_options.h. The game's sound driver pans each 3D source by its angle
// to the camera into whatever speaker count the device reports (stereo, 5.1 or
// 7.1), so a layout is only the mix format it is given. Headphones ask it for
// 7.1 and render that binaurally (audio/output_dsp.h).
//
// Live changes: the pacing thread reads the choice before every buffer.
// Night mode and a layout with fewer channels than the game's mix (a downmix)
// apply at the next buffer. A layout that needs more channels than the game
// opened makes the sound client report its device invalid
// (recomp::hle::AudioReopenClients); the driver then opens a new client with the
// new mix format, and until it has, the old mix plays unchanged.
#include "audio_options.h"

#include <algorithm>
#include <atomic>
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

std::atomic<int> g_speakers{0};
std::atomic<bool> g_night{false};

// The channels the game's mix has to have for the layout: headphones render a
// 7.1 mix; auto keeps what the device offers (0).
int MixFor(Speakers s) {
  switch (s) {
    case Speakers::kStereo: return 2;
    case Speakers::kSurround51: return 6;
    case Speakers::kSurround71: case Speakers::kHeadphones: return 8;
    default: return 0;
  }
}

// Device stream channels for a game mix of `game` channels.
int OutFor(int game) {
  switch (Speakers(g_speakers.load(std::memory_order_relaxed))) {
    case Speakers::kStereo: case Speakers::kHeadphones: return 2;
    case Speakers::kSurround51: return std::min(game, 6);
    default: return game;
  }
}

// Folds or copies `in` (G channels, WAVE order FL FR FC LFE BL BR SL SR) into
// `out` (O channels). Only reductions are made; anything else copies what fits.
void Convert(const float* in, float* out, uint32_t frames, int G, int O) {
  constexpr float kC = 0.7071f;
  for (uint32_t i = 0; i < frames; i++) {
    const float* s = in + size_t(i) * G;
    float* d = out + size_t(i) * O;
    if (G == O) {
      std::memcpy(d, s, size_t(O) * sizeof(float));
    } else if (O == 2 && G >= 6) {
      const float bl = s[4], br = s[5];
      const float sl = G == 8 ? s[6] : 0.0f, sr = G == 8 ? s[7] : 0.0f;
      d[0] = std::clamp(s[0] + kC * s[2] + 0.35f * s[3] + 0.5f * (bl + sl), -1.0f, 1.0f);
      d[1] = std::clamp(s[1] + kC * s[2] + 0.35f * s[3] + 0.5f * (br + sr), -1.0f, 1.0f);
    } else if (O == 6 && G == 8) {
      for (int c = 0; c < 4; c++) d[c] = s[c];
      d[4] = std::clamp(kC * (s[4] + s[6]), -1.0f, 1.0f);
      d[5] = std::clamp(kC * (s[5] + s[7]), -1.0f, 1.0f);
    } else {
      for (int c = 0; c < O; c++) d[c] = c < G ? s[c] : 0.0f;
    }
  }
}

// Runs on the audio pacing thread only.
void Process(const float* in, float* out, uint32_t frames, int game, int channels, int rate) {
  static std::unique_ptr<ffxii::audio::Headphones> headphones;
  static std::unique_ptr<ffxii::audio::NightMode> night;
  static int made_for = 0;
  static bool was_night = false;
  if (made_for != rate) {
    made_for = rate;
    headphones = std::make_unique<ffxii::audio::Headphones>(rate);
    night = std::make_unique<ffxii::audio::NightMode>(rate);
  }
  if (Speakers(g_speakers.load(std::memory_order_relaxed)) == Speakers::kHeadphones &&
      game == ffxii::audio::Headphones::kInputs && channels == 2)
    headphones->Process(in, out, frames);
  else
    Convert(in, out, frames, game, channels);
  const bool on = g_night.load(std::memory_order_relaxed);
  if (on) {
    if (!was_night) night = std::make_unique<ffxii::audio::NightMode>(rate);  // no stale envelope
    night->Process(out, frames, channels);
  }
  was_night = on;
}

std::string Choice(const char* env, const char* key) {
  const char* e = std::getenv(env);
  return e && *e ? std::string(e) : config_rows::IniValue(key);
}

void Publish() {
  auto& out = recomp::hle::AudioOutputOptions();
  out.mix_channels = MixFor(Speakers(g_speakers.load()));
  out.out_channels_for = OutFor;
  out.process = Process;  // a copy of the mix per buffer when nothing is on; cheaper than reopening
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
  g_speakers = choice;
  const std::string night = Choice("FFXII_NIGHT_MODE", "NightMode");
  g_night = night == "1" || night == "on";
  Publish();
  std::fprintf(stderr, "[audio] speakers %s, night mode %s\n", kSpeakerNames[choice], g_night ? "on" : "off");
}

void SetSpeakers(Speakers s) {
  g_speakers = int(s);
  Publish();
  const auto st = recomp::hle::GetAudioStatus();
  const int need = MixFor(s);
  const int offered = st.mix_channels;
  // A mix that already has the channels the layout needs (auto accepts any) only changes how it
  // is folded, which the pacing thread does at its next buffer.
  const bool reopen = st.clients > 0 && st.game_channels != (need ? need : offered);
  std::fprintf(stderr, "[audio] speakers now %s (game mix %d, wants %d)%s\n", kSpeakerNames[int(s)], st.game_channels,
               need ? need : offered, reopen ? "; asking the game to reopen its audio" : "");
  if (reopen) recomp::hle::AudioReopenClients();
}

void SetNightMode(bool on) {
  g_night = on;
  std::fprintf(stderr, "[audio] night mode now %s\n", on ? "on" : "off");
}

Speakers CurrentSpeakers() { return Speakers(g_speakers.load()); }
bool NightModeOn() { return g_night.load(); }

std::string Describe() {
  const auto st = recomp::hle::GetAudioStatus();
  char buf[256];
  std::snprintf(buf, sizeof buf,
                "speakers %s, night mode %s; game mix %d ch, device stream %d ch, next open %d ch; "
                "clients %d, opened %u, stream reopens %u, invalidations %u",
                kSpeakerNames[g_speakers.load()], g_night ? "on" : "off", st.game_channels, st.device_channels,
                st.mix_channels, st.clients, st.opened, st.stream_reopens, st.invalidated);
  return buf;
}

}  // namespace ffxii::audio_options
