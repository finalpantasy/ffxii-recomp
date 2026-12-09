#include "save_state.h"

#include "save_remap.h"

#include <chrono>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <vector>

namespace fs = std::filesystem;
using namespace ffxii::save;

namespace {

void Expect(bool condition, const char* message) {
  if (!condition) throw std::runtime_error(message);
}

std::vector<std::uint8_t> Bytes(std::initializer_list<int> values) {
  std::vector<std::uint8_t> out;
  for (int value : values) out.push_back(std::uint8_t(value));
  return out;
}

std::vector<std::uint8_t> Text(const std::string& value) {
  return std::vector<std::uint8_t>(value.begin(), value.end());
}

std::vector<std::uint8_t> ReadFile(const fs::path& path) {
  std::ifstream file(path, std::ios::binary);
  return std::vector<std::uint8_t>(std::istreambuf_iterator<char>(file), {});
}

struct Temporary {
  fs::path path = fs::temp_directory_path() /
                  ("ffxii-save-state-" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
  ~Temporary() { std::filesystem::remove_all(path); }
};

void HashAndRoundTrip() {
  const std::string abc_hex = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
  const auto abc = SaveHash(Text("abc"));
  for (std::size_t i = 0; i < 32; ++i) {
    const std::string byte = abc_hex.substr(i * 2, 2);
    Expect(abc[i] == std::stoul(byte, nullptr, 16), "SHA-256 abc vector");
  }
  const auto empty = SaveHash({});
  Expect(empty[0] == 0xe3 && empty[1] == 0xb0 && empty[2] == 0xc4 && empty[3] == 0x42,
         "SHA-256 empty vector");

  State state;
  state.save_hash = abc;
  state.mods = {{"zeta", "2.0", 7, true, Bytes({0, 1, 2, 255})},
                {"alpha", "", 0, false, {}}};
  state.resources = {{"battle|p 13 |mod.item", 557}, {"other|r |mod.skill", 42}};
  std::vector<std::uint8_t> encoded;
  std::string error;
  Expect(Encode(state, encoded, error), error.c_str());
  State decoded;
  Expect(Decode(encoded, decoded, error), error.c_str());
  Expect(decoded.save_hash == abc, "save hash round trip");
  Expect(decoded.mods.size() == 2, "mod count round trip");
  Expect(decoded.mods[0].id == "alpha" && decoded.mods[1].id == "zeta", "deterministic ordering");
  Expect(decoded.mods[1].save_version == 7 && decoded.mods[1].required &&
             decoded.mods[1].data == Bytes({0, 1, 2, 255}),
         "binary mod data round trip");
  Expect(decoded.resources == state.resources, "resource-id map round trip");

  State legacy;
  legacy.mods = {{"alpha", "1", 0, false, {}}};
  std::vector<std::uint8_t> old_encoded;
  Expect(Encode(legacy, old_encoded, error), error.c_str());
  old_encoded[8] = 1;
  old_encoded.resize(old_encoded.size() - 4);
  Expect(Decode(old_encoded, decoded, error) && decoded.mods.size() == 1 && decoded.resources.empty(),
         "version 1 sidecar remains readable");

  auto trailing = encoded;
  trailing.push_back(0);
  Expect(!Decode(trailing, decoded, error), "trailing data rejected");
  encoded.pop_back();
  Expect(!Decode(encoded, decoded, error), "truncation rejected");

  State duplicate;
  duplicate.mods = {{"Same", "1", 0, false, {}}, {"same", "2", 0, false, {}}};
  Expect(!Encode(duplicate, encoded, error), "case-insensitive duplicate rejected");

  State oversized;
  oversized.mods = {{"large", "1", 0, false, std::vector<std::uint8_t>(kMaxModState + 1)}};
  Expect(!Encode(oversized, encoded, error), "oversized mod state rejected");
}

void FileLifecycle() {
  Temporary temporary;
  const std::string slot = (temporary.path / "FFXII_001").string();
  const auto vanilla = Text("first vanilla save");
  State state;
  state.mods = {{"quest", "1.2", 3, true, Bytes({9, 8, 7})}};
  std::string error;

  State loaded;
  Expect(Load(slot, vanilla, loaded, error) && loaded.mods.empty(), "missing sidecar is empty");
  Expect(Store(slot, vanilla, state, error), error.c_str());
  Expect(Load(slot, vanilla, loaded, error), error.c_str());
  Expect(loaded.mods.size() == 1 && loaded.mods[0].data == Bytes({9, 8, 7}),
         "stored mod state loads");

  state.mods[0].data = Bytes({4});
  Expect(Store(slot, vanilla, state, error), error.c_str());
  State backup;
  Expect(Decode(ReadFile(slot + ".mods.bak"), backup, error), "backup decodes");
  Expect(backup.mods[0].data == Bytes({9, 8, 7}), "backup holds previous complete state");

  const auto changed = Text("retail replaced this save");
  if (!Load(slot, changed, loaded, error)) throw std::runtime_error(error);
  Expect(loaded.mods.empty(), "hash mismatch starts empty");
  State orphan;
  Expect(Decode(ReadFile(slot + ".mods.orphan"), orphan, error), "orphan decodes");
  Expect(orphan.mods[0].data == Bytes({4}), "orphan preserves old mod state");
  Expect(orphan.save_hash == SaveHash(vanilla), "orphan retains original binding");

  std::ofstream(slot + ".mods", std::ios::binary | std::ios::trunc) << "bad";
  Expect(!Load(slot, vanilla, loaded, error), "malformed sidecar rejected");
}

void ResourceRemapping() {
  std::vector<std::uint8_t> save(353936, 0);
  const auto put = [&](std::size_t at, std::uint16_t value) {
    save[at] = std::uint8_t(value);
    save[at + 1] = std::uint8_t(value >> 8);
  };
  const std::size_t first = 0x2200 + 0x58;
  const std::size_t second = 0x4E68C + 39 * 0x1C8 + 0x60;
  put(first, 0x122D);
  put(second, 0x122D);
  put(first + 2, 0x1001);
  const std::size_t inventory = 0x6948 + (0x122D - 0x1000 + 0x40) * 2;
  put(inventory, 0x122D | 0xA800);
  put(0xBB4C, 0x122D);
  put(0xBB4C + 2, 0x1001);
  put(0xBB4C + 4, 0xFFFF);
  put(0xBB4C + 6, 0x122D);
  const std::map<std::string, std::uint32_t> stored{{"battle|p 13 |mod.item", 557}};
  const std::map<std::string, std::uint32_t> current{{"battle|p 13 |mod.item", 558}};
  const std::size_t changed = RemapKnownIds(save, stored, current);
  if (changed != 3)
    std::printf("changed %zu, inventory %04X at %zX\n", changed,
                unsigned(save[inventory] | save[inventory + 1] << 8), inventory);
  Expect(changed == 4, "equipment, inventory and menu order remap");
  Expect((save[first] | save[first + 1] << 8) == 0x122E, "first table remapped");
  Expect((save[second] | save[second + 1] << 8) == 0x122E, "second table remapped");
  Expect((save[first + 2] | save[first + 3] << 8) == 0x1001, "unrelated item unchanged");
  const std::size_t migrated = 0x6948 + (0x122E - 0x1000 + 0x40) * 2;
  Expect(save[inventory] == 0 && save[inventory + 1] == 0, "old inventory slot cleared");
  Expect((save[migrated] | save[migrated + 1] << 8) == (0x122D | 0xA800),
         "packed inventory word moves unchanged to the new id");
  Expect((save[0xBB4C] | save[0xBB4C + 1] << 8) == 0x122E, "menu order remapped");
  Expect((save[0xBB4C + 2] | save[0xBB4C + 3] << 8) == 0x1001, "other menu entries unchanged");
  Expect((save[0xBB4C + 6] | save[0xBB4C + 7] << 8) == 0x122D,
         "bytes after the menu terminator are untouched");
  Expect(RemapKnownIds(save, stored, current) == 0, "remap is idempotent");
  Expect(RemapKnownIds(save, stored, {}) == 0, "missing current mapping is preserved");
  std::vector<std::uint16_t> live(0x400, 0);
  live[0x122D - 0x1000 + 0x40] = 0x122D | 0xA800;
  Expect(RemapInventory(live, stored, current) == 1, "live inventory migrated");
  Expect(live[0x122D - 0x1000 + 0x40] == 0, "live old inventory slot cleared");
  Expect(live[0x122E - 0x1000 + 0x40] == (0x122D | 0xA800),
         "live packed inventory word preserved");
  std::vector<std::uint8_t> older(321168, 0);
  Expect(RemapKnownIds(older, stored, current) == 0, "older layout refused");
}

}  // namespace

int main() {
  try {
    HashAndRoundTrip();
    FileLifecycle();
    ResourceRemapping();
    std::cout << "save state: 3 test groups passed\n";
    return 0;
  } catch (const std::exception& error) {
    std::cerr << "save state test failed: " << error.what() << '\n';
    return 1;
  }
}
