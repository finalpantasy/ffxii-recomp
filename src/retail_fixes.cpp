// Fixes for bugs that ship in the original game (Steam 1.0.4.0). The whole list,
// with the bugs that are not fixed here, is analysis/retail-bugs.md.
//
// On by default. Config > Bug Fixes (ini RetailFixes) switches all of them at once: the hooks
// stay installed and pass straight to the original while off, so the original behavior stays
// available for comparisons. --retail-fixes on|off and --no-retail-fixes (FFXII_RETAIL_FIXES,
// FFXII_NO_RETAIL_FIXES=1) override the saved choice (src/config_rows.cpp applies it), and
// FFXII_RETAIL_FIXES_OFF=id1,id2 leaves single fixes out entirely.
//
// evade-display  The Evade number in the menus and the shops is the plain sum of
//                parry, weapon and shield evade. Battle (0x3896B0) rolls the
//                three one after another, and 0x389370 first adds the license
//                bonuses, which the sum leaves out. The number shown becomes the
//                real chance to evade. Nothing in battle reads it.
// hp-bar         The overhead HP bar picks one of 26 images by HP * 100 / max / 4,
//                and image 0 is the empty bar, so anyone alive under 4% looks
//                dead. The last sliver now stays until HP is 0.
// text           Two typos in the English event text, patched as the files are
//                read: a doubled "you" (sav_b01) and "hanger" for "hangar"
//                (var_b01). Only the original bytes at the original place in a
//                file of the original size are touched, so a mod's copy is kept.
#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <initializer_list>
#include <string>

#if defined(_WIN32)
#include <windows.h>
#else
#include <sys/mman.h>
#endif

