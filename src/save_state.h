#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <map>
#include <span>
#include <string>
#include <vector>

namespace ffxii::save {

inline constexpr std::size_t kMaxModState = 1024 * 1024;
inline constexpr std::size_t kMaxSidecar = 64 * 1024 * 1024;

struct ModState {
  std::string id;
  std::string version;
  std::uint32_t save_version = 0;
  bool required = false;
  std::vector<std::uint8_t> data;
};

struct State {
  std::array<std::uint8_t, 32> save_hash{};
  std::vector<ModState> mods;
  std::map<std::string, std::uint32_t> resources;  // scoped stable id -> absolute index
};

std::array<std::uint8_t, 32> SaveHash(std::span<const std::uint8_t> vanilla);

bool Encode(const State& state, std::vector<std::uint8_t>& out, std::string& error);
bool Decode(std::span<const std::uint8_t> bytes, State& out, std::string& error);

// A missing sidecar is an empty state, not an error. A hash mismatch moves the
// old sidecar to .mods.orphan before returning an empty state.
bool Load(const std::string& slot, std::span<const std::uint8_t> vanilla,
          State& out, std::string& error);

// Writes <slot>.mods through <slot>.mods.tmp, preserving the previous complete
// sidecar as .mods.bak before replacing it.
bool Store(const std::string& slot, std::span<const std::uint8_t> vanilla,
           const State& state, std::string& error);

}  // namespace ffxii::save
