#include "resource_registry.h"

#include <algorithm>
#include <filesystem>
#include <fstream>
#include <sstream>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

namespace ffxii::text {
namespace {

constexpr std::size_t kMaxIndex = 1000000;

bool Index(const std::string& text, std::size_t& value) {
  if (text.empty() || text.find_first_not_of("0123456789") != std::string::npos) return false;
  try {
    value = std::stoull(text);
  } catch (...) {
    return false;
  }
  return value <= kMaxIndex;
}

std::string Hex(const Bytes& bytes) {
  static constexpr char digits[] = "0123456789abcdef";
  std::string out;
  out.reserve(bytes.size() * 2);
  for (const uint8_t byte : bytes) {
    out.push_back(digits[byte >> 4]);
    out.push_back(digits[byte & 15]);
  }
  return out;
}

bool Unhex(const std::string& text, Bytes& out) {
  if (text.size() % 2) return false;
  out.clear();
  for (size_t i = 0; i < text.size(); i += 2) {
    const auto digit = [](char c) -> int {
      if (c >= '0' && c <= '9') return c - '0';
      if (c >= 'a' && c <= 'f') return c - 'a' + 10;
      if (c >= 'A' && c <= 'F') return c - 'A' + 10;
      return -1;
    };
    const int hi = digit(text[i]), lo = digit(text[i + 1]);
    if (hi < 0 || lo < 0) return false;
    out.push_back(uint8_t(hi << 4 | lo));
  }
  return true;
}

bool Replace(const std::filesystem::path& from, const std::filesystem::path& to) {
#ifdef _WIN32
  return MoveFileExW(from.wstring().c_str(), to.wstring().c_str(),
                     MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) != 0;
#else
  std::error_code ec;
  std::filesystem::rename(from, to, ec);
  return !ec;
#endif
}

}  // namespace

bool ResourceRegistry::Load(const std::string& path, std::string& error) {
  entries_.clear();
  std::ifstream input(std::filesystem::u8path(path));
  if (!input) {
    if (std::filesystem::exists(std::filesystem::u8path(path))) {
      error = "cannot read resource registry";
      return false;
    }
    return true;
  }
  std::string line;
  std::size_t line_number = 0;
  while (std::getline(input, line)) {
    ++line_number;
    if (line.empty() || line[0] == '#') continue;
    std::istringstream row(line);
    std::string table, id, index, from, hex;
    if (!std::getline(row, table, '\t') || !std::getline(row, id, '\t') ||
        !std::getline(row, index, '\t') || !std::getline(row, from, '\t') ||
        table.empty() || id.empty()) {
      error = "invalid resource registry line " + std::to_string(line_number);
      return false;
    }
    std::getline(row, hex);
    ResourceEntry entry;
    if (!Index(index, entry.index) || !Unhex(hex, entry.bytes)) {
      error = "invalid resource index or template on line " + std::to_string(line_number);
      return false;
    }
    if (from != "-") entry.from = from;
    if (entry.from.empty() && entry.bytes.empty()) {
      error = "missing resource template on line " + std::to_string(line_number);
      return false;
    }
    const bool index_used = std::any_of(entries_.begin(), entries_.end(), [&](const auto& item) {
      return item.first.first == table && item.second.index == entry.index;
    });
    if (index_used) {
      error = "duplicate table index: " + table + index;
      return false;
    }
    if (!entries_.emplace(Key{table, id}, std::move(entry)).second) {
      error = "duplicate resource id: " + table + id;
      return false;
    }
  }
  return true;
}

bool ResourceRegistry::Save(const std::string& path, std::string& error) const {
  const std::filesystem::path output = std::filesystem::u8path(path);
  const std::filesystem::path temporary = std::filesystem::u8path(path + ".tmp");
  std::error_code ec;
  if (!output.parent_path().empty()) std::filesystem::create_directories(output.parent_path(), ec);
  if (ec) {
    error = "cannot create resource registry folder: " + ec.message();
    return false;
  }
  {
    std::ofstream out(temporary, std::ios::trunc);
    out << "# FFXII resource ids 1\n";
    for (const auto& [key, entry] : entries_)
      out << key.first << '\t' << key.second << '\t' << entry.index << '\t'
          << (entry.from.empty() ? "-" : entry.from) << '\t' << Hex(entry.bytes) << '\n';
    out.flush();
    if (!out) {
      error = "cannot write resource registry";
      return false;
    }
  }
  if (!Replace(temporary, output)) {
    error = "cannot replace resource registry";
    return false;
  }
  return true;
}

const ResourceEntry* ResourceRegistry::Assign(const std::string& table, const std::string& id,
                                              std::size_t original_count, const std::string& from,
                                              const Bytes& bytes) {
  const Key key{table, id};
  if (const auto it = entries_.find(key); it != entries_.end()) return &it->second;
  std::size_t index = original_count;
  while (index <= kMaxIndex) {
    const bool used = std::any_of(entries_.begin(), entries_.end(), [&](const auto& item) {
      return item.first.first == table && item.second.index == index;
    });
    if (!used) break;
    ++index;
  }
  if (index > kMaxIndex || (from.empty() && bytes.empty())) return nullptr;
  return &entries_.emplace(key, ResourceEntry{index, from, bytes}).first->second;
}

const ResourceEntry* ResourceRegistry::Find(const std::string& table, const std::string& id) const {
  const auto it = entries_.find(Key{table, id});
  return it == entries_.end() ? nullptr : &it->second;
}

}  // namespace ffxii::text
