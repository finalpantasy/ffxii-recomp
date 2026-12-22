#pragma once
// Frame Rate Limit choices above 60 fps in Config > Graphics Settings.
//
// The retail row toggles the game's FrameLimit field (settings +0x48) between
// 0 (30 FPS, label string 307 of menu_command.bin) and 1 (60 FPS, string
// 308). The recomp adds 120, 144, 165, 240 and Match Screen (screen_rate.h), which is
// what a player who never chose gets: the game field stays 1 for every choice
// from 60 up, the choice is saved in <exe dir>/ffxii_recomp.ini
// (`FrameRate = 120` or `FrameRate = screen`), and string 308 is rewritten in the
// loaded file to show it. The choice applies at once (frame_rate.h, between two
// frame bodies); the retail row only applied at the next start. --fps picks the
// start rate.

#include <cstdint>
#include <memory>
#include <string>

#include "text_formats.h"

namespace ffxii::fps_menu {

// A choice is a rate (30, or 60 to 1000) or this.
inline constexpr int kMatchScreen = 1;
inline constexpr const char* kMatchName = "screen";  // in the ini and for --fps

// The row's rates, in order; Match Screen comes after them.
inline constexpr int kRates[] = {30, 60, 120, 144, 165, 240};
// The choice after `cur` (before it, going down). A rate the row does not list, such
// as the launcher's 90, steps to the nearest listed one.
inline constexpr int Next(int cur, bool down) {
  constexpr int n = int(sizeof(kRates) / sizeof(kRates[0]));
  if (cur == kMatchScreen) return down ? kRates[n - 1] : kRates[0];
  if (down) {
    for (int i = n - 1; i >= 0; i--)
      if (kRates[i] < cur) return kRates[i];
  } else {
    for (int r : kRates)
      if (r > cur) return r;
  }
  return kMatchScreen;
}

// "screen" or a rate as a choice; 0 when it is neither.
int ParseChoice(const char* text);
// The choice saved in ffxii_recomp.ini, or 0.
int SavedChoice();
// The choice this run starts with: --fps, else the saved one, else Match Screen (60 in
// background test runs, unless FFXII_SCREEN_RATE gives them a screen).
int StartChoice();
// The rate of a choice on the screen the game is on now.
int RateOf(int choice);

// The choice the menu row stands on: the last one set, else 30 when the game field
// is 0, else the saved one, else the one this run started with.
int Choice(bool game_field_60);
void SetChoice(int choice);
// Shows a choice on the row without saving it (dev port `fps`).
void ShowChoice(int choice);

// menu_command.bin of any language (path as mods::Normalize gives it).
bool IsMenuCommand(const std::string& path);
// The file with string 308 widened to hold the longest label, or null when
// it does not look like the retail table.
std::shared_ptr<const text::Bytes> Patch(const text::Bytes& original, const std::string& lang = "us");
// The game read [pos, pos+n) of the patched file to guest address dst.
void OnRead(uint64_t dst, uint64_t pos, uint64_t n);
// help_menu.bin: help lines for the rows added in config_rows.cpp.
bool IsHelpMenu(const std::string& path);
std::shared_ptr<const text::Bytes> PatchHelp(const text::Bytes& original, const std::string& lang = "us");
// Language folder of a test_battle path ("us" for ps2data/image/ff12/test_battle/us/...).
std::string Language(const std::string& path);

}  // namespace ffxii::fps_menu