#include "guest_types.h"
#include "hook_registry.h"
#include "retail_fixes.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace ffxii::retail_fixes {
namespace {

std::atomic<bool> g_enabled{true};

enum { kEvade, kHpBar, kText, kFixCount };
Fix g_fixes[kFixCount] = {
    {"evade-display", "Evade in the menus shows the real chance", true},
    {"hp-bar", "Overhead HP bar is empty only at 0 HP", true},
    {"text", "English text typos", true},
};

template <class T>
T Rd(uint64_t va) {
  T v;
  std::memcpy(&v, recomp::g_guest_base + va, sizeof v);
  return v;
}
template <class T>
void Wr(uint64_t va, T v) { std::memcpy(recomp::g_guest_base + va, &v, sizeof v); }

// Calls guest code and puts every register back, so a hook can do it before the
// original runs. Returns rax.
uint64_t Call(recomp::Ctx& c, uint64_t va, std::initializer_list<uint64_t> args) {
  const recomp::Ctx keep = c;
  recomp::CallGuest(c, va, args);
  const uint64_t r = c.rax;
  c = keep;
  return r;
}

// --- evade-display -------------------------------------------------------------
// Character record (as the stat code sees it, 0x24 before the party record):
// +4 class, +5 kind (0 = party), +0x24 stats, +0x68 and +0x78 augment bits (from
// equipment and from licenses). Stats: +0xD parry, +0xE weapon evade, +0xF shield
// evade, +0x11 the number shown.
constexpr uint64_t kParty = 0x21B2938 - 0x24, kRecord = 0x1C8;
constexpr int kRecords = 40;
constexpr uint64_t kAugments = 0x2EBF040;  // -> {+8 u16 stride, +0xC handle}

recomp::GuestFn g_orig_stats = nullptr, g_orig_load = nullptr;

bool HasAugment(uint64_t rec, int id) {
  return ((Rd<uint8_t>(rec + 0x68 + id / 8) | Rd<uint8_t>(rec + 0x78 + id / 8)) >> (id % 8)) & 1;
}

// The same steps as 0x389370 and 0x3896B0.
void ShowRealEvade(recomp::Ctx& c, uint64_t rec, uint64_t stats) {
  int parry = Rd<uint8_t>(stats + 0xD), shield = Rd<uint8_t>(stats + 0xF);
  const int weapon = Rd<uint8_t>(stats + 0xE);
  // 0x2F8E90 tells guests and summons (classes 0x1B to 0x27) from the six leads.
  const bool lead = uint8_t(Rd<uint8_t>(rec + 4) - 0x1B) > 0xC;
  if (HasAugment(rec, 4) && (lead || parry)) parry += 30;
  if (shield) {
    const uint64_t table = Rd<uint64_t>(kAugments);
    const uint64_t rows = table ? uint32_t(Call(c, 0x20E600, {Rd<uint32_t>(table + 0xC)})) : 0;
    if (rows)
      for (int id : {0x58, 0x59, 0x5A, 3})
        if (HasAugment(rec, id)) shield += Rd<uint16_t>(rows + Rd<uint16_t>(table + 8) * id + 4);
  }
  int hit = 1000000;  // chance that all three rolls miss, in millionths
  for (int e : {parry, weapon, shield}) hit = hit / 100 * (100 - std::min(e, 100));
  Wr<uint8_t>(stats + 0x11, uint8_t((1000000 - hit + 5000) / 10000));
}

// 0x2FEF30(record, stats or null, equipment or null): builds the stats, both for
// the character and for the equipment preview.
void StatsHook(recomp::Ctx& c) {
  const uint64_t rec = c.rcx, stats = c.rdx ? c.rdx : c.rcx + 0x24;
  g_orig_stats(c);
  if (g_enabled.load(std::memory_order_relaxed) && rec && Rd<uint8_t>(rec + 5) == 0) ShowRealEvade(c, rec, stats);
}

// 0x233C10, the first save function after the load copy: a save holds the number
// the game stored, so work it out again.
void LoadHook(recomp::Ctx& c) {
  g_orig_load(c);
  if (!g_enabled.load(std::memory_order_relaxed)) return;
  for (int i = 0; i < kRecords; ++i) {
    const uint64_t rec = kParty + i * kRecord;
    if (Rd<uint8_t>(rec + 5) == 0 && Rd<uint32_t>(rec + 0x24)) ShowRealEvade(c, rec, rec + 0x24);
  }
}

// --- hp-bar --------------------------------------------------------------------
constexpr uint64_t kBarImages = 0x916F08;  // 26 bytes, read only at 0x2C83AB
constexpr uint8_t kBarEmpty = 0x15, kBarSliver = 0x14;
recomp::GuestFn g_orig_bar = nullptr;

// 0x2C8310(?, actor, shown, ...): draws one bar. 0x320640(actor, 0, 0) is its HP.
void BarHook(recomp::Ctx& c) {
  if (!g_enabled.load(std::memory_order_relaxed)) {
    Wr<uint8_t>(kBarImages, kBarEmpty);
  } else if (uint16_t(c.r8)) {
    const bool alive = int32_t(Call(c, 0x320640, {c.rdx, 0, 0})) > 0;
    Wr<uint8_t>(kBarImages, alive ? kBarSliver : kBarEmpty);
  }
  g_orig_bar(c);
}

// The table is in the exe's read-only data.
bool MakeWritable(uint64_t va) {
  uint8_t* p = recomp::g_guest_base + (va & ~uint64_t(0xFFF));
#if defined(_WIN32)
  DWORD old;
  return VirtualProtect(p, 0x1000, PAGE_READWRITE, &old) != 0;
#else
  return mprotect(p, 0x1000, PROT_READ | PROT_WRITE) == 0;
#endif
}

// --- text ----------------------------------------------------------------------
struct Typo {
  const char* file;
  uint64_t size;    // of the whole file
  uint64_t offset;  // of `was`
  uint32_t len;
  const char* was;
  const char* now;
};
// The game's character set: space 04, line break 02, a-z 3A-53, "!" 99, end 00.
// "hanger off" -> "hangar off".
#define HANGER "\x41\x3A\x47\x40\x3E\x4B\x04\x48\x3F\x3F"
#define HANGAR "\x41\x3A\x47\x40\x3A\x4B\x04\x48\x3F\x3F"
constexpr Typo kTypos[] = {
    // "you / you luck!" -> "you / luck!"; strings are found by offset, so the rest
    // stays in place and the freed bytes become terminators.
    {"sav_b01.ebp", 328512, 0x4998C, 17,
     "\x52\x48\x4E\x02\x52\x48\x4E\x04\x45\x4E\x3C\x44\x99\x00\x0F\x3B\x81",
     "\x52\x48\x4E\x02\x45\x4E\x3C\x44\x99\x00\x00\x00\x00\x00\x0F\x3B\x81"},
    {"var_b01.ebp", 163840, 0x2712A, 10, HANGER, HANGAR},
    {"var_b01.ebp", 163840, 0x271AD, 10, HANGER, HANGAR},
    {"var_b01.ebp", 163840, 0x27230, 10, HANGER, HANGAR},
};
#undef HANGER
#undef HANGAR
recomp::GuestFn g_orig_read = nullptr;

// 0x215110(reader, dst, length) -> bytes: one read of an archive file. The caller
// moves the reader's position afterwards.
void ReadHook(recomp::Ctx& c) {
  const auto* reader = guest::At<guest::VbfReader>(c.rcx);
  const uint64_t pos = reader->position, dst = c.rdx;
  const uint64_t size = reader->entry ? guest::At<guest::VbfEntry>(reader->entry)->size : 0;
  g_orig_read(c);
  const uint64_t got = uint32_t(c.rax);
  if (!g_enabled.load(std::memory_order_relaxed)) return;
  for (const Typo& t : kTypos) {
    if (size != t.size || t.offset < pos || t.offset + t.len > pos + got) continue;
    uint8_t* p = recomp::g_guest_base + dst + (t.offset - pos);
    if (std::memcmp(p, t.was, t.len) != 0) continue;
    std::memcpy(p, t.now, t.len);
    std::fprintf(stderr, "[retail-fixes] text: %s +0x%llX\n", t.file, (unsigned long long)t.offset);
  }
}

bool Listed(const char* list, const char* id) {
  return list && ("," + std::string(list) + ",").find("," + std::string(id) + ",") != std::string::npos;
}

}  // namespace

const Fix* List(int* count) {
  if (count) *count = kFixCount;
  return g_fixes;
}

bool Enabled() { return g_enabled.load(); }

void SetEnabled(bool on) {
  if (g_enabled.exchange(on) != on) std::fprintf(stderr, "[retail-fixes] %s\n", on ? "on" : "off");
}

void Install() {
  const char* off = std::getenv("FFXII_RETAIL_FIXES_OFF");
  for (Fix& f : g_fixes) f.on = !Listed(off, f.id);

  constexpr const char* kOwner = "retail_fixes";
  if (g_fixes[kEvade].on)
    g_fixes[kEvade].on = hooks::Install(0x2FEF30, StatsHook, &g_orig_stats, kOwner) &&
                         hooks::Install(0x233C10, LoadHook, &g_orig_load, kOwner);
  if (g_fixes[kHpBar].on)
    g_fixes[kHpBar].on = MakeWritable(kBarImages) && hooks::Install(0x2C8310, BarHook, &g_orig_bar, kOwner);
  if (g_fixes[kText].on) g_fixes[kText].on = hooks::Install(0x215110, ReadHook, &g_orig_read, kOwner);

  for (const Fix& f : g_fixes) std::fprintf(stderr, "[retail-fixes] %s: %s\n", f.id, f.on ? "installed" : "left out");
}

}  // namespace ffxii::retail_fixes
