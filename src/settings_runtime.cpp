#include "hook_registry.h"
#include "safe_write.h"
#include "settings.h"

#include "guest_globals.h"

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <string>
#include <type_traits>

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include "x86/lifted.h"
#include "x86/runtime.h"

namespace ffxii::settings {
namespace {

std::atomic<std::uint32_t> g_logged{0};
recomp::GuestFn g_set_original = nullptr;
recomp::GuestFn g_load_original = nullptr;

void Log(const Override& override) {
  const std::uint32_t bit = std::uint32_t(1) << override.index;
  if (!(g_logged.fetch_or(bit, std::memory_order_relaxed) & bit))
    std::fprintf(stderr, "[settings] %s = %s (index %u, value %u)\n", override.name.c_str(),
                 override.requested.c_str(), override.index, override.value);
}

// Supersampling (render scale above 1): the game sees Resolution and
// WindowSize times k, while SwARc keeps the host window at the base size
// (RECOMP_SUPERSAMPLE) and the system scales the swap chain down.
void ApplySupersample(std::uint64_t settings) {
  static const double k = [] {
    const char* e = std::getenv("RECOMP_SUPERSAMPLE");
    const double v = e ? std::atof(e) : 1.0;
    return v > 1.0 && v <= 4.0 ? v : 1.0;
  }();
  if (k == 1.0) return;
  for (const char* name : {"Resolution", "WindowSize"}) {
    std::uint32_t index;
    if (!IndexOf(name, index)) continue;
    std::uint32_t* p = guest::At<std::uint32_t>(settings + index * sizeof(std::uint32_t));
    const std::uint32_t w = *p >> 16, h = *p & 0xFFFF;
    static std::uint32_t last[2] = {0, 0};
    std::uint32_t& lw = last[name[0] == 'W'];
    if (*p == lw) continue;
    if (!w || !h) continue;
    const std::uint32_t nw = std::uint32_t(w * k + 0.5), nh = std::uint32_t(h * k + 0.5);
    if (nw > 0xFFFF || nh > 0xFFFF) continue;
    *p = (nw << 16) | nh;
    lw = *p;
    std::fprintf(stderr, "[supersample] %s %ux%u -> %ux%u\n", name, w, h, nw, nh);
  }
}

// First run (no GameSetting.ini yet): start borderless at the desktop's
// resolution instead of the game's 1280x720 window at 30 fps; FrameLimit 60 is what
// Match Screen (fps_menu.h) needs. Later starts keep whatever the player chose.

void DetectFirstRun() {
  const std::string path = recomp::DataDir() +
      "/drive_c/Documents and Settings/Player/My Documents/My Games/FINAL FANTASY XII THE ZODIAC AGE/0/GameSetting.ini";
  std::error_code ec;
  if (std::filesystem::exists(std::filesystem::u8path(path), ec)) return;
  DEVMODEW mode{};
  mode.dmSize = sizeof mode;
  if (!EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &mode)) return;
  const std::uint32_t w = mode.dmPelsWidth, h = mode.dmPelsHeight;
  if (w < 640 || h < 360 || w > 0xFFFF || h > 0xFFFF) return;
  // The game fills every key the file lacks with its own defaults and then
  // rewrites the whole file, so a partial file is enough.
  std::filesystem::create_directories(std::filesystem::u8path(path).parent_path(), ec);
  const std::string size = std::to_string(w) + "*" + std::to_string(h);
  if (ffxii::WriteFileSafely(std::filesystem::u8path(path), "Resolution=" + size + "\r\nScreenMode=SM_BORDERLESS\r\nWindowSize=" +
                                                                 size + "\r\nFrameLimit=60\r\n"))
    std::fprintf(stderr, "[settings] first run: borderless %ux%u\n", w, h);
}

void SetterHook(recomp::Ctx& c) {
  const std::uint32_t index = std::uint32_t(c.rdx);
  const auto overrides = Overrides();
  for (const Override& override : *overrides) {
    if (override.index != index) continue;
    c.r8 = override.value;
    Log(override);
    break;
  }
  g_set_original(c);
}

void LoadHook(recomp::Ctx& c) {
  const std::uint64_t settings = c.rcx;
  g_load_original(c);
  if (!settings) return;
  struct Guard { std::uint64_t s; ~Guard() { ApplySupersample(s); } } guard{settings};
  const auto overrides = Overrides();
  for (const Override& override : *overrides) {
    *guest::At<std::uint32_t>(settings + override.index * sizeof(std::uint32_t)) = override.value;
    Log(override);
  }
}

// Settings written at run time (Write: Luau ffxii.settings.set, dev port opt)
// only store the value; the renderer reads most of them when it builds its
// resources. The retail Config page applies a change right after its setter
// (0x1D1660: Shadows at 0x1D49C1, MSAA 0x1D4A3D, Post AA 0x1D4A8A, Quality
// 0x1D4B7D through 0x1D5120). Frame() repeats those steps on the game thread.
std::atomic<std::uint32_t> g_pending{0};
std::atomic<std::int32_t> g_pending_quality{-1};

constexpr std::uint32_t kQuality = 3, kAnisotropic = 6, kShadow = 7, kMsaa = 8, kPostAa = 9,
                        kWaterQuality = 16;
constexpr std::uint32_t kApplied = (1u << kQuality) | (1u << kAnisotropic) | (1u << kShadow) |
                                   (1u << kMsaa) | (1u << kPostAa) | (1u << kWaterQuality);
// Rows the retail page marks as a custom preset (Quality = 3) after a change.
constexpr std::uint32_t kCustomRows = (1u << kAnisotropic) | (1u << kShadow) | (1u << kMsaa) |
                                      (1u << kPostAa) | (1u << 10) | (1u << 12) | (1u << 13) | (1u << 15);

std::uint32_t U32(std::uint64_t va) { return *guest::At<std::uint32_t>(va); }
std::uint64_t U64(std::uint64_t va) { return *guest::At<std::uint64_t>(va); }

void Apply(recomp::Ctx& c, std::uint32_t mask, std::int32_t quality) {
  const std::uint64_t s = guest::kSettings.Get();
  if (!s) return;
  if (mask & (1u << kQuality)) {
    // 0x1DE4F0 fills the preset's fields and returns early when the stored
    // value already equals the new one, which Write has just made true.
    *guest::At<std::int32_t>(s + kQuality * 4) = -1;
    recomp::CallGuest(c, 0x1DE4F0, {s, std::uint64_t(std::uint32_t(quality))});
    mask |= kApplied;  // 0x1D5120 then applies every subsystem
  } else if (mask & kCustomRows) {
    *guest::At<std::int32_t>(s + kQuality * 4) = 3;
  }
  if (mask & (1u << kAnisotropic)) {
    recomp::CallGuest(c, 0x18AC50, {U64(0x1F7E340)});
    const std::uint64_t o = recomp::CallGuest(c, 0x1BDAB0, {});
    recomp::CallGuest(c, 0x1BD940, {o});
  }
  if (mask & (1u << kWaterQuality)) {
    const std::uint64_t o = recomp::CallGuest(c, 0x1A9930, {});
    recomp::CallGuest(c, 0x1A5B00, {o, U32(s + kWaterQuality * 4)});
  }
  if (mask & (1u << kShadow)) {
    const std::uint32_t wh = std::uint32_t(recomp::CallGuest(c, 0x1DE5A0, {s}));
    const std::uint64_t obj = recomp::CallGuest(c, 0x1F0850, {});
    if (obj)
      recomp::CallGuest(c, 0x1EF520, {obj, std::uint64_t(std::int64_t(std::int32_t(wh) >> 16)),
                                      std::uint64_t(std::int64_t(std::int16_t(wh & 0xFFFF)))});
  }
  if (mask & (1u << kMsaa)) {
    std::uint64_t o = recomp::CallGuest(c, 0x189120, {});
    *guest::At<std::uint8_t>(o + 0xDBA) = U32(s + kMsaa * 4) != 0;
    const std::uint64_t v = std::uint32_t(recomp::CallGuest(c, 0x1DE570, {s}));
    o = recomp::CallGuest(c, 0x189120, {});
    recomp::CallGuest(c, 0x189520, {o, v});
  }
  if (mask & (1u << kPostAa)) {
    const std::uint64_t o = recomp::CallGuest(c, 0x193D50, {});
    *guest::At<std::uint8_t>(o + 0x4A3) = U32(s + kPostAa * 4) == 1;
  }
  std::fprintf(stderr, "[settings] applied live (mask %05X, quality %d)\n", mask & kApplied,
               *guest::At<std::int32_t>(s + kQuality * 4));
}

}  // namespace

