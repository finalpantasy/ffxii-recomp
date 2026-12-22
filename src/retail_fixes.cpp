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
// equip-preview  Previews (the highlighted item on the Equip screen, shops) took
//                the evade augments from the worn gear, so an accessory that
//                adds one (item 0x116A adds the parry bonus) did not raise the
//                previewed Evade. They now come from the previewed gear, the
//                class and the learned licenses, as the full recompute 0x30FED0
//                builds them.
// hp-bar         The overhead HP bar picks one of 26 images by HP * 100 / max / 4,
//                and image 0 is the empty bar, so anyone alive under 4% looks
//                dead. The last sliver now stays until HP is 0.
// text           Two typos in the English event text, patched as the files are
//                read: a doubled "you" (sav_b01) and "hanger" for "hangar"
//                (var_b01). Only the original bytes at the original place in a
//                file of the original size are touched, so a mod's copy is kept.
//
// Two crashes are always fixed, whatever the switch says: stealing from a target with no
// steal list (kEmptySteal) and an area load that meets a material without its main texture
// (SamplerHook).
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <initializer_list>
#include <optional>
#include <string>
#include <thread>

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

namespace recomp {
uint64_t HeapAllocProcess(uint64_t size, bool zero);
}

namespace ffxii::retail_fixes {
namespace {

std::atomic<bool> g_enabled{true};

enum { kEvade, kPreview, kHpBar, kText, kFixCount };
Fix g_fixes[kFixCount] = {
    {"evade-display", "Evade in the menus shows the real chance", true},
    {"equip-preview", "Equip previews count the previewed accessory's augment", true},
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
constexpr uint64_t kEmptySteal = 0x2F97F00;  // free guest space after the moved Config table
std::atomic<bool> g_refresh{false};
uint64_t g_scratch = 0;

bool HasAugment(uint64_t rec, int id) {
  return ((Rd<uint8_t>(rec + 0x68 + id / 8) | Rd<uint8_t>(rec + 0x78 + id / 8)) >> (id % 8)) & 1;
}

// Row `i` of a game table {+8 u16 stride, +0xC handle}, or 0.
uint64_t TableRow(recomp::Ctx& c, uint64_t global, uint32_t i) {
  const uint64_t t = Rd<uint64_t>(global);
  const uint64_t rows = t ? uint32_t(Call(c, 0x20E600, {Rd<uint32_t>(t + 0xC)})) : 0;
  return rows ? rows + uint64_t(Rd<uint16_t>(t + 8)) * i : 0;
}

// The augment an item adds while equipped, or -1. The full recompute 0x30FED0
// takes one from each equipped accessory: gear row +0x1A when 0x31E9A0 says 3.
int GearAugment(recomp::Ctx& c, uint16_t id) {
  if (id < 0x1000 || id == 0xFFFF || !uint32_t(Call(c, 0x322C50, {6, id, 0}))) return -1;
  const uint64_t row = TableRow(c, 0x2EBF0F8, id - 0x1000u);
  if (!row || uint32_t(Call(c, 0x31E9A0, {row})) != 3) return -1;
  const uint8_t a = Rd<uint8_t>(row + 0x1A);
  return a == 0xFF ? -1 : a;
}

// Whether augment `id` comes from something other than gear, as 0x30FED0 builds
// it for a party member: the class masks (+0x50, +0x54) and learned licenses
// (bit i at record +0x194; license rows of type 2 list up to eight augments).
bool OtherAugment(recomp::Ctx& c, uint64_t rec, int id) {
  if (id < 64)
    if (const uint64_t cls = TableRow(c, 0x2EBF130, Rd<uint8_t>(rec + 4)))
      if ((Rd<uint32_t>(cls + 0x50 + 4 * (id / 32)) >> (id % 32)) & 1) return true;
  // The table is looked up once and each license type asked once: this runs for
  // every highlighted item in the Equip list and shops.
  const uint64_t first = TableRow(c, 0x2EBF038, 0);
  if (!first) return false;
  const uint64_t stride = Rd<uint16_t>(Rd<uint64_t>(0x2EBF038) + 8);
  int8_t kind[256];
  std::memset(kind, -1, sizeof kind);
  for (uint32_t i = 0; i < 0x169; ++i) {
    if (!((Rd<uint8_t>(rec + 0x194 + i / 8) >> (i % 8)) & 1)) continue;
    const uint64_t row = first + stride * i;
    const uint8_t type = Rd<uint8_t>(row + 5);
    if (kind[type] < 0) kind[type] = int8_t(uint32_t(Call(c, 0x323890, {type})) == 2);
    if (!kind[type]) continue;
    for (int k = 0; k < 8; ++k)
      if (Rd<uint16_t>(row + 8 + 2 * k) == id) return true;
  }
  return false;
}

// The augments of the worn gear and of the previewed gear at `equip` (five item
// ids each), looked up once per stats build.
struct GearAugments {
  int worn[5], preview[5];
  GearAugments(recomp::Ctx& c, uint64_t rec, uint64_t equip) {
    for (int k = 0; k < 5; ++k) {
      worn[k] = GearAugment(c, Rd<uint16_t>(rec + 0x50 + 2 * k));
      preview[k] = GearAugment(c, Rd<uint16_t>(equip + 2 * k));
    }
  }
};

// Augment `id` with the previewed gear instead of the worn gear.
bool PreviewAugment(recomp::Ctx& c, uint64_t rec, const GearAugments& g, int id) {
  bool worn = false, preview = false;
  for (int k = 0; k < 5; ++k) {
    worn |= g.worn[k] == id;
    preview |= g.preview[k] == id;
  }
  if (preview) return true;
  if (!HasAugment(rec, id)) return false;
  return !worn || OtherAugment(c, rec, id);
}

// The same steps as 0x389370 and 0x3896B0. `equip` is previewed gear, or 0 for
// the worn gear.
void ShowRealEvade(recomp::Ctx& c, uint64_t rec, uint64_t stats, uint64_t equip = 0) {
  std::optional<GearAugments> gear;
  auto has = [&](int id) {
    if (!equip) return HasAugment(rec, id);
    if (!gear) gear.emplace(c, rec, equip);
    return PreviewAugment(c, rec, *gear, id);
  };
  int parry = Rd<uint8_t>(stats + 0xD), shield = Rd<uint8_t>(stats + 0xF);
  const int weapon = Rd<uint8_t>(stats + 0xE);
  // 0x2F8E90 tells guests and summons (classes 0x1B to 0x27) from the six leads.
  const bool lead = uint8_t(Rd<uint8_t>(rec + 4) - 0x1B) > 0xC;
  if (has(4) && (lead || parry)) parry += 30;
  if (shield) {
    const uint64_t table = Rd<uint64_t>(kAugments);
    const uint64_t rows = table ? uint32_t(Call(c, 0x20E600, {Rd<uint32_t>(table + 0xC)})) : 0;
    if (rows)
      for (int id : {0x58, 0x59, 0x5A, 3})
        if (has(id)) shield += Rd<uint16_t>(rows + Rd<uint16_t>(table + 8) * id + 4);
  }
  int hit = 1000000;  // chance that all three rolls miss, in millionths
  for (int e : {parry, weapon, shield}) hit = hit / 100 * (100 - std::min(e, 100));
  Wr<uint8_t>(stats + 0x11, uint8_t((1000000 - hit + 5000) / 10000));
}

// 0x2FEF30(record, stats or null, equipment or null): builds the stats, both for
// the character and for the equipment preview.
void StatsHook(recomp::Ctx& c) {
  const uint64_t rec = c.rcx, stats = c.rdx ? c.rdx : c.rcx + 0x24;
  // A preview (the Equip screen's highlighted item, shops) passes other gear;
  // its augments count, not the worn gear's (equip-preview).
  const uint64_t equip = c.r8 && c.r8 != rec + 0x50 && g_fixes[kPreview].on ? c.r8 : 0;
  g_orig_stats(c);
  if (g_enabled.load(std::memory_order_relaxed) && rec && Rd<uint8_t>(rec + 5) == 0) ShowRealEvade(c, rec, stats, equip);
}

// 0x233C10, the first save function after the load copy: a save holds the number
// the game stored, so work it out again.
void LoadHook(recomp::Ctx& c) {
  g_orig_load(c);
  if (!g_enabled.load(std::memory_order_relaxed)) {
    g_refresh = true;  // a save made with the fixes on holds the fixed number
    return;
  }
  for (int i = 0; i < kRecords; ++i) {
    const uint64_t rec = kParty + i * kRecord;
    if (Rd<uint8_t>(rec + 5) == 0 && Rd<uint32_t>(rec + 0x24)) ShowRealEvade(c, rec, rec + 0x24);
  }
}

// Switching the fixes rewrites every party member's shown Evade on the next
// field frame: 0x2FEF30 builds into a scratch block (StatsHook decides retail
// or fixed), and only byte +0x11 is copied, so no other cached stat moves.

void RefreshEvade(recomp::Ctx& c) {
  if (!g_refresh.exchange(false) || !g_orig_stats) return;
  if (!g_scratch) g_scratch = recomp::HeapAllocProcess(0x40, true);
  if (!g_scratch) return;
  int n = 0;
  for (int i = 0; i < kRecords; ++i) {
    const uint64_t rec = kParty + i * kRecord;
    if (Rd<uint8_t>(rec + 5) != 0 || !Rd<uint32_t>(rec + 0x24)) continue;
    Call(c, 0x2FEF30, {rec, g_scratch, rec + 0x50});
    Wr<uint8_t>(rec + 0x24 + 0x11, Rd<uint8_t>(g_scratch + 0x11));
    ++n;
  }
  std::fprintf(stderr, "[retail-fixes] shown Evade rebuilt for %d members\n", n);
}

// --- hp-bar --------------------------------------------------------------------
constexpr uint64_t kBarImages = 0x916F08;  // 26 bytes, read only at 0x2C83AB
constexpr uint8_t kBarEmpty = 0x15, kBarSliver = 0x14;
recomp::GuestFn g_orig_bar = nullptr;

// 0x2C8310(?, actor, shown, ...): draws one bar. 0x320640(actor, 0, 0) is its HP.
void BarHook(recomp::Ctx& c) {
  RefreshEvade(c);
  // A shown value of 0 is an empty bar; without this a KO'd member drawn after a
  // living one under 4% would get that member's sliver.
  if (!g_enabled.load(std::memory_order_relaxed) || !uint16_t(c.r8)) {
    Wr<uint8_t>(kBarImages, kBarEmpty);
  } else {
    const bool alive = int32_t(Call(c, 0x320640, {c.rdx, 0, 0})) > 0;
    Wr<uint8_t>(kBarImages, alive ? kBarSliver : kBarEmpty);
  }
  g_orig_bar(c);
}

// --- area-load crash -----------------------------------------------------------
// While an area loads, 0x1A5B30 asks 0x1E3F70 for every mesh's main texture, the material
// parameter "TextureSampler". 0x1E3F70 looks the name up in the parameter class (0x18D240)
// and uses the answer without a check, so a material that lacks the parameter ended the game
// (seen once in map 0x2C8). A material with no parameters at all gives 0, "no texture", and
// 0x1A5B30 handles that, so a missing one gives 0 too.
//
// material +0x20 -> {u32 count, then at +8 the set (one) or a pointer to the sets (more)};
// set {-> class, -> values {u32 size, ...}}; class: two field lists {u32 count, -> fields} at
// +0x40 and +0x50; field, 0x18 bytes: +8 -> name (bit 0 is a tag), +0x10 u16 offset, +0x12 size.
recomp::GuestFn g_orig_sampler = nullptr;

bool HasParameter(recomp::Ctx& c, uint64_t set, uint64_t name) {
  const uint64_t cls = Rd<uint64_t>(set), values = Rd<uint64_t>(set + 8);
  const uint64_t field = cls ? Call(c, 0x18D240, {cls, name}) : 0;
  if (!field || !values) return false;
  const uint32_t at = Rd<uint16_t>(field + 0x10), size = Rd<uint16_t>(field + 0x12) & 0x1FFF;
  return at >= 4 && at + size <= Rd<uint32_t>(values);
}

std::string FieldNames(uint64_t cls) {
  std::string out;
  for (uint64_t list : {cls + 0x40, cls + 0x50}) {
    const uint32_t n = Rd<uint32_t>(list) & 0x7FFFFFFF;
    const uint64_t fields = Rd<uint64_t>(list + 8);
    for (uint32_t i = 0; fields && i < n && i < 24; ++i) {
      const uint64_t name = Rd<uint64_t>(fields + 0x18 * i + 8) & ~uint64_t(1);
      if (!name) continue;
      const char* s = reinterpret_cast<const char*>(recomp::g_guest_base + name);
      out += (out.empty() ? "" : " ") + std::string(s, strnlen(s, 48));
    }
  }
  return out;
}

void SamplerHook(recomp::Ctx& c) {
  const uint64_t material = c.rcx, name = c.rdx;
  const uint64_t sets = Rd<uint64_t>(material + 0x20);
  const uint32_t count = Rd<uint32_t>(sets) & 0x7FFFFFFF;
  const uint64_t set = count ? Rd<uint64_t>(count > 1 ? Rd<uint64_t>(sets + 8) : sets + 8) : 0;
  if (!count || HasParameter(c, set, name)) return g_orig_sampler(c);

  // Why it was missing is not known. If another thread was still filling the class in, a
  // short wait gives the right texture; the budget keeps odd mod models from slowing loads.
  static std::atomic<int> waits{40}, lines{8};
  int waited = 0;
  bool found = false;
  while (!found && waits.fetch_sub(1) > 0) {
    std::this_thread::sleep_for(std::chrono::milliseconds(5));
    ++waited;
    found = HasParameter(c, set, name);
  }
  if (lines.fetch_sub(1) > 0) {
    const uint64_t cls = Rd<uint64_t>(set);
    std::fprintf(stderr, "[retail-fixes] map %X: material %llX %s after %d ms (class %llX: %s)\n",
                 Rd<uint32_t>(0x2164280 + 0x1244), (unsigned long long)material,
                 found ? "got its main texture" : "has no main texture, drawn without one", waited * 5,
                 (unsigned long long)cls, cls ? FieldNames(cls).c_str() : "none");
  }
  if (found) return g_orig_sampler(c);
  c.rax = 0;
  c.rsp += 8;  // ret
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
  if (!g_enabled.load(std::memory_order_relaxed) || got > size) return;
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
  if (g_enabled.exchange(on) == on) return;
  std::fprintf(stderr, "[retail-fixes] %s\n", on ? "on" : "off");
  g_refresh = true;
}

void Install() {
  // The empty steal list the manifest patch at 0x3903D7 points a non-foe Steal target at
  // (always on: it replaces a crash).
  for (uint64_t at : {kEmptySteal + 0x32, kEmptySteal + 0x34, kEmptySteal + 0x36}) Wr<uint16_t>(at, 0xFFFF);
  const char* off = std::getenv("FFXII_RETAIL_FIXES_OFF");
  for (Fix& f : g_fixes) f.on = !Listed(off, f.id);

  constexpr const char* kOwner = "retail_fixes";
  // Always on as well. The function is XMM-clean and so is the hook.
  if (!hooks::InstallXmmSafe(0x1E3F70, SamplerHook, &g_orig_sampler, kOwner))
    std::fprintf(stderr, "[retail-fixes] area-load guard not installed\n");
  if (g_fixes[kEvade].on)
    g_fixes[kEvade].on = hooks::Install(0x2FEF30, StatsHook, &g_orig_stats, kOwner) &&
                         hooks::Install(0x233C10, LoadHook, &g_orig_load, kOwner);
  g_fixes[kPreview].on = g_fixes[kPreview].on && g_fixes[kEvade].on;
  if (g_fixes[kHpBar].on)
    g_fixes[kHpBar].on = MakeWritable(kBarImages) && hooks::Install(0x2C8310, BarHook, &g_orig_bar, kOwner);
  if (g_fixes[kText].on) g_fixes[kText].on = hooks::Install(0x215110, ReadHook, &g_orig_read, kOwner);

  for (const Fix& f : g_fixes) std::fprintf(stderr, "[retail-fixes] %s: %s\n", f.id, f.on ? "installed" : "left out");
}

}  // namespace ffxii::retail_fixes
