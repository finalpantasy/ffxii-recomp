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

// Copies `Renderer` and `FpsOverlay` from ffxii_recomp.ini into the
// FFXII_RENDERER and FFXII_FPS_OVERLAY switches unless the command line or
// the environment already set them. Call before the runtime starts.
void ApplyIni();

// Hooks the page builder and the row handlers. Call from before_entry.
void Install();

}  // namespace ffxii::config_rows
