// The part of the game code module that is not game code. It is compiled with
// the engine, carried inside the exe as an object file, and linked with the
// code translated on the player's PC. No C runtime: everything outside comes
// through the slots in code_glue.S.
#include "code_module_abi.h"
#include "x86/lifted_xmmclean.h"
#include "x86/sse.h"
#include "x86/x87.h"

namespace recomp {
extern const LiftedFn kLiftedBodies[];
extern const uint32_t kLiftedBodyCount;

uint8_t* g_guest_base = nullptr;
thread_local uint32_t g_entry_skip = 0;
std::atomic<bool> g_xmm_clean_unsafe{false};
namespace sse { bool g_lazy_flags = false; }
namespace x87::run {
bool g_enabled = true;
bool g_doubles = true;
}
namespace {
const bool* g_rows = nullptr;
uint32_t g_row_count = 0;
}
void RegisterXmmClean(const bool* rows, uint32_t count) {
  g_rows = rows;
  g_row_count = count;
}
}  // namespace recomp

extern "C" {
extern void* ffxii_slots[];
extern void* ffxii_slots_end[];
extern const char ffxii_code_id[];  // written by the build
// The catch type of guest exceptions points into this vtable; the engine
// copies its C++ runtime's one here.
void* ffxii_class_type_info[16] __asm__("_ZTVN10__cxxabiv117__class_type_infoE") = {};

// Thread-local storage, which the C runtime's startup code normally sets up.
uint32_t _tls_index = 0;
__attribute__((section(".tls"))) char _tls_start = 0;
__attribute__((section(".tls$ZZZ"))) char _tls_end = 0;
struct TlsDirectory {
  const void *start, *end;
  uint32_t* index;
  const void* callbacks;
  uint32_t zero_fill, characteristics;
};
extern const TlsDirectory _tls_used = {&_tls_start, &_tls_end, &_tls_index, nullptr, 0, 0};

using Ctor = void (*)();
extern Ctor __CTOR_LIST__[];

int DllMain(void*, uint32_t reason, void*) {
  if (reason == 1)
    for (Ctor* p = __CTOR_LIST__ + 1; *p; ++p) (*p)();
  return 1;
}

__attribute__((dllexport)) const ffxii::code::ModuleApi* ffxii_code_module() {
  using namespace recomp;
  static ffxii::code::ModuleApi api;
  void** blocks;
  __asm__("movq %%gs:0x58, %0" : "=r"(blocks));
  api.abi = ffxii::code::kAbi;
  api.slots = ffxii_slots;
  api.slot_count = uint32_t(ffxii_slots_end - ffxii_slots);
  api.id = ffxii_code_id;
  api.functions = kLiftedFunctions;
  api.function_count = kLiftedFunctionCount;
  api.bodies = kLiftedBodies;
  api.body_count = kLiftedBodyCount;
  api.entry_hooks = kLiftedEntryHooks ? g_entry_hooks : nullptr;
  api.xmm_clean = g_rows;
  api.xmm_clean_count = g_row_count;
  api.tls_index = &_tls_index;
  api.entry_skip_offset =
      uint32_t(reinterpret_cast<char*>(&g_entry_skip) - static_cast<char*>(blocks[_tls_index]));
  api.xmm_clean_unsafe = &g_xmm_clean_unsafe;
  api.guest_base = &g_guest_base;
  api.sse_lazy_flags = &sse::g_lazy_flags;
  api.x87_doubles = &x87::run::g_doubles;
  api.x87_enabled = &x87::run::g_enabled;
  api.class_type_info_vtable = ffxii_class_type_info;
  api.class_type_info_words = 16;
  return &api;
}
}
