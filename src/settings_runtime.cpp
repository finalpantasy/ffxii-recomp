#include "settings.h"

#include "guest_globals.h"

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>

#include "x86/lifted.h"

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

}  // namespace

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
      break;
    }
  }
  return true;
}

bool Install() {
  if (Overrides()->empty() && !std::getenv("RECOMP_SUPERSAMPLE")) return true;
  if (!recomp::SetEntryHook(0x1DF340, &SetterHook, &g_set_original) || !g_set_original ||
      !recomp::SetEntryHook(0x1DF350, &LoadHook, &g_load_original) || !g_load_original) {
    std::fprintf(stderr, "[settings] setter/load hooks 1DF340/1DF350 not installed\n");
    return false;
  }
  return true;
}

}  // namespace ffxii::settings
