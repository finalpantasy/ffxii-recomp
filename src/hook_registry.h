// Live registry of installed hooks: which function, who installed it (the engine
// file or the mod id), through what (engine, native, luau, wasm, dev) and how it
// reaches the function (entry hook, direct-call wrapper or dispatcher only).
// Records are never removed and their strings live for the whole process, so the
// C ABI (ffxii_api::hooks_list) can hand out pointers. The static catalog of
// possible hook points is analysis/maps/hookpoints.tsv (ffxii-dev hooks).
#pragma once
#include <atomic>
#include <cstdint>
#include <string>
#include <vector>

#include "x86/lifted.h"

namespace ffxii::hooks {

struct Record {
  uint64_t va = 0;
  const char* owner = "";  // engine file stem or mod id
  const char* via = "";    // engine, native, luau, wasm, dev
  const char* how = "";    // entry, direct, dispatch
  uint32_t order = 0;      // install order across the process; later ones run outermost
};

// recomp::SetEntryHook plus a record (owner: the engine file, via "engine").
bool Install(uint64_t va, recomp::GuestFn fn, recomp::GuestFn* original, const char* owner);
// Records a hook installed elsewhere.
void Note(uint64_t va, const std::string& owner, const std::string& via, const char* how);

std::vector<Record> List();
std::vector<Record> At(uint64_t va);
// One line per hook: "VA order via owner how".
std::string Text();

// Hook profiler: per (VA, via) call counts and time for script hooks (Luau, WASM).
// Off unless FFXII_HOOKPROF=1 or the dev port's `hookprof on`. Self time is the
// hook's total minus the time spent in the original it called.
struct Prof {
  std::atomic<uint64_t> calls{0}, total_ns{0}, orig_ns{0};
};
extern std::atomic<bool> g_prof_on;
// Stable pointer for the lifetime of the process.
Prof* ProfSlot(uint64_t va, const char* via);
void ProfReset();
// One line per counted hook: "VA owner via calls total_ns self_ns".
std::string ProfText();
uint64_t ProfNowNs();
extern thread_local uint64_t tl_orig_ns;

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
