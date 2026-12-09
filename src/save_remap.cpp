#include "save_remap.h"

#include <vector>

namespace ffxii::save {

std::size_t RemapKnownIds(std::span<std::uint8_t> save,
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
  auto replace = [&](std::size_t at) {
    const std::uint16_t id = uint16_t(save[at] | uint16_t(save[at + 1]) << 8);
    const auto change = changes.find(id);
    if (change == changes.end()) return;
    save[at] = uint8_t(change->second);
    save[at + 1] = uint8_t(change->second >> 8);
    ++count;
  };
  for (const std::size_t table : kTables)
    for (std::size_t record = 0; record < kRecords; ++record)
      for (const std::size_t field : kEquipment)
        replace(table + record * kStride + field);

  // Inventory words: low 10 bits owned, high 6 bits equipped (save.md).
  constexpr std::size_t kInventory = 0x6948;
  auto inventory_at = [&save](std::uint16_t id) -> std::size_t {
    if (id < 0x1000) return kInventory + id * 2;
    if (id < 0x2000) return kInventory + (id - 0x1000 + 0x40) * 2;
    if (id < 0x3000) return kInventory + (id - 0x2000 + 0x1E4) * 2;
    return save.size();
  };
  const std::vector<std::uint8_t> original(save.begin(), save.end());
  for (const auto& [old_id, new_id] : changes) {
    const std::size_t from = inventory_at(old_id), to = inventory_at(new_id);
    if (from + 2 > save.size() || to + 2 > save.size()) continue;
    if (original[from] == 0 && original[from + 1] == 0) continue;
    if (original[to] != 0 || original[to + 1] != 0) continue;
    save[to] = original[from];
    save[to + 1] = original[from + 1];
    save[from] = save[from + 1] = 0;
    ++count;
  }

  // Menu order is a packed u16 id list terminated by 0xFFFF (save.md).
  struct MenuList { std::size_t offset; std::uint16_t category; };
  constexpr MenuList kMenus[] = {
      {0xBACC, 0x0000},  // items
      {0xBB4C, 0x1000},  // weapons and other gear
      {0xC5B6, 0x2000},  // loot
  };
  for (const auto& list : kMenus) {
    for (std::size_t at = list.offset; at + 2 <= save.size(); at += 2) {
      const std::uint16_t id = uint16_t(save[at] | uint16_t(save[at + 1]) << 8);
      if (id == 0xFFFF) break;
      if ((id & 0xF000) == list.category) replace(at);
    }
  }
  return count;
}

std::size_t RemapInventory(std::span<std::uint16_t> inventory,
                           const std::map<std::string, std::uint32_t>& stored,
                           const std::map<std::string, std::uint32_t>& current) {
  auto index_of = [](std::uint16_t id) -> std::size_t {
    if (id < 0x1000) return id;
    if (id < 0x2000) return id - 0x1000 + 0x40;
    if (id < 0x3000) return id - 0x2000 + 0x1E4;
    return 0;
  };
  std::size_t count = 0;
  for (const auto& [name, old_index] : stored) {
    const auto next = current.find(name);
    if (next == current.end() || next->second == old_index ||
        old_index > UINT16_MAX - 0x1000 || next->second > UINT16_MAX - 0x1000)
      continue;
    const std::size_t from = index_of(uint16_t(0x1000 + old_index));
    const std::size_t to = index_of(uint16_t(0x1000 + next->second));
    if (from >= inventory.size() || to >= inventory.size() || from == to ||
        inventory[from] == 0 || inventory[to] != 0)
      continue;
    inventory[to] = inventory[from];
    inventory[from] = 0;
    ++count;
  }
  return count;
}

}  // namespace ffxii::save