thread_local recomp::Ctx* t_limiter = nullptr;

void Frame(recomp::Ctx& c) {
  if (!g_pending.load(std::memory_order_relaxed)) return;
  const std::uint32_t mask = g_pending.exchange(0);
  const std::int32_t quality = g_pending_quality.exchange(-1);
  // CallGuest loads the argument registers and the callees clobber the
  // volatile ones; the limiter's caller may still read them.
  const std::uint64_t rax = c.rax, rcx = c.rcx, rdx = c.rdx, r8 = c.r8, r9 = c.r9, r10 = c.r10, r11 = c.r11;
  std::remove_cvref_t<decltype(c.xmm[0])> x[6];
  for (int i = 0; i < 6; i++) x[i] = c.xmm[i];
  Apply(c, mask, quality);
  c.rax = rax; c.rcx = rcx; c.rdx = rdx; c.r8 = r8; c.r9 = r9; c.r10 = r10; c.r11 = r11;
  for (int i = 0; i < 6; i++) c.xmm[i] = x[i];
}

void BeginFrame(recomp::Ctx& c) {
  t_limiter = &c;
  Frame(c);
}
void EndFrame() { t_limiter = nullptr; }

bool Read(std::string_view name, const std::int32_t*& value, std::string& error) {
  std::uint32_t index;
  if (!IndexOf(name, index)) {
    error = "unknown setting '" + std::string(name) + "'";
    return false;
  }
  const std::uint64_t settings = guest::kSettings.Get();
  if (!settings) {
    value = nullptr;
    return true;
  }
  value = guest::At<std::int32_t>(settings + index * sizeof(std::int32_t));
  return true;
}

