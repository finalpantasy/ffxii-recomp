#include "save_state.h"

#include <algorithm>
#include <cctype>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <unordered_set>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

namespace ffxii::save {
namespace {

namespace fs = std::filesystem;

constexpr std::uint8_t kMagic[] = {'F', 'F', 'X', 'I', 'I', 'M', 'O', 'D'};
constexpr std::uint32_t kVersion = 2;

constexpr std::uint32_t kShaK[] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2};

uint32_t Rotate(uint32_t x, unsigned n) { return (x >> n) | (x << (32 - n)); }

void ShaBlock(std::array<std::uint32_t, 8>& h, const std::uint8_t* block) {
  uint32_t w[64];
  for (size_t i = 0; i < 16; ++i) {
    w[i] = uint32_t(block[i * 4]) << 24 | uint32_t(block[i * 4 + 1]) << 16 |
           uint32_t(block[i * 4 + 2]) << 8 | block[i * 4 + 3];
  }
  for (size_t i = 16; i < 64; ++i) {
    const uint32_t s0 = Rotate(w[i - 15], 7) ^ Rotate(w[i - 15], 18) ^ (w[i - 15] >> 3);
    const uint32_t s1 = Rotate(w[i - 2], 17) ^ Rotate(w[i - 2], 19) ^ (w[i - 2] >> 10);
    w[i] = w[i - 16] + s0 + w[i - 7] + s1;
  }
  uint32_t a = h[0], b = h[1], c = h[2], d = h[3];
  uint32_t e = h[4], f = h[5], g = h[6], hh = h[7];
  for (size_t i = 0; i < 64; ++i) {
    const uint32_t s1 = Rotate(e, 6) ^ Rotate(e, 11) ^ Rotate(e, 25);
    const uint32_t t1 = hh + s1 + ((e & f) ^ (~e & g)) + kShaK[i] + w[i];
    const uint32_t s0 = Rotate(a, 2) ^ Rotate(a, 13) ^ Rotate(a, 22);
    const uint32_t t2 = s0 + ((a & b) ^ (a & c) ^ (b & c));
    hh = g; g = f; f = e; e = d + t1;
    d = c; c = b; b = a; a = t1 + t2;
  }
  size_t i = 0;
  for (const uint32_t v : {a, b, c, d, e, f, g, hh}) h[i++] += v;
}

void Put16(std::vector<std::uint8_t>& out, uint16_t v) {
  out.push_back(uint8_t(v));
  out.push_back(uint8_t(v >> 8));
}

void Put32(std::vector<std::uint8_t>& out, uint32_t v) {
  for (size_t i = 0; i < 4; ++i) out.push_back(uint8_t(v >> (i * 8)));
}

bool ReadBytes(std::span<const std::uint8_t> in, std::size_t& at, void* out, std::size_t n) {
  if (at > in.size() || n > in.size() - at) return false;
  std::memcpy(out, in.data() + at, n);
  at += n;
  return true;
}

uint16_t Get16(std::span<const std::uint8_t> in, std::size_t& at, bool& ok) {
  uint8_t b[2];
  if (!ReadBytes(in, at, b, 2)) {
    ok = false;
    return 0;
  }
  return uint16_t(b[0] | uint16_t(b[1]) << 8);
}

uint32_t Get32(std::span<const std::uint8_t> in, std::size_t& at, bool& ok) {
  uint8_t b[4];
  if (!ReadBytes(in, at, b, 4)) {
    ok = false;
    return 0;
  }
  return uint32_t(b[0]) | uint32_t(b[1]) << 8 | uint32_t(b[2]) << 16 | uint32_t(b[3]) << 24;
}

bool ReadString(std::span<const std::uint8_t> in, std::size_t& at, std::size_t n,
                std::string& out, bool& ok) {
  if (at > in.size() || n > in.size() - at) {
    ok = false;
    return false;
  }
  out.assign(reinterpret_cast<const char*>(in.data() + at), n);
  at += n;
  return true;
}

bool ReplacePath(const fs::path& from, const fs::path& to, std::string& error) {
#ifdef _WIN32
  if (MoveFileExW(from.wstring().c_str(), to.wstring().c_str(),
                  MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH))
    return true;
  error = "cannot replace save-state sidecar (Windows error " + std::to_string(GetLastError()) + ")";
  return false;
#else
  std::error_code ec;
  fs::rename(from, to, ec);
  if (!ec) return true;
  error = "cannot replace save-state sidecar: " + ec.message();
  return false;
#endif
}

std::mutex g_file_mu;

}  // namespace

