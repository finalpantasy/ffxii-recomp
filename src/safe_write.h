// Replaces a small text file in one step: the new text goes to <path>.tmp and
// takes the old file's place only once it is complete, so a crash or a full
// disk never leaves half a settings file.
#pragma once

#include <chrono>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <string>
#include <system_error>
#include <thread>

namespace ffxii {
inline std::string Utf8(const std::filesystem::path& p) {
  const std::u8string s = p.generic_u8string();
  return std::string(s.begin(), s.end());
}
// Reads a file that is about to be written back with changes. No such file is
// fine (true, empty text). False means the file is there but cannot be read,
// because it is locked or access is denied: it must then be left alone, or
// everything else in it would be lost. A lock often lasts only a moment (virus
// scanner, search indexer), so this tries for a tenth of a second.
inline bool ReadForRewrite(const std::filesystem::path& path, std::string& text) {
  for (int i = 0; i < 6; ++i) {
    if (i) std::this_thread::sleep_for(std::chrono::milliseconds(20));
    text.clear();
    std::error_code ec;
    if (!std::filesystem::exists(path, ec) && !ec) return true;
    std::ifstream in(path, std::ios::binary);
    if (!in) continue;
    text.assign(std::istreambuf_iterator<char>(in), std::istreambuf_iterator<char>());
    if (!in.bad()) return true;
  }
  text.clear();
  return false;
}
inline bool Unreadable(const std::filesystem::path& path) {
  std::string text;
  return !ReadForRewrite(path, text);
}
inline bool WriteFileSafely(const std::filesystem::path& path, const std::string& text) {
  std::filesystem::path tmp = path;
  tmp += ".tmp";
  std::error_code ec;
  {
    std::ofstream out(tmp, std::ios::binary | std::ios::trunc);
    out << text;
    out.close();
    if (!out) {
      std::filesystem::remove(tmp, ec);
      return false;
    }
  }
  // Either file may be held for a moment, as above.
  for (int i = 0; i < 6; ++i) {
    if (i) std::this_thread::sleep_for(std::chrono::milliseconds(20));
    std::filesystem::rename(tmp, path, ec);
    if (!ec) return true;
  }
  std::error_code gone;
  std::filesystem::remove(tmp, gone);
  return false;
}
}  // namespace ffxii
