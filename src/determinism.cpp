// Deterministic mode, input recording and replay.
//
// --deterministic (FFXII_DETERMINISTIC=1): the simulation thread (the one that
// runs the frame body 0x22A580) reads a virtual clock that advances exactly
// 1/60 s per body (SwARc x86/guest_clock.h) and the frame limit is 60 fps.
// Sync: once the field has been free for 600 bodies (streaming done) the map is
// loaded once more; the RNGs are held while it loads, and clock, tick count and
// half-rate parity are reset at the first free body. After 180 more free bodies
// comes the "anchor": RNGs and clock are reset again and tick 0 starts.
// Loads queued by the simulation thread run at once (analysis/determinism.md).
// --record FILE: the pad block the game reads (0x2F97360, rebuilt by 0x2498B0
// each body) is written per tick from the anchor on.
// --replay FILE: that block is overwritten with the recorded ticks, so live
// input does not reach the game. The game exits when the recording ends.
// --state-log FILE: one line of party, foe and RNG state per tick.
// --record-ticks N (FFXII_RECORD_TICKS): stop and exit after N ticks.
// Record and replay imply --deterministic.
#include "determinism.h"

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

#include "guest_globals.h"
#include "hook_registry.h"
#include "settings.h"
#include "x86/guest_clock.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

// SwARc win32/input_state.h (recomp_win32): the virtual XInput pad.
namespace recomp {
struct TestPadState {
  uint16_t buttons = 0;
  uint8_t left_trigger = 0, right_trigger = 0;
  int16_t lx = 0, ly = 0, rx = 0, ry = 0;
};
void SetTestPad(const TestPadState& state);
bool GetTestPad(TestPadState* out);
}  // namespace recomp

