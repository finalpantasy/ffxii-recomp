// One text file with what is needed to look into a player's problem.
#pragma once

#include <filesystem>
#include <string>
#include <string_view>

namespace ffxii::report {

// Replaces every `from` (any letter case, either slash) in `text` with `to`.
// With `word`, only where no letter or digit touches it.
std::string Replace(std::string text, std::string_view from, std::string_view to, bool word = false);

// The first `head` and the last `tail` bytes of a long text, cut at line ends.
std::string Trim(const std::string& text, size_t head, size_t tail);

// Writes the report: version, PC, settings, mods, the last logs and crash reports,
// without the Windows user name, the PC name or the user folder. Never sent anywhere.
// `file` empty: <exe dir>/ffxii_report-<time>.txt. Returns the file, or empty.
std::filesystem::path Save(const std::string& file = {});

// Opens the folder with the file selected.
void Show(const std::filesystem::path& file);

}  // namespace ffxii::report
