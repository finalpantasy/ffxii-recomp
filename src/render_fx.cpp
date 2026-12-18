#include "render_fx.h"

#include <atomic>
#include <cstdio>
#include <cstdlib>

#include "config_rows.h"

// SwARc win32/post_fx.cpp and hdr.cpp; -1 follows the environment.
namespace recomp::hle::postfx {
extern std::atomic<int> g_ao, g_fog, g_shafts, g_ssr, g_sky;
}
namespace recomp::hle::hdr {
extern std::atomic<int> g_hdr;
// Every flip swap chain is made 10-bit so HDR can be switched by colour space alone.
extern std::atomic<bool> g_live;
}

namespace ffxii::render_fx {
namespace {

namespace fx = ::recomp::hle::postfx;

const Option kOptions[kCount] = {
    {"AmbientOcclusion", "FFXII_FX_AO", "--ao", "Contact shadows",
     "Better shading in corners and under feet. Needs the game's Ambient Occlusion setting on.",
     {"original", "gtao", "high"}, {"Original", "GTAO", "GTAO High"}, true},
    {"VolumetricFog", "FFXII_FX_FOG", "--fog", "Ground haze",
     "Fog that settles low and glows toward the sun, in places the game already fogs.",
     {"off", "on"}, {"Off", "On"}, true},
    {"LightShafts", "FFXII_FX_SHAFTS", "--light-shafts", "Light shafts",
     "Beams from the sun around roofs, rocks and people.", {"off", "on"}, {"Off", "On"}, true},
    {"Reflections", "FFXII_FX_SSR", "--reflections", "Water reflections",
     "Water mirrors what is on screen above it.", {"off", "on"}, {"Off", "On"}, true},
    {"Sky", "FFXII_FX_SKY", "--sky", "Drifting clouds",
     "A moving cloud layer over the game's sky.", {"off", "on"}, {"Off", "On"}, true},
    {"HDR", "FFXII_HDR", "--hdr", "HDR output",
     "Brighter highlights on an HDR display with Windows HDR on.",
     {"off", "on", "force"}, {"Off", "On", "Force"}, true},
};

std::atomic<int>* Live(int i) {
  std::atomic<int>* const live[kCount] = {&fx::g_ao, &fx::g_fog, &fx::g_shafts, &fx::g_ssr, &fx::g_sky,
                                          &::recomp::hle::hdr::g_hdr};
  return live[i];
}

void PutEnv(const char* name, const std::string& v) {
#ifdef _WIN32
  _putenv_s(name, v.c_str());
#else
  setenv(name, v.c_str(), 1);
#endif
}

int Clamp(int i, int v) { return v < 0 || v >= Choices(i) ? 0 : v; }

}  // namespace

const Option& At(int i) { return kOptions[i]; }

int Choices(int i) { return kOptions[i].words[2] ? 3 : 2; }

int Value(int i) {
  if (kOptions[i].live) {
    const int v = Live(i)->load();
    if (v >= 0) return Clamp(i, v);
    if (const char* e = std::getenv(kOptions[i].env); e && *e) return Clamp(i, std::atoi(e));
  }
  return Clamp(i, std::atoi(config_rows::IniValue(kOptions[i].key).c_str()));
}

void Set(int i, int value) {
  value = Clamp(i, value);
  config_rows::SetIniValue(kOptions[i].key, std::to_string(value));
  if (kOptions[i].live) Live(i)->store(value);
  std::fprintf(stderr, "[render_fx] %s %s\n", kOptions[i].key, kOptions[i].words[value]);
}

int ParseFlag(const std::string& flag, const std::string& word) {
  if (flag == "--hdr-paper" || flag == "--hdr-peak") {
    const int nits = std::atoi(word.c_str());
    if (nits < 80 || nits > 10000) return 0;
    PutEnv(flag == "--hdr-peak" ? "FFXII_HDR_PEAK" : "FFXII_HDR_PAPER", std::to_string(nits));
    return 1;
  }
  for (int i = 0; i < kCount; ++i) {
    if (flag != kOptions[i].flag) continue;
    for (int v = 0; v < Choices(i); ++v)
      if (word == kOptions[i].words[v] || word == std::to_string(v)) {
        PutEnv(kOptions[i].env, std::to_string(v));
        return 1;
      }
    return 0;
  }
  return -1;
}

void ApplyIni() {
  ::recomp::hle::hdr::g_live.store(true);
  // HDR brightness in nits, for hand editing.
  const char* const nits[2][2] = {{"HDRPaperWhite", "FFXII_HDR_PAPER"}, {"HDRPeak", "FFXII_HDR_PEAK"}};
  for (const auto& n : nits) {
    if (const char* e = std::getenv(n[1]); e && *e) continue;
    if (const std::string v = config_rows::IniValue(n[0]); !v.empty()) PutEnv(n[1], v);
  }
  for (const Option& o : kOptions) {
    if (const char* e = std::getenv(o.env); e && *e) continue;
    const std::string v = config_rows::IniValue(o.key);
    if (!v.empty() && v != "0") PutEnv(o.env, v);
  }
}

}  // namespace ffxii::render_fx
