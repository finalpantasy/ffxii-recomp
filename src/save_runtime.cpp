#include "hook_registry.h"
#include "save_runtime.h"

#include "guest_globals.h"
#include "save_remap.h"
#include "stable_ids.h"

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <map>
#include <mutex>
#include <utility>
#include <vector>

#include "runtime/log.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace ffxii {
void EmitRuntimeSaveEvents(const char* event, const char* mod_id, std::uint32_t stored_version);
namespace luau {
void EmitSaveEvent(const char* event, const char* mod_id, std::uint32_t stored_version);
}
}

namespace ffxii::save {
namespace {

namespace fs = std::filesystem;

std::mutex g_mu;
State g_state;
std::map<std::string, ModState> g_registered;
int g_slot = -1;
int g_pending_load = -1;
recomp::GuestFn g_load_original = nullptr;
recomp::GuestFn g_new_game_original = nullptr;

std::string Fold(std::string id) {
  std::transform(id.begin(), id.end(), id.begin(), [](unsigned char c) { return char(std::tolower(c)); });
  return id;
}

std::string SlotPath(int slot) {
  char name[32];
  std::snprintf(name, sizeof name, "FFXII_%03d", slot);
  return recomp::DataDir() +
         "/drive_c/Documents and Settings/Player/My Documents/My Games/FINAL FANTASY XII THE ZODIAC AGE/0/" +
         name;
}

bool ReadFile(const std::string& path, std::vector<std::uint8_t>& out) {
  std::ifstream file(fs::u8path(path), std::ios::binary);
  if (!file) return false;
  file.seekg(0, std::ios::end);
  const std::streamoff size = file.tellg();
  if (size < 0 || size > 16 * 1024 * 1024) return false;
  out.resize(size_t(size));
  file.seekg(0);
  return !size || file.read(reinterpret_cast<char*>(out.data()), size).good();
}

int FileSlot(const std::string& path) {
  const std::string name = fs::u8path(path).filename().string();
  if (name.size() != 9 || Fold(name.substr(0, 6)) != "ffxii_") return -1;
  for (size_t i = 6; i < name.size(); ++i)
    if (name[i] < '0' || name[i] > '9') return -1;
  return std::atoi(name.c_str() + 6);
}

uint32_t VanillaSize(const std::vector<std::uint8_t>& bytes) {
  if (bytes.size() < 12) return 0;
  return uint32_t(bytes[4]) | uint32_t(bytes[5]) << 8 |
         uint32_t(bytes[6]) << 16 | uint32_t(bytes[7]) << 24;
}

bool ValidVanilla(const std::vector<std::uint8_t>& bytes) {
  if (bytes.size() < 12 || std::memcmp(bytes.data(), "SAFH", 4) != 0) return false;
  const uint32_t size = VanillaSize(bytes);
  return size == 353936 || size == 321168;
}

void AddRegisteredLocked() {
  for (const auto& [id, info] : g_registered) {
    auto it = std::find_if(g_state.mods.begin(), g_state.mods.end(),
                           [&](const ModState& m) { return Fold(m.id) == id; });
    if (it == g_state.mods.end()) {
      ModState add = info;
      add.data.clear();
      g_state.mods.push_back(std::move(add));
    } else {
      it->version = info.version;
      it->save_version = info.save_version;
      it->required = info.required;
    }
  }
}

void LoadSlot(int slot) {
  std::vector<std::pair<std::string, std::uint32_t>> loaded;
  {
  std::lock_guard<std::mutex> lock(g_mu);
  g_slot = slot;
  g_state = State{};
  const std::string path = SlotPath(slot);
  std::vector<std::uint8_t> vanilla;
  if (!ReadFile(path, vanilla)) {
    std::fprintf(stderr, "[save] cannot read slot %d to bind mod state\n", slot);
    return;
  }
  std::string error;
  if (!Load(path, vanilla, g_state, error)) {
    std::fprintf(stderr, "[save] slot %d mod state not loaded: %s\n", slot, error.c_str());
    g_state = State{};
  }
  for (const ModState& stored : g_state.mods) {
    if (stored.required && !g_registered.count(Fold(stored.id)))
      std::fprintf(stderr, "[save] slot %d requires missing mod '%s'\n", slot, stored.id.c_str());
    if (const auto it = g_registered.find(Fold(stored.id));
        it != g_registered.end() && stored.save_version > it->second.save_version)
      std::fprintf(stderr, "[save] mod '%s' stored version %u is newer than installed %u\n",
                   stored.id.c_str(), stored.save_version, it->second.save_version);
  }
  AddRegisteredLocked();
  const auto current_resources = mods::StableResourceIds();
  if (!current_resources.empty()) {
    for (const auto& [name, index] : g_state.resources) {
      const auto current = current_resources.find(name);
      if (current == current_resources.end())
        std::fprintf(stderr, "[save] resource '%s' is not in the current registry\n", name.c_str());
      else if (current->second != index)
        std::fprintf(stderr, "[save] resource '%s' index changed: %u -> %u\n",
                     name.c_str(), index, current->second);
    }
  }
  if (!current_resources.empty()) {
    std::span<std::uint8_t> block(guest::kSaveBlock.Ptr(), VanillaSize(vanilla));
    const std::size_t inventory_size =
        (guest::kDataSectionVa + guest::kDataSectionSize - 0x21B7054) / sizeof(std::uint16_t);
    const std::size_t migrated = RemapKnownIds(block, g_state.resources, current_resources) +
        RemapInventory(std::span<std::uint16_t>(reinterpret_cast<std::uint16_t*>(guest::kInventoryWords.Ptr()), inventory_size),
                       g_state.resources, current_resources);
    if (migrated) {
      for (const auto& [name, index] : g_state.resources) {
        if (const auto current = current_resources.find(name);
            current != current_resources.end() && current->second != index)
          g_state.resources[name] = current->second;
      }
      std::fprintf(stderr, "[save] remapped known ids in slot %d\n", slot);
    }
  }
  for (const auto& [id, info] : g_registered) {
    const auto stored = std::find_if(g_state.mods.begin(), g_state.mods.end(),
                                     [&](const ModState& m) { return Fold(m.id) == id; });
    loaded.emplace_back(info.id, stored == g_state.mods.end() ? info.save_version : stored->save_version);
  }
  std::fprintf(stderr, "[save] slot %d: %zu mod state(s)\n", slot, g_state.mods.size());
  }
  for (const auto& [id, version] : loaded) {
    luau::EmitSaveEvent("load", id.c_str(), version);
    EmitRuntimeSaveEvents("load", id.c_str(), version);
  }
}

void LoadHook(recomp::Ctx& c) {
  int slot = -1;
  {
    std::lock_guard<std::mutex> lock(g_mu);
    slot = std::exchange(g_pending_load, -1);
  }
  if (slot >= 0) LoadSlot(slot);
  g_load_original(c);
}

void NewGameHook(recomp::Ctx& c) {
  g_new_game_original(c);
  {
    std::lock_guard<std::mutex> lock(g_mu);
    g_slot = -1;
    g_pending_load = -1;
    g_state = State{};
    AddRegisteredLocked();
  }
  std::fprintf(stderr, "[save] new game: reset mod state\n");
  luau::EmitSaveEvent("new_game", nullptr, 0);
  EmitRuntimeSaveEvents("new_game", nullptr, 0);
}

}  // namespace

void Install() {
  static bool installed = false;
  if (installed) return;
  installed = true;
  if (!::ffxii::hooks::Install(0x233C10, &LoadHook, &g_load_original, "save_runtime") || !g_load_original)
    std::fprintf(stderr, "[save] post-load hook 233C10 not installed\n");
  if (!::ffxii::hooks::Install(0x2EF5F0, &NewGameHook, &g_new_game_original, "save_runtime") || !g_new_game_original)
    std::fprintf(stderr, "[save] new-game hook 2EF5F0 not installed\n");
}

void RegisterMod(const std::string& id, const std::string& version,
                 std::uint32_t save_version, bool required) {
  std::lock_guard<std::mutex> lock(g_mu);
  const std::string folded = Fold(id);
  g_registered[folded] = ModState{id, version, save_version, required, {}};
  AddRegisteredLocked();
}

bool ReadMod(const std::string& id, ModState& out, std::string& error) {
  std::lock_guard<std::mutex> lock(g_mu);
  const std::string folded = Fold(id);
  const auto it = std::find_if(g_state.mods.begin(), g_state.mods.end(),
                               [&](const ModState& m) { return Fold(m.id) == folded; });
  if (it == g_state.mods.end()) return false;
  out = *it;
  return true;
}

bool WriteMod(const std::string& id, std::span<const std::uint8_t> data,
              std::string& error) {
  if (data.size() > kMaxModState) {
    error = "mod state exceeds 1 MiB";
    return false;
  }
  std::lock_guard<std::mutex> lock(g_mu);
  const std::string folded = Fold(id);
  const auto it = std::find_if(g_state.mods.begin(), g_state.mods.end(),
                               [&](const ModState& m) { return Fold(m.id) == folded; });
  if (it == g_state.mods.end()) {
    ModState mod;
    mod.id = id;
    if (const auto info = g_registered.find(folded); info != g_registered.end()) {
      mod.version = info->second.version;
      mod.save_version = info->second.save_version;
      mod.required = info->second.required;
    }
    mod.data.assign(data.begin(), data.end());
    g_state.mods.push_back(std::move(mod));
  } else {
    it->data.assign(data.begin(), data.end());
  }
  return true;
}

void FileClosed(const std::string& host_path, bool write_intent) {
  const int slot = FileSlot(host_path);
  if (slot < 0) {
    if (write_intent && host_path.find("FINAL FANTASY XII THE ZODIAC AGE") != std::string::npos)
      std::fprintf(stderr, "[save] written file %s\n",
                   fs::u8path(host_path).filename().string().c_str());
    return;
  }
  std::fprintf(stderr, "[save] close slot %d, write_intent %d\n", slot, int(write_intent));
  if (!write_intent) {
    std::vector<std::uint8_t> vanilla;
    if (!ReadFile(host_path, vanilla) || !ValidVanilla(vanilla)) return;
    std::fprintf(stderr, "[save] read slot %d\n", slot);
    std::lock_guard<std::mutex> lock(g_mu);
    g_pending_load = slot;
    return;
  }
  std::vector<std::uint8_t> vanilla;
  if (!ReadFile(host_path, vanilla) || !ValidVanilla(vanilla)) {
    std::fprintf(stderr, "[save] not writing mod state: invalid or incomplete slot %d\n", slot);
    return;
  }
  luau::EmitSaveEvent("save", nullptr, 0);
  EmitRuntimeSaveEvents("save", nullptr, 0);
  std::lock_guard<std::mutex> lock(g_mu);
  g_slot = slot;
  for (const auto& [name, index] : mods::StableResourceIds())
    g_state.resources.emplace(name, index);
  std::string error;
  if (!Store(host_path, vanilla, g_state, error)) {
    std::fprintf(stderr, "[save] cannot store mod state for slot %d: %s\n", slot, error.c_str());
    return;
  }
  std::fprintf(stderr, "[save] slot %d: write_intent %zu mod state(s)\n", slot, g_state.mods.size());
}

}  // namespace ffxii::save
