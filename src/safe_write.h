// Replaces a small text file in one step: the new text goes to <path>.tmp and
// takes the old file's place only once it is complete, so a crash or a full
// disk never leaves half a settings file.
#pragma once

#include <filesystem>
#include <fstream>
#include <string>
#include <system_error>

namespace ffxii {
inline std::string Utf8(const std::filesystem::path& p) {
  const std::u8string s = p.generic_u8string();
  return std::string(s.begin(), s.end());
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
  std::filesystem::rename(tmp, path, ec);
  if (!ec) return true;
  std::error_code gone;
  std::filesystem::remove(tmp, gone);
  return false;
}
}  // namespace ffxii
