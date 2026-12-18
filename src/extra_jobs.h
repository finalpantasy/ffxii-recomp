#pragma once
// Extra jobs: license-board jobs beyond the game's twelve, added by mods
// (analysis/extra-jobs.md). A mod lists each one as
//   <mod>/jobs/extra/<id>.txt  first line the name, up to two more lines of description
//   <mod>/jobs/extra/<id>.bin  its license board ("licd", 24 x 24 license ids)
// with <id> from 12 to 119; the character record stores that id as its job.
// The job wheel shows them twelve to a page. The job picker setting chooses
// how players reach them: a list beside the wheel (default), where Up/Down
// walk through every job, or wheel pages, where Up/Down change the page.

#include <algorithm>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <string>
#include <utility>
#include <vector>

namespace ffxii::extra_jobs {

// Loads the extra jobs of the enabled mods and, when there are any, hooks
// the job getters and setters, the license checks, the job wheel and the text
// getter. Always hooks the post-load point, which turns job ids no enabled
// mod provides into "no job", so a save keeps working without its mod.
void Install();

// Job picker: 0 list beside the wheel, 1 wheel pages. Saved as JobPicker
// (list or wheel) in ffxii_recomp.ini; --job-picker overrides it.
enum Picker { kPickList = 0, kPickWheel = 1 };
int PickerMode();
void SetPickerMode(int mode);  // applies at once and saves
bool HasExtraJobs();

// What the job list beside the wheel shows; false while it is hidden.
struct ListRow {
  int id = 0;
  std::string name;
  bool taken = false;  // held by a party member
};
struct ListView {
  std::vector<ListRow> rows;  // the twelve, then added jobs by id
  int current = -1;           // id under the wheel cursor
};
bool ListSnapshot(ListView& out);

// The jobs a mod folder adds (jobs/extra/<id>.txt): id and name, by id.
// Reads only files, so the launcher can use it before the game runs.
inline std::vector<std::pair<int, std::string>> JobsIn(const std::string& mod_root) {
  std::vector<std::pair<int, std::string>> out;
  std::error_code ec;
  const std::filesystem::path dir = std::filesystem::u8path(mod_root) / "jobs" / "extra";
  if (mod_root.empty() || !std::filesystem::is_directory(dir, ec)) return out;
  for (const auto& e : std::filesystem::directory_iterator(dir, ec)) {
    if (e.path().extension() != ".txt") continue;
    const std::string stem = e.path().stem().string();
    char* end = nullptr;
    const long id = std::strtol(stem.c_str(), &end, 10);
    if (stem.empty() || *end || id < 12 || id > 119) continue;
    std::ifstream f(e.path());
    std::string name;
    std::getline(f, name);
    if (!name.empty() && name.back() == '\r') name.pop_back();
    out.emplace_back(int(id), name.empty() ? "Job " + std::to_string(id) : name);
  }
  std::sort(out.begin(), out.end());
  return out;
}

}  // namespace ffxii::extra_jobs
