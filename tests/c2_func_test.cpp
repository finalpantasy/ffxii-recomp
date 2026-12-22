// C2 (analysis/retail-compare.md): whole game functions run natively (the
// retail machine code) and lifted (the generated code linked into
// ffxii_recomp) from the same state, and everything they leave behind is
// compared: all 16 general registers, XMM0-15, MXCSR and every byte of
// memory either side wrote. Windows x64 hosts only; dev-time.
//
//   ffxii_c2_test --exe <FFXII_TZA.exe> [--trials N] [--seed S]
//                 [--trial K] [--exact-sse-flags] [--verbose]
//                 [--abi [--int-return]] [--overrides] [--coverage] VA...
//
// Layout (the same addresses natively and in the guest arena, so pointers
// stored in data mean the same thing on both sides):
//   0x120000   the retail image, mapped by hand at its preferred base;
//              .bss filled once per run with pointer-rich random data
//   0x3100000  heap, refilled each trial (pointer-rich random)
//   0x3500000  stack, refilled each trial; rsp at entry kStackEntry
//   0x3540000  trap page (int3): every import slot points here
// Natively, everything from 0x10000 to 0x3800000 outside that is reserved
// and inaccessible, as is the guest arena outside it.
//
// A trial that faults or runs over 200 ms natively is skipped (random data
// sends many paths into bad pointers); one that then faults, times out or
// differs lifted is a mismatch. Rerun one trial with --seed S --trial K.
//
// Every import slot points at the trap page, so trials that call an import
// (memcpy and the other CRT calls the lifted code inlines included) fault
// natively and are skipped.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>
#include <vector>

#define RECOMP_LIFT_X64 1
#include "../src/first_run/code_module.h"
#include "x86/lifted.h"
#include "x86/runtime.h"
#include "x86/sse_quiet.h"
#include "../src/overrides.h"

namespace {

constexpr uint64_t kImageBase = 0x120000;
constexpr uint64_t kHeap = 0x3100000, kHeapEnd = 0x3500000;
constexpr uint64_t kStack = 0x3500000, kStackEnd = 0x3540000;
constexpr uint64_t kStackEntry = 0x3530000;  // rsp before the call
constexpr uint64_t kTrap = 0x3540000;
constexpr uint64_t kLo = 0x120000, kHi = 0x3550000;  // committed both sides
constexpr uint64_t kResLo = 0x10000, kResHi = 0x3800000;  // native reservation
constexpr uint32_t kPage = 0x1000;

struct Regs {
  uint64_t r[16];  // 0x00 rax rcx rdx rbx rsp rbp rsi rdi r8..r15
  uint64_t flags;  // 0x80
  uint32_t mxcsr;  // 0x88
  uint32_t pad;
  uint8_t xmm[16][16];  // 0x90
};
static_assert(offsetof(Regs, flags) == 0x80 && offsetof(Regs, xmm) == 0x90);

const char* kRegName[16] = {"rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi",
                            "r8",  "r9",  "r10", "r11", "r12", "r13", "r14", "r15"};

}  // namespace

extern "C" {
Regs* c2_in;
Regs* c2_out;
uint64_t c2_fn, c2_host_rsp, c2_tmp;
uint32_t c2_host_mxcsr;
int c2_call_native();                          // runs c2_fn on c2_in, into c2_out
int c2_call_guarded(void (*fn)(void*), void* arg);  // fn(arg); 1 if recovered
void c2_native_ret();
void c2_recover();
}

