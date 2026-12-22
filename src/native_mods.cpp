// Native module loader (include/ffxii_mod.h): loads the DLLs that enabled
// mods declare with `native = ...` in mod.ini and gives each the version 1
// API. Runs from GameConfig::before_entry, after dispatch is set up and
// before the game's entry point, so hooks are in place before any guest
// code runs.

#include "native_mods.h"

#include "first_run/code_module.h"
#include "direct_hooks.h"
#include "hook_registry.h"

#include <algorithm>
#include <type_traits>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <mutex>
#include <sstream>
#include <filesystem>
#include <string>
#include <unordered_set>
#include <vector>

#if defined(_WIN32)
#include <windows.h>
#else
#include <dlfcn.h>
#endif

#include "ffxii_mod.h"
#include "luau_mods.h"
#if FFXII_HAVE_WASMTIME
#include "wasm_mods.h"
#endif
#include "mod_index.h"
#include "mods_live.h"
#include "save_runtime.h"
#include "runtime/env.h"
#include "runtime/platform.h"
#include "x86/ctx.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace {

using recomp::Ctx;

// ffxii_cpu is Ctx; ffxii_fn(ffxii_cpu*) and recomp's GuestFn(Ctx&) are the
// same machine-level function (one pointer argument), so hooks go into the
// dispatch table as they are and originals come back the same way.
Ctx& C(ffxii_cpu* p) { return *reinterpret_cast<Ctx*>(p); }
const Ctx& C(const ffxii_cpu* p) { return *reinterpret_cast<const Ctx*>(p); }
using GuestFn = void (*)(Ctx&);

uint64_t* RegPtr(Ctx& c, int r) {
  switch (r) {
    case FFXII_RAX: return &c.rax;
    case FFXII_RCX: return &c.rcx;
    case FFXII_RDX: return &c.rdx;
    case FFXII_RBX: return &c.rbx;
    case FFXII_RSP: return &c.rsp;
    case FFXII_RBP: return &c.rbp;
    case FFXII_RSI: return &c.rsi;
    case FFXII_RDI: return &c.rdi;
    case FFXII_R8: return &c.r8;
    case FFXII_R9: return &c.r9;
    case FFXII_R10: return &c.r10;
    case FFXII_R11: return &c.r11;
    case FFXII_R12: return &c.r12;
    case FFXII_R13: return &c.r13;
    case FFXII_R14: return &c.r14;
    case FFXII_R15: return &c.r15;
    default: return nullptr;
  }
}

uint64_t ApiReg(const ffxii_cpu* cpu, int r) {
  const uint64_t* p = RegPtr(const_cast<Ctx&>(C(cpu)), r);
  return p ? *p : 0;
}
void ApiSetReg(ffxii_cpu* cpu, int r, uint64_t v) {
  if (uint64_t* p = RegPtr(C(cpu), r)) *p = v;
}
void ApiXmm(const ffxii_cpu* cpu, int i, void* out) {
  if (i >= 0 && i < 16) std::memcpy(out, C(cpu).xmm[i].b, 16);
}
void ApiSetXmm(ffxii_cpu* cpu, int i, const void* in) {
  if (i >= 0 && i < 16) std::memcpy(C(cpu).xmm[i].b, in, 16);
}
void* ApiGuestPtr(uint64_t va) { return recomp::g_guest_base + va; }

// The mod whose ffxii_mod_init runs on this thread: plain hook() calls are recorded under it.
thread_local const char* g_init_owner = nullptr;

