// Quick start: from launch straight into the field.
//
// --quick (FFXII_QUICK=1): every boot movie is skipped as soon as it starts, and
// Return is pressed on the logos, the title and the Load list until a map
// loads, so the newest save opens with no hands on the keyboard. The title
// cursor starts on Load when a save exists, and the Load list on the newest
// save; with no save, the same presses start a New Game.
// --map HEX[:ENT] (FFXII_QUICK_MAP): that save loads into map HEX at
// entrance ENT (default 0) instead of where it was saved, by rewriting the
// save block's map id (+0x1244) and entrance (+0x1240) once, at 0x233C10, the
// first save function after the load copy (as `ffxii-dev warp armed` does).
// Implies --quick.
//
// Guest state read here: map id in the save block 0x2164280 + 0x1244 (0 at
// boot, 0xFFFFFFFF on the logos, 0xC on the title and its menus); movie
// object [0x1F81218], state dword +4 (3 playing; 5 asks it to stop); scene
// flag words 0x215F1C0..0x215F200 (all 0 in the free field).
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>

#include "frame_rate.h"
#include "hook_registry.h"
#include "x86/lifted.h"

namespace recomp {
bool PushTestKey(const char* name, double secs);
}  // namespace recomp

namespace ffxii::quickstart {
namespace {

constexpr uint64_t kSave = 0x2164280, kMap = kSave + 0x1244, kEnt = kSave + 0x1240;
constexpr uint64_t kMovie = 0x1F81218;

bool g_on = false;
bool g_warp = false;
uint32_t g_map = 0, g_ent = 0;
recomp::GuestFn g_orig_load = nullptr;
std::chrono::steady_clock::time_point g_t0;
uint64_t g_frame = 0, g_phase_frame = 0;
bool g_box_seen = false;
int g_phase = 0;  // 0 boot/title, 1 load box, 3 map loading, 2 done

template <class T>
T Rd(uint64_t va) {
  T v;
  std::memcpy(&v, recomp::g_guest_base + va, sizeof v);
  return v;
}
template <class T>
void Wr(uint64_t va, T v) { std::memcpy(recomp::g_guest_base + va, &v, sizeof v); }

double Secs() { return std::chrono::duration<double>(std::chrono::steady_clock::now() - g_t0).count(); }

void LoadHook(recomp::Ctx& c) {
  if (g_warp) {
    g_warp = false;
    std::fprintf(stderr, "[quick] map %X entrance %u -> %X %u\n", Rd<uint32_t>(kMap), Rd<uint32_t>(kEnt), g_map, g_ent);
    Wr<uint32_t>(kMap, g_map);
    Wr<uint32_t>(kEnt, g_ent);
  }
  g_orig_load(c);
}

uint32_t SceneFlags() {
  uint32_t f = 0;
  for (uint64_t a = 0x215F1C0; a <= 0x215F200; a += 4) f |= Rd<uint32_t>(a);
  return f;
}
bool SceneFree() { return SceneFlags() == 0; }

}  // namespace

void Install() {
  const char* q = std::getenv("FFXII_QUICK");
  const char* m = std::getenv("FFXII_QUICK_MAP");
  g_on = (q && *q && *q != '0') || (m && *m);
  if (!g_on) return;
  g_t0 = std::chrono::steady_clock::now();
  if (m && *m) {
    char* end = nullptr;
    g_map = static_cast<uint32_t>(std::strtoul(m, &end, 16));
    if (end && *end == ':') g_ent = static_cast<uint32_t>(std::strtoul(end + 1, nullptr, 10));
    g_warp = ::ffxii::hooks::Install(0x233C10, LoadHook, &g_orig_load, "quickstart");
    if (!g_warp) std::fprintf(stderr, "[quick] could not hook 0x233C10; --map ignored\n");
  }
  std::fprintf(stderr, "[quick] on%s\n", g_warp ? " (map override armed)" : "");
}

// Called once per frame by the frame limiter (frame_rate.cpp), game thread.
void Frame() {
  if (!g_on || g_phase == 2) return;
  ++g_frame;
  const uint64_t mv = Rd<uint64_t>(kMovie);
  const uint32_t mstate = mv ? Rd<uint32_t>(mv + 4) : 0xFFFFFFFFu;
  const uint32_t map = Rd<uint32_t>(kMap);
  // Every boot-phase change is logged, so a start that hangs shows where.
  static uint64_t s_mv = 1;
  static uint32_t s_ms = 1, s_map = 1;
  if (mv != s_mv || mstate != s_ms || map != s_map) {
    std::fprintf(stderr, "[quick] frame %llu (%.1f s): movie %llX state %d, map %X\n", (unsigned long long)g_frame, Secs(),
                 (unsigned long long)mv, int(mstate), map);
    s_mv = mv, s_ms = mstate, s_map = map;
  }
  if (mv && mstate == 3) Wr<uint32_t>(mv + 4, 5);
  const bool menu = map == 0 || map == 0xFFFFFFFFu || map == 0xC;
  // Frame counts below are for 60 fps. At higher rates they grow, or the 50 ms key
  // presses would run into each other and the game would see one long press.
  const uint64_t rate = uint64_t(std::max(60, ::ffxii::frame_rate::CurrentRate()));
  const uint64_t every = 12 * rate / 60, box_every = 20 * rate / 60, box_wait = 300 * rate / 60;
  if (g_phase == 0) {
    if (menu) {
      if (g_frame % every == 0) recomp::PushTestKey("Return", 0.05);
      return;
    }
    g_phase = 1;
    g_phase_frame = g_frame;
    std::fprintf(stderr, "[quick] loading map %X at %.1f s\n", map, Secs());
  }
  // The Load list then shows "Load complete." and waits for one more press.
  // While it is up the scene flags carry 0x00200000 (0x00339F43 against
  // 0x00139F43 once it closes), so press only then: a press that reached the
  // field would open the battle menu.
  if (g_phase == 1) {
    if (SceneFlags() & 0x00200000u) {
      g_box_seen = true;
      if ((g_frame - g_phase_frame) % box_every == box_every / 2) recomp::PushTestKey("Return", 0.05);
      return;
    }
    if (!g_box_seen && g_frame - g_phase_frame < box_wait) return;  // box not up yet
    g_phase = 3;
    std::fprintf(stderr, "[quick] load box closed at %.1f s\n", Secs());
  }
  if (!menu && SceneFree()) {
    g_phase = 2;
    std::fprintf(stderr, "[quick] in the field (map %X) at %.1f s\n", map, Secs());
  }
}

}  // namespace ffxii::quickstart
