#pragma once

#include <cstdint>
#include <memory>
#include <span>
#include <string>
#include <string_view>
#include <vector>

namespace ffxii::settings {

struct Override {
  std::uint32_t index;
  std::uint32_t value;
  std::string name;
  std::string requested;
};

std::string List();
bool ParseOverride(std::string_view argument, Override& out, std::string& error);
std::uint32_t ValueFor(std::span<const Override> overrides, std::uint32_t index,
                       std::uint32_t incoming);
bool IndexOf(std::string_view name, std::uint32_t& index);
std::shared_ptr<const std::vector<Override>> Overrides();
bool AddOverride(std::string_view argument, std::string& error);
bool Read(std::string_view name, const std::int32_t*& value, std::string& error);
bool Write(std::string_view name, std::string_view value, std::string& error);
bool Install();

}  // namespace ffxii::settings
