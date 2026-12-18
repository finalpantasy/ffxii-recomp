#pragma once
// The running game's mod set, for the in-game Mods menu.

#include <string>

#include "mod_index.h"

namespace ffxii::mods {

// A copy of the current index (empty mods when there is no mods folder) and
// its root folder.
Index LiveIndex(std::string* root = nullptr);

// Turns mods on or off by id list (ModsDisabled), rebuilds the index and the
// text merges at once. Files the game opens from then on come from the new
// set. Call SyncScriptMods afterwards for Luau and WebAssembly mods; native
// modules change at the next start.
void SetDisabled(const std::string& ids);

// Brings the running Luau and WebAssembly mods in line with the live index:
// a mod that went off is unloaded (its hooks pass calls on and leave the hook
// list, its HUD layers go), one that came on is loaded (its init runs again),
// and one whose script or module files changed since it loaded is reloaded.
// `only` limits it to one mod id; `force` reloads a running mod whatever its
// files say. State kept with ffxii.save stays across a reload. Returns one
// line per change; empty when nothing changed. Native DLL mods are not touched.
std::string SyncScriptMods(const std::string& only = "", bool force = false);

// One line per script or WebAssembly mod: id, runtimes, running/off/failed.
std::string ScriptModList();

}  // namespace ffxii::mods