// Win64 thunks. Both save the host's non-volatile state and c2_host_rsp;
// c2_recover (where the fault handler and the watchdog send a stuck
// thread) restores it and returns 1 from whichever thunk was running.
asm(R"(
  .intel_syntax noprefix
  .text
  .globl c2_call_native
c2_call_native:
  push rbx
  push rbp
  push rdi
  push rsi
  push r12
  push r13
  push r14
  push r15
  sub rsp, 0xA8
  movaps [rsp+0x00], xmm6
  movaps [rsp+0x10], xmm7
  movaps [rsp+0x20], xmm8
  movaps [rsp+0x30], xmm9
  movaps [rsp+0x40], xmm10
  movaps [rsp+0x50], xmm11
  movaps [rsp+0x60], xmm12
  movaps [rsp+0x70], xmm13
  movaps [rsp+0x80], xmm14
  movaps [rsp+0x90], xmm15
  stmxcsr [rip+c2_host_mxcsr]
  mov [rip+c2_host_rsp], rsp
  mov r11, [rip+c2_in]
  ldmxcsr [r11+0x88]
  movups xmm0, [r11+0x90]
  movups xmm1, [r11+0xA0]
  movups xmm2, [r11+0xB0]
  movups xmm3, [r11+0xC0]
  movups xmm4, [r11+0xD0]
  movups xmm5, [r11+0xE0]
  movups xmm6, [r11+0xF0]
  movups xmm7, [r11+0x100]
  movups xmm8, [r11+0x110]
  movups xmm9, [r11+0x120]
  movups xmm10, [r11+0x130]
  movups xmm11, [r11+0x140]
  movups xmm12, [r11+0x150]
  movups xmm13, [r11+0x160]
  movups xmm14, [r11+0x170]
  movups xmm15, [r11+0x180]
  mov rsp, [r11+0x20]
  push qword ptr [r11+0x80]
  popfq
  mov rax, [r11+0x00]
  mov rcx, [r11+0x08]
  mov rdx, [r11+0x10]
  mov rbx, [r11+0x18]
  mov rbp, [r11+0x28]
  mov rsi, [r11+0x30]
  mov rdi, [r11+0x38]
  mov r8,  [r11+0x40]
  mov r9,  [r11+0x48]
  mov r10, [r11+0x50]
  mov r12, [r11+0x60]
  mov r13, [r11+0x68]
  mov r14, [r11+0x70]
  mov r15, [r11+0x78]
  mov r11, [r11+0x58]
  call qword ptr [rip+c2_fn]
  .globl c2_native_ret
c2_native_ret:
  mov [rip+c2_tmp], r11
  mov r11, [rip+c2_out]
  mov [r11+0x00], rax
  mov [r11+0x08], rcx
  mov [r11+0x10], rdx
  mov [r11+0x18], rbx
  mov [r11+0x20], rsp
  mov [r11+0x28], rbp
  mov [r11+0x30], rsi
  mov [r11+0x38], rdi
  mov [r11+0x40], r8
  mov [r11+0x48], r9
  mov [r11+0x50], r10
  mov rax, [rip+c2_tmp]
  mov [r11+0x58], rax
  mov [r11+0x60], r12
  mov [r11+0x68], r13
  mov [r11+0x70], r14
  mov [r11+0x78], r15
  mov rsp, [rip+c2_host_rsp]
  pushfq
  pop rax
  mov [r11+0x80], rax
  stmxcsr [r11+0x88]
  movups [r11+0x90], xmm0
  movups [r11+0xA0], xmm1
  movups [r11+0xB0], xmm2
  movups [r11+0xC0], xmm3
  movups [r11+0xD0], xmm4
  movups [r11+0xE0], xmm5
  movups [r11+0xF0], xmm6
  movups [r11+0x100], xmm7
  movups [r11+0x110], xmm8
  movups [r11+0x120], xmm9
  movups [r11+0x130], xmm10
  movups [r11+0x140], xmm11
  movups [r11+0x150], xmm12
  movups [r11+0x160], xmm13
  movups [r11+0x170], xmm14
  movups [r11+0x180], xmm15
  xor eax, eax
c2_epilogue:
  cld
  ldmxcsr [rip+c2_host_mxcsr]
  movaps xmm6,  [rsp+0x00]
  movaps xmm7,  [rsp+0x10]
  movaps xmm8,  [rsp+0x20]
  movaps xmm9,  [rsp+0x30]
  movaps xmm10, [rsp+0x40]
  movaps xmm11, [rsp+0x50]
  movaps xmm12, [rsp+0x60]
  movaps xmm13, [rsp+0x70]
  movaps xmm14, [rsp+0x80]
  movaps xmm15, [rsp+0x90]
  add rsp, 0xA8
  pop r15
  pop r14
  pop r13
  pop r12
  pop rsi
  pop rdi
  pop rbp
  pop rbx
  ret

  .globl c2_call_guarded
c2_call_guarded:
  push rbx
  push rbp
  push rdi
  push rsi
  push r12
  push r13
  push r14
  push r15
  sub rsp, 0xA8
  movaps [rsp+0x00], xmm6
  movaps [rsp+0x10], xmm7
  movaps [rsp+0x20], xmm8
  movaps [rsp+0x30], xmm9
  movaps [rsp+0x40], xmm10
  movaps [rsp+0x50], xmm11
  movaps [rsp+0x60], xmm12
  movaps [rsp+0x70], xmm13
  movaps [rsp+0x80], xmm14
  movaps [rsp+0x90], xmm15
  stmxcsr [rip+c2_host_mxcsr]
  mov [rip+c2_host_rsp], rsp
  mov rax, rcx
  mov rcx, rdx
  sub rsp, 0x20
  call rax
  add rsp, 0x20
  xor eax, eax
  jmp c2_epilogue

  .globl c2_recover
c2_recover:
  mov rsp, [rip+c2_host_rsp]
  mov eax, 1
  jmp c2_epilogue
  .att_syntax prefix
)");

