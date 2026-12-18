#pragma once

#include <cstdint>
#include <span>
#include <string>

#include "save_state.h"

namespace ffxii::save {

// Installs post-load and new-game hooks. main.cpp also assigns FileClosed to GameConfig.
void Install();
void FileClosed(const std::string& host_path, bool write_intent);

// Rolling copies of save slots in <save folder>/autosave-backups, newest `keep`
// per slot (0, the default: none). Every slot in the folder is copied before the
// session's first write, then each slot again after it is written.
void SetBackupKeep(int keep);

void RegisterMod(const std::string& id, const std::string& version,
                 std::uint32_t save_version, bool required);

// ReadMod returns false without an error when the mod has no stored state.
bool ReadMod(const std::string& id, ModState& out, std::string& error);
bool WriteMod(const std::string& id, std::span<const std::uint8_t> data,
              std::string& error);

}  // namespace ffxii::save
