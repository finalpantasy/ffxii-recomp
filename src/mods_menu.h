#pragma once
// In-game Mods menu (src/mods_menu.cpp): F5, or Back + Y on a pad.

namespace ffxii::mods_menu {

// Sets the SwARc present-overlay and input-capture hooks and the Luau
// ffxii.mod.setting reader. Call from before_entry.
void Install();

bool IsOpen();
void Open();  // from the Config row

}  // namespace ffxii::mods_menu