namespace {

// ---- state of the current call (fault handler, watchdog) ----------------
volatile LONG g_armed = 0;           // 1 while a guarded call runs
volatile DWORD g_fault_code = 0;
volatile uint64_t g_fault_rip = 0, g_fault_addr = 0;
volatile LONGLONG g_deadline = 0;    // QPC ticks; 0 = none
HANDLE g_main_thread = nullptr;
LONGLONG g_qpf = 1;

// --coverage: the native run single-steps (TF) and logs every instruction
// address in .text; trials that complete add theirs to g_cov_seen.
bool g_cov = false;
bool g_abi = false;  // --abi: compare only what a Win64 caller sees
bool g_int_ret = false;  // --int-return: with --abi, xmm0 is not a return value (scratch)
// --bench: thread cycles (QueryThreadCycleTime) spent in the lifted calls of
// compared trials, so two builds can be timed on identical inputs. Builds
// whose lifted code is bit-identical in behavior run the same paths.
bool g_bench = false;
uint64_t g_bench_cycles = 0, g_bench_calls = 0;
std::vector<uint32_t> g_cov_trial;  // this trial's addresses (preallocated)
size_t g_cov_n = 0;
std::vector<uint8_t> g_cov_seen;   // one byte per .text byte
constexpr uint64_t kText = 0x121000, kTextEnd = 0x8C2000;

LONG CALLBACK FaultHandler(EXCEPTION_POINTERS* ep) {
  if (!g_armed) return EXCEPTION_CONTINUE_SEARCH;
  DWORD code = ep->ExceptionRecord->ExceptionCode;
  if (g_cov && code == EXCEPTION_SINGLE_STEP) {
    uint64_t rip = ep->ContextRecord->Rip;
    if (rip == uint64_t(&c2_native_ret)) {
      ep->ContextRecord->EFlags &= ~0x100u;
    } else {
      if (rip >= kText && rip < kTextEnd && g_cov_n < g_cov_trial.size())
        g_cov_trial[g_cov_n++] = uint32_t(rip);
      ep->ContextRecord->EFlags |= 0x100u;
    }
    return EXCEPTION_CONTINUE_EXECUTION;
  }
  ep->ContextRecord->EFlags &= ~0x100u;
  // C++ exceptions and debugger notices are not faults.
  if (code == 0xE06D7363 || code == 0x406D1388 || code == DBG_PRINTEXCEPTION_C)
    return EXCEPTION_CONTINUE_SEARCH;
  g_armed = 0;
  g_fault_code = code;
  g_fault_rip = ep->ContextRecord->Rip;
  g_fault_addr = ep->ExceptionRecord->NumberParameters >= 2
                     ? ep->ExceptionRecord->ExceptionInformation[1] : 0;
  ep->ContextRecord->Rip = uint64_t(&c2_recover);
  return EXCEPTION_CONTINUE_EXECUTION;
}

DWORD WINAPI Watchdog(void*) {
  for (;;) {
    Sleep(5);
    LONGLONG dl = g_deadline;
    if (!dl || !g_armed) continue;
    LARGE_INTEGER now;
    QueryPerformanceCounter(&now);
    if (now.QuadPart < dl) continue;
    if (SuspendThread(g_main_thread) == DWORD(-1)) continue;
    if (g_armed && g_deadline == dl) {
      CONTEXT ctx{};
      ctx.ContextFlags = CONTEXT_CONTROL;
      if (GetThreadContext(g_main_thread, &ctx)) {
        g_armed = 0;
        g_fault_code = 0xC0DE7135;  // timeout
        g_fault_rip = ctx.Rip;
        g_fault_addr = 0;
        ctx.Rip = uint64_t(&c2_recover);
        SetThreadContext(g_main_thread, &ctx);
      }
    }
    ResumeThread(g_main_thread);
  }
}

void Arm(int ms) {
  g_fault_code = 0;
  LARGE_INTEGER now;
  QueryPerformanceCounter(&now);
  g_deadline = now.QuadPart + g_qpf * ms / 1000;
  g_armed = 1;
}
void Disarm() {
  g_armed = 0;
  g_deadline = 0;
}

// ---- random ---------------------------------------------------------------
struct Rng {
  uint64_t s;
  uint64_t Next() {
    uint64_t z = (s += 0x9E3779B97F4A7C15ull);
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ull;
    z = (z ^ (z >> 27)) * 0x94D049BB133111EBull;
    return z ^ (z >> 31);
  }
  uint32_t Below(uint32_t n) { return uint32_t((Next() >> 32) * n >> 32); }
  float Float() {  // a mix of ordinary values and edge cases
    switch (Below(8)) {
      case 0: return 0.0f;
      case 1: { uint32_t b = uint32_t(Next()); float f; std::memcpy(&f, &b, 4); return f; }
      case 2: return float(int(Below(200)) - 100);
      default: return (float(Below(1u << 24)) / float(1u << 24) - 0.5f) * 2000.0f;
    }
  }
  uint64_t HeapPtr() { return kHeap + (Below(uint32_t(kHeapEnd - kHeap)) & ~7u); }
  // One 8-byte value of the pointer-rich fill: a heap pointer with
  // probability ptr percent, else a byte, zero, two floats or random bits.
  uint64_t Word(uint32_t ptr) {
    uint32_t k = Below(100);
    if (k < ptr) return HeapPtr();
    k = (k - ptr) * 100 / (100 - ptr);
    if (k < 35) return Below(256);
    if (k < 60) return 0;
    if (k < 80) {
      float a = Float(), b = Float();
      uint32_t x, y;
      std::memcpy(&x, &a, 4);
      std::memcpy(&y, &b, 4);
      return uint64_t(y) << 32 | x;
    }
    return Next();
  }
};

void Fill(Rng& r, uint8_t* p, size_t n, uint32_t ptr) {
  for (size_t i = 0; i + 8 <= n; i += 8) {
    uint64_t w = r.Word(ptr);
    std::memcpy(p + i, &w, 8);
  }
}

// ---- the two address spaces ------------------------------------------------
uint8_t* g_arena = nullptr;  // host address of guest VA 0 (natively: VA = address)
std::vector<uint8_t> g_base;                          // [kLo, kHi) after setup

uint8_t* N(uint64_t va) { return reinterpret_cast<uint8_t*>(va); }
uint8_t* L(uint64_t va) { return g_arena + va; }
void PokeBoth(uint64_t va, const void* p, size_t n) {
  std::memcpy(N(va), p, n);
  std::memcpy(L(va), p, n);
}
template <typename T>
void SetBoth(uint64_t va, T v) {
  PokeBoth(va, &v, sizeof(T));
}

bool LoadImage(const char* path, uint64_t* bss_lo, uint64_t* bss_hi) {
  FILE* f = std::fopen(path, "rb");
  if (!f) return false;
  std::vector<uint8_t> d;
  std::fseek(f, 0, SEEK_END);
  d.resize(size_t(std::ftell(f)));
  std::fseek(f, 0, SEEK_SET);
  bool ok = std::fread(d.data(), 1, d.size(), f) == d.size();
  std::fclose(f);
  if (!ok) return false;
  auto u16 = [&](size_t o) { uint16_t v; std::memcpy(&v, &d[o], 2); return v; };
  auto u32 = [&](size_t o) { uint32_t v; std::memcpy(&v, &d[o], 4); return v; };
  auto u64 = [&](size_t o) { uint64_t v; std::memcpy(&v, &d[o], 8); return v; };
  uint32_t pe = u32(0x3C);
  uint16_t nsec = u16(pe + 6), optsz = u16(pe + 20);
  size_t opt = pe + 24;
  if (u64(opt + 24) != kImageBase) {
    std::printf("image base %llX, expected %llX\n", (unsigned long long)u64(opt + 24),
                (unsigned long long)kImageBase);
    return false;
  }
  uint32_t hdr = u32(opt + 60), size_img = u32(opt + 56);
  if (kImageBase + size_img > kHeap) return false;
  std::memcpy(N(kImageBase), d.data(), hdr);
  size_t sec = opt + optsz;
  *bss_lo = *bss_hi = 0;
  for (int i = 0; i < nsec; i++) {
    size_t s = sec + 40 * size_t(i);
    char name[9] = {};
    std::memcpy(name, &d[s], 8);
    uint32_t vs = u32(s + 8), va = u32(s + 12), rs = u32(s + 16), ro = u32(s + 20);
    std::memcpy(N(kImageBase + va), &d[ro], rs < vs || !vs ? rs : vs);
    if (!std::strcmp(name, ".data") && vs > rs) {
      *bss_lo = kImageBase + va + rs;
      *bss_hi = kImageBase + va + vs;
    }
  }
  // Imports: every slot points at the trap page. The lifted code would
  // send an indirect call through a slot to the dispatcher, which knows no
  // host function, so binding real ones natively would only move the
  // failure to the lifted side.
  uint32_t imp = u32(opt + 112 + 8);
  int trapped = 0;
  for (uint64_t desc = kImageBase + imp;; desc += 20) {
    uint32_t ilt, iat;
    std::memcpy(&ilt, N(desc), 4);
    std::memcpy(&iat, N(desc + 16), 4);
    if (!iat) break;
    if (!ilt) ilt = iat;
    for (uint64_t k = 0;; k++, trapped++) {
      uint64_t ent;
      std::memcpy(&ent, N(kImageBase + ilt + 8 * k), 8);
      if (!ent) break;
      std::memcpy(N(kImageBase + iat + 8 * k), &kTrap, 8);
    }
  }
  std::printf("image: %u bytes mapped at %llX, .bss %llX-%llX, %d import slots trapped\n",
              size_img, (unsigned long long)kImageBase, (unsigned long long)*bss_lo,
              (unsigned long long)*bss_hi, trapped);
  return true;
}

// ---- lifted functions ---------------------------------------------------------
std::map<uint64_t, recomp::GuestFn> g_lifted;
uint64_t g_sabotage = 0;

struct LiftArg {
  recomp::Ctx* c;
  recomp::GuestFn fn;
};
void RunLifted(void* p) {
  auto* a = static_cast<LiftArg*>(p);
  a->fn(*a->c);
}

// ---- per-function inputs ---------------------------------------------------------
// Generic inputs: the four argument registers each a heap pointer, zero or
// a small integer; xmm0-3 floats; every other register random.
void GenericInputs(Rng& r, Regs& in) {
  for (int i = 0; i < 16; i++) in.r[i] = r.Next();
  for (int a : {1, 2, 8, 9}) {
    uint32_t k = r.Below(10);
    in.r[a] = k < 5 ? r.HeapPtr() : k < 7 ? 0 : r.Below(k < 9 ? 64 : 0x10000);
  }
  for (int i = 0; i < 16; i++)
    for (int j = 0; j < 4; j++) {
      float f = r.Float();
      std::memcpy(&in.xmm[i][4 * j], &f, 4);
    }
}

// 0x3D8E50: the battle and effects RNG step (retail-compare.md, C3). Its
// state is the float at 0x1EF93E8, used while the dword 0x22D9138 is set.
void SetupRng(Rng& r, Regs& in) {
  uint32_t state;
  switch (r.Below(4)) {
    case 0: state = 0x458DC800; break;  // the boot seed, 4537.0f
    case 1: { float f = float(r.Below(1u << 20)); std::memcpy(&state, &f, 4); break; }
    default: state = uint32_t(r.Next());
  }
  SetBoth<uint32_t>(0x1EF93E8, state);
  uint32_t k = r.Below(8);
  SetBoth<uint32_t>(0x22D9138, k == 0 ? 0 : k == 1 ? uint32_t(r.Next()) : 1);
  float x = r.Float();
  std::memset(in.xmm[0], 0, 16);
  std::memcpy(in.xmm[0], &x, 4);
}

// 0x2FEF30(stats, out, equip): the equipment and level stat recompute
// (analysis/formats/save.md). stats is a character record + 8; out and
// equip are optional (0 or a pointer).
void SetupStats(Rng& r, Regs& in) {
  in.r[1] = r.HeapPtr();
  in.r[2] = r.Below(2) ? 0 : r.HeapPtr();
  in.r[8] = r.Below(2) ? 0 : r.HeapPtr();
  // The party table 0x236820 walks: count at 0x208E6A0, 0xF50-byte records
  // from the pointer at 0x208E688. Kept small so the walk stays in the heap.
  SetBoth<uint32_t>(0x208E6A0, 1 + r.Below(8));
  SetBoth<uint64_t>(0x208E688, kHeap + (r.Below(0x100000) & ~7u));
  // Data tables: each global points to a header whose +0x8 is the entry
  // size (u16) and +0xC the table's offset from the base pointer that
  // 0x20E600 adds (global 0x1F83530).
  SetBoth<uint64_t>(0x1F83530, kHeap);
  uint64_t hdr = kHeap + 0x380000;
  for (uint64_t g : {0x2EBF040, 0x2EBF0F8, 0x2EBF120, 0x2EBF130, 0x2EBF140, 0x2EBF148,
                     0x2EBF150}) {
    SetBoth<uint64_t>(g, hdr);
    SetBoth<uint16_t>(hdr + 8, uint16_t(4 + r.Below(0x7D)));
    SetBoth<uint32_t>(hdr + 0xC, r.Below(0x300000));
    hdr += 0x40;
  }
}

// 0x628B40(obj, desc, slot, entries, count): the render thread's
// constant-buffer fill (analysis/routine-overrides.md). Builds a valid
// object, descriptor and entry list so trials reach the transpose loops:
// random inputs alone stop at the early exits. Entries are type '0' (4x3
// matrices) or '1' (4x4); a few matrices start with the 0xFFFFFFFF end
// mark, a few destination offsets pass the object's limit, and about one
// entry in 16 is a plain copy, which calls the memcpy import and so is
// skipped natively (the in-game verify mode covers that path).
void SetupCbFill(Rng& r, Regs& in) {
  const uint64_t obj = kHeap + 0x100000, desc = kHeap + 0x110000;
  const uint64_t ents = kHeap + 0x120000, dstbuf = kHeap + 0x200000;
  const uint64_t srcbase = kHeap + 0x300000;
  in.r[1] = obj;
  in.r[2] = desc;
  in.r[8] = r.Below(4);
  in.r[9] = ents;
  SetBoth<uint64_t>(obj + 0x10, dstbuf);
  SetBoth<uint32_t>(obj + 0x28, 0x6000 + r.Below(0x2000));
  SetBoth<uint64_t>(desc + 0x28, r.Below(16) ? 1 + r.Below(1000) : 0);
  SetBoth<uint64_t>(desc + 0x38 + in.r[8] * 8, srcbase);
  const uint32_t n = 1 + r.Below(8);
  SetBoth<uint16_t>(kStackEntry + 0x20, uint16_t(n));  // 5th argument
  for (uint32_t i = 0; i < n; i++) {
    const uint64_t e = ents + i * 16;
    const uint32_t kind = r.Below(16);
    const uint8_t type = kind == 0 ? uint8_t('A' + r.Below(8)) : kind < 8 ? 0x30 : 0x31;
    const uint32_t stride = type == 0x30 ? 48 : 64;
    const uint32_t m = r.Below(10);
    const uint32_t srcoff = (r.Below(0x6000)) & ~3u;
    SetBoth<uint16_t>(e + 0, uint16_t(srcoff));
    SetBoth<uint32_t>(e + 4, (r.Below(0x7000)) & ~15u);
    SetBoth<uint32_t>(e + 8, type == 0x30 || type == 0x31 ? m * stride + r.Below(r.Below(4) ? 1 : stride)
                                                         : 4 * (1 + r.Below(32)));
    SetBoth<uint8_t>(e + 12, type);
    for (uint32_t j = 0; j < m; j++)
      SetBoth<uint32_t>(srcbase + srcoff + j * stride,
                        r.Below(12) ? uint32_t(r.Word(0)) : 0xFFFFFFFFu);
  }
}

// 0x217150(out, b, a): 4x4 float matrix product. Valid pointers, sometimes
// aliased (out == a or out == b), with ordinary values, zeros, infinities
// and an occasional NaN (the override passes those to the lifted body).
void SetupMat4(Rng& r, Regs& in) {
  uint64_t p[3];
  for (uint64_t& v : p) v = kHeap + 0x100000 + (r.Below(0x10000) & ~3u);
  const uint32_t alias = r.Below(8);
  if (alias == 0) p[0] = p[1];
  if (alias == 1) p[0] = p[2];
  for (int m = 1; m < 3; m++)
    for (int i = 0; i < 16; i++) {
      float f = r.Float();
      const uint32_t k = r.Below(64);
      if (k == 0) f = __builtin_inff();
      if (k == 1) f = -__builtin_inff();
      SetBoth<float>(p[m] + 4 * i, f);
    }
  in.r[1] = p[0];
  in.r[2] = p[1];
  in.r[8] = p[2];
}

// 0x1E25F0(s0..s7) (perf lane): AND of the box outcodes of 8 spheres (x,
// y, z, r), the pointers in rcx, rdx, r8, r9 and the stack arguments.
// Spheres cluster around an offset so the AND is often nonzero; some use
// edge-case floats.
void SetupCull8(Rng& r, Regs& in) {
  float o[3];
  for (float& v : o) v = float(int(r.Below(5)) - 2) * 1.5f;
  uint64_t p[8];
  for (uint64_t& q : p) {
    q = kHeap + (r.Below(0x3FF000) & ~3u);
    bool edge = r.Below(8) == 0;
    for (int i = 0; i < 4; i++) {
      float f = edge ? r.Float() : (float(r.Below(1u << 24)) / float(1u << 24) - 0.5f) * 2.0f;
      if (!edge && i < 3) f += o[i];
      if (!edge && i == 3) f = f * 0.75f + 0.25f;  // radius about -0.5 .. 1
      SetBoth<float>(q + 4 * i, f);
    }
  }
  in.r[1] = p[0];
  in.r[2] = p[1];
  in.r[8] = p[2];
  in.r[9] = p[3];
  for (int i = 0; i < 4; i++) SetBoth<uint64_t>(kStackEntry + 0x20 + 8 * i, p[4 + i]);
}

using Setup = void (*)(Rng&, Regs&);
Setup SetupFor(uint64_t va) {
  if (va == 0x3D8E50) return SetupRng;
  if (va == 0x2FEF30) return SetupStats;
  if (va == 0x628B40) return SetupCbFill;
  if (va == 0x217150) return SetupMat4;
  if (va == 0x1E25F0) return SetupCull8;
  return nullptr;
}

// ---- one trial -------------------------------------------------------------------
enum Outcome { kSkipped, kMatch, kMismatch };
uint64_t g_flag_diffs = 0, g_teb_skips = 0;
std::vector<void*> g_ww_buf_n, g_ww_buf_l;

// Guest VAs of the pages written since the last ResetWriteWatch; base is
// the host address of guest VA 0 (0 natively).
std::vector<uint64_t> DirtyPages(uintptr_t base, std::vector<void*>& buf) {
  ULONG_PTR count = buf.size();
  ULONG gran = 0;
  std::vector<uint64_t> out;
  if (GetWriteWatch(0, reinterpret_cast<void*>(base + kLo), kHi - kLo, buf.data(), &count,
                    &gran) != 0) {
    std::printf("GetWriteWatch failed\n");
    std::exit(3);
  }
  for (ULONG_PTR i = 0; i < count; i++) out.push_back(uintptr_t(buf[i]) - base);
  return out;
}

Outcome Trial(uint64_t va, recomp::GuestFn fn, uint64_t seed, uint64_t k, bool verbose,
              uint64_t* faults) {
  Rng r{seed * 0x100000001B3ull + k};
  // Heap and stack: fresh pointer-rich random each trial.
  static std::vector<uint8_t> fill(kStackEnd - kHeap);
  Fill(r, fill.data(), fill.size(), 70);
  PokeBoth(kHeap, fill.data(), fill.size());
  Regs in{};
  GenericInputs(r, in);
  in.r[4] = kStackEntry;
  in.flags = 0x202 | (r.Next() & 0x8D5);  // random arithmetic flags, DF clear
  in.mxcsr = 0x1F80;
  if (Setup s = SetupFor(va)) s(r, in);
  if (g_cov) {
    in.flags |= 0x100;  // trap after the first instruction of the function
    g_cov_n = 0;
  }

  ResetWriteWatch(N(kLo), kHi - kLo);
  ResetWriteWatch(L(kLo), kHi - kLo);

  // Native.
  Regs out{};
  c2_in = &in;
  c2_out = &out;
  c2_fn = va;
  Arm(g_cov ? 20000 : 200);
  int nfault = c2_call_native();
  Disarm();
  if (g_cov && !nfault)
    for (size_t i = 0; i < g_cov_n; i++) g_cov_seen[g_cov_trial[i] - kText] = 1;
  in.flags &= ~0x100ull;
  Outcome res = kMatch;
  std::vector<uint64_t> pages;
  if (nfault) {
    (*faults)++;
    if (verbose)
      std::printf("trial %llu: native %s at %llX (addr %llX), skipped\n", (unsigned long long)k,
                  g_fault_code == 0xC0DE7135 ? "timeout" : "fault",
                  (unsigned long long)g_fault_rip, (unsigned long long)g_fault_addr);
    res = kSkipped;
    pages = DirtyPages(0, g_ww_buf_n);
  } else {
    // Lifted: the same registers, and the return address the native call pushed.
    alignas(64) static recomp::Ctx c;
    c = recomp::Ctx{};
    uint64_t* cr[16] = {&c.rax, &c.rcx, &c.rdx, &c.rbx, &c.rsp, &c.rbp, &c.rsi, &c.rdi,
                        &c.r8,  &c.r9,  &c.r10, &c.r11, &c.r12, &c.r13, &c.r14, &c.r15};
    for (int i = 0; i < 16; i++) *cr[i] = in.r[i];
    c.rsp = kStackEntry - 8;
    uint64_t ret = uint64_t(&c2_native_ret);
    std::memcpy(L(c.rsp), &ret, 8);
    c.eflags = uint32_t(in.flags);
    c.mxcsr = in.mxcsr;
    for (int i = 0; i < 16; i++) std::memcpy(c.xmm[i].b, in.xmm[i], 16);
    // --sabotage VA: flip a byte of the lifted side's input, to show that a
    // difference is caught.
    if (g_sabotage) L(g_sabotage)[0] ^= 1;
    if (std::getenv("C2_DUMP")) std::fprintf(stderr, "native done, running lifted\n");
    LiftArg a{&c, fn};
    Arm(2000);
    ULONG64 cy0 = 0, cy1 = 0;
    if (g_bench) QueryThreadCycleTime(GetCurrentThread(), &cy0);
    int lfault = c2_call_guarded(&RunLifted, &a);
    if (g_bench) QueryThreadCycleTime(GetCurrentThread(), &cy1);
    Disarm();
    if (recomp::sse::g_lazy_flags) recomp::sse::EnsureHostMxcsr();
    char why[256] = "";
    if (std::getenv("C2_DUMP")) {
      for (int i = 0; i < 2; i++) {
        uint32_t a, l, n;
        std::memcpy(&a, in.xmm[i], 4);
        std::memcpy(&l, c.xmm[i].b, 4);
        std::memcpy(&n, out.xmm[i], 4);
        std::printf("xmm%d in %08X lifted %08X native %08X\n", i, a, l, n);
      }
      uint32_t ln, nn;
      std::memcpy(&ln, L(in.r[1] + 0x100), 4);
      std::memcpy(&nn, N(in.r[1] + 0x100), 4);
      std::printf("[rcx+0x100] lifted %08X native %08X; rax in %llX\n", ln, nn,
                  (unsigned long long)in.r[0]);
    }
    if (g_bench && !lfault) {
      g_bench_cycles += cy1 - cy0;
      g_bench_calls++;
    }
    if (lfault) {
      std::snprintf(why, sizeof why, "lifted %s at %llX (addr %llX)",
                    g_fault_code == 0xC0DE7135 ? "timeout" : "fault",
                    (unsigned long long)g_fault_rip, (unsigned long long)g_fault_addr);
    } else {
      // --abi (routine overrides, src/overrides.cpp): only what a Win64
      // caller can see is compared: rax, the nonvolatile registers, xmm0
      // and xmm6-15. Volatile registers hold leftovers of the body.
      constexpr uint32_t kAbiRegs = 0xF0F9;  // rax rbx rsp rbp rsi rdi r12-r15
      for (int i = 0; i < 16 && !*why; i++)
        if ((!g_abi || (kAbiRegs >> i & 1)) && *cr[i] != out.r[i])
          std::snprintf(why, sizeof why, "%s lifted %llX native %llX", kRegName[i],
                        (unsigned long long)*cr[i], (unsigned long long)out.r[i]);
      for (int i = 0; i < 16 && !*why; i++)
        if ((!g_abi || (i == 0 && !g_int_ret) || i >= 6) && std::memcmp(c.xmm[i].b, out.xmm[i], 16)) {
          uint64_t l[2], n[2];
          std::memcpy(l, c.xmm[i].b, 16);
          std::memcpy(n, out.xmm[i], 16);
          std::snprintf(why, sizeof why, "xmm%d lifted %016llX%016llX native %016llX%016llX", i,
                        (unsigned long long)l[1], (unsigned long long)l[0],
                        (unsigned long long)n[1], (unsigned long long)n[0]);
        }
      // Lazy SSE flags leave MXCSR's sticky exception bits alone by design.
      uint32_t mmask = recomp::sse::g_lazy_flags ? ~0x3Fu : ~0u;
      if (!*why && (c.mxcsr & mmask) != (out.mxcsr & mmask))
        std::snprintf(why, sizeof why, "mxcsr lifted %X native %X", c.mxcsr, out.mxcsr);
      // Flags are not preserved across a Win64 call except DF, and the last
      // flag-writing instruction often leaves some undefined (AF after shl):
      // only DF must match; other differences are counted.
      if (!*why && (c.eflags & 0x400) != (out.flags & 0x400))
        std::snprintf(why, sizeof why, "DF lifted %X native %llX", c.eflags,
                      (unsigned long long)out.flags);
      if ((c.eflags & 0x8D5) != (out.flags & 0x8D5)) g_flag_diffs++;
    }
    // A lifted fault in the first 64 KiB of the arena where the native run
    // went on is a gs-relative (TEB, TLS) access: natively it reads this
    // host thread's TEB, which the lifted side cannot share. Not comparable.
    bool teb = lfault && g_fault_code == EXCEPTION_ACCESS_VIOLATION &&
               g_fault_addr - uintptr_t(g_arena) < 0x10000;
    if (teb) {
      g_teb_skips++;
      *why = 0;
    }
    pages = DirtyPages(0, g_ww_buf_n);
    for (uint64_t p : DirtyPages(uintptr_t(g_arena), g_ww_buf_l)) pages.push_back(p);
    if (!*why && !lfault) {
      for (uint64_t p : pages)
        // Single-stepping pushes exception frames onto the native stack
        // below rsp: --coverage leaves that range out.
        if (!(g_cov && p >= kStack && p < kStackEntry) &&
            std::memcmp(N(p), L(p), kPage)) {
          // --abi: the callee's own frame below the return address and its
          // 32-byte home space above it are dead after the return.
          auto dead = [&](uint64_t a) {
            return g_abi && a >= kStack && a < kStackEntry + 0x20 &&
                   !(a >= kStackEntry - 8 && a < kStackEntry);
          };
          uint64_t o = 0;
          while (o < kPage && (N(p)[o] == L(p)[o] || dead(p + o))) o++;
          if (o == kPage) continue;
          std::snprintf(why, sizeof why, "memory at %llX: lifted %02X native %02X",
                        (unsigned long long)(p + o), L(p)[o], N(p)[o]);
          break;
        }
    }
    if (teb) {
      res = kSkipped;
    } else if (*why) {
      res = kMismatch;
      std::printf("MISMATCH %llX trial %llu (--seed %llu --trial %llu): %s; input rcx %llX\n",
                  (unsigned long long)va, (unsigned long long)k, (unsigned long long)seed,
                  (unsigned long long)k, why, (unsigned long long)in.r[1]);
    } else if (verbose) {
      std::printf("trial %llu: match, rax %llX, %zu pages written\n", (unsigned long long)k,
                  (unsigned long long)out.r[0], pages.size());
    }
  }
  // Back to the base state on both sides.
  for (uint64_t p : pages) {
    std::memcpy(N(p), &g_base[p - kLo], kPage);
    std::memcpy(L(p), &g_base[p - kLo], kPage);
  }
  return res;
}

}  // namespace