int HookImpl(uint64_t va, ffxii_fn fn, ffxii_fn* original, const char* owner, const char* via) {
  // A mod that loads while the game runs (menu, folder watch) and a script on the game
  // thread may hook at the same moment; the dispatch table and direct::Install have no lock.
  static std::mutex mu;
  std::lock_guard<std::mutex> lock(mu);
  const char* how = "entry";
  GuestFn hook = reinterpret_cast<GuestFn>(fn);
  GuestFn prev = nullptr;
  if (ffxii::direct::Covers(va)) {
    // Project wrappers that offer the hook before their own code.
    prev = recomp::ReplaceDispatch(va, hook);
    if (!prev) return -1;
    prev = ffxii::direct::Install(va, hook, prev);
    how = "direct";
  } else if (!recomp::SetEntryHook(va, hook, &prev)) {
    // No entry hook (not a lifted entry, or the lift has none): the
    // dispatcher alone, which misses direct calls.
    prev = recomp::ReplaceDispatch(va, hook);
    if (!prev) return -1;
    how = "dispatch";
  }
  // An entry hook needs no dispatcher change: dispatched calls reach the
  // lifted function, whose entry runs the hook.
  if (original) *original = reinterpret_cast<ffxii_fn>(prev);
  ffxii::hooks::Note(va, owner ? owner : "?", via ? via : "native", how);
  std::fprintf(stderr, "[%s] hook %08llX (%s, %s)\n", via ? via : "native", static_cast<unsigned long long>(va),
               owner ? owner : "?", how);
  return 0;
}
int ApiHook(uint64_t va, ffxii_fn fn, ffxii_fn* original) {
  return HookImpl(va, fn, original, g_init_owner, "native");
}
int ApiHookFrom(const ffxii_api* api, const char* via, uint64_t va, ffxii_fn fn, ffxii_fn* original) {
  return HookImpl(va, fn, original, api && api->mod_id ? api->mod_id : nullptr, via);
}
uint32_t ApiHooksList(ffxii_hook_info* out, uint32_t capacity) {
  const auto all = ffxii::hooks::List();
  for (uint32_t i = 0; out && i < capacity && i < all.size(); i++)
    out[i] = {all[i].va, all[i].owner, all[i].via, all[i].how, all[i].order};
  return uint32_t(all.size());
}
int ApiCoversDirect(uint64_t va) {
  if (ffxii::direct::Covers(va)) return 1;
  if (!ffxii::code::EntryHooks()) return 0;
  const recomp::LiftedFn* end = ffxii::code::Functions() + ffxii::code::FunctionCount();
  const recomp::LiftedFn* it = std::lower_bound(
      ffxii::code::Functions(), end, va,
      [](const recomp::LiftedFn& f, uint64_t v) { return f.va < v; });
  return it != end && it->va == va ? 1 : 0;
}
void ApiRet(ffxii_cpu* cpu) { C(cpu).rsp += 8; }

uint64_t ApiCall(ffxii_cpu* cpu, uint64_t va, const uint64_t* a, uint32_t n) {
  Ctx& c = C(cpu);
  // CallGuest loads the argument registers and the callee may clobber every
  // volatile one. Put them back afterwards, so a hook that calls guest code
  // before original(cpu) still passes the hooked function its own arguments.
  // rax and xmm0 keep the callee's result.
  struct Keep {
    Ctx& c;
    uint64_t rcx, rdx, r8, r9, r10, r11;
    std::remove_cvref_t<decltype(Ctx::xmm[0])> x1, x2, x3, x4, x5;
    explicit Keep(Ctx& cc)
        : c(cc), rcx(cc.rcx), rdx(cc.rdx), r8(cc.r8), r9(cc.r9), r10(cc.r10), r11(cc.r11),
          x1(cc.xmm[1]), x2(cc.xmm[2]), x3(cc.xmm[3]), x4(cc.xmm[4]), x5(cc.xmm[5]) {}
    ~Keep() {
      c.rcx = rcx; c.rdx = rdx; c.r8 = r8; c.r9 = r9; c.r10 = r10; c.r11 = r11;
      c.xmm[1] = x1; c.xmm[2] = x2; c.xmm[3] = x3; c.xmm[4] = x4; c.xmm[5] = x5;
    }
  } keep(c);
  switch (n) {
    case 0: return recomp::CallGuest(c, va, {});
    case 1: return recomp::CallGuest(c, va, {a[0]});
    case 2: return recomp::CallGuest(c, va, {a[0], a[1]});
    case 3: return recomp::CallGuest(c, va, {a[0], a[1], a[2]});
    case 4: return recomp::CallGuest(c, va, {a[0], a[1], a[2], a[3]});
    case 5: return recomp::CallGuest(c, va, {a[0], a[1], a[2], a[3], a[4]});
    case 6: return recomp::CallGuest(c, va, {a[0], a[1], a[2], a[3], a[4], a[5]});
    case 7: return recomp::CallGuest(c, va, {a[0], a[1], a[2], a[3], a[4], a[5], a[6]});
    default: return recomp::CallGuest(c, va, {a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]});
  }
}

