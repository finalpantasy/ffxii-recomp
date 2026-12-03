#pragma once
// Routine overrides: hand-written C++ replacements for the hottest lifted
// game functions (ranked by tools/hotprof). Each one is installed as an
// entry hook (SwARc SetEntryHook), so direct calls, indirect calls and mod
// hooks all reach it, and is checked against the retail machine code with
// `ffxii_c2_test --abi --overrides VA` (analysis/routine-overrides.md).

namespace ffxii::overrides {

// Installs every override unless FFXII_NO_OVERRIDES=1 (`--no-overrides`).
// Returns how many were installed. Runs before native mods load, so mod
// hooks on the same functions wrap the override.
int Install();

}  // namespace ffxii::overrides
