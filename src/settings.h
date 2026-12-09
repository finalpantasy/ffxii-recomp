#pragma once

#include <cstdint>
#include <span>
#include <string>
#include <string_view>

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
std::span<const Override> Overrides();
bool AddOverride(std::string_view argument, std::string& error);
bool Install();

}  // namespace ffxii::settings
