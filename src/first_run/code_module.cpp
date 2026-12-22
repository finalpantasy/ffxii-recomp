#include "code_module.h"

#include <windows.h>

#include <algorithm>
#include <array>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <utility>

#include "x86/sse.h"
#include "x86/x87.h"

extern "C" {
extern void* const ffxii_engine_functions[];
extern void* const ffxii_engine_functions_end[];
extern const uint64_t ffxii_lifted_vas[];
extern const uint64_t ffxii_lifted_vas_end[];
extern void* ffxii_lifted_slots[];
extern void* const ffxii_cti_vtable[] __asm__("_ZTVN10__cxxabiv117__class_type_infoE");
}

namespace ffxii::code {
namespace {

const ModuleApi* g_api = nullptr;

const recomp::LiftedFn* Find(const recomp::LiftedFn* fns, uint32_t count, uint64_t va) {
  const recomp::LiftedFn* end = fns + count;
  const recomp::LiftedFn* it =
      std::lower_bound(fns, end, va, [](const recomp::LiftedFn& f, uint64_t v) { return f.va < v; });
  return it != end && it->va == va ? it : nullptr;
}

}  // namespace

bool Loaded() { return g_api != nullptr; }
const recomp::LiftedFn* Functions() { return g_api->functions; }
uint32_t FunctionCount() { return g_api ? g_api->function_count : 0; }
std::atomic<recomp::GuestFn>* EntryHooks() { return g_api ? g_api->entry_hooks : nullptr; }
std::atomic<bool>* XmmCleanUnsafe() { return g_api->xmm_clean_unsafe; }

uint32_t& EntrySkip() {
  void** blocks;
  __asm__("movq %%gs:0x58, %0" : "=r"(blocks));
  return *reinterpret_cast<uint32_t*>(static_cast<char*>(blocks[*g_api->tls_index]) +
                                      g_api->entry_skip_offset);
}

bool Load(const std::filesystem::path& dll, const std::string& want_id, std::string& error) {
  if (g_api) return true;
  HMODULE mod = LoadLibraryExW(dll.c_str(), nullptr, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
  if (!mod) {
    error = "the built game code could not be loaded (Windows error " + std::to_string(GetLastError()) + ")";
    return false;
  }
  const auto get = reinterpret_cast<ModuleApiFn>(reinterpret_cast<void*>(GetProcAddress(mod, kApiName)));
  const ModuleApi* api = get ? get() : nullptr;
  const size_t want = size_t(ffxii_engine_functions_end - ffxii_engine_functions);
  if (!api || api->abi != kAbi || api->slot_count != want || (!want_id.empty() && want_id != api->id)) {
    error = "the built game code belongs to another version";
    FreeLibrary(mod);
    return false;
  }
  std::copy(ffxii_engine_functions, ffxii_engine_functions_end, api->slots);
  // Itanium vtable: offset-to-top, type info, then the virtual functions
  // (nine in __class_type_info).
  std::copy(ffxii_cti_vtable, ffxii_cti_vtable + 11, api->class_type_info_vtable);
  const size_t lifted = size_t(ffxii_lifted_vas_end - ffxii_lifted_vas);
  for (size_t i = 0; i < lifted; i++) {
    const recomp::LiftedFn* f = Find(api->bodies, api->body_count, ffxii_lifted_vas[i]);
    if (!f) {
      error = "the built game code is incomplete";
      FreeLibrary(mod);
      return false;
    }
    ffxii_lifted_slots[i] = reinterpret_cast<void*>(f->fn);
  }
  g_api = api;
  Sync();
  // RECOMP_XMMCLEAN_OFF=1: every call spills and reloads XMM state (A/B on one build).
  const char* e = std::getenv("RECOMP_XMMCLEAN_OFF");
  if (e && *e && *e != '0') api->xmm_clean_unsafe->store(true, std::memory_order_release);
  recomp::RegisterLiftedFunctions(api->functions, api->function_count);
  return true;
}

void Sync() {
  *g_api->guest_base = recomp::g_guest_base;
  *g_api->sse_lazy_flags = recomp::sse::g_lazy_flags;
  *g_api->x87_doubles = recomp::x87::run::g_doubles;
  *g_api->x87_enabled = recomp::x87::run::g_enabled;
}

}  // namespace ffxii::code

// Entry hooks, as SwARc x86/lifted_table.cpp installs them, on the module's tables.
namespace recomp {
bool SetEntryHook(uint64_t va, GuestFn fn, GuestFn* original);
bool SetEntryHookXmmSafe(uint64_t va, GuestFn fn, GuestFn* original);
namespace {

thread_local bool g_hook_xmm_safe = false;

// A hook's original must run the function without its hook once. GuestFn takes
// no closure, so each hooked function gets one of a fixed pool of trampolines.
constexpr uint32_t kMaxHooked = 1024;
uint32_t g_tramp_row[kMaxHooked];
GuestFn g_tramp_fn[kMaxHooked];
uint32_t g_tramp_used = 0;
std::mutex g_tramp_mu;

template <uint32_t K>
void Trampoline(Ctx& c) {
  ffxii::code::EntrySkip() = g_tramp_row[K] + 1;
  g_tramp_fn[K](c);
}
template <uint32_t... K>
constexpr std::array<GuestFn, sizeof...(K)> MakeTrampolines(std::integer_sequence<uint32_t, K...>) {
  return {&Trampoline<K>...};
}
constexpr auto kTrampolines = MakeTrampolines(std::make_integer_sequence<uint32_t, kMaxHooked>{});

}  // namespace

bool SetEntryHook(uint64_t va, GuestFn fn, GuestFn* original) {
  const ffxii::code::ModuleApi* api = ffxii::code::g_api;
  if (!api || !api->entry_hooks || !fn) return false;
  const LiftedFn* it = ffxii::code::Find(api->functions, api->function_count, va);
  if (!it) return false;
  const uint32_t row = uint32_t(it - api->functions);

  std::lock_guard<std::mutex> lock(g_tramp_mu);
  GuestFn prev = api->entry_hooks[row].load(std::memory_order_acquire);
  GuestFn orig = prev;
  if (!prev) {
    uint32_t k = 0;
    while (k < g_tramp_used && g_tramp_row[k] != row) ++k;
    if (k == g_tramp_used) {
      if (g_tramp_used == kMaxHooked) return false;
      // A replaced function's original is its translated body, not the
      // engine's wrapper, which already ran around the hook.
      const LiftedFn* b = ffxii::code::Find(api->bodies, api->body_count, va);
      g_tramp_fn[k] = b ? b->fn : it->fn;
      g_tramp_row[k] = row;
      ++g_tramp_used;
    }
    orig = kTrampolines[k];
  }
  if (original) *original = orig;
  // A hook may use c.xmm and c.mxcsr, so one on an XMM-clean function turns
  // the XMM spill of direct calls back on before it can run.
  if (api->xmm_clean && row < api->xmm_clean_count && api->xmm_clean[row] && !g_hook_xmm_safe &&
      !api->xmm_clean_unsafe->exchange(true, std::memory_order_acq_rel))
    std::fprintf(stderr, "[lifted] hook on XMM-clean 0x%llX: XMM-clean calls off\n", (unsigned long long)va);
  api->entry_hooks[row].store(fn, std::memory_order_release);
  return true;
}

bool SetEntryHookXmmSafe(uint64_t va, GuestFn fn, GuestFn* original) {
  g_hook_xmm_safe = true;
  const bool ok = SetEntryHook(va, fn, original);
  g_hook_xmm_safe = false;
  return ok;
}

}  // namespace recomp
