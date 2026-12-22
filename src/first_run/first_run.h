// The first-run build. The exe ships without any game code; it translates the
// player's own FFXII_TZA.exe to C++, compiles that with the compiler it
// carries and links ffxii_code.dll, all on the player's PC. Later starts load
// that file and play.
#pragma once

#include <filesystem>
#include <string>

namespace ffxii::first_run {

enum class Phase { Idle, Checking, Translating, Compiling, Linking, Done, Failed, Stopped };

struct Status {
  Phase phase = Phase::Idle;
  int done = 0, total = 0;  // parts compiled
  double fraction = 0;      // of the whole build
  double seconds_left = -1; // -1: not known yet
  std::string error;
  bool Busy() const { return phase >= Phase::Checking && phase <= Phase::Linking; }
};

// `--build-worker ...`: one step of the build in its own process. -1: not asked for.
int WorkerMain(int argc, char** argv);

// Folder that holds ffxii_code.dll and, during the build, ffxii_build
// (--build-dir; default: the exe's folder).
void SetDir(const std::filesystem::path& dir);
// Most compile processes at once (--jobs; 0 picks by processor and free memory).
void SetJobs(int jobs);

// Loads the built game code. False when it is missing or belongs to another version.
bool Ready();
// True when an earlier build stopped part way and can go on.
bool CanResume();

// Builds in the background from this FFXII_TZA.exe; progress through Get().
void Start(const std::filesystem::path& game_exe);
void Stop();  // ends the workers and waits; finished parts are kept
Status Get();

// `--build`: the same with progress on the console. Returns the exit code.
int Console(const std::filesystem::path& game_exe);

}  // namespace ffxii::first_run
