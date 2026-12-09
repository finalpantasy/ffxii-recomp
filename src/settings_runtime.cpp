#include "settings.h"

#include "guest_globals.h"

#include <atomic>
#include <cstdint>
#include <cstdio>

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

void SetterHook(recomp::Ctx& c) {
  const std::uint32_t index = std::uint32_t(c.rdx);
  for (const Override& override : Overrides()) {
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
  for (const Override& override : Overrides()) {
    *guest::At<std::uint32_t>(settings + override.index * sizeof(std::uint32_t)) = override.value;
    Log(override);
  }
}

}  // namespace

bool Install() {
  if (Overrides().empty()) return true;
  if (!recomp::SetEntryHook(0x1DF340, &SetterHook, &g_set_original) || !g_set_original ||
      !recomp::SetEntryHook(0x1DF350, &LoadHook, &g_load_original) || !g_load_original) {
    std::fprintf(stderr, "[settings] setter/load hooks 1DF340/1DF350 not installed\n");
    return false;
  }
  return true;
}

}  // namespace ffxii::settings
