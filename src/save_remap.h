#pragma once

#include <cstddef>
#include <cstdint>
#include <map>
#include <span>
#include <string>

namespace ffxii::save {

// Rewrites only the five equipment ids in both character tables of the modern
// save layout. Returns the number of changed fields. Older layouts are refused.
std::size_t RemapEquipment(std::span<std::uint8_t> save,
                           const std::map<std::string, std::uint32_t>& stored,
                           const std::map<std::string, std::uint32_t>& current);

}  // namespace ffxii::save