int main(int argc, char** argv) {
  std::setvbuf(stdout, nullptr, _IONBF, 0);
  const char* exe = nullptr;
  uint64_t trials = 3000, seed = 1, only = ~0ull;
  bool verbose = false, exact = false, overrides = false;
  std::vector<uint64_t> vas;
  for (int i = 1; i < argc; i++) {
    std::string a = argv[i];
    auto val = [&]() -> const char* { return i + 1 < argc ? argv[++i] : ""; };
    if (a == "--exe") exe = val();
    else if (a == "--trials") trials = std::strtoull(val(), nullptr, 0);
    else if (a == "--seed") seed = std::strtoull(val(), nullptr, 0);
    else if (a == "--trial") only = std::strtoull(val(), nullptr, 0);
    else if (a == "--verbose") verbose = true;
    else if (a == "--coverage") g_cov = true;
    else if (a == "--bench") g_bench = true;
    else if (a == "--sabotage") g_sabotage = std::strtoull(val(), nullptr, 16);
    else if (a == "--exact-sse-flags") exact = true;
    else if (a == "--abi") g_abi = true;
    else if (a == "--int-return") g_int_ret = true;
    else if (a == "--overrides") overrides = true;
    else vas.push_back(std::strtoull(a.c_str(), nullptr, 16));
  }
  if (!exe || vas.empty()) {
    std::printf("usage: ffxii_c2_test --exe FFXII_TZA.exe [--trials N] [--seed S] "
                "[--trial K] [--exact-sse-flags] [--verbose] VA...\n");
    return 2;
  }
  // Native side: reserve 0x10000-0x3800000 so nothing else lives there,
  // commit [kLo, kHi) with write watch.
  void* res = VirtualAlloc(N(kResLo), kResHi - kResLo, MEM_RESERVE | MEM_WRITE_WATCH, PAGE_NOACCESS);
  if (res != N(kResLo) ||
      !VirtualAlloc(N(kLo), kHi - kLo, MEM_COMMIT, PAGE_EXECUTE_READWRITE)) {
    std::printf("cannot map %llX-%llX natively (error %lu)\n", (unsigned long long)kResLo,
                (unsigned long long)kResHi, GetLastError());
    return 3;
  }
  // Guest arena: 16 GiB reserved, only [kLo, kHi) committed.
  constexpr uint64_t kArena = 16ull << 30;
  g_arena = static_cast<uint8_t*>(VirtualAlloc(reinterpret_cast<void*>(0x20000000000ull), kArena,
                                               MEM_RESERVE | MEM_WRITE_WATCH, PAGE_NOACCESS));
  if (!g_arena)
    g_arena = static_cast<uint8_t*>(VirtualAlloc(nullptr, kArena, MEM_RESERVE | MEM_WRITE_WATCH,
                                                 PAGE_NOACCESS));
  if (!g_arena || !VirtualAlloc(L(kLo), kHi - kLo, MEM_COMMIT, PAGE_READWRITE)) {
    std::printf("cannot reserve the guest arena\n");
    return 3;
  }
  recomp::g_guest_base = g_arena;
  // The game code module of a finished build (FFXII_CODE_DLL), as the game loads it.
  if (std::string why; !ffxii::code::Load(std::getenv("FFXII_CODE_DLL") ? std::getenv("FFXII_CODE_DLL") : "ffxii_code.dll", "", why)) {
    std::printf("%s\n", why.c_str());
    return 3;
  }
  uint64_t bss_lo, bss_hi;
  if (!LoadImage(exe, &bss_lo, &bss_hi)) {
    std::printf("cannot load %s\n", exe);
    return 3;
  }
  std::memset(N(kTrap), 0xCC, kPage);
  // Only .text and the trap page execute natively (a random function
  // pointer into the heap must fault, as the lifted dispatcher refuses it).
  DWORD old;
  if (!VirtualProtect(N(kLo), kHi - kLo, PAGE_READWRITE, &old) ||
      !VirtualProtect(N(kText), kTextEnd - kText, PAGE_EXECUTE_READ, &old) ||
      !VirtualProtect(N(kTrap), kPage, PAGE_EXECUTE_READ, &old)) {
    std::printf("VirtualProtect failed\n");
    return 3;
  }
  // .bss: pointer-rich random, fixed for the run (a function of the seed).
  {
    Rng r{seed ^ 0xB55B55ull};
    Fill(r, N(bss_lo), (bss_hi - bss_lo) & ~7ull, 90);
  }
  std::memcpy(L(kLo), N(kLo), kHi - kLo);
  g_base.assign(N(kLo), N(kHi));
  g_ww_buf_n.resize((kHi - kLo) / kPage);
  g_ww_buf_l.resize((kHi - kLo) / kPage);

  for (uint32_t i = 0; i < ffxii::code::FunctionCount(); i++)
    g_lifted[ffxii::code::Functions()[i].va] = ffxii::code::Functions()[i].fn;
  recomp::sse::g_lazy_flags = !exact && recomp::sse::kNativeSse;
  if (recomp::sse::g_lazy_flags) recomp::sse::EnsureHostMxcsr();
  ffxii::code::Sync();
  if (overrides) ffxii::overrides::Install();
  std::printf("lifted functions: %zu; SSE flags %s; seed %llu\n", g_lifted.size(),
              recomp::sse::g_lazy_flags ? "lazy (game default)" : "exact",
              (unsigned long long)seed);

  LARGE_INTEGER q;
  QueryPerformanceFrequency(&q);
  g_qpf = q.QuadPart;
  DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &g_main_thread,
                  0, FALSE, DUPLICATE_SAME_ACCESS);
  // The dispatcher (indirect calls and jumps in lifted code) needs the
  // EXE's code range; it also installs the runtime's fault handler, so
  // ours is added after it, in front.
  static recomp::Process proc;
  proc.x64 = true;
  proc.code = {{kText, kTextEnd - kText}};
  recomp::g_proc = &proc;
  recomp::InitDispatch();
  if (g_cov) {
    g_cov_trial.resize(1u << 22);
    g_cov_seen.assign(kTextEnd - kText, 0);
  }
  AddVectoredExceptionHandler(1, FaultHandler);
  CreateThread(nullptr, 0, Watchdog, nullptr, 0, nullptr);

  int bad = 0;
  for (uint64_t va : vas) {
    auto it = g_lifted.find(va);
    if (it == g_lifted.end()) {
      std::printf("%llX: not a lifted entry\n", (unsigned long long)va);
      bad++;
      continue;
    }
    uint64_t n[3] = {}, faults = 0;
    g_flag_diffs = g_teb_skips = 0;
    for (uint64_t k = 0; k < trials; k++) {
      if (only != ~0ull && k != only) continue;
      n[Trial(va, it->second, seed, k, verbose, &faults)]++;
    }
    if (g_cov) {
      size_t insns = 0, fns = 0;
      for (size_t i = 0; i < g_cov_seen.size(); i++)
        if (g_cov_seen[i]) {
          insns++;
          fns += g_lifted.count(kText + i);
          g_cov_seen[i] = 0;
        }
      std::printf("%llX: compared trials ran %zu distinct instructions natively, %zu function "
                  "entries\n", (unsigned long long)va, insns, fns);
    }
    std::printf("%llX: %llu compared, %llu mismatches, %llu skipped (native fault or timeout), "
                "%llu skipped (TEB access), %llu with other arithmetic flags at return\n",
                (unsigned long long)va, (unsigned long long)(n[kMatch] + n[kMismatch]),
                (unsigned long long)n[kMismatch], (unsigned long long)(n[kSkipped] - g_teb_skips),
                (unsigned long long)g_teb_skips, (unsigned long long)g_flag_diffs);
    if (g_bench && g_bench_calls)
      std::printf("%llX: bench %llu lifted calls, %llu cycles, %.0f cycles per call\n",
                  (unsigned long long)va, (unsigned long long)g_bench_calls,
                  (unsigned long long)g_bench_cycles, double(g_bench_cycles) / g_bench_calls);
    g_bench_cycles = g_bench_calls = 0;
    if (n[kMismatch] || !(n[kMatch] + n[kMismatch])) bad++;
  }
  std::printf("%s\n", bad ? "FAILED" : "PASSED");
  return bad ? 1 : 0;
}
