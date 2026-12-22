#include "display_opts.h"

#include "config_rows.h"
#include "hook_registry.h"
#include "safe_write.h"
#include "settings.h"

#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <string>
#include <utility>
#include <vector>

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

#include "x86/lifted.h"
#include "x86/runtime.h"

namespace ffxii::display_opts {
namespace {

std::string Choice(const char* env, const char* key, const char* fallback) {
  if (const char* e = std::getenv(env); e && *e) return e;
  const std::string v = config_rows::IniValue(key);
  return v.empty() ? fallback : v;
}

bool OnBattery() {
  if (const char* e = std::getenv("FFXII_POWER"); e && *e) return std::string(e) == "battery";
#if defined(_WIN32)
  SYSTEM_POWER_STATUS s{};
  return GetSystemPowerStatus(&s) && s.ACLineStatus == 0;
#else
  return false;
#endif
}

void SetEnv(const char* name, const char* value) {
#if defined(_WIN32)
  _putenv_s(name, value);
#else
  setenv(name, value, 1);
#endif
}

// What the saver changes in the game's own settings. Quality must be Custom or
// the preset would overrule the single values.
constexpr std::pair<const char*, const char*> kSaver[] = {
    {"FrameLimit", "30"},    {"Quality", "VQ_CUSTOM"}, {"Shadow", "Low"},
    {"MSAA", "Off"},         {"PostAA", "FXAA"},       {"HDAO", "Off"},
    {"DepthofField", "Off"}, {"Glare", "Off"},         {"SoftParticle", "Off"},
    {"CharacterSelfShadow", "Off"}, {"WaterQuality", "Low"}};

std::vector<std::pair<std::string, std::string>> g_saved;  // key, the player's value

std::vector<std::string> ReadLines(const std::filesystem::path& p) {
  std::ifstream in(p, std::ios::binary);
  std::vector<std::string> lines;
  for (std::string line; std::getline(in, line);) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    lines.push_back(line);
  }
  return lines;
}

bool OnCommandLine(const char* key) {
  std::uint32_t index = 0;
  if (!settings::IndexOf(key, index)) return false;
  for (const auto& o : *settings::Overrides())
    if (o.index == index) return true;
  return false;
}

std::atomic<float> g_distance{1.0f};
recomp::GuestFn g_camera_original = nullptr;

// 0x3820C0 copies the winning camera slot to 0x2AED560 (near) / 0x2AED564 (far).
// It does not rewrite the far plane on every call, so remember what was written
// here and never scale that value again (it compounded to millions).
void CameraHook(recomp::Ctx& c) {
  g_camera_original(c);
  float* far_plane = reinterpret_cast<float*>(recomp::g_guest_base + 0x2AED564);
  const float far_now = *far_plane;
  static const bool log = std::getenv("FFXII_DRAW_DISTANCE_LOG") != nullptr;
  static int logged = 0;
  static float last = 0, written = 0, base = 0;
  if (log && far_now != last && logged < 40) {
    ++logged;
    last = far_now;
    std::fprintf(stderr, "[distance] near %.3f far %.1f\n",
                 *reinterpret_cast<float*>(recomp::g_guest_base + 0x2AED560), far_now);
  }
  // base is the game's own far plane; a value other than the one written here is a new
  // base. Rescaling from base each call lets the multiplier change while playing.
  if (far_now != written) base = far_now;
  if (base > 0 && base < 1e7f) {
    const float want = base * g_distance.load(std::memory_order_relaxed);
    if (want != far_now) *far_plane = written = want;
  }
}

bool BatterySaverActive() {
  const std::string mode = Choice("FFXII_BATTERY_SAVER", "BatterySaver", "auto");
  return mode != "off" && (mode == "on" || OnBattery());
}

}  // namespace

