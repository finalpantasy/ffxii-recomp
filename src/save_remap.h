#pragma once

#include <cstddef>
#include <cstdint>
#include <map>
#include <span>
#include <string>

namespace ffxii::save {

// Rewrites known equipment ids and packed inventory counts in the modern save
// layout. Returns the number of changed fields. Older layouts are refused.
std::size_t RemapKnownIds(std::span<std::uint8_t> save,
                           const std::map<std::string, std::uint32_t>& stored,
                           const std::map<std::string, std::uint32_t>& current);

// The live packed inventory is a separate array, populated before the load hook.
std::size_t RemapInventory(std::span<std::uint16_t> inventory,
                           const std::map<std::string, std::uint32_t>& stored,
                           const std::map<std::string, std::uint32_t>& current);

}  // namespace ffxii::save
