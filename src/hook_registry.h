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

#include "hook_prof.h"
#include "x86/lifted.h"

namespace recomp {
// SwARc x86/lifted_table.cpp: SetEntryHook for a hook that never reads or writes
// c.xmm or c.mxcsr itself, so XMM-clean calls stay on.
bool SetEntryHookXmmSafe(uint64_t va, GuestFn fn, GuestFn* original);
}  // namespace recomp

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
// Install for a hook body that never touches c.xmm or c.mxcsr: a hook on an XMM-clean
// function then leaves the game-wide XMM-clean call shortcut on.
bool InstallXmmSafe(uint64_t va, recomp::GuestFn fn, recomp::GuestFn* original, const char* owner);
// Records a hook installed elsewhere.
void Note(uint64_t va, const std::string& owner, const std::string& via, const char* how);
// List and At skip hooks of a mod that unloaded (Retire in hook_prof.h).

std::vector<Record> List();
std::vector<Record> At(uint64_t va);
// One line per hook: "VA order via owner how".
std::string Text();

}  // namespace ffxii::hooks
