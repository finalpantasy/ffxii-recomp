// The launcher window: game folder, display, graphics, controls and mods, then Play.
// It runs inside ffxii_recomp.exe before the game starts (src/main.cpp), on Windows only.
#pragma once

#include <string>

namespace ffxii::launcher {

struct Choice {
  bool play = false;      // false: the player closed the window
  std::string game_dir;   // checked install folder
  bool quick = false;     // skip the intro and continue the newest save
};

// True when a double-clicked start should show the launcher: ffxii_recomp.ini
// Launcher is not 0, or Shift is held.
bool ShowAtStart();

// ffxii_recomp.ini GameDir when it holds the game, else the first Steam install found.
std::string SavedGameDir();

// True when dir holds x64/FFXII_TZA.exe and FFXII_TZA.vbf.
bool IsGameDir(const std::string& dir);

// Shows the window until Play or close. Settings are saved either way.
Choice Run(const std::string& game_dir);

}  // namespace ffxii::launcher
