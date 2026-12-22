// Luau script mods (luau_mods.h).

#include "luau_mods.h"

#include "hook_prof.h"
#include "hud.h"

#include "hook_prof.h"
#include "save_state.h"

#include <algorithm>
#include <array>
#include <vector>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <map>
#include <mutex>
#include <new>
#include <type_traits>
#include <utility>

#include "lua.h"
#include "luacode.h"
#include "luacodegen.h"
#include "lualib.h"

namespace ffxii::luau {

// Optional guest range check for ffxii.read_*/write_* (native build:
// committed pages, writable for writes). Null: no check (the mod lab arena).
bool (*g_range_ok)(uint64_t va, uint64_t len, bool write) = nullptr;
void SetRangeCheck(bool (*ok)(uint64_t, uint64_t, bool)) { g_range_ok = ok; }

namespace {

constexpr int kCpuTag = 1;
constexpr size_t kSlots = 512;  // script hooks across all mods

const char* const kRegNames[FFXII_REG_COUNT] = {"rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi",
                                                "r8",  "r9",  "r10", "r11", "r12", "r13", "r14", "r15"};

uint64_t ToU64(double d) {
  if (!(d == d)) return 0;
  if (d < 0) return d <= -9223372036854775808.0 ? uint64_t(INT64_MIN) : uint64_t(int64_t(d));
  if (d >= 18446744073709551615.0) return UINT64_MAX;
  return uint64_t(d);
}

// The cpu userdata: valid only while its hook runs.
struct CpuUd {
  ffxii_cpu* cpu = nullptr;
  ffxii_fn original = nullptr;
  bool finished = false;  // original(cpu) or ffxii.ret(cpu) happened
};

}  // namespace

class Mod {
 public:
  const ffxii_api* api = nullptr;
  lua_State* L = nullptr;
  std::recursive_mutex mu;
  CpuUd* cpu = nullptr;  // the one cpu userdata, reused by every call
  // What every hook call needs sits on the stack of L, which never runs
  // code after loading, so its slots are absolute: 1 the cpu userdata,
  // 2 the original() function, 3 and up each hook's script function. Calls
  // copy them to H and run there; copying a slot is cheaper than a registry
  // read. (On H itself a nested hook call would see the slots of the C
  // function it was entered from, since stack indexes are frame-relative.)
  lua_State* H = nullptr;
  int fixed = 0;  // L's stack height
  std::vector<size_t> slots;
  bool warned = false;
  bool loading = false;
  std::atomic<bool> dead{false};  // Unload ran: hook calls pass straight to the original
  // Eval: E is the sandboxed thread whose globals every eval chunk shares
  // (0 until the first Eval); capture collects print/ffxii.log lines while
  // an Eval runs.
  lua_State* E = nullptr;
  std::string* capture = nullptr;
  int new_game_ref = -1;
  int load_ref = -1;
  int save_ref = -1;
  int setting_ref = -1;  // ffxii.mod.on_change
  int unload_ref = -1;   // ffxii.mod.on_unload