// The port's GPU extras go off, unless the environment or a flag set them.
// Runs before the ini is read, so saved extras do not come back on.
void ApplyBatterySaverEnv() {
  if (!BatterySaverActive()) return;
  for (const auto& [name, value] : {std::pair<const char*, const char*>{"FFXII_D3D_SHADOW_SCALE", "0.5"},
                                    {"FFXII_D3D_INTERP", "0"},
                                    {"FFXII_SHARPEN", "0"},
                                    {"FFXII_CHAR_PBR", "off"},
                                    {"FFXII_DRAW_DISTANCE", "1"}}) {
    const char* e = std::getenv(name);
    if (!e || !*e) SetEnv(name, value);
  }
  // Supersampling costs the most; a render scale below 100% stays as saved.
  if (std::atof(Choice("FFXII_RENDER_SCALE", "RenderScale", "1").c_str()) > 1.0 && !std::getenv("FFXII_RENDER_SCALE"))
    SetEnv("FFXII_RENDER_SCALE", "1");
}

void ApplyBatterySaver(const std::string& game_setting_ini) {
  const std::string mode = Choice("FFXII_BATTERY_SAVER", "BatterySaver", "auto");
  if (!BatterySaverActive()) return;
  // --fps (or FFXII_SIM_MULT) is an explicit choice: it needs the game's 60 fps
  // mode, so the saver then lowers only the effects.
  const bool fps_chosen = std::getenv("FFXII_FPS") || std::getenv("FFXII_SIM_MULT");
  std::fprintf(stderr, "[power] battery saver on (%s): %slow effects\n",
               mode == "on" ? "forced" : "running on battery", fps_chosen ? "" : "30 fps, ");

  for (const std::string& line : ReadLines(std::filesystem::u8path(game_setting_ini))) {
    const size_t eq = line.find('=');
    if (eq == std::string::npos) continue;
    for (const auto& [key, value] : kSaver)
      if (line.compare(0, eq, key) == 0) g_saved.emplace_back(key, line.substr(eq + 1));
  }
  for (const auto& [key, value] : kSaver) {
    if (OnCommandLine(key)) continue;  // --set wins
    if (fps_chosen && std::string(key) == "FrameLimit") continue;
    std::string error;
    if (!settings::AddOverride(std::string(key) + "=" + value, error))
      std::fprintf(stderr, "[power] %s\n", error.c_str());
  }
}

void GameFileClosed(const std::string& host_path, bool write_intent) {
  if (g_saved.empty() || !write_intent) return;
  const std::filesystem::path path = std::filesystem::u8path(host_path);
  if (path.filename() != "GameSetting.ini") return;
  std::vector<std::string> lines = ReadLines(path);
  for (std::string& line : lines) {
    const size_t eq = line.find('=');
    if (eq == std::string::npos) continue;
    for (const auto& [key, value] : g_saved)
      if (line.compare(0, eq, key) == 0) line = key + "=" + value;
  }
  std::string text;
  for (const std::string& line : lines) text += line + "\r\n";
  // Temp file plus rename: a crash here must not leave the player's settings empty.
  if (ffxii::WriteFileSafely(path, text))
    std::fprintf(stderr, "[power] kept your saved settings in GameSetting.ini\n");
  else
    std::fprintf(stderr, "[power] could not restore GameSetting.ini\n");
}

void InstallDrawDistance() {
  const std::string v = Choice("FFXII_DRAW_DISTANCE", "DrawDistance", "1");
  const float k = std::strtof(v.c_str(), nullptr);
  g_distance = k >= 1.0f && k <= 4.0f ? k : 1.0f;
  // Installed at x1 too, so SetDrawDistance can change it while playing.
  if (!hooks::InstallXmmSafe(0x3820C0, &CameraHook, &g_camera_original, "display_opts") ||
      !g_camera_original) {
    std::fprintf(stderr, "[distance] hook 3820C0 not installed\n");
    return;
  }
  std::fprintf(stderr, "[distance] draw distance x%.2f\n", g_distance.load());
}

void SetDrawDistance(float k) {
  if (!(k >= 1.0f && k <= 4.0f)) return;
  g_distance = k;
  char buf[16];
  std::snprintf(buf, sizeof buf, "%g", k);
  config_rows::SetIniValue("DrawDistance", buf);
  std::fprintf(stderr, "[distance] draw distance x%.2f\n", k);
}

float DrawDistance() { return g_distance.load(); }

}  // namespace ffxii::display_opts