namespace ffxii::determinism {
namespace {

constexpr uint64_t kPad = 0x2F97360;  // two pads and the tail copies
constexpr size_t kPadSize = 0x50;
constexpr uint64_t kSave = 0x2164280;
constexpr uint64_t kRngFx = 0x1EF93E8, kRngFxTwin = 0x22D92E0, kRngBattle = 0x22C256C;
constexpr uint64_t kMapLoads = 0x208E6B0;
constexpr uint64_t kParty = 0x21B2938, kPartyStride = 0x1C8;
constexpr uint64_t kActors = 0x208E688, kActorCount = 0x208E6A0, kActorSize = 0xF50;

constexpr uint64_t kFrameNs = 16666667;
constexpr uint64_t kEpochNs = 1600000000ull * 1000000000ull;  // fixed, 2020-09-13
constexpr uint64_t kAnchorNs = kEpochNs + 3600ull * 1000000000ull;
constexpr int kSettle = 180;
// Before the reload: long enough for the first load's streaming to finish, so the
// reload finds its assets in memory.
constexpr int kFirstSettle = 600;
constexpr uint64_t kReloadNs = kEpochNs + 1800ull * 1000000000ull;
constexpr uint64_t kLoadedNs = kEpochNs + 2700ull * 1000000000ull;
constexpr uint32_t kLoadedTicks = 100000;  // past any boot and load

bool g_on = false;
thread_local bool t_sim = false;
std::atomic<uint64_t> g_body_ns{kEpochNs};
thread_local uint64_t t_last_ns = 0;

std::FILE* g_record = nullptr;
std::FILE* g_log = nullptr;
std::vector<std::vector<uint8_t>> g_replay;
bool g_replaying = false;
uint64_t g_max_ticks = 0;
bool g_anchored = false;
// Map reload before the anchor: 0 not asked, 1 wanted, 2 loading, 3 loaded.
int g_reload = 0;
uint64_t g_tick = 0;
uint64_t g_sync_loads = 0;  // loads run on the simulation thread
int g_free = 0;
uint32_t g_anchor_ticks = 0;
recomp::GuestFn g_orig_pad = nullptr;

template <class T>
T Rd(uint64_t va) {
  T v;
  std::memcpy(&v, recomp::g_guest_base + va, sizeof v);
  return v;
}
template <class T>
void Wr(uint64_t va, T v) { std::memcpy(recomp::g_guest_base + va, &v, sizeof v); }

// Monotonic: 100 ns per read on top of the body's time, so a spin on the clock
// inside one body still ends.
bool Clock(uint64_t* ns) {
  if (!t_sim) return false;
  const uint64_t base = g_body_ns.load(std::memory_order_relaxed);
  t_last_ns = t_last_ns + 100 > base ? t_last_ns + 100 : base;
  *ns = t_last_ns;
  return true;
}

void Hex(std::string& s, uint64_t va, size_t n) {
  static const char* d = "0123456789abcdef";
  for (size_t i = 0; i < n; ++i) {
    const uint8_t b = recomp::g_guest_base[va + i];
    s += d[b >> 4];
    s += d[b & 15];
  }
}

uint32_t SceneFlags() {
  uint32_t f = 0;
  for (uint64_t a = 0x215F1C0; a <= 0x215F200; a += 4) f |= Rd<uint32_t>(a);
  return f;
}

bool FieldFree() {
  const uint32_t map = Rd<uint32_t>(kSave + 0x1244);
  if (map == 0 || map == 0xC || map == 0xFFFFFFFF) return false;
  // All flag words are 0 in the free field; a menu, event or load sets bits.
  return SceneFlags() == 0 && Rd<uint32_t>(kActorCount) > 0;
}

// Fixed RNG states and virtual time.
void ReseedRng() {
  Wr<uint32_t>(kRngFx, 0x458DC800);  // 4537.0f, the retail boot seed
  Wr<uint32_t>(kRngFxTwin, 0x458DC800);
  Wr<uint32_t>(kRngBattle, 0x12345678);
}

void Reseed(uint64_t ns) {
  g_body_ns.store(ns);
  t_last_ns = ns;
  ReseedRng();
}

// The game's MT19937 (random directions), seeded from the time at boot: the
// two calls of its seeding function 0x15BCF0, with a fixed seed.
void ReseedDirections(recomp::Ctx& c) {
  const recomp::Ctx keep = c;
  recomp::CallGuest(c, 0x18D740, {0x1F7F600, 5489});
  recomp::CallGuest(c, 0x18EE20, {0x1F7F600});
  c = keep;
}

void Anchor() {
  g_anchored = true;
  g_tick = 0;
  Reseed(kAnchorNs);
  std::fprintf(stderr, "[replay] %llu loads run on the simulation thread so far\n", (unsigned long long)g_sync_loads);
  g_anchor_ticks = guest::kTicks.Get();
  std::fprintf(stderr, "[replay] anchor: map %X story %u ticks %u flags %X\n", Rd<uint32_t>(kSave + 0x1244),
               Rd<uint32_t>(kSave + 0x200), g_anchor_ticks, SceneFlags());
}

// name=value pairs; the checker compares them pair by pair.
void LogState() {
  std::string s;
  s.reserve(4096);
  char b[96];
  std::snprintf(b, sizeof b, "t=%llu ticks=%u map=%x story=%u flags=%x", (unsigned long long)g_tick,
                guest::kTicks.Get() - g_anchor_ticks, Rd<uint32_t>(kSave + 0x1244), Rd<uint32_t>(kSave + 0x200),
                SceneFlags());
  s += b;
  std::snprintf(b, sizeof b, " rngfx=%08x rngbt=%08x loads=%u", Rd<uint32_t>(kRngFx), Rd<uint32_t>(kRngBattle),
                Rd<uint32_t>(kMapLoads));
  s += b;
  for (int i = 0; i < 14; ++i) {
    const uint64_t p = kParty + i * kPartyStride;
    const uint32_t max = Rd<uint32_t>(p);
    if (max == 0 || max >= 100000) continue;
    std::snprintf(b, sizeof b, " party%d.hp=%u/%u party%d.mp=", i, Rd<uint32_t>(p + 0x24), max, i);
    s += b;
    Hex(s, p + 0x28, 4);
    std::snprintf(b, sizeof b, " party%d.status=%08x", i, Rd<uint32_t>(p + 0x40));
    s += b;
  }
  const uint64_t base = Rd<uint64_t>(kActors);
  uint32_t n = Rd<uint32_t>(kActorCount);
  if (n > 64) n = 64;
  std::snprintf(b, sizeof b, " actors=%u", n);
  s += b;
  for (uint32_t i = 0; base && i < n; ++i) {
    const uint64_t a = base + i * kActorSize;
    if (Rd<uint32_t>(a) == 0) continue;
    std::snprintf(b, sizeof b, " a%u.flags=%08x a%u.hp=%u/%u a%u.pos=", i, Rd<uint32_t>(a), i, Rd<uint32_t>(a + 0x48),
                  Rd<uint32_t>(a + 0x24), i);
    s += b;
    Hex(s, a + 0xF0, 12);
  }
  s += '\n';
  std::fwrite(s.data(), 1, s.size(), g_log);
  if (g_tick % 60 == 0) std::fflush(g_log);
}

[[noreturn]] void Finish(const char* why) {
  std::fprintf(stderr, "[replay] %s after %llu ticks\n", why, (unsigned long long)g_tick);
  if (g_record) std::fclose(g_record);
  if (g_log) std::fclose(g_log);
  std::fflush(nullptr);
  std::_Exit(0);
}

// Loading a save can leave the battle menu open (a late confirm press), which
// would differ from run to run. With a virtual pad, cancel (A) closes it.
void CloseLoadMenu() {
  static int open = 0, hold = 0;
  recomp::TestPadState pad{};
  if (hold > 0) {
    if (--hold == 0) recomp::SetTestPad(pad);
    return;
  }
  open = SceneFlags() == 0x41 ? open + 1 : 0;
  if (open < 120 || !recomp::GetTestPad(nullptr)) return;
  open = 0;
  hold = 8;
  pad.buttons = 0x1000;
  recomp::SetTestPad(pad);
}

// The game's file request queue: 0x1A0BB0 and 0x1A0C50 (manager, request,
// run_now). A loader thread drains it at disk speed, so a load would finish on a
// different tick in each run. For requests from the simulation thread, take the
// function's own run_now path: the load is done before the call returns.
recomp::GuestFn g_orig_queue_a = nullptr, g_orig_queue_b = nullptr;

void QueueNow(recomp::Ctx& c) {
  if (!t_sim) return;
  c.r8 = (c.r8 & ~uint64_t{0xFF}) | 1;
  ++g_sync_loads;
}
void QueueHookA(recomp::Ctx& c) {
  QueueNow(c);
  g_orig_queue_a(c);
}
void QueueHookB(recomp::Ctx& c) {
  QueueNow(c);
  g_orig_queue_b(c);
}

// 0x2498B0: once per frame body, rebuilds the pad block from the sample ring.
void PadHook(recomp::Ctx& c) {
  g_orig_pad(c);
  if (!t_sim) return;
  // A state log alone only watches: no menu press, reload or reseed.
  if (!g_anchored && !g_on) {
    if (!FieldFree()) return;
    g_anchored = true;
    g_anchor_ticks = guest::kTicks.Get();
  }
  if (!g_anchored) {
    CloseLoadMenu();
    static uint64_t waits = 0;
    if (++waits % 600 == 0)
      std::fprintf(stderr, "[replay] waiting for the sync point: map %X flags %X actors %u parity %d free %d\n",
                   Rd<uint32_t>(kSave + 0x1244), SceneFlags(), Rd<uint32_t>(kActorCount), guest::kHalfRateParity.Get(), g_free);
    const bool free = FieldFree();
    if (g_reload == 2 && !free) g_reload = 3;
    g_free = free ? g_free + 1 : 0;
    // The reload takes a different number of bodies each run. Hold the RNGs while
    // it loads, and start the settle period from one clock and tick count.
    if (g_reload == 3 && !free) ReseedRng();
    if (g_reload == 3 && g_free == 1) {
      Reseed(kLoadedNs);
      guest::kTicks.Set(kLoadedTicks);
      guest::kHalfRateParity.Set(0);  // so the settle period has one length
      ReseedDirections(c);
    }
    if (g_free < (g_reload == 0 ? kFirstSettle : kSettle) || guest::kHalfRateParity.Get() != 0) return;
    if (g_reload == 0) {
      g_reload = 1;  // TaskRun asks for it
      return;
    }
    if (g_reload != 3) return;
    ReseedDirections(c);
    Anchor();
  }
  if ((g_max_ticks && g_tick >= g_max_ticks)) Finish("tick limit");
  if (g_replaying) {
    if (g_tick >= g_replay.size()) Finish("replay done");
    std::memcpy(recomp::g_guest_base + kPad, g_replay[g_tick].data(), kPadSize);
  }
  if (g_record) {
    std::string s;
    Hex(s, kPad, kPadSize);
    s += '\n';
    std::fwrite(s.data(), 1, s.size(), g_record);
    if (g_tick % 60 == 0) std::fflush(g_record);
  }
  if (g_log) LogState();
  ++g_tick;
}

const char* Env(const char* name) {
  const char* v = std::getenv(name);
  return v && *v ? v : nullptr;
}

bool LoadReplay(const char* path) {
  std::FILE* f = std::fopen(path, "rb");
  if (!f) return false;
  char line[512];
  if (!std::fgets(line, sizeof line, f) || std::strncmp(line, "FFXIIREPLAY 1", 13) != 0) {
    std::fclose(f);
    return false;
  }
  while (std::fgets(line, sizeof line, f)) {
    if (std::strlen(line) < 2 * kPadSize) continue;
    std::vector<uint8_t> t(kPadSize);
    for (size_t i = 0; i < kPadSize; ++i) {
      char h[3] = {line[2 * i], line[2 * i + 1], 0};
      t[i] = uint8_t(std::strtoul(h, nullptr, 16));
    }
    g_replay.push_back(std::move(t));
  }
  std::fclose(f);
  return !g_replay.empty();
}

}  // namespace

void Install() {
  const char* det = Env("FFXII_DETERMINISTIC");
  const char* record = Env("FFXII_RECORD");
  const char* replay = Env("FFXII_REPLAY");
  const char* log = Env("FFXII_STATE_LOG");
  g_on = (det && *det != '0') || record || replay;
  if (!g_on && !log) return;
  if (const char* n = Env("FFXII_RECORD_TICKS")) g_max_ticks = std::strtoull(n, nullptr, 10);
  if (replay) {
    if (!LoadReplay(replay)) {
      std::fprintf(stderr, "[replay] cannot read recording %s\n", replay);
      std::exit(2);
    }
    g_replaying = true;
    recomp::SetTestPad(recomp::TestPadState{});  // a pad must be present, as when recording
  }
  if (record && !(g_record = std::fopen(record, "wb"))) {
    std::fprintf(stderr, "[replay] cannot write %s\n", record);
    std::exit(2);
  }
  if (g_record) std::fputs("FFXIIREPLAY 1\n", g_record);
  if (log && !(g_log = std::fopen(log, "wb"))) {
    std::fprintf(stderr, "[replay] cannot write %s\n", log);
    std::exit(2);
  }
  if (g_on) {
    std::string error;
    if (!settings::AddOverride("FrameLimit=60", error))
      std::fprintf(stderr, "[replay] FrameLimit: %s\n", error.c_str());
    recomp::g_guest_clock = &Clock;
    if (!hooks::InstallXmmSafe(0x1A0BB0, &QueueHookA, &g_orig_queue_a, "determinism") ||
        !hooks::InstallXmmSafe(0x1A0C50, &QueueHookB, &g_orig_queue_b, "determinism")) {
      std::fprintf(stderr, "[replay] load queue hooks not installed\n");
      std::exit(2);
    }
  }
  if (!hooks::InstallXmmSafe(0x2498B0, &PadHook, &g_orig_pad, "determinism") || !g_orig_pad) {
    std::fprintf(stderr, "[replay] pad hook 2498B0 not installed\n");
    std::exit(2);
  }
  std::fprintf(stderr, "[replay] deterministic=%d record=%d replay=%zu ticks state-log=%d\n", g_on,
               g_record != nullptr, g_replay.size(), g_log != nullptr);
}

// How long the first load ran differs from run to run (loader threads), and
// with it where every actor has wandered. So the map is loaded once more from
// fixed RNG states, with its assets already in memory.
void TaskRun(recomp::Ctx& c) {
  if (!t_sim || g_reload != 1) return;
  const uint32_t map = Rd<uint32_t>(kSave + 0x1244), ent = Rd<uint32_t>(kSave + 0x1240);
  Reseed(kReloadNs);
  const recomp::Ctx keep = c;
  const uint64_t refused = recomp::CallGuest(c, 0x314440, {map, ent, 10, 1});
  c = keep;
  if (refused & 0xFF) return;  // a load still runs; ask again next body
  g_reload = 2;
  std::fprintf(stderr, "[replay] reloading map %X entrance %u\n", map, ent);
}

bool On() { return g_on; }

void BeginBody() {
  if (!g_on && !g_log) return;
  t_sim = true;
  if (g_on) g_body_ns.fetch_add(kFrameNs, std::memory_order_relaxed);
}

}  // namespace ffxii::determinism
