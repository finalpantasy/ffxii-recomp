#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

#include "save_state.h"
#include "wasm_mods.h"

namespace {

std::vector<std::uint8_t> stored;

void WriteFile(const std::filesystem::path& path, const char* text) {
  std::ofstream out(path);
  out << text;
}

}  // namespace

int main() {
  stored.clear();
  ffxii_api api{};
  api.mod_id = "wasm-save-test";
  api.log = [](const ffxii_api*, const char* message) { std::fprintf(stderr, "%s\n", message); };
  api.save_read = [](const ffxii_api*, void* out, uint64_t capacity) -> int64_t {
    if (capacity && !out) return -1;
    if (out && capacity < stored.size()) return -1;
    if (out) std::memcpy(out, stored.data(), stored.size());
    return int64_t(stored.size());
  };
  api.save_write = [](const ffxii_api*, const void* data, uint64_t size) -> int32_t {
    if (size > ffxii::save::kMaxModState || (size && !data)) return -1;
    if (size) stored.assign(static_cast<const std::uint8_t*>(data), static_cast<const std::uint8_t*>(data) + size);
    else stored.clear();
    return 0;
  };

  const auto dir = std::filesystem::temp_directory_path() / "ffxii-wasm-save-test";
  std::filesystem::remove_all(dir);
  std::filesystem::create_directories(dir);
  WriteFile(dir / "good.wat", R"(
(module
  (import "ffxii" "save_read" (func $read (param i32 i32) (result i64)))
  (import "ffxii" "save_write" (func $write (param i32 i32) (result i32)))
  (memory (export "memory") 1)
  (func (export "ffxii_init") (result i32)
    (if (i64.ne (call $read (i32.const 0) (i32.const 0)) (i64.const 0)) (then (return (i32.const 1))))
    (i32.store8 (i32.const 16) (i32.const 65))
    (i32.store8 (i32.const 17) (i32.const 0))
    (i32.store8 (i32.const 18) (i32.const 66))
    (if (call $write (i32.const 16) (i32.const 3)) (then (return (i32.const 2))))
    (if (i64.ne (call $read (i32.const 0) (i32.const 0)) (i64.const 3)) (then (return (i32.const 3))))
    (if (i64.ne (call $read (i32.const 32) (i32.const 2)) (i64.const -1)) (then (return (i32.const 4))))
    (drop (call $read (i32.const 32) (i32.const 3)))
    (if (i32.ne (i32.load8_u (i32.const 32)) (i32.const 65)) (then (return (i32.const 5))))
    (if (i32.ne (i32.load8_u (i32.const 33)) (i32.const 0)) (then (return (i32.const 6))))
    (if (i32.ne (i32.load8_u (i32.const 34)) (i32.const 66)) (then (return (i32.const 7))))
    (i32.const 0))
  (func (export "on_load") (param i32)
    (i32.store (i32.const 40) (local.get 0))
    (drop (call $write (i32.const 40) (i32.const 4))))
  (func (export "on_save")
    (i32.store (i32.const 40) (i32.const 9))
    (drop (call $write (i32.const 40) (i32.const 4))))
  (func (export "on_new_game")
    (i32.store (i32.const 40) (i32.const 11))
    (drop (call $write (i32.const 40) (i32.const 4)))))
)");
  std::string error;
  ffxii::wasm::Options options;
  options.time_limit_ms = 1000;
  auto mod = ffxii::wasm::Load(&api, {(dir / "good.wat").string()}, options, error);
  if (!mod) {
    std::fprintf(stderr, "%s\n", error.c_str());
    return 1;
  }
  if (stored != std::vector<std::uint8_t>({65, 0, 66})) {
    std::fprintf(stderr, "WASM save data did not round trip\n");
    return 1;
  }
  ffxii::wasm::EmitSaveEvent("load", "wasm-save-test", 7);
  if (stored != std::vector<std::uint8_t>({7, 0, 0, 0})) {
    std::fprintf(stderr, "WASM on_load did not receive save_version 7\n");
    return 1;
  }
  ffxii::wasm::EmitSaveEvent("save", nullptr, 0);
  if (stored != std::vector<std::uint8_t>({9, 0, 0, 0})) {
    std::fprintf(stderr, "WASM on_save did not run\n");
    return 1;
  }
  ffxii::wasm::EmitSaveEvent("new_game", nullptr, 0);
  if (stored != std::vector<std::uint8_t>({11, 0, 0, 0})) {
    std::fprintf(stderr, "WASM on_new_game did not run\n");
    return 1;
  }

  ffxii::wasm::Unload(mod);
  WriteFile(dir / "bad.wat", R"(
(module
  (import "ffxii" "save_write" (func $write (param i32 i32) (result i32)))
  (memory (export "memory") 1)
  (func (export "ffxii_init") (result i32)
    (drop (call $write (i32.const 65530) (i32.const 10)))
    (i32.const 0)))
)");
  auto bad = ffxii::wasm::Load(&api, {(dir / "bad.wat").string()}, options, error);
  if (bad || error.find("source outside module memory") == std::string::npos) {
    std::fprintf(stderr, "out-of-bounds save write was not trapped: %s\n", error.c_str());
    return 1;
  }
  std::filesystem::remove_all(dir);
  std::puts("WebAssembly save API tests passed");
  return 0;
}
