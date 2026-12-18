// Extra rows on Config > Graphics Settings (analysis/config-menu-rows.md).
#pragma once

#include "text_formats.h"

namespace ffxii::config_rows {

// menu_command.bin / help_menu.bin string replacements for the added rows
// ("s <index>" keys, as text::Rebuild takes them).
// Labels and help lines of the added rows; lang is the archive's language folder
// (us, fr, de, es, it ...). Languages without a translation get English.
text::Replacements MenuStrings(const std::string& lang = "us");
text::Replacements HelpStrings(const std::string& lang = "us");

// Shows `text` for string `key` ("s <index>") of resident text table `table` (1 menu_command,
// 3 help_menu) from the process heap, for replacements that do not fit in the table's
// original size. An empty text stops serving the key.
void ServeText(int table, const std::string& key, const std::string& text);

// Copies `Renderer` and `FpsOverlay` from ffxii_recomp.ini into the
// FFXII_RENDERER and FFXII_FPS_OVERLAY switches unless the command line or
// the environment already set them. Call before the runtime starts.
void ApplyIni();

// Hooks the page builder and the row handlers. Call from before_entry.
void Install();

// For the launcher, which runs before the game process exists. data_dir is the
// portable data folder (<exe dir>/data/ffxii).
std::string SaveFolder(const std::string& data_dir);  // GameSetting.ini, keymap.ini, saves
// keymap.ini layout: 1 recommended (WASD), 0 original, -1 the player's own.
int KeyLayout(const std::string& data_dir);
bool SetKeyLayout(const std::string& data_dir, bool recommended);
// ffxii_recomp.ini in the exe folder.
std::string IniValue(const std::string& key);
void SetIniValue(const std::string& key, const std::string& value);

// Dev port: apply one option live by its ffxii_recomp.ini key (false if unknown).
bool SetLive(const std::string& key, const std::string& value, std::string& msg);
std::string LiveKeys();

}  // namespace ffxii::config_rows
