// Routine overrides; see overrides.h and analysis/routine-overrides.md.
//
// Rules for an override:
// - Same effect as the retail function on everything a Win64 caller can
//   observe: rax (or xmm0), the nonvolatile registers rbx rbp rsi rdi
//   r12-r15 xmm6-15, rsp after the return, and guest memory except the
//   callee's own dead stack frame. ffxii_c2_test --abi checks exactly that.
// - It ends like a `ret`: pops the return address the caller pushed.
// - Only functions that touch XMM or MXCSR somewhere in their call tree:
//   a hook on an XMM-clean function turns the XMM-clean call fast path
//   off for the whole game (SwARc lifted_table.cpp).

#include "overrides.h"

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <atomic>
#include <cstring>
#include <mutex>
#include <vector>

#define RECOMP_LIFT_X64 1
#include "x86/lifted.h"
#include "x86/sse_quiet.h"

// Float overrides must round exactly like the retail mulss/addss: no FMA.
#pragma clang fp contract(off)

namespace ffxii::overrides {
namespace {

using recomp::Ctx;

inline uint8_t* G(uint64_t va) { return recomp::g_guest_base + va; }
template <class T>
inline T Rd(uint64_t va) {
  T v;
  std::memcpy(&v, G(va), sizeof v);
  return v;
}
template <class T>
inline void Wr(uint64_t va, T v) {
  std::memcpy(G(va), &v, sizeof v);
}
// The `ret` at the end of the replaced function.
inline void Ret(Ctx& c) { c.rsp += 8; }

// Guest memory writes of an override go through a Sink: Direct writes
// guest memory; Record keeps them (FFXII_OVERRIDE_VERIFY=1), so the lifted
// body can run on the untouched state and its result be compared.
struct Direct {
  void Write(uint64_t va, const void* p, size_t n) { std::memmove(G(va), p, n); }
  void Move(uint64_t dst, uint64_t src, size_t n) { std::memmove(G(dst), G(src), n); }
};
struct Record {
  struct W {
    uint64_t va;
    std::vector<uint8_t> b;
  };
  std::vector<W> w;
  void Write(uint64_t va, const void* p, size_t n) {
    w.push_back({va, std::vector<uint8_t>((const uint8_t*)p, (const uint8_t*)p + n)});
  }
  void Move(uint64_t dst, uint64_t src, size_t n) { Write(dst, G(src), n); }
};

struct VerifyStats {
  std::atomic<uint64_t> calls{0}, bad{0};
};
bool g_verify = false;

// ---------------------------------------------------------------------
// 0x628B40: constant-buffer fill on the render thread (hotprof fight run
// 2026-12-03: 7-10% of the render thread). Called as
//   bool f(Obj* rcx, Desc* rdx, int r8d, Entry* r9, u16 count /*5th arg*/)
// For each of `count` 16-byte entries at r9 (u16 src offset at -4 from the
// cursor, u32 dst offset, u32 size, u8 type), when dst offset is below
// [rcx+0x28]: dst = [rcx+0x10] + dst offset, src = [rdx+0x38+r8d*8] + src
// offset, and by type:
//   '0'  size/48 matrices, 4 rows of 3 floats -> 3 rows of 4 (transpose)
//   '1'  size/64 4x4 matrices, transposed
//   else memcpy(dst, src, size)
// A matrix whose first dword is 0xFFFFFFFF ends that entry. Floats move as
// bits (movss), so the copies are integer moves. rax follows the retail
// register flow (see the asm at 0x628BB0-0x6294F7): low byte 1 at the end.
template <class Sink>
bool Body628B40(Ctx& c, Sink& out) {
  uint64_t rax = c.rax;
  if (Rd<uint64_t>(c.rdx + 0x28) != 0) {
    const uint64_t r14 = Rd<uint64_t>(c.rdx + 0x38 + int64_t(int32_t(uint32_t(c.r8))) * 8);
    const uint16_t count = Rd<uint16_t>(c.rsp + 0x28);
    rax = count;
    if (count && r14 && c.r9) {
      const uint64_t obj = c.rcx;
      uint64_t cur = c.r9 + 4;
      for (uint32_t n = count; n; n--, cur += 0x10) {
        const uint32_t dstoff = Rd<uint32_t>(cur);
        if (dstoff >= Rd<uint32_t>(obj + 0x28)) continue;
        const uint64_t src = r14 + Rd<uint16_t>(cur - 4);
        const uint32_t size = Rd<uint32_t>(cur + 4);
        const uint8_t type = Rd<uint8_t>(cur + 8);
        uint64_t dst = Rd<uint64_t>(obj + 0x10) + dstoff;
        if (type == 0x30 || type == 0x31) {
          uint32_t m, rows, stride;
          if (type == 0x30) {
            const unsigned __int128 p = (unsigned __int128)0xAAAAAAAAAAAAAAABull * size;
            rax = uint64_t(p);
            m = uint32_t(uint64_t(p >> 64) >> 5);
            rows = 3, stride = 48;
          } else {
            m = size >> 6;
            rows = 4, stride = 64;
          }
          uint64_t s = src;
          for (uint32_t k = 0; k < m; k++, s += stride, dst += stride) {
            if (Rd<uint32_t>(s) == 0xFFFFFFFFu) break;
            // The retail loop is unrolled by four over every full group
            // (k = 4t..4t+3 < m) and sets eax = m - 3 once a group's
            // fourth matrix passes its end check.
            if (k % 4 == 3) rax = uint32_t(m - 3);
            uint32_t in[16], o[16];
            std::memcpy(in, G(s), stride);
            for (uint32_t i = 0; i < rows; i++)
              for (uint32_t j = 0; j < 4; j++) o[i * 4 + j] = in[j * rows + i];
            out.Write(dst, o, stride);
          }
        } else {
          out.Move(dst, src, size);
          rax = dst;
        }
      }
    }
  }
  c.rax = (rax & ~0xFFull) | 1;
  Ret(c);
  return true;
}

// ---------------------------------------------------------------------
// Float overrides below need the default guest MXCSR (masked, round to
// nearest, no DAZ/FTZ) and lazy SSE flags; otherwise (or on --exact-sse-flags)
// they return false and the lifted body runs, since it keeps sticky flags.
inline bool FloatOk(const Ctx& c) { return recomp::sse::quiet::Lazy(c); }

// 0x1E25F0: AND of the box outcodes of 8 spheres (x, y, z, r); pointers in
// rcx, rdx, r8, r9 and the stack arguments at rsp+0x28..0x40 (2.9% of the
// game thread). Per sphere: 1 x-r>0, 2 y-r>0, 4 z-r>0, 8 x+r<0, 0x10 y+r<0,
// 0x20 z+r<0. Retail is branchless comiss + cmova/seta; comiss with a NaN is
// unordered, which no `a` condition takes, and C++ `>` is false for NaN too.
// Result in eax, zero-extended. No memory writes.
inline uint32_t Outcode(uint64_t p) {
  const float x = Rd<float>(p), y = Rd<float>(p + 4), z = Rd<float>(p + 8), w = Rd<float>(p + 12);
  uint32_t m = 0;
  m |= (x - w > 0.0f) ? 0x01u : 0u;
  m |= (y - w > 0.0f) ? 0x02u : 0u;
  m |= (z - w > 0.0f) ? 0x04u : 0u;
  m |= (0.0f > x + w) ? 0x08u : 0u;
  m |= (0.0f > y + w) ? 0x10u : 0u;
  m |= (0.0f > z + w) ? 0x20u : 0u;
  return m;
}
template <class Sink>
bool Body1E25F0(Ctx& c, Sink&) {
  if (!FloatOk(c)) return false;
  uint32_t m = Outcode(c.rcx) & Outcode(c.rdx) & Outcode(c.r8) & Outcode(c.r9);
  for (int i = 0; i < 4; i++) m &= Outcode(Rd<uint64_t>(c.rsp + 0x28 + 8 * i));
  c.rax = m;
  Ret(c);
  return true;
}

// Each override: Body<Sink> above, then this wrapper. In verify mode the
// override runs into a Record on a copy of the registers, the lifted body
// (orig) runs for real, and every recorded byte, rax and rsp are compared.
template <bool (*Body)(Ctx&, Direct&), bool (*BodyRec)(Ctx&, Record&), int kSlot>
void Wrap(Ctx& c);

recomp::GuestFn g_orig[8];
VerifyStats g_vstats[8];
const char* g_vname[8];

template <bool (*Body)(Ctx&, Direct&), bool (*BodyRec)(Ctx&, Record&), int kSlot>
void Wrap(Ctx& c) {
  if (!g_verify) {
    Direct d;
    if (!Body(c, d)) g_orig[kSlot](c);  // declined: the lifted body runs
    return;
  }
  Ctx mine = c;
  Record rec;
  if (!BodyRec(mine, rec)) {
    g_orig[kSlot](c);
    return;
  }
  g_orig[kSlot](c);
  bool ok = mine.rax == c.rax && mine.rsp == c.rsp;
  for (const Record::W& w : rec.w)
    if (std::memcmp(G(w.va), w.b.data(), w.b.size())) ok = false;
  const uint64_t n = ++g_vstats[kSlot].calls;
  if (!ok) {
    const uint64_t b = ++g_vstats[kSlot].bad;
    if (b <= 5)
      std::fprintf(stderr, "[overrides] VERIFY MISMATCH %s call %llu: rax %llX vs lifted %llX, %zu writes\n",
                   g_vname[kSlot], (unsigned long long)n, (unsigned long long)mine.rax,
                   (unsigned long long)c.rax, rec.w.size());
  }
  if ((n & (n - 1)) == 0 && n >= 1024)
    std::fprintf(stderr, "[overrides] verify %s: %llu calls, %llu mismatches\n", g_vname[kSlot],
                 (unsigned long long)n, (unsigned long long)g_vstats[kSlot].bad.load());
}

struct Override {
  uint64_t va;
  recomp::GuestFn fn;
  const char* what;
};

// Filled in from hotprof rankings; one row per verified override.
const Override kOverrides[] = {
    {0x628B40, Wrap<Body628B40<Direct>, Body628B40<Record>, 0>, "constant-buffer fill (matrix transposes)"},
    {0x1E25F0, Wrap<Body1E25F0<Direct>, Body1E25F0<Record>, 1>, "8-sphere outcode AND (cull test)"},
};

}  // namespace

int Install() {
  if (const char* e = std::getenv("FFXII_NO_OVERRIDES"); e && *e && *e != '0') {
    std::fprintf(stderr, "[overrides] off (FFXII_NO_OVERRIDES)\n");
    return 0;
  }
  if (const char* e = std::getenv("FFXII_OVERRIDE_VERIFY"); e && *e && *e != '0') {
    g_verify = true;
    std::fprintf(stderr, "[overrides] verify mode: each call is checked against the lifted body\n");
  }
  int n = 0;
  for (size_t i = 0; i < sizeof kOverrides / sizeof kOverrides[0]; i++) {
    const Override& o = kOverrides[i];  // row i is Wrap's kSlot
    if (!o.fn) continue;
    recomp::GuestFn orig = nullptr;
    g_vname[i] = o.what;
    if (recomp::SetEntryHook(o.va, o.fn, &orig)) {
      g_orig[i] = orig;
      n++;
    } else {
      std::fprintf(stderr, "[overrides] %llX (%s) not installed\n", (unsigned long long)o.va, o.what);
    }
  }
  std::fprintf(stderr, "[overrides] %d installed\n", n);
  return n;
}

}  // namespace ffxii::overrides
