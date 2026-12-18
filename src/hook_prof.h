// Hook profiler counters, header-only so every script runtime (Luau, WASM, the Mod Lab) can time its hooks
// without linking hook_registry.cpp. hook_registry.cpp formats them for the dev port (ProfText).
// Off unless FFXII_HOOKPROF=1 or the dev port's `hookprof on`. Self time is the hook's total minus the time
// spent in the original it called.
#pragma once
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <utility>

namespace ffxii::hooks {

struct Prof {
  std::atomic<uint64_t> calls{0}, total_ns{0}, orig_ns{0};
};

inline std::atomic<bool> g_prof_on{std::getenv("FFXII_HOOKPROF") != nullptr && std::getenv("FFXII_HOOKPROF")[0] == '1'};
inline thread_local uint64_t tl_orig_ns = 0;

struct ProfTable {
  std::mutex mu;
  std::map<std::pair<uint64_t, std::string>, std::unique_ptr<Prof>> slots;
};
inline ProfTable& ProfAll() {
  static ProfTable t;
  return t;
}

inline uint64_t ProfNowNs() {
  return uint64_t(std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
}

// Stable pointer for the lifetime of the process.
inline Prof* ProfSlot(uint64_t va, const char* via) {
  ProfTable& t = ProfAll();
  std::lock_guard<std::mutex> lock(t.mu);
  auto& p = t.slots[{va, via ? via : ""}];
  if (!p) p = std::make_unique<Prof>();
  return p.get();
}

inline void ProfReset() {
  ProfTable& t = ProfAll();
  std::lock_guard<std::mutex> lock(t.mu);
  for (auto& [k, p] : t.slots) {
    p->calls = 0;
    p->total_ns = 0;
    p->orig_ns = 0;
  }
}

// One line per counted hook: "VA owner via calls total_ns self_ns" (hook_registry.cpp).
std::string ProfText();

// Times one hook call (put it first in the hook thunk).
struct ProfScope {
  Prof* p = nullptr;
  uint64_t t0 = 0, o0 = 0;
  explicit ProfScope(Prof* slot) {
    if (slot && g_prof_on.load(std::memory_order_relaxed)) {
      p = slot;
      o0 = tl_orig_ns;
      t0 = ProfNowNs();
    }
  }
  ~ProfScope() {
    if (!p) return;
    p->calls.fetch_add(1, std::memory_order_relaxed);
    p->total_ns.fetch_add(ProfNowNs() - t0, std::memory_order_relaxed);
    p->orig_ns.fetch_add(tl_orig_ns - o0, std::memory_order_relaxed);
  }
};
// Times a call of the original from inside a hook.
struct OrigScope {
  uint64_t t0 = 0;
  bool on = false;
  OrigScope() : on(g_prof_on.load(std::memory_order_relaxed)) {
    if (on) t0 = ProfNowNs();
  }
  ~OrigScope() {
    if (on) tl_orig_ns += ProfNowNs() - t0;
  }
};

}  // namespace ffxii::hooks
