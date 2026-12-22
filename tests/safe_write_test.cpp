// src/safe_write.h: rewriting a settings file must never lose what was in it.
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <string>

#ifdef _WIN32
#include <windows.h>
#endif

#include "safe_write.h"

namespace fs = std::filesystem;

namespace {
int g_failed = 0;
#define CHECK(x) \
  do { \
    if (!(x)) { \
      std::fprintf(stderr, "line %d: %s\n", __LINE__, #x); \
      ++g_failed; \
    } \
  } while (0)

std::string Read(const fs::path& p) {
  std::ifstream in(p, std::ios::binary);
  return {std::istreambuf_iterator<char>(in), std::istreambuf_iterator<char>()};
}
}  // namespace

int main() {
  // A name outside the old Windows code pages, as in a player's own folder.
  const fs::path dir = fs::temp_directory_path() / fs::u8path("ffxii_safe_write_\xE8\xA8\xAD\xE5\xAE\x9A");
  std::error_code ec;
  fs::remove_all(dir, ec);
  fs::create_directories(dir);
  const fs::path ini = dir / "a.ini";
  const fs::path tmp = dir / "a.ini.tmp";
  std::string text = "x";

  // No file yet: an empty start, not an error.
  CHECK(ffxii::ReadForRewrite(ini, text) && text.empty());
  CHECK(!ffxii::Unreadable(ini));

  const std::string first = "FrameRate = 144\r\nRenderScale = 1.5\r\n";
  CHECK(ffxii::WriteFileSafely(ini, first));
  CHECK(Read(ini) == first);
  CHECK(!fs::exists(tmp));
  CHECK(ffxii::ReadForRewrite(ini, text) && text == first);

#ifdef _WIN32
  // Another program holds the file and shares nothing.
  HANDLE h = CreateFileW(ini.c_str(), GENERIC_READ, 0, nullptr, OPEN_EXISTING, 0, nullptr);
  CHECK(h != INVALID_HANDLE_VALUE);
  CHECK(!ffxii::ReadForRewrite(ini, text) && text.empty());
  CHECK(ffxii::Unreadable(ini));
  CHECK(!ffxii::WriteFileSafely(ini, "FrameRate = 60\r\n"));
  CloseHandle(h);
  CHECK(Read(ini) == first);  // nothing lost
  CHECK(!fs::exists(tmp));    // and nothing left behind
#endif

  CHECK(ffxii::WriteFileSafely(ini, "FrameRate = 60\r\n"));
  CHECK(Read(ini) == "FrameRate = 60\r\n");
  // A folder that is not there: false, no crash.
  CHECK(!ffxii::WriteFileSafely(dir / "missing" / "a.ini", "x"));

  fs::remove_all(dir, ec);
  if (g_failed) return 1;
  std::puts("safe write tests passed");
  return 0;
}
