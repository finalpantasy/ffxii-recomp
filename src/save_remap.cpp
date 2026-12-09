#include "save_remap.h"

namespace ffxii::save {

std::size_t RemapEquipment(std::span<std::uint8_t> save,
                           const std::map<std::string, std::uint32_t>& stored,
                           const std::map<std::string, std::uint32_t>& current) {
  constexpr std::size_t kModernSize = 353936;
  constexpr std::size_t kRecords = 40;
  constexpr std::size_t kStride = 0x1C8;
  constexpr std::size_t kTables[] = {0x2200, 0x4E68C};
  constexpr std::size_t kEquipment[] = {0x58, 0x5A, 0x5C, 0x5E, 0x60};
  if (save.size() != kModernSize) return 0;
  std::map<std::uint16_t, std::uint16_t> changes;
  for (const auto& [name, old_index] : stored) {
    const auto next = current.find(name);
    if (next == current.end() || next->second == old_index ||
        old_index > UINT16_MAX - 0x1000 || next->second > UINT16_MAX - 0x1000)
      continue;
    changes[uint16_t(0x1000 + old_index)] = uint16_t(0x1000 + next->second);
  }
  std::size_t count = 0;
  for (const std::size_t table : kTables) {
    for (std::size_t record = 0; record < kRecords; ++record) {
      for (const std::size_t field : kEquipment) {
        const std::size_t at = table + record * kStride + field;
        const std::uint16_t id = uint16_t(save[at] | uint16_t(save[at + 1]) << 8);
        const auto change = changes.find(id);
        if (change == changes.end()) continue;
        save[at] = uint8_t(change->second);
        save[at + 1] = uint8_t(change->second >> 8);
        ++count;
      }
    }
  }
  return count;
}

}  // namespace ffxii::save