// Every guest page of [va, va + len) is committed (and writable).
bool GuestRange(uint64_t va, uint64_t len, bool write) {
  if (len == 0) return true;
  if (va + len < va) return false;
  const recomp::GuestMemory& mem = recomp::g_proc->mem;
  constexpr uint64_t kPage = recomp::GuestMemory::kPageSize;
  for (uint64_t p = va & ~(kPage - 1); p < va + len; p += kPage) {
    if (!mem.IsCommitted(p)) return false;
    if (write && !(uint8_t(mem.QueryProt(p)) & uint8_t(recomp::Prot::W))) return false;
  }
  return true;
}
[[maybe_unused]] bool GuestReadable(uint64_t va, uint64_t len) { return GuestRange(va, len, false); }
[[maybe_unused]] bool GuestWritable(uint64_t va, uint64_t len) { return GuestRange(va, len, true); }

void ApiLog(const ffxii_api* api, const char* msg) {
  std::fprintf(stderr, "[mod %s] %s\n", api && api->mod_id ? api->mod_id : "?", msg ? msg : "");
}

int64_t ApiSaveRead(const ffxii_api* api, void* out, uint64_t capacity) {
  ffxii::save::ModState state;
  std::string error;
  if (!ffxii::save::ReadMod(api->mod_id, state, error) && !error.empty()) {
    ApiLog(api, error.c_str());
    return -1;
  }
  if (capacity && !out) {
    ApiLog(api, "save_read: nonzero capacity with a null buffer");
    return -1;
  }
  if (out && capacity < state.data.size()) {
    ApiLog(api, "save_read: buffer too small");
    return -1;
  }
  if (out) std::memcpy(out, state.data.data(), state.data.size());
  return int64_t(state.data.size());
}

int32_t ApiSaveWrite(const ffxii_api* api, const void* data, uint64_t size) {
  if (size > ffxii::save::kMaxModState || (size && !data)) return -1;
  std::string error;
  if (ffxii::save::WriteMod(api->mod_id,
                     {static_cast<const std::uint8_t*>(data), std::size_t(size)}, error))
    return 0;
  ApiLog(api, error.c_str());
  return -1;
}

struct NativeSaveEvents {
  ffxii_save_event_fn new_game = nullptr;
  ffxii_save_event_fn load = nullptr;
  ffxii_save_event_fn save = nullptr;
};
std::mutex g_save_events_mu;
std::map<std::string, NativeSaveEvents> g_save_events;

void ApiSaveEvent(const ffxii_api* api, ffxii_save_event_fn callback, const char* event) {
  std::lock_guard lock(g_save_events_mu);
  NativeSaveEvents& events = g_save_events[api->mod_id];
  if (std::strcmp(event, "new_game") == 0) events.new_game = callback;
  else if (std::strcmp(event, "load") == 0) events.load = callback;
  else if (std::strcmp(event, "save") == 0) events.save = callback;
}

// Per-module API copies (mod_id and mod_dir differ) and their strings,
// alive for the whole process.
struct Loaded {
  std::string id, dir;
  ffxii_api api{};
};
std::deque<Loaded> g_loaded;  // entries stay in place once added
std::mutex g_loaded_mu;

void* OpenLib(const std::string& path, std::string* err) {
#if defined(_WIN32)
  // The DLL's own dependencies resolve from its folder first.
  HMODULE h = LoadLibraryExW(std::filesystem::u8path(path).wstring().c_str(), nullptr,
                             LOAD_WITH_ALTERED_SEARCH_PATH);
  if (!h) *err = "LoadLibrary error " + std::to_string(GetLastError());
  return reinterpret_cast<void*>(h);
#else
  void* h = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
  if (!h) *err = dlerror();
  return h;
#endif
}
void* Sym(void* lib, const char* name) {
#if defined(_WIN32)
  return reinterpret_cast<void*>(GetProcAddress(reinterpret_cast<HMODULE>(lib), name));
#else
  return dlsym(lib, name);
#endif
}
void CloseLib(void* lib) {
#if defined(_WIN32)
  FreeLibrary(reinterpret_cast<HMODULE>(lib));
#else
  dlclose(lib);
#endif
}

}  // namespace

