#pragma once
// The game code module: the player's own game, translated and compiled on
// their PC by the first-run build (first_run.cpp). The exe carries no game code.
#include <atomic>
#include <cstdint>
#include <filesystem>
#include <string>

#include "code_module_abi.h"

namespace ffxii::code {

// Loads and binds the module; false with the reason in `error`. Call before RunProcess.
bool Load(const std::filesystem::path& dll, const std::string& want_id, std::string& error);
// The id a module was built with, or "" (loads nothing else, runs no game code).
bool Loaded();
// Copies the engine settings the module keeps; call before the first guest code runs.
void Sync();

const recomp::LiftedFn* Functions();
uint32_t FunctionCount();
// Null when the translation has no entry hooks.
std::atomic<recomp::GuestFn>* EntryHooks();
std::atomic<bool>* XmmCleanUnsafe();
// This thread's "run the function without its hook once" (row + 1).
uint32_t& EntrySkip();

}  // namespace ffxii::code