  void Log(const std::string& s) const {
    if (capture) {
      capture->append(s);
      capture->push_back('\n');
    }
    api->log(api, s.c_str());
  }
};

namespace {

struct Slot {
  std::atomic<Mod*> mod{nullptr};
  int fn_idx = 0;  // the hook function's slot on Mod::H
  // After the owner unloads: the hook stays in its chain and passes calls on, and the next load
  // of the same mod id reuses the slot for the same VA (hook chains cannot shrink).
  bool retired = false;
  std::string owner;
  uint64_t va = 0;
  ffxii_fn original = nullptr;
  ffxii::hooks::Prof* prof = nullptr;  // hook profiler counter
};
std::array<Slot, kSlots> g_slots;
std::mutex g_slots_mu;
// Every loaded mod stays alive until Unload: its hooks may be installed
// even when a later script of the same mod failed.
std::vector<std::shared_ptr<Mod>> g_alive;
std::mutex g_alive_mu;
// Unloaded mods: a hook call that raced the unload may still hold the pointer.
std::vector<std::shared_ptr<Mod>> g_graveyard;
SaveRead g_save_read;
SaveWrite g_save_write;
SettingRead g_setting_read;
ModSettingRead g_mod_setting_read;
ModSettingWrite g_mod_setting_write;
NoticeFn g_notice;
HostUi g_ui;

// One mod at a time holds the pad and keys (ffxii.input.capture). The hold counts as busy for a
// moment after it ends, so the press that closed one screen does not open another.
std::mutex g_hold_mu;
const void* g_holder = nullptr;
const void* g_last_holder = nullptr;
std::chrono::steady_clock::time_point g_hold_end{};

bool HeldByOther(const void* who) {  // g_hold_mu held
  if (g_holder) return g_holder != who;
  return g_last_holder && g_last_holder != who &&
         std::chrono::steady_clock::now() - g_hold_end < std::chrono::milliseconds(300);
}

bool Hold(const void* who, bool on) {
  std::lock_guard<std::mutex> lock(g_hold_mu);
  if (on) {
    if (HeldByOther(who)) return false;
    g_holder = who;
  } else {
    if (g_holder != who) return true;  // not ours: leave the other screen's hold alone
    g_holder = nullptr;
    g_last_holder = who;
    g_hold_end = std::chrono::steady_clock::now();
  }
  if (g_ui.capture) g_ui.capture(on);
  return true;
}
SettingWrite g_setting_write;

Mod* ModOf(lua_State* L) { return static_cast<Mod*>(lua_callbacks(L)->userdata); }

CpuUd* CheckCpu(lua_State* L, int idx) {
  void* p = lua_touserdatatagged(L, idx, kCpuTag);
  if (!p) luaL_typeerror(L, idx, "cpu");
  CpuUd* u = static_cast<CpuUd*>(p);
  if (!u->cpu) luaL_error(L, "cpu used outside its hook");
  return u;
}

// One hook call: runs the script function with (cpu, original).
void Invoke(size_t i, ffxii_cpu* raw) {
  Slot& s = g_slots[i];
  ffxii::hooks::ProfScope prof(s.prof);
  Mod* m = s.mod.load(std::memory_order_acquire);
  if (!m) {
    s.original(raw);
    return;
  }
  std::unique_lock<std::recursive_mutex> lock(m->mu);
  if (m->dead) {
    lock.unlock();
    s.original(raw);
    return;
  }
  CpuUd* u = m->cpu;
  const CpuUd saved = *u;
  u->cpu = raw;
  u->original = s.original;
  u->finished = false;
  lua_State* L = m->H;
  lua_xpush(m->L, L, s.fn_idx);
  lua_xpush(m->L, L, 1);
  lua_xpush(m->L, L, 2);
  // The first four integer arguments, so reading them costs no C call.
  const ffxii_api* a = m->api;
  lua_pushnumber(L, double(a->reg(raw, FFXII_RCX)));
  lua_pushnumber(L, double(a->reg(raw, FFXII_RDX)));
  lua_pushnumber(L, double(a->reg(raw, FFXII_R8)));
  lua_pushnumber(L, double(a->reg(raw, FFXII_R9)));
  if (lua_pcall(L, 6, 0, 0) != LUA_OK) {
    m->Log(std::string("hook error: ") + (lua_tostring(L, -1) ? lua_tostring(L, -1) : "?"));
    lua_pop(L, 1);
  } else if (!u->finished && !m->warned) {
    m->warned = true;
    m->Log("a hook returned without original(cpu) or ffxii.ret(cpu); the original ran");
  }
  const bool finished = u->finished;
  *u = saved;
  if (!finished) {
    ffxii::hooks::OrigScope os;
    s.original(raw);
  }
}

template <size_t... I>
constexpr std::array<ffxii_fn, sizeof...(I)> MakeThunks(std::index_sequence<I...>) {
  return {{[](ffxii_cpu* c) { Invoke(I, c); }...}};
}
const std::array<ffxii_fn, kSlots> kThunks = MakeThunks(std::make_index_sequence<kSlots>{});

int16_t Atom(lua_State*, const char* s, size_t l) {
  if (l < 2 || l > 3) return -1;
  for (int r = 0; r < FFXII_REG_COUNT; r++)
    if (std::strlen(kRegNames[r]) == l && std::memcmp(kRegNames[r], s, l) == 0) return int16_t(r);
  return -1;
}

int CpuIndex(lua_State* L) {
  CpuUd* u = CheckCpu(L, 1);
  int atom = -1;
  const char* k = lua_tostringatom(L, 2, &atom);
  if (atom < 0 || atom >= FFXII_REG_COUNT) luaL_error(L, "cpu has no field '%s'", k ? k : "?");
  lua_pushnumber(L, double(ModOf(L)->api->reg(u->cpu, atom)));
  return 1;
}

int CpuNewIndex(lua_State* L) {
  CpuUd* u = CheckCpu(L, 1);
  int atom = -1;
  const char* k = lua_tostringatom(L, 2, &atom);
  if (atom < 0 || atom >= FFXII_REG_COUNT) luaL_error(L, "cpu has no register '%s'", k ? k : "?");
  ModOf(L)->api->set_reg(u->cpu, atom, ToU64(luaL_checknumber(L, 3)));
  return 0;
}

int Original(lua_State* L) {
  CpuUd* u = CheckCpu(L, 1);
  if (u->finished) luaL_error(L, "original(cpu) or ffxii.ret(cpu) already ran in this call");
  u->finished = true;
  ffxii_fn fn = u->original;
  ffxii_cpu* raw = u->cpu;
  ffxii::hooks::OrigScope os;
  fn(raw);
  return 0;
}

int Ret(lua_State* L) {
  CpuUd* u = CheckCpu(L, 1);
  if (u->finished) luaL_error(L, "original(cpu) or ffxii.ret(cpu) already ran in this call");
  u->finished = true;
  ModOf(L)->api->ret(u->cpu);
  return 0;
}

int Hook(lua_State* L) {
  Mod* m = ModOf(L);
  const uint64_t va = ToU64(luaL_checknumber(L, 1));
  luaL_checktype(L, 2, LUA_TFUNCTION);
  const std::string owner = m->api->mod_id ? m->api->mod_id : "";
  size_t i = kSlots;
  bool reused = false;
  {
    std::lock_guard<std::mutex> lock(g_slots_mu);
    for (size_t k = 0; k < kSlots && i == kSlots; k++)
      if (!g_slots[k].mod.load() && g_slots[k].retired && g_slots[k].va == va && g_slots[k].owner == owner) {
        i = k;
        reused = true;
      }
    for (size_t k = 0; k < kSlots && i == kSlots; k++)
      if (!g_slots[k].mod.load() && !g_slots[k].retired) i = k;
    if (i != kSlots) g_slots[i].mod.store(m);
  }
  if (i == kSlots) luaL_error(L, "too many script hooks (%d)", int(kSlots));
  Slot& s = g_slots[i];
  if (lua_gettop(m->L) != m->fixed || !lua_checkstack(m->L, 2)) {
    s.mod.store(nullptr);
    luaL_error(L, "ffxii.hook can only be called while the script loads");
  }
  lua_xpush(L, m->L, 2);
  s.fn_idx = ++m->fixed;
  if (reused) {
    s.retired = false;
    ffxii::hooks::Revive(va, owner, "luau");
    m->slots.push_back(i);
    lua_pushboolean(L, 1);
    return 1;
  }
  s.owner = owner;
  s.va = va;
  s.prof = ffxii::hooks::ProfSlot(va, "luau");
  const ffxii_api* api = m->api;
  const int rc = api->hook_from ? api->hook_from(api, "luau", va, kThunks[i], &s.original)
                                : api->hook(va, kThunks[i], &s.original);
  if (rc != 0) {
    lua_pop(m->L, 1);
    m->fixed--;
    s.mod.store(nullptr);
    s.owner.clear();
    s.va = 0;
    char line[96];
    std::snprintf(line, sizeof line, "hook %08llX refused (not a lifted function entry)",
                  static_cast<unsigned long long>(va));
    m->Log(line);
    lua_pushboolean(L, 0);
    return 1;
  }
  m->slots.push_back(i);
  lua_pushboolean(L, 1);
  return 1;
}

int Arg(lua_State* L) {
  CpuUd* u = CheckCpu(L, 1);
  const int i = luaL_checkinteger(L, 2);
  const ffxii_api* a = ModOf(L)->api;
  static constexpr int kRegs[4] = {FFXII_RCX, FFXII_RDX, FFXII_R8, FFXII_R9};
  uint64_t v;
  if (i >= 0 && i < 4) {
    v = a->reg(u->cpu, kRegs[i]);
  } else if (i >= 4) {
    std::memcpy(&v, a->guest_ptr(a->reg(u->cpu, FFXII_RSP) + 8 + 8 * uint64_t(i)), 8);
  } else {
    luaL_argerror(L, 2, "argument index below 0");
  }
  lua_pushnumber(L, double(v));
  return 1;
}

int XmmF32(lua_State* L) {
  CpuUd* u = CheckCpu(L, 1);
  const int i = luaL_checkinteger(L, 2);
  if (i < 0 || i > 15) luaL_argerror(L, 2, "xmm index 0-15");
  uint8_t b[16];
  ModOf(L)->api->xmm(u->cpu, i, b);
  float f;
  std::memcpy(&f, b, 4);
  lua_pushnumber(L, f);
  return 1;
}

int SetXmmF32(lua_State* L) {
  CpuUd* u = CheckCpu(L, 1);
  const int i = luaL_checkinteger(L, 2);
  if (i < 0 || i > 15) luaL_argerror(L, 2, "xmm index 0-15");
  const float f = float(luaL_checknumber(L, 3));
  const ffxii_api* a = ModOf(L)->api;
  uint8_t b[16];
  a->xmm(u->cpu, i, b);
  std::memcpy(b, &f, 4);
  a->set_xmm(u->cpu, i, b);
  return 0;
}

int Call(lua_State* L) {
  CpuUd* u = CheckCpu(L, 1);
  const uint64_t va = ToU64(luaL_checknumber(L, 2));
  uint64_t args[8];
  const int n = lua_gettop(L) - 2;
  if (n > 8) luaL_error(L, "ffxii.call takes up to 8 arguments");
  for (int k = 0; k < n; k++) args[k] = ToU64(luaL_checknumber(L, 3 + k));
  lua_pushnumber(L, double(ModOf(L)->api->call(u->cpu, va, args, uint32_t(n))));
  return 1;
}

template <class T>
int Read(lua_State* L) {
  const uint64_t va = ToU64(luaL_checknumber(L, 1));
  if (g_range_ok && !g_range_ok(va, sizeof(T), false)) luaL_error(L, "read of unmapped guest address 0x%llx", (unsigned long long)va);
  T v;
  std::memcpy(&v, ModOf(L)->api->guest_ptr(va), sizeof v);
  lua_pushnumber(L, double(v));
  return 1;
}

template <class T>
int Write(lua_State* L) {
  const uint64_t va = ToU64(luaL_checknumber(L, 1));
  const double d = luaL_checknumber(L, 2);
  T v;
  if constexpr (std::is_floating_point_v<T>) v = T(d);
  else v = T(ToU64(d));
  if (g_range_ok && !g_range_ok(va, sizeof(T), true)) luaL_error(L, "write to unmapped or read-only guest address 0x%llx", (unsigned long long)va);
  std::memcpy(ModOf(L)->api->guest_ptr(va), &v, sizeof v);
  return 0;
}

constexpr int kSaveDepth = 64;

void Put32(std::vector<uint8_t>& out, uint32_t v) {
  for (int i = 0; i < 4; ++i) out.push_back(uint8_t(v >> (8 * i)));
}

void EncodeValue(lua_State* L, int index, std::vector<uint8_t>& out, int depth) {
  if (depth > kSaveDepth) luaL_error(L, "save table is nested too deeply");
  luaL_checkstack(L, 4, "save table");  // each level keeps a key and a value on the stack
  index = lua_absindex(L, index);
  switch (lua_type(L, index)) {
    case LUA_TNIL:
      out.push_back(0);
      break;
    case LUA_TBOOLEAN:
      out.push_back(lua_toboolean(L, index) ? 2 : 1);
      break;
    case LUA_TNUMBER: {
      const double value = lua_tonumber(L, index);
      if (!std::isfinite(value)) luaL_error(L, "save numbers must be finite");
      out.push_back(3);
      uint64_t bits;
      std::memcpy(&bits, &value, sizeof bits);
      for (int i = 0; i < 8; ++i) out.push_back(uint8_t(bits >> (8 * i)));
      break;
    }
    case LUA_TSTRING: {
      size_t size = 0;
      const char* text = lua_tolstring(L, index, &size);
      if (size > UINT32_MAX) luaL_error(L, "save string is too long");
      out.push_back(4);
      Put32(out, uint32_t(size));
      out.insert(out.end(), text, text + size);
      break;
    }
    case LUA_TTABLE: {
      out.push_back(5);
      std::vector<uint8_t> entries;
      uint32_t count = 0;
      lua_pushnil(L);
      while (lua_next(L, index)) {
        const int key = lua_absindex(L, -2);
        if (lua_type(L, key) == LUA_TSTRING) {
          size_t size = 0;
          const char* text = lua_tolstring(L, key, &size);
          if (size > UINT32_MAX) luaL_error(L, "save key is too long");
          entries.push_back(0);
          Put32(entries, uint32_t(size));
          entries.insert(entries.end(), text, text + size);
        } else if (lua_type(L, key) == LUA_TNUMBER) {
          const double value = lua_tonumber(L, key);
          if (value < 0 || value > 9007199254740991.0 || value != std::floor(value))
            luaL_error(L, "save table number keys must be nonnegative integers up to 2^53-1");
          entries.push_back(1);
          const uint64_t bits = uint64_t(value);
          for (int i = 0; i < 8; ++i) entries.push_back(uint8_t(bits >> (8 * i)));
        } else {
          luaL_error(L, "save table keys must be strings or nonnegative integers");
        }
        EncodeValue(L, -1, entries, depth + 1);
        ++count;
        lua_pop(L, 1);
        if (entries.size() > ffxii::save::kMaxModState) luaL_error(L, "mod save state exceeds 1 MiB");
      }
      Put32(out, count);
      out.insert(out.end(), entries.begin(), entries.end());
      break;
    }
    default:
      luaL_error(L, "save values must be nil, boolean, finite number, string or table");
  }
  if (out.size() > ffxii::save::kMaxModState) luaL_error(L, "mod save state exceeds 1 MiB");
}

uint32_t Take32(lua_State* L, std::span<const uint8_t> in, size_t& at) {
  if (at > in.size() || in.size() - at < 4) luaL_error(L, "truncated mod save state");
  const uint32_t value = uint32_t(in[at]) | uint32_t(in[at + 1]) << 8 |
                         uint32_t(in[at + 2]) << 16 | uint32_t(in[at + 3]) << 24;
  at += 4;
  return value;
}

uint64_t Take64(lua_State* L, std::span<const uint8_t> in, size_t& at) {
  if (at > in.size() || in.size() - at < 8) luaL_error(L, "truncated mod save state");
  uint64_t value = 0;
  for (int i = 0; i < 8; ++i) value |= uint64_t(in[at + i]) << (8 * i);
  at += 8;
  return value;
}

void DecodeValue(lua_State* L, std::span<const uint8_t> in, size_t& at, int depth) {
  if (depth > kSaveDepth || at >= in.size()) luaL_error(L, "invalid mod save state");
  luaL_checkstack(L, 4, "saved table");  // each level keeps a table and a key on the stack
  switch (in[at++]) {
    case 0: lua_pushnil(L); return;
    case 1: lua_pushboolean(L, 0); return;
    case 2: lua_pushboolean(L, 1); return;
    case 3: {
      const uint64_t bits = Take64(L, in, at);
      double value;
      std::memcpy(&value, &bits, sizeof value);
      if (!std::isfinite(value)) luaL_error(L, "invalid saved number");
      lua_pushnumber(L, value);
      return;
    }
    case 4: {
      const uint32_t size = Take32(L, in, at);
      if (at > in.size() || in.size() - at < size) luaL_error(L, "truncated saved string");
      lua_pushlstring(L, reinterpret_cast<const char*>(in.data() + at), size);
      at += size;
      return;
    }
    case 5: {
      const uint32_t count = Take32(L, in, at);
      lua_createtable(L, 0, 0);
      for (uint32_t i = 0; i < count; ++i) {
        if (at >= in.size()) luaL_error(L, "truncated saved table");
        if (in[at++] == 0) {
          const uint32_t size = Take32(L, in, at);
          if (at > in.size() || in.size() - at < size) luaL_error(L, "truncated saved key");
          lua_pushlstring(L, reinterpret_cast<const char*>(in.data() + at), size);
          at += size;
        } else if (in[at - 1] == 1) {
          lua_pushnumber(L, double(Take64(L, in, at)));
        } else {
          luaL_error(L, "invalid saved table key");
        }
        DecodeValue(L, in, at, depth + 1);
        lua_rawset(L, -3);
      }
      return;
    }
    default: luaL_error(L, "unknown saved value type");
  }
}

std::map<std::string, std::vector<uint8_t>> ReadDocument(lua_State* L) {
  if (!g_save_read) luaL_error(L, "save state is unavailable in this context");
  std::vector<uint8_t> bytes;
  std::string error;
  if (!g_save_read(ModOf(L)->api->mod_id, bytes, error)) luaL_error(L, "%s", error.c_str());
  std::map<std::string, std::vector<uint8_t>> values;
  size_t at = 0;
  while (at < bytes.size()) {
    const uint32_t size = Take32(L, bytes, at);
    if (at > bytes.size() || bytes.size() - at < size) luaL_error(L, "truncated save key");
    std::string key(reinterpret_cast<const char*>(bytes.data() + at), size);
    at += size;
    const uint32_t value_size = Take32(L, bytes, at);
    if (at > bytes.size() || bytes.size() - at < value_size) luaL_error(L, "truncated save value");
    if (!values.emplace(std::move(key), std::vector<uint8_t>(bytes.begin() + at, bytes.begin() + at + value_size)).second)
      luaL_error(L, "duplicate save key");
    at += value_size;
  }
  return values;
}

int SaveGet(lua_State* L) {
  const std::string key = luaL_checkstring(L, 1);
  auto values = ReadDocument(L);
  const auto it = values.find(key);
  if (it == values.end()) {
    lua_pushnil(L);
    return 1;
  }
  size_t at = 0;
  DecodeValue(L, it->second, at, 0);
  if (at != it->second.size()) luaL_error(L, "trailing bytes in save value");
  return 1;
}

int SaveSet(lua_State* L) {
  const std::string key = luaL_checkstring(L, 1);
  luaL_checkany(L, 2);
  auto values = ReadDocument(L);
  if (lua_isnil(L, 2)) {
    values.erase(key);
  } else {
    std::vector<uint8_t> encoded;
    EncodeValue(L, 2, encoded, 0);
    values[key] = std::move(encoded);
  }
  std::vector<uint8_t> bytes;
  for (const auto& [name, value] : values) {
    Put32(bytes, uint32_t(name.size()));
    bytes.insert(bytes.end(), name.begin(), name.end());
    Put32(bytes, uint32_t(value.size()));
    bytes.insert(bytes.end(), value.begin(), value.end());
  }
  if (!g_save_write) luaL_error(L, "save state is unavailable in this context");
  std::string error;
  if (!g_save_write(ModOf(L)->api->mod_id, bytes, error)) luaL_error(L, "%s", error.c_str());
  return 0;
}

int SettingGet(lua_State* L) {
  const std::string name = luaL_checkstring(L, 1);
  if (!g_setting_read) luaL_error(L, "settings are unavailable in this context");
  const int32_t* value = nullptr;
  std::string error;
  if (!g_setting_read(name, value, error)) luaL_error(L, "%s", error.c_str());
  if (value) lua_pushnumber(L, *value);
  else lua_pushnil(L);
  return 1;
}

int SettingSet(lua_State* L) {
  const std::string name = luaL_checkstring(L, 1);
  std::string requested;
  if (lua_type(L, 2) == LUA_TNUMBER) {
    const double number = lua_tonumber(L, 2);
    if (!std::isfinite(number) || std::trunc(number) != number ||
        number < double(INT32_MIN) || number > double(INT32_MAX))
      luaL_error(L, "setting numbers must be signed 32-bit integers");
    requested = std::to_string(int32_t(number));
  } else {
    requested = luaL_checkstring(L, 2);
  }
  if (!g_setting_write) luaL_error(L, "settings are unavailable in this context");
  std::string error;
  if (!g_setting_write(name, requested, error)) luaL_error(L, "%s", error.c_str());
  ModOf(L)->Log("setting " + name + " = " + requested);
  return 0;
}

int SaveOn(lua_State* L) {
  Mod* m = ModOf(L);
  luaL_checktype(L, 1, LUA_TFUNCTION);
  if (!m->loading || lua_gettop(m->L) != m->fixed)
    luaL_error(L, "save callbacks can only be registered while the script loads");
  const char* event = lua_tostring(L, lua_upvalueindex(1));
  if (event && std::strncmp(event, "on_", 3) == 0) event += 3;
  int* slot = std::strcmp(event, "new_game") == 0 ? &m->new_game_ref
              : std::strcmp(event, "load") == 0 ? &m->load_ref
              : std::strcmp(event, "save") == 0 ? &m->save_ref : nullptr;
  if (!slot) luaL_error(L, "unknown save event");
  lua_xpush(L, m->L, 1);
  if (*slot >= 0) lua_unref(m->L, *slot);
  *slot = lua_ref(m->L, -1);
  lua_pop(m->L, 1);
  return 0;
}

int LogFn(lua_State* L) {
  std::string line;
  const int n = lua_gettop(L);
  for (int k = 1; k <= n; k++) {
    size_t len = 0;
    const char* s = luaL_tolstring(L, k, &len);
    if (k > 1) line += '\t';
    line.append(s, len);
    lua_pop(L, 1);
  }
  ModOf(L)->Log(line);
  return 0;
}

int ModSettingFn(lua_State* L) {
  const std::string key = luaL_checkstring(L, 1);
  std::string v;
  if (!g_mod_setting_read || !g_mod_setting_read(ModOf(L)->api->mod_id ? ModOf(L)->api->mod_id : "", key, v)) {
    lua_pushnil(L);
    return 1;
  }
  char* end = nullptr;
  const double x = std::strtod(v.c_str(), &end);
  if (v == "on" || v == "off") lua_pushboolean(L, v == "on");
  else if (!v.empty() && !*end) lua_pushnumber(L, x);
  else lua_pushstring(L, v.c_str());
  return 1;
}

int ModSetSettingFn(lua_State* L) {
  const std::string key = luaL_checkstring(L, 1);
  std::string v;
  if (lua_type(L, 2) == LUA_TBOOLEAN) v = lua_toboolean(L, 2) ? "on" : "off";
  else if (lua_type(L, 2) == LUA_TNUMBER) {
    char b[32];
    std::snprintf(b, sizeof b, "%.6g", lua_tonumber(L, 2));
    v = b;
  } else v = luaL_checkstring(L, 2);
  const char* id = ModOf(L)->api->mod_id ? ModOf(L)->api->mod_id : "";
  lua_pushboolean(L, g_mod_setting_write && g_mod_setting_write(id, key, v));
  return 1;
}

// ffxii.hooks.list([va]): every installed hook (or those on one function) as
// { va, owner, via, how, order } tables, in install order.
int HooksList(lua_State* L) {
  const ffxii_api* api = ModOf(L)->api;
  const bool one = !lua_isnoneornil(L, 1);
  const uint64_t want = one ? ToU64(luaL_checknumber(L, 1)) : 0;
  lua_newtable(L);
  if (!api->hooks_list) return 1;
  std::vector<ffxii_hook_info> all(api->hooks_list(nullptr, 0));
  all.resize(std::min<size_t>(all.size(), api->hooks_list(all.data(), uint32_t(all.size()))));
  int n = 0;
  for (const ffxii_hook_info& h : all) {
    if (one && h.va != want) continue;
    lua_createtable(L, 0, 5);
    lua_pushnumber(L, double(h.va));
    lua_setfield(L, -2, "va");
    lua_pushstring(L, h.owner ? h.owner : "");
    lua_setfield(L, -2, "owner");
    lua_pushstring(L, h.via ? h.via : "");
    lua_setfield(L, -2, "via");
    lua_pushstring(L, h.how ? h.how : "");
    lua_setfield(L, -2, "how");
    lua_pushnumber(L, double(h.order));
    lua_setfield(L, -2, "order");
    lua_rawseti(L, -2, ++n);
  }
  return 1;
}

// ffxii.hooks.covers_direct(va): true when a hook there also catches direct calls.
int HooksCovers(lua_State* L) {
  const ffxii_api* api = ModOf(L)->api;
  lua_pushboolean(L, api->hook_covers_direct && api->hook_covers_direct(ToU64(luaL_checknumber(L, 1))) == 1);
  return 1;
}

int NoticeLua(lua_State* L) {
  const std::string text = luaL_checkstring(L, 1);
  if (g_notice) g_notice(text);
  ModOf(L)->Log("notice: " + text);
  return 0;
}

float Num(lua_State* L, int t, const char* k, float d) {
  lua_getfield(L, t, k);
  const float v = lua_isnumber(L, -1) ? float(lua_tonumber(L, -1)) : d;
  lua_pop(L, 1);
  return v;
}

std::string Str(lua_State* L, int t, const char* k) {
  lua_getfield(L, t, k);
  std::string v = lua_isstring(L, -1) ? lua_tostring(L, -1) : "";
  lua_pop(L, 1);
  return v;
}

bool Flag(lua_State* L, int t, const char* k) {
  lua_getfield(L, t, k);
  const bool v = lua_toboolean(L, -1) != 0;
  lua_pop(L, 1);
  return v;
}

// One HUD item from the table at index t: text or rect, at x/y (fractions of
// the picture) or at world wx/wy/wz.
ffxii::hud::Item HudItem(lua_State* L, int t) {
  luaL_checktype(L, t, LUA_TTABLE);
  t = lua_absindex(L, t);
  ffxii::hud::Item i;
  i.text = Str(L, t, "text");
  i.w = Num(L, t, "w", 0);
  i.h = Num(L, t, "h", 0);
  if (i.text.empty() && i.w > 0 && i.h > 0) i.kind = ffxii::hud::Kind::kRect;
  if (i.text.size() > 2000) i.text.resize(2000);
  i.x = Num(L, t, "x", 0.5f);
  i.y = Num(L, t, "y", 0.5f);
  lua_getfield(L, t, "wx");
  i.world = lua_isnumber(L, -1) != 0;
  lua_pop(L, 1);
  i.wx = Num(L, t, "wx", 0);
  i.wy = Num(L, t, "wy", 0);
  i.wz = Num(L, t, "wz", 0);
  i.dx = Num(L, t, "dx", 0);
  i.dy = Num(L, t, "dy", 0);
  i.size = Num(L, t, "size", 1);
  i.rise = Num(L, t, "rise", 0);
  i.ttl = Num(L, t, "ttl", 0);
  i.box = Flag(L, t, "box");
  lua_getfield(L, t, "color");
  if (lua_isnumber(L, -1)) i.color = uint32_t(lua_tonumber(L, -1));
  lua_pop(L, 1);
  const std::string a = Str(L, t, "align");
  if (a == "left") i.align = ffxii::hud::Align::kLeft;
  else if (a == "right") i.align = ffxii::hud::Align::kRight;
  return i;
}

// ffxii.hud.layer(name, items): replaces this mod's layer of HUD items.
int HudLayer(lua_State* L) {
  const std::string name = luaL_checkstring(L, 1);
  std::vector<ffxii::hud::Item> items;
  if (!lua_isnoneornil(L, 2)) {
    luaL_checktype(L, 2, LUA_TTABLE);
    const int n = lua_objlen(L, 2);
    for (int k = 1; k <= n && k <= 256; ++k) {
      lua_rawgeti(L, 2, k);
      items.push_back(HudItem(L, -1));
      lua_pop(L, 1);
    }
  }
  const char* id = ModOf(L)->api->mod_id;
  ffxii::hud::SetLayer(std::string(id ? id : "") + "/" + name, std::move(items));
  return 0;
}

// ffxii.hud.add(item): a transient item (ttl seconds, default 1).
int HudAdd(lua_State* L) {
  ffxii::hud::Add(HudItem(L, 1));
  return 0;
}

int InputCapture(lua_State* L) {
  lua_pushboolean(L, Hold(ModOf(L), lua_toboolean(L, 1) != 0));
  return 1;
}

// ffxii.input.pad() -> buttons (XInput bits), lx, ly, rx, ry, lt, rt
int InputPad(lua_State* L) {
  int16_t p[7] = {};
  if (g_ui.pad) g_ui.pad(p);
  lua_pushnumber(L, uint16_t(p[0]));
  for (int k = 1; k < 7; ++k) lua_pushnumber(L, p[k]);
  return 7;
}

int InputKey(lua_State* L) {
  const int vk = int(luaL_checknumber(L, 1));
  lua_pushboolean(L, g_ui.key && vk >= 0 && vk < 256 && g_ui.key(vk));
  return 1;
}

// ffxii.camera(command): the model viewer's camera (viewer.h), from a hook on
// the game thread. Returns ok, reply.
int CameraFn(lua_State* L) {
  const std::string cmd = luaL_checkstring(L, 1);
  bool ok = false;
  const std::string out = g_ui.camera ? g_ui.camera(cmd, ok) : "no camera here";
  lua_pushboolean(L, ok);
  lua_pushlstring(L, out.data(), out.size());
  return 2;
}

int Backups(lua_State* L) {
  if (g_ui.backups) g_ui.backups(int(luaL_checknumber(L, 1)));
  return 0;
}

int ModOnChange(lua_State* L) {
  Mod* m = ModOf(L);
  luaL_checktype(L, 1, LUA_TFUNCTION);
  if (!m->loading || lua_gettop(m->L) != m->fixed)
    luaL_error(L, "on_change can only be registered while the script loads");
  lua_xpush(L, m->L, 1);
  if (m->setting_ref >= 0) lua_unref(m->L, m->setting_ref);
  m->setting_ref = lua_ref(m->L, -1);
  lua_pop(m->L, 1);
  return 0;
}

// ffxii.mod.on_unload(fn): fn runs once when the mod is turned off or reloaded while the game
// runs, before its hooks stop. The place to undo what the mod wrote into live game memory.
int ModOnUnload(lua_State* L) {
  Mod* m = ModOf(L);
  luaL_checktype(L, 1, LUA_TFUNCTION);
  if (!m->loading || lua_gettop(m->L) != m->fixed)
    luaL_error(L, "on_unload can only be registered while the script loads");
  lua_xpush(L, m->L, 1);
  if (m->unload_ref >= 0) lua_unref(m->L, m->unload_ref);
  m->unload_ref = lua_ref(m->L, -1);
  lua_pop(m->L, 1);
  return 0;
}

// ffxii.input.busy(): another mod's screen or the app's own menu has the pad and keys.
int InputBusy(lua_State* L) {
  bool busy = g_ui.menu_open && g_ui.menu_open();
  if (!busy) {
    std::lock_guard<std::mutex> lock(g_hold_mu);
    busy = HeldByOther(ModOf(L));
  }
  lua_pushboolean(L, busy);
  return 1;
}

void OpenApi(lua_State* L, Mod* m) {
  static const luaL_Reg kFns[] = {
      {"hook", Hook},           {"ret", Ret},
      {"arg", Arg},             {"xmm_f32", XmmF32},
      {"set_xmm_f32", SetXmmF32}, {"call", Call},
      {"log", LogFn},           {"read_u8", Read<uint8_t>},
      {"read_u16", Read<uint16_t>}, {"read_u32", Read<uint32_t>},
      {"read_u64", Read<uint64_t>}, {"read_i8", Read<int8_t>},
      {"read_i16", Read<int16_t>}, {"read_i32", Read<int32_t>},
      {"read_f32", Read<float>}, {"read_f64", Read<double>},
      {"write_u8", Write<uint8_t>}, {"write_u16", Write<uint16_t>},
      {"write_u32", Write<uint32_t>}, {"write_u64", Write<uint64_t>},
      {"write_i8", Write<int8_t>}, {"write_i16", Write<int16_t>},
      {"write_i32", Write<int32_t>}, {"write_f32", Write<float>},
      {"write_f64", Write<double>}, {nullptr, nullptr}};
  lua_newtable(L);
  luaL_register(L, nullptr, kFns);
  lua_pushstring(L, m->api->mod_id ? m->api->mod_id : "");
  lua_setfield(L, -2, "mod_id");
  lua_pushstring(L, m->api->game_version ? m->api->game_version : "");
  lua_setfield(L, -2, "game_version");
  lua_newtable(L);
  lua_pushcfunction(L, SaveGet, "save.get");
  lua_setfield(L, -2, "get");
  lua_pushcfunction(L, SaveSet, "save.set");
  lua_setfield(L, -2, "set");
  for (const char* event : {"on_new_game", "on_load", "on_save"}) {
    lua_pushstring(L, event);
    lua_pushcclosure(L, SaveOn, event, 1);
    lua_setfield(L, -2, event);
  }
  lua_setfield(L, -2, "save");
  lua_newtable(L);
  lua_pushcfunction(L, SettingGet, "settings.get");
  lua_setfield(L, -2, "get");
  lua_pushcfunction(L, SettingSet, "settings.set");
  lua_setfield(L, -2, "set");
  lua_setfield(L, -2, "settings");
  lua_newtable(L);
  lua_pushcfunction(L, ModSettingFn, "mod.setting");
  lua_setfield(L, -2, "setting");
  lua_pushcfunction(L, ModOnChange, "mod.on_change");
  lua_setfield(L, -2, "on_change");
  lua_pushcfunction(L, ModOnUnload, "mod.on_unload");
  lua_setfield(L, -2, "on_unload");
  lua_pushcfunction(L, ModSetSettingFn, "mod.set_setting");
  lua_setfield(L, -2, "set_setting");
  lua_setfield(L, -2, "mod");
  lua_newtable(L);
  lua_pushcfunction(L, HudLayer, "hud.layer");
  lua_setfield(L, -2, "layer");
  lua_pushcfunction(L, HudAdd, "hud.add");
  lua_setfield(L, -2, "add");
  lua_setfield(L, -2, "hud");

  lua_newtable(L);
  lua_pushcfunction(L, InputCapture, "input.capture");
  lua_setfield(L, -2, "capture");
  lua_pushcfunction(L, InputBusy, "input.busy");
  lua_setfield(L, -2, "busy");
  lua_pushcfunction(L, InputPad, "input.pad");
  lua_setfield(L, -2, "pad");
  lua_pushcfunction(L, InputKey, "input.key");
  lua_setfield(L, -2, "key");
  lua_setfield(L, -2, "input");
  lua_pushcfunction(L, CameraFn, "camera");
  lua_setfield(L, -2, "camera");
  lua_pushcfunction(L, Backups, "backups");
  lua_setfield(L, -2, "backups");

  lua_newtable(L);
  lua_pushcfunction(L, NoticeLua, "ui.notice");
  lua_setfield(L, -2, "notice");
  lua_setfield(L, -2, "ui");
  lua_newtable(L);
  lua_pushcfunction(L, HooksList, "hooks.list");
  lua_setfield(L, -2, "list");
  lua_pushcfunction(L, HooksCovers, "hooks.covers_direct");
  lua_setfield(L, -2, "covers_direct");
  lua_setfield(L, -2, "hooks");
  lua_setglobal(L, "ffxii");
  lua_pushcfunction(L, LogFn, "print");
  lua_setglobal(L, "print");

  // cpu userdata type and the one shared instance.
  luaL_newmetatable(L, "ffxii.cpu");
  lua_pushcfunction(L, CpuIndex, "cpu.__index");
  lua_setfield(L, -2, "__index");
  lua_pushcfunction(L, CpuNewIndex, "cpu.__newindex");
  lua_setfield(L, -2, "__newindex");
  lua_pushstring(L, "cpu");
  lua_setfield(L, -2, "__type");
  lua_setreadonly(L, -1, true);
  lua_setuserdatametatable(L, kCpuTag);
  // H: the hook-call thread (see Mod::H), kept alive by the registry.
  m->H = lua_newthread(L);
  lua_ref(L, -1);
  lua_pop(L, 1);
  m->cpu = static_cast<CpuUd*>(lua_newuserdatataggedwithmetatable(L, sizeof(CpuUd), kCpuTag));
  new (m->cpu) CpuUd();
  lua_pushcfunction(L, Original, "original");
  m->fixed = lua_gettop(L);
}

bool RunChunk(Mod* m, const std::string& name, const std::string& src, const Options& opt, std::string& err) {
  lua_CompileOptions co{};
  co.optimizationLevel = 2;
  co.debugLevel = 1;
  size_t size = 0;
  char* bc = luau_compile(src.data(), src.size(), &co, &size);
  lua_State* T = lua_newthread(m->L);
  const int tref = lua_ref(m->L, -1);  // anchored in the registry, off L's stack
  lua_pop(m->L, 1);
  struct Unref {
    lua_State* L;
    int ref;
    ~Unref() { lua_unref(L, ref); }
  } unref{m->L, tref};
  luaL_sandboxthread(T);
  const std::string chunk = "=" + name;
  const int rc = luau_load(T, chunk.c_str(), bc, size, 0);
  std::free(bc);
  if (rc != 0) {
    err = name + ": " + (lua_tostring(T, -1) ? lua_tostring(T, -1) : "load failed");
    return false;
  }
  if (opt.native && NativeSupported()) luau_codegen_compile(T, -1);
  std::lock_guard<std::recursive_mutex> lock(m->mu);
  struct Loading {
    bool& value;
    ~Loading() { value = false; }
  } loading{m->loading};
  m->loading = true;
  if (lua_pcall(T, 0, 0, 0) != LUA_OK) {
    err = name + ": " + (lua_tostring(T, -1) ? lua_tostring(T, -1) : "error");
    return false;
  }
  return true;
}

std::shared_ptr<Mod> NewMod(const ffxii_api* api, const Options& opt) {
  auto m = std::make_shared<Mod>();
  m->api = api;
  m->L = luaL_newstate();
  lua_Callbacks* cb = lua_callbacks(m->L);
  cb->userdata = m.get();
  cb->useratom = Atom;
  if (opt.native && NativeSupported()) luau_codegen_create(m->L);
  luaL_openlibs(m->L);
  OpenApi(m->L, m.get());
  luaL_sandbox(m->L);
  std::lock_guard<std::mutex> lock(g_alive_mu);
  g_alive.push_back(m);
  return m;
}

}  // namespace

void SetSaveHandlers(SaveRead read, SaveWrite write) {
  g_save_read = std::move(read);
  g_save_write = std::move(write);
}

void SetSettingsHandlers(SettingRead read, SettingWrite write) {
  g_setting_read = std::move(read);
  g_setting_write = std::move(write);
}

void SetModSettingReader(ModSettingRead read) { g_mod_setting_read = std::move(read); }
void SetModSettingWriter(ModSettingWrite write) { g_mod_setting_write = std::move(write); }
void SetHostUi(HostUi ui) { g_ui = std::move(ui); }

void SetNoticeHandler(NoticeFn fn) { g_notice = std::move(fn); }

void EmitModSettingChange(const std::string& mod_id, const std::string& key) {
  std::vector<std::shared_ptr<Mod>> mods;
  {
    std::lock_guard<std::mutex> lock(g_alive_mu);
    mods = g_alive;
  }
  for (const auto& m : mods) {
    if (!m->api->mod_id || mod_id != m->api->mod_id || m->setting_ref < 0) continue;
    std::lock_guard<std::recursive_mutex> lock(m->mu);
    if (m->dead || !m->H || m->setting_ref < 0) continue;  // unloaded while this waited
    lua_State* L = m->H;
    lua_getref(L, m->setting_ref);
    lua_pushstring(L, key.c_str());
    if (lua_pcall(L, 1, 0, 0) != LUA_OK) {
      m->Log("on_change callback error: " + std::string(lua_tostring(L, -1) ? lua_tostring(L, -1) : "?"));
      lua_pop(L, 1);
    }
  }
}

void EmitSaveEvent(const char* event, const char* mod_id, std::uint32_t stored_version) {
  std::vector<std::shared_ptr<Mod>> mods;
  {
    std::lock_guard<std::mutex> lock(g_alive_mu);
    mods = g_alive;
  }
  const auto callback = [event](const Mod& m) {
    return std::strcmp(event, "new_game") == 0 ? m.new_game_ref
           : std::strcmp(event, "load") == 0 ? m.load_ref
           : std::strcmp(event, "save") == 0 ? m.save_ref : -1;
  };
  for (const auto& m : mods) {
    if (mod_id && std::strcmp(mod_id, m->api->mod_id) != 0) continue;
    if (callback(*m) < 0) continue;
    std::lock_guard<std::recursive_mutex> lock(m->mu);
    const int ref = callback(*m);
    if (m->dead || !m->H || ref < 0) continue;  // unloaded while this waited
    lua_State* L = m->H;
    lua_getref(L, ref);
    const bool load = std::strcmp(event, "load") == 0;
    if (load) lua_pushnumber(L, stored_version);
    if (lua_pcall(L, load ? 1 : 0, 0, 0) != LUA_OK) {
      m->Log(std::string(event) + " callback error: " +
             (lua_tostring(L, -1) ? lua_tostring(L, -1) : "?"));
      lua_pop(L, 1);
    }
  }
}

bool NativeSupported() { return luau_codegen_supported() != 0; }

std::shared_ptr<Mod> LoadSource(const ffxii_api* api, const std::string& name, const std::string& source,
                                const Options& opt, std::string& err) {
  auto m = NewMod(api, opt);
  if (!RunChunk(m.get(), name, source, opt, err)) return nullptr;
  return m;
}

bool Eval(const std::shared_ptr<Mod>& mod, const std::string& name, const std::string& source, std::string& out,
          std::string& err) {
  Mod* m = mod.get();
  std::lock_guard<std::recursive_mutex> lock(m->mu);
  if (!m->E) {
    m->E = lua_newthread(m->L);
    lua_ref(m->L, -1);  // kept for the mod's life
    lua_pop(m->L, 1);
    luaL_sandboxthread(m->E);  // E's own globals, reading through to the library
  }
  lua_CompileOptions co{};
  co.optimizationLevel = 1;
  co.debugLevel = 1;
  size_t size = 0;
  char* bc = luau_compile(source.data(), source.size(), &co, &size);
  lua_State* T = lua_newthread(m->E);  // shares E's globals
  const int tref = lua_ref(m->E, -1);
  lua_pop(m->E, 1);
  struct Unref {
    lua_State* L;
    int ref;
    ~Unref() { lua_unref(L, ref); }
  } unref{m->E, tref};
  const std::string chunk = "=" + name;
  int rc = luau_load(T, chunk.c_str(), bc, size, 0);
  std::free(bc);
  if (rc != 0) {
    err = lua_tostring(T, -1) ? lua_tostring(T, -1) : "load failed";
    return false;
  }
  m->capture = &out;
  rc = lua_pcall(T, 0, LUA_MULTRET, 0);
  m->capture = nullptr;
  if (rc != LUA_OK) {
    err = lua_tostring(T, -1) ? lua_tostring(T, -1) : "error";
    return false;
  }
  const int n = lua_gettop(T);
  for (int k = 1; k <= n; k++) {
    size_t len = 0;
    const char* s = luaL_tolstring(T, k, &len);
    if (k > 1) out += '\t';
    out.append(s, len);
    lua_pop(T, 1);
  }
  if (n) out += '\n';
  return true;
}

std::shared_ptr<Mod> Load(const ffxii_api* api, const std::vector<std::string>& files, const Options& opt,
                          std::string& err) {
  auto m = NewMod(api, opt);
  for (const auto& f : files) {
    std::ifstream in(f, std::ios::binary);
    if (!in) {
      err = "cannot read " + f;
      Unload(m);
      return nullptr;
    }
    const std::string src((std::istreambuf_iterator<char>(in)), {});
    const size_t slash = f.find_last_of("/\\");
    if (!RunChunk(m.get(), slash == std::string::npos ? f : f.substr(slash + 1), src, opt, err)) {
      Unload(m);  // hooks it installed pass through, and a reload reuses them
      return nullptr;
    }
  }
  return m;
}

void Unload(std::shared_ptr<Mod>& mod) {
  if (!mod) return;
  std::unique_lock<std::recursive_mutex> run(mod->mu);  // waits for a hook call in flight
  if (mod->unload_ref >= 0 && mod->H && !mod->dead) {
    lua_State* L = mod->H;
    lua_getref(L, mod->unload_ref);
    if (lua_pcall(L, 0, 0, 0) != LUA_OK) {
      mod->Log("on_unload callback error: " + std::string(lua_tostring(L, -1) ? lua_tostring(L, -1) : "?"));
      lua_pop(L, 1);
    }
  }
  Hold(mod.get(), false);
  mod->dead = true;
  {
    std::lock_guard<std::mutex> lock(g_slots_mu);
    for (size_t i : mod->slots) {
      g_slots[i].mod.store(nullptr);
      g_slots[i].retired = true;
      ffxii::hooks::Retire(g_slots[i].va, g_slots[i].owner, "luau");
    }
  }
  if (mod->api && mod->api->mod_id) ffxii::hud::ClearPrefix(std::string(mod->api->mod_id) + "/");
  lua_close(mod->L);
  mod->L = nullptr;
  mod->H = nullptr;
  mod->E = nullptr;
  mod->new_game_ref = mod->load_ref = mod->save_ref = mod->setting_ref = mod->unload_ref = -1;
  run.unlock();
  {
    std::lock_guard<std::mutex> lock(g_alive_mu);
    for (auto it = g_alive.begin(); it != g_alive.end(); ++it)
      if (*it == mod) {
        g_alive.erase(it);
        break;
      }
    g_graveyard.push_back(mod);
  }
  mod.reset();
}

}  // namespace ffxii::luau