namespace ffxii {
namespace dev {
void Start(const ffxii_api* api);
}

namespace {

// The api a mod's modules and scripts receive; it lives as long as the process.
const ffxii_api* ApiFor(const mods::ModInfo& m) {
  std::lock_guard<std::mutex> lock(g_loaded_mu);
  Loaded& l = g_loaded.emplace_back();
  l.id = m.id;
  l.dir = m.root;
  ffxii_api& a = l.api;
  a.abi = FFXII_MOD_ABI;
  a.size = sizeof(ffxii_api);
  a.game_version = "1.0.4.0";
  a.mod_id = l.id.c_str();
  a.mod_dir = l.dir.c_str();
  a.reg = ApiReg;
  a.set_reg = ApiSetReg;
  a.xmm = ApiXmm;
  a.set_xmm = ApiSetXmm;
  a.guest_ptr = ApiGuestPtr;
  a.hook = ApiHook;
  a.hook_covers_direct = ApiCoversDirect;
  a.ret = ApiRet;
  a.call = ApiCall;
  a.log = ApiLog;
  a.save_read = ApiSaveRead;
  a.save_write = ApiSaveWrite;
  a.on_new_game = [](const ffxii_api* api, ffxii_save_event_fn fn) { ApiSaveEvent(api, fn, "new_game"); };
  a.on_load = [](const ffxii_api* api, ffxii_save_event_fn fn) { ApiSaveEvent(api, fn, "load"); };
  a.on_save = [](const ffxii_api* api, ffxii_save_event_fn fn) { ApiSaveEvent(api, fn, "save"); };
  a.hook_from = ApiHookFrom;
  a.hooks_list = ApiHooksList;
  return &a;
}

}  // namespace

namespace {
// ---- Luau and WebAssembly mods: loaded, unloaded and reloaded while the game runs ----------
// Each mod with scripts or WebAssembly modules has an entry here. A hook cannot leave its
// chain, so an unloaded mod's hooks stay and pass calls to the original (luau_mods.cpp,
// wasm_mods.cpp), and the next load of the same mod reuses them. State kept by ffxii.save
// belongs to the save module, not the script, so it survives a reload. Native DLLs cannot be
// unloaded safely: they stay restart-only.
struct Scripted {
  const ffxii_api* api = nullptr;
  std::shared_ptr<luau::Mod> lua;
#if FFXII_HAVE_WASMTIME
  std::shared_ptr<wasm::Mod> wasm;
#endif
  uint64_t sig = 0;
  bool loaded = false;
  std::string note;  // last failure
};
std::map<std::string, Scripted> g_scripted;
std::recursive_mutex g_script_mu;
luau::Options g_lopt;
#if FFXII_HAVE_WASMTIME
wasm::Options g_wopt;
#endif

// Path, size and time of every script and module file, so an edit is noticed.
uint64_t ScriptSig(const mods::ModInfo& m) {
  uint64_t h = 1469598103934665603ull;
  auto mix = [&](const std::string& s) {
    for (unsigned char c : s) h = (h ^ c) * 1099511628211ull;
    h = (h ^ 0xFF) * 1099511628211ull;
  };
  std::error_code ec;
  for (const auto* list : {&m.scripts, &m.wasm})
    for (const std::string& rel : *list) {
      const std::string path = m.root + "/" + rel;
      mix(rel);
      mix(std::to_string(std::filesystem::file_size(path, ec)));
      mix(std::to_string(std::filesystem::last_write_time(path, ec).time_since_epoch().count()));
    }
  return h | 1;
}

void UnloadScripted(Scripted& s) {
  luau::Unload(s.lua);
#if FFXII_HAVE_WASMTIME
  wasm::Unload(s.wasm);
#endif
  s.loaded = false;
}

// Runs the mod's scripts and modules (their init). Needs g_script_mu.
bool LoadScripted(const mods::ModInfo& m, Scripted& s) {
  if (!s.api) s.api = ApiFor(m);
  s.sig = ScriptSig(m);
  s.note.clear();
  bool ok = true;
  if (!m.scripts.empty()) {
    std::vector<std::string> files;
    for (const std::string& rel : m.scripts) files.push_back(m.root + "/" + rel);
    std::string err;
    s.lua = luau::Load(s.api, files, g_lopt, err);
    std::fprintf(stderr, "[luau] %s: %zu scripts%s%s%s\n", m.id.c_str(), files.size(),
                 g_lopt.native && luau::NativeSupported() ? " (native code)" : " (interpreter)",
                 s.lua ? "" : " failed: ", err.c_str());
    if (!s.lua) {
      ok = false;
      s.note = err;
    }
  }
  if (!m.wasm.empty()) {
#if FFXII_HAVE_WASMTIME
    std::vector<std::string> files;
    for (const std::string& rel : m.wasm) files.push_back(m.root + "/" + rel);
    std::string err;
    s.wasm = wasm::Load(s.api, files, g_wopt, err);
    std::fprintf(stderr, "[wasm] %s: %zu modules (Wasmtime %s)%s%s\n", m.id.c_str(), files.size(),
                 wasm::RuntimeVersion(), s.wasm ? "" : " failed: ", err.c_str());
    if (!s.wasm) {
      ok = false;
      s.note += (s.note.empty() ? "" : "; ") + err;
    }
#else
    std::fprintf(stderr, "[wasm] %s: %zu modules not loaded (no WASM runtime in this build)\n", m.id.c_str(),
                 m.wasm.size());
#endif
  }
  // One part failed: the part that did load must not run on, since the next try loads a new copy.
  if (!ok) UnloadScripted(s);
  s.loaded = ok;
  return ok;
}

}  // namespace

namespace mods {

std::string SyncScriptMods(const std::string& only, bool force) {
  const Index index = LiveIndex();
  std::lock_guard<std::recursive_mutex> lock(g_script_mu);
  std::ostringstream out;
  std::map<std::string, bool> seen;
  for (const ModInfo& m : index.mods) {
    if (m.scripts.empty() && m.wasm.empty()) continue;
    if (!only.empty() && m.id != only) continue;
    seen[m.id] = true;
    Scripted& s = g_scripted[m.id];
    if (m.enabled && !s.loaded) {
      save::RegisterMod(m.id, m.version, m.save_version, m.save_required);
      const bool ok = LoadScripted(m, s);
      out << m.id << (ok ? " loaded" : " failed to load: " + s.note) << "\n";
    } else if (!m.enabled && s.loaded) {
      UnloadScripted(s);
      out << m.id << " unloaded\n";
    } else if (m.enabled && s.loaded && (force || ScriptSig(m) != s.sig)) {
      UnloadScripted(s);
      const bool ok = LoadScripted(m, s);
      out << m.id << (ok ? " reloaded" : " failed to reload: " + s.note) << "\n";
    }
  }
  if (only.empty())
    for (auto& [id, s] : g_scripted)
      if (!seen.count(id) && s.loaded) {
        UnloadScripted(s);  // the mod's folder is gone
        out << id << " unloaded (removed)\n";
      }
  if (only.empty() == false && !seen.count(only)) out << only << ": no script or WebAssembly mod with that id\n";
  return out.str();
}

std::string ScriptModList() {
  const Index index = LiveIndex();
  std::lock_guard<std::recursive_mutex> lock(g_script_mu);
  std::ostringstream out;
  for (const ModInfo& m : index.mods) {
    if (m.scripts.empty() && m.wasm.empty()) continue;
    const auto it = g_scripted.find(m.id);
    const bool loaded = it != g_scripted.end() && it->second.loaded;
    out << m.id << " " << (!m.scripts.empty() ? "luau" : "") << (!m.scripts.empty() && !m.wasm.empty() ? "+" : "")
        << (!m.wasm.empty() ? "wasm" : "") << " " << (loaded ? "running" : m.enabled ? "failed" : "off");
    if (it != g_scripted.end() && !it->second.note.empty()) out << " (" << it->second.note << ")";
    out << "\n";
  }
  return out.str();
}

}  // namespace mods

void LoadNativeModules() {
  luau::SetRangeCheck(GuestRange);
  luau::SetSaveHandlers(
      [](const std::string& id, std::vector<std::uint8_t>& data, std::string& error) {
        save::ModState state;
        if (!save::ReadMod(id, state, error)) return error.empty();
        data = std::move(state.data);
        return true;
      },
      [](const std::string& id, std::span<const std::uint8_t> data, std::string& error) {
        return save::WriteMod(id, data, error);
      });
  const char* no_native = recomp::Env("MODS_NO_NATIVE");
  const bool native = !(no_native && *no_native && *no_native != '0');
  if (!native) std::fprintf(stderr, "[native] native modules off\n");
  const char* interp = recomp::Env("LUAU_INTERP");
  luau::Options lopt;
  lopt.native = !(interp && *interp && *interp != '0');
  g_lopt = lopt;
#if FFXII_HAVE_WASMTIME
  g_wopt.readable = GuestReadable;
  g_wopt.writable = GuestWritable;
  if (const char* lim = recomp::Env("WASM_TIME_LIMIT_MS")) g_wopt.time_limit_ms = uint32_t(std::strtoul(lim, nullptr, 10));
#endif
  const char* dir = recomp::Env("MODS_DIR");
  const char* off = recomp::Env("MODS_DISABLE");
  const std::string root = mods::ResolveRoot(dir ? dir : "", recomp::platform::ExeDir(),
                                             recomp::g_proc->game_dir);
  const mods::Index index = mods::Build(root, mods::ParseIdList(off ? off : ""));
  for (const mods::ModInfo& m : index.mods)
    if (m.enabled) save::RegisterMod(m.id, m.version, m.save_version, m.save_required);
  for (size_t i : mods::NativeLoadOrder(index)) {
    const mods::ModInfo& m = index.mods[i];
    const ffxii_api* api = nullptr;
    for (const std::string& rel : native ? m.native : std::vector<std::string>{}) {
      const std::string path = m.root + "/" + rel;
      std::string err;
      void* lib = OpenLib(path, &err);
      if (!lib) {
        std::fprintf(stderr, "[native] %s: cannot load %s: %s\n", m.id.c_str(), path.c_str(),
                     err.c_str());
        continue;
      }
      auto init = reinterpret_cast<ffxii_mod_init_fn>(Sym(lib, "ffxii_mod_init"));
      if (!init) {
        std::fprintf(stderr, "[native] %s: %s exports no ffxii_mod_init\n", m.id.c_str(),
                     rel.c_str());
        CloseLib(lib);
        continue;
      }
      if (!api) api = ApiFor(m);
      g_init_owner = api->mod_id;
      const int rc = init(api);
      g_init_owner = nullptr;
      // A failed module stays loaded: hooks it installed may point into it.
      std::fprintf(stderr, "[native] %s: %s init -> %d%s\n", m.id.c_str(), rel.c_str(), rc,
                   rc ? " (failed)" : "");
    }
    // Scripts and WebAssembly modules are sandboxed, so --no-native-mods leaves them on. They load
    // and unload while the game runs too (SyncScriptMods).
    if (!m.scripts.empty() || !m.wasm.empty()) {
      std::lock_guard<std::recursive_mutex> lock(g_script_mu);
      Scripted& s = g_scripted[m.id];
      if (api) s.api = api;
      LoadScripted(m, s);
      if (!api) api = s.api;
    }
  }
  // The live dev port (dev_server.cpp), when FFXII_DEVPORT is set.
  mods::ModInfo dev_info;
  dev_info.id = "dev";
  dev::Start(ApiFor(dev_info));
}

}  // namespace ffxii

