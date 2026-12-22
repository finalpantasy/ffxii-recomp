// What a player needs when something goes wrong: a log beside the exe, a
// plain message for a wrong game version or a crash, and their Steam saves.
#pragma once

#include <filesystem>
#include <string>

namespace ffxii::support {

inline constexpr const char* kVersion = "0.8.0-dev.1";

// Double-clicked (the console belongs to this process): hide the console and
// write stdout and stderr to <exe dir>/ffxii_recomp.log (the last run is kept
// as ffxii_recomp.old.log). Started from a terminal or with the output
// redirected: nothing changes.
void StartLog();

// True when exe is the Steam 1.0.4.0 FFXII_TZA.exe this build was made from.
// Otherwise explains it and asks whether to start anyway (no by default;
// FFXII_ANY_EXE=1 skips the check).
bool CheckGameExe(const std::filesystem::path& exe);

// The same check without the question (the first-run build needs the exact file).
bool IsGameExe(const std::filesystem::path& exe);

// First run: copies the newest Steam profile's saves into save_dir when it
// holds none. The originals are only read. FFXII_IMPORT_SAVES=0 turns it off,
// and test runs (FFXII_BACKGROUND=1) need FFXII_IMPORT_SAVES=1.
void ImportSteamSaves(const std::string& save_dir);

// After this a fatal error also shows a message that says where the report is.
void InstallCrashMessage();

// `--message TEXT`: the detached process that shows the crash message and offers to
// save a report (report.h). -1: not asked for.
int MessageMain(int argc, char** argv);

// Version, Windows, processor and memory in one line.
std::string SystemLine();

// A message box, or stderr only in test runs.
void Tell(const std::string& text);

}  // namespace ffxii::support