std::array<std::uint8_t, 32> SaveHash(std::span<const std::uint8_t> vanilla) {
  std::array<std::uint32_t, 8> h{0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                                 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
  std::size_t at = 0;
  while (vanilla.size() - at >= 64) {
    ShaBlock(h, vanilla.data() + at);
    at += 64;
  }
  std::array<std::uint8_t, 128> tail{};
  const std::size_t remaining = vanilla.size() - at;
  if (remaining) std::memcpy(tail.data(), vanilla.data() + at, remaining);
  tail[remaining] = 0x80;
  const std::uint64_t bits = uint64_t(vanilla.size()) * 8;
  const std::size_t length_at = remaining < 56 ? 56 : 120;
  for (size_t i = 0; i < 8; ++i) tail[length_at + i] = uint8_t(bits >> ((7 - i) * 8));
  ShaBlock(h, tail.data());
  if (length_at == 120) ShaBlock(h, tail.data() + 64);
  std::array<std::uint8_t, 32> out{};
  for (size_t i = 0; i < h.size(); ++i) {
    out[i * 4] = uint8_t(h[i] >> 24);
    out[i * 4 + 1] = uint8_t(h[i] >> 16);
    out[i * 4 + 2] = uint8_t(h[i] >> 8);
    out[i * 4 + 3] = uint8_t(h[i]);
  }
  return out;
}

bool Encode(const State& state, std::vector<std::uint8_t>& out, std::string& error) {
  std::vector<const ModState*> mods;
  std::unordered_set<std::string> ids;
  for (const ModState& mod : state.mods) {
    if (mod.id.empty() || mod.id.size() > UINT16_MAX || mod.version.size() > UINT16_MAX) {
      error = "mod id or version is empty or too long";
      return false;
    }
    std::string id = mod.id;
    std::transform(id.begin(), id.end(), id.begin(), [](unsigned char c) { return char(std::tolower(c)); });
    if (!ids.insert(id).second) {
      error = "duplicate mod id: " + mod.id;
      return false;
    }
    if (mod.data.size() > kMaxModState) {
      error = "mod state exceeds 1 MiB: " + mod.id;
      return false;
    }
    mods.push_back(&mod);
  }
  std::sort(mods.begin(), mods.end(), [](const ModState* a, const ModState* b) { return a->id < b->id; });
  out.clear();
  out.insert(out.end(), std::begin(kMagic), std::end(kMagic));
  Put32(out, kVersion);
  out.insert(out.end(), state.save_hash.begin(), state.save_hash.end());
  Put32(out, uint32_t(mods.size()));
  for (const ModState* mod : mods) {
    Put16(out, uint16_t(mod->id.size()));
    Put16(out, uint16_t(mod->version.size()));
    Put32(out, mod->save_version);
    Put32(out, mod->required ? 1u : 0u);
    Put32(out, uint32_t(mod->data.size()));
    out.insert(out.end(), mod->id.begin(), mod->id.end());
    out.insert(out.end(), mod->version.begin(), mod->version.end());
    out.insert(out.end(), mod->data.begin(), mod->data.end());
    if (out.size() > kMaxSidecar) {
      error = "save-state sidecar exceeds 64 MiB";
      return false;
    }
  }
  Put32(out, uint32_t(state.resources.size()));
  for (const auto& [name, index] : state.resources) {
    if (name.empty() || name.size() > UINT16_MAX) {
      error = "resource id is empty or too long";
      return false;
    }
    Put16(out, uint16_t(name.size()));
    Put32(out, index);
    out.insert(out.end(), name.begin(), name.end());
  }
  if (out.size() > kMaxSidecar) {
    error = "save-state sidecar exceeds 64 MiB";
    return false;
  }
  return true;
}

bool Decode(std::span<const std::uint8_t> bytes, State& out, std::string& error) {
  State parsed;
  std::size_t at = 0;
  bool ok = true;
  if (bytes.size() < 48 || bytes.size() > kMaxSidecar) {
    error = "truncated save-state sidecar";
    return false;
  }
  uint8_t magic[8];
  if (!ReadBytes(bytes, at, magic, 8) || std::memcmp(magic, kMagic, 8) != 0) {
    error = "bad save-state sidecar magic";
    return false;
  }
  const uint32_t version = Get32(bytes, at, ok);
  if (version == 0 || version > kVersion) {
    error = "unsupported save-state sidecar version";
    return false;
  }
  if (!ReadBytes(bytes, at, parsed.save_hash.data(), parsed.save_hash.size())) ok = false;
  const uint32_t count = Get32(bytes, at, ok);
  if (!ok) {
    error = "truncated save-state sidecar";
    return false;
  }
  std::unordered_set<std::string> ids;
  for (uint32_t i = 0; i < count; ++i) {
    ModState mod;
    const uint16_t id_size = Get16(bytes, at, ok);
    const uint16_t version_size = Get16(bytes, at, ok);
    mod.save_version = Get32(bytes, at, ok);
    mod.required = Get32(bytes, at, ok) != 0;
    const uint32_t data_size = Get32(bytes, at, ok);
    if (!ok || data_size > kMaxModState) {
      error = "invalid mod-state size";
      return false;
    }
    std::string id;
    if (!ReadString(bytes, at, id_size, id, ok) || id.size() != id_size || id.empty() ||
        !ReadString(bytes, at, version_size, mod.version, ok) || mod.version.size() != version_size) {
      error = "invalid mod id or version";
      return false;
    }
    mod.id = std::move(id);
    std::string folded = mod.id;
    std::transform(folded.begin(), folded.end(), folded.begin(), [](unsigned char c) { return char(std::tolower(c)); });
    if (!ids.insert(folded).second) {
      error = "duplicate mod id: " + mod.id;
      return false;
    }
    if (at > bytes.size() || data_size > bytes.size() - at) {
      error = "truncated mod state";
      return false;
    }
    mod.data.assign(bytes.begin() + at, bytes.begin() + at + data_size);
    at += data_size;
    parsed.mods.push_back(std::move(mod));
  }
  if (version >= 2) {
    const uint32_t count = Get32(bytes, at, ok);
    if (!ok) {
      error = "truncated resource-id table";
      return false;
    }
    for (uint32_t i = 0; i < count; ++i) {
      const uint16_t size = Get16(bytes, at, ok);
      const uint32_t index = Get32(bytes, at, ok);
      std::string name;
      if (!ok || !ReadString(bytes, at, size, name, ok) || name.empty()) {
        error = "invalid resource-id entry";
        return false;
      }
      if (!parsed.resources.emplace(std::move(name), index).second) {
        error = "duplicate resource id in save-state sidecar";
        return false;
      }
    }
  }
  if (at != bytes.size()) {
    error = "trailing bytes in save-state sidecar";
    return false;
  }
  out = std::move(parsed);
  return true;
}

bool Load(const std::string& slot, std::span<const std::uint8_t> vanilla,
          State& out, std::string& error) {
  std::lock_guard<std::mutex> lock(g_file_mu);
  out = State{};
  out.save_hash = SaveHash(vanilla);
  const fs::path path = fs::u8path(slot + ".mods");
  std::error_code ec;
  if (!fs::is_regular_file(path, ec)) return true;
  std::ifstream file(path, std::ios::binary);
  file.seekg(0, std::ios::end);
  const std::streamoff size = file.tellg();
  if (size < 0 || uint64_t(size) > kMaxSidecar) {
    error = "save-state sidecar is too large or unreadable";
    return false;
  }
  std::vector<std::uint8_t> bytes(static_cast<size_t>(size));
  file.seekg(0);
  if (size && !file.read(reinterpret_cast<char*>(bytes.data()), size)) {
    error = "cannot read save-state sidecar";
    return false;
  }
  file.close();
  State stored;
  if (!Decode(bytes, stored, error)) return false;
  if (stored.save_hash == out.save_hash) {
    out = std::move(stored);
    return true;
  }
  if (!ReplacePath(path, fs::u8path(slot + ".mods.orphan"), error)) return false;
  return true;
}

bool Store(const std::string& slot, std::span<const std::uint8_t> vanilla,
           const State& state, std::string& error) {
  std::lock_guard<std::mutex> lock(g_file_mu);
  State current = state;
  current.save_hash = SaveHash(vanilla);
  std::vector<std::uint8_t> bytes;
  if (!Encode(current, bytes, error)) return false;
  const fs::path path = fs::u8path(slot + ".mods");
  const fs::path temporary = fs::u8path(slot + ".mods.tmp");
  const fs::path backup = fs::u8path(slot + ".mods.bak");
  std::error_code ec;
  if (!path.parent_path().empty()) fs::create_directories(path.parent_path(), ec);
  if (ec) {
    error = "cannot create save folder: " + ec.message();
    return false;
  }
  {
    std::ofstream file(temporary, std::ios::binary | std::ios::trunc);
    if (!bytes.empty()) file.write(reinterpret_cast<const char*>(bytes.data()), bytes.size());
    file.flush();
    if (!file) {
      error = "cannot write save-state sidecar";
      return false;
    }
  }
  if (fs::is_regular_file(path, ec)) {
    fs::copy_file(path, backup, fs::copy_options::overwrite_existing, ec);
    if (ec) {
      error = "cannot back up save-state sidecar: " + ec.message();
      fs::remove(temporary, ec);
      return false;
    }
  }
  if (!ReplacePath(temporary, path, error)) return false;
  return true;
}

}  // namespace ffxii::save
