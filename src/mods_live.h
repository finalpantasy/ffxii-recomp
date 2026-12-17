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
// set; scripts, WebAssembly and native modules change at the next start.
void SetDisabled(const std::string& ids);

}  // namespace ffxii::mods
