#pragma once

#include <cstddef>
#include <map>
#include <string>
#include <utility>

#include "text_formats.h"

namespace ffxii::text {

struct ResourceEntry {
  std::size_t index = 0;
  std::string from;
  Bytes bytes;
  bool operator==(const ResourceEntry&) const = default;
};

class ResourceRegistry {
 public:
  using Key = std::pair<std::string, std::string>;

  bool Load(const std::string& path, std::string& error);
  bool Save(const std::string& path, std::string& error) const;
  const ResourceEntry* Assign(const std::string& table, const std::string& id,
                              std::size_t original_count, const std::string& from,
                              const Bytes& bytes);
  const ResourceEntry* Find(const std::string& table, const std::string& id) const;
  const std::map<Key, ResourceEntry>& entries() const { return entries_; }

 private:
  std::map<Key, ResourceEntry> entries_;
};

}  // namespace ffxii::text