namespace ffxii {

bool GuestRangeOk(uint64_t va, uint64_t len, bool write) { return GuestRange(va, len, write); }

void EmitNativeSaveEvent(const char* event, const char* mod_id, std::uint32_t stored_version) {
  std::map<std::string, NativeSaveEvents> events;
  {
    std::lock_guard lock(g_save_events_mu);
    events = g_save_events;
  }
  for (const auto& [id, callbacks] : events) {
    if (mod_id && id != mod_id) continue;
    const ffxii_save_event_fn fn = std::strcmp(event, "new_game") == 0 ? callbacks.new_game
                                   : std::strcmp(event, "load") == 0 ? callbacks.load
                                   : std::strcmp(event, "save") == 0 ? callbacks.save : nullptr;
    if (!fn) continue;
    const ffxii_api* api = nullptr;
    {
      std::lock_guard<std::mutex> lock(g_loaded_mu);
      const auto it = std::find_if(g_loaded.begin(), g_loaded.end(), [&](const Loaded& m) { return m.id == id; });
      if (it != g_loaded.end()) api = &it->api;
    }
    if (api) fn(api, stored_version);
  }
}

void EmitRuntimeSaveEvents(const char* event, const char* mod_id, std::uint32_t stored_version) {
  EmitNativeSaveEvent(event, mod_id, stored_version);
#if FFXII_HAVE_WASMTIME
  wasm::EmitSaveEvent(event, mod_id, stored_version);
#endif
}

}  // namespace ffxii
