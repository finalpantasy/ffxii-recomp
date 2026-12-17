// Times mod text merging over a mods folder and checks that the parallel
// merge gives the same report and files as a serial one.
// Usage: text_merge_bench <mods dir> <FFXII_TZA.vbf>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <string>

#include "../src/mod_index.h"
#include "../src/text_mods.h"
#include "../src/vbf_reader.h"

using namespace ffxii;

static text::ModTextMerges Run(const mods::Index& ix, vbf::Archive& a, const char* threads, double& ms) {
#ifdef _WIN32
  _putenv_s("FFXII_MERGE_THREADS", threads);
#else
  setenv("FFXII_MERGE_THREADS", threads, 1);
#endif
  const auto t0 = std::chrono::steady_clock::now();
  text::ModTextMerges m = text::MergeModText(ix, a, nullptr);
  ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count();
  return m;
}

int main(int argc, char** argv) {
  if (argc < 3) {
    std::fprintf(stderr, "usage: text_merge_bench <mods dir> <FFXII_TZA.vbf>\n");
    return 2;
  }
  const mods::Index ix = mods::Build(argv[1]);
  vbf::Archive a;
  std::string err;
  if (!a.Open(argv[2], err)) {
    std::fprintf(stderr, "%s\n", err.c_str());
    return 2;
  }
  double serial = 0, parallel = 0;
  const auto s = Run(ix, a, "1", serial);
  const auto p = Run(ix, a, "0", parallel);
  bool same = s.report == p.report && s.problems == p.problems && s.files.size() == p.files.size();
  for (const auto& [path, bytes] : s.files) {
    const auto it = p.files.find(path);
    if (it == p.files.end() || *it->second != *bytes) same = false;
  }
  if (const char* want = std::getenv("BENCH_SHOW")) {
    std::printf("%s", s.report.c_str());
    if (auto it = s.files.find(want); it != s.files.end()) std::printf("%s: %zu bytes\n", want, it->second->size());
  }
  std::printf("files %zu, problems %d, serial %.0f ms, parallel %.0f ms, identical %s\n", s.files.size(),
              s.problems, serial, parallel, same ? "yes" : "NO");
  return same ? 0 : 1;
}
