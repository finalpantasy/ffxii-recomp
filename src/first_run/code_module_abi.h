#pragma once
// What the game code module (ffxii_code.dll) hands to the engine. The module
// imports nothing: the engine fills its slots, so renaming the exe is harmless.
#include <atomic>
#include <cstdint>

#define RECOMP_LIFT_X64 1
#include "x86/lifted.h"

namespace ffxii::code {

inline constexpr uint32_t kAbi = 1;

struct ModuleApi {
  uint32_t abi;
  uint32_t slot_count;
  void** slots;  // engine functions, in code_symbols.inc order
  const char* id;  // what the module was built from (BuildId)
  const recomp::LiftedFn* functions;
  uint32_t function_count;
  uint32_t body_count;
  const recomp::LiftedFn* bodies;  // translated originals of replaced functions
  std::atomic<recomp::GuestFn>* entry_hooks;
  const bool* xmm_clean;  // per function row; null without the feature
  uint32_t xmm_clean_count;
  uint32_t entry_skip_offset;  // of g_entry_skip in the module's TLS block
  const uint32_t* tls_index;
  std::atomic<bool>* xmm_clean_unsafe;
  // The module's own copies of engine settings that never change once the
  // game runs, so translated code reads them without an extra load.
  uint8_t** guest_base;
  bool* sse_lazy_flags;
  bool* x87_doubles;
  bool* x87_enabled;
  void** class_type_info_vtable;
  uint32_t class_type_info_words;
};

using ModuleApiFn = const ModuleApi* (*)();
inline constexpr char kApiName[] = "ffxii_code_module";

}  // namespace ffxii::code