bool Write(std::string_view name, std::string_view requested, std::string& error) {
  const std::string argument = std::string(name) + "=" + std::string(requested);
  if (!AddOverride(argument, error)) return false;
  if (!Install()) {
    error = "settings hooks could not be installed";
    return false;
  }
  const std::uint64_t settings = guest::kSettings.Get();
  if (settings) {
    const auto overrides = Overrides();
    std::uint32_t index;
    IndexOf(name, index);
    for (const Override& override : *overrides) {
      if (override.index != index) continue;
      *guest::At<std::uint32_t>(settings + index * sizeof(std::uint32_t)) = override.value;
      Log(override);
      if (index == kQuality) g_pending_quality.store(std::int32_t(override.value));
      g_pending.fetch_or(1u << index);
      if (t_limiter) Frame(*t_limiter);  // inside the limiter (dev port, paused or not)
      break;
    }
  }
  return true;
}

bool Install() {
  static bool installed = false, detected = false;
  if (installed) return true;
  if (!detected) {
    detected = true;
    if (!std::getenv("FFXII_NO_FIRST_RUN_DISPLAY")) DetectFirstRun();
  }
  if (Overrides()->empty() && !std::getenv("RECOMP_SUPERSAMPLE")) return true;
  if (!::ffxii::hooks::Install(0x1DF340, &SetterHook, &g_set_original, "settings_runtime") || !g_set_original ||
      !::ffxii::hooks::Install(0x1DF350, &LoadHook, &g_load_original, "settings_runtime") || !g_load_original) {
    std::fprintf(stderr, "[settings] setter/load hooks 1DF340/1DF350 not installed\n");
    return false;
  }
  installed = true;
  return true;
}

}  // namespace ffxii::settings
