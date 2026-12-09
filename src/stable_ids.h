#pragma once

#include <cstdint>
#include <map>
#include <string>

namespace ffxii::mods {

// Snapshot of the active registry: scoped resource name -> absolute table index.
std::map<std::string, std::uint32_t> StableResourceIds();

}  // namespace ffxii::mods
