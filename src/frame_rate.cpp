// Frame-rate experiment (FFXII_SIM_MULT=k, static trace 2026-11-22).
// 001EDDC0(fps60) sets the frame-timing globals the game reads in about
// 550 places: 0x1DFE0B4 frames per 30 Hz tick (int, 1 or 2), 0x1DFE0B8
// the same as a float, 0x1DFE0BC the per-frame time scale (1.0 or 0.5),
// and 0x1F82E38 the 60 fps flag. With FrameLimit=60 and k > 1 this wrapper
// rescales them for 60*k fps after the original runs.
// 006234A0 is the frame limiter: it sleeps until r14 * 1/60 s (0x9010A0, or
// 1.001/60 at 0x900378) have passed since the last frame. 0x1E03F0 shares
// those constants to turn the 60 Hz tick count into seconds, so the wrapper
// divides them by k only while the limiter runs. It also logs, once a
// second, the 1/60 s tick counter 0x208F570 (60 per second = real speed).
//
// Measurement switches (analysis/frame-timing.md, experiment 3):
//   FFXII_SKIP_DRIVER=k   limiter at 1/(60k) s; the drivers 0x250540 and
//                         0x2507C0 and the camera step 0x3820C0 run only when a
//                         1/60 s tick of wall time is due.
//   FFXII_SKIP_HANDLER=1  also skip the field handler 0x22A770 on other frames.
//   FFXII_CAMLOG=1        log ticks, call counters and the camera twice a second.
//   FFXII_MODE_LOG=1      log the byte 0x2064AD3 after 0x259240 (not frame-only).

#include <atomic>
#include <mutex>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>

#include "hook_registry.h"
#include "fps_menu.h"
#include "frame_rate.h"
#include <map>
#include <unordered_map>
#include <set>
#include <vector>

#include "direct_hooks.h"
#include "determinism.h"
#include "quickstart.h"
#include "screen_rate.h"
#include "guest_globals.h"
#include "../audio/movie_channel_map.h"
#include "runtime/env.h"
#include "runtime/platform.h"
#include "x86/lifted.h"
#include "x86/lifted_xmmclean.h"
#include "x86/probe_hook.h"
#include "x86/runtime.h"

namespace ffxii::settings { void BeginFrame(::recomp::Ctx& c); void EndFrame(); }

namespace recomp::hle {
// SwARc dxgi.cpp, --fps-overlay: a third number under the frame rate.
extern double (*g_fps_overlay_extra)();
// SwARc xinput.cpp: true gives the game the same input as its last read.
extern bool (*g_input_hold)(int kind);
// SwARc dxgi.cpp: the sync interval for each present; null keeps the game's.
extern uint32_t (*g_dxgi_present_interval)(uint32_t interval);
}  // namespace recomp::hle

namespace {
// 1/60 s game ticks per second since the previous call (the overlay calls it
// every 0.5 s). 60 means the game runs at normal speed.
double OverlayTicksPerSecond() {
  static uint32_t last_ticks = 0;
  static auto last_time = std::chrono::steady_clock::now();
  const uint32_t t = ::ffxii::guest::kTicks.Get();
  const auto now = std::chrono::steady_clock::now();
  const double dt = std::chrono::duration<double>(now - last_time).count();
  const double rate = dt > 0 ? double(uint32_t(t - last_ticks)) / dt : 0;
  last_ticks = t;
  last_time = now;
  return rate > 1000 ? 0 : rate;  // the counter starts or resets
}
const bool kOverlayExtra = (::recomp::hle::g_fps_overlay_extra = &OverlayTicksPerSecond, true);

// The windowed and borderless limiter path (0x6237D0) presents with interval
// 0 whatever the Vsync setting says (Kimi, win-kimi-vsync-borderless.log).
// Keep a nonzero request; otherwise sync to the display when Vsync is On.
uint32_t PresentInterval(uint32_t requested) {
  if (requested) return requested;
  const uint64_t settings = ::ffxii::guest::kSettings.Get();
  if (!settings) return 0;
  return *::ffxii::guest::At<uint32_t>(settings + ::ffxii::guest::kSettingVSync) ? 1 : 0;
}
const bool kPresentInterval = (::recomp::hle::g_dxgi_present_interval = &PresentInterval, true);
}  // namespace

namespace recomp::ffxii {
void MaybeStartWatch(uint64_t frame);
void CbScanFrame();
bool g_skip_frame = false;  // this frame skips the driver (FFXII_SKIP_DRIVER)
uint64_t LimitedFrames();
void SpeedLog();
}

namespace recomp::gen {
void f_001EDDC0_lifted(::recomp::Ctx& c);
void f_006234A0_lifted(::recomp::Ctx& c);
void f_00248030_lifted(::recomp::Ctx& c);
void f_00259240_lifted(::recomp::Ctx& c);
void f_00250540_lifted(::recomp::Ctx& c);
void f_00250730_lifted(::recomp::Ctx& c);
void f_002507C0_lifted(::recomp::Ctx& c);
void f_003820C0_lifted(::recomp::Ctx& c);
void f_0022A770_lifted(::recomp::Ctx& c);
void f_0022A580_lifted(::recomp::Ctx& c);
void f_0060EC80_lifted(::recomp::Ctx& c);
void f_0060A410_lifted(::recomp::Ctx& c);
void f_0022B6E0_lifted(::recomp::Ctx& c);
void f_0022B8C0_lifted(::recomp::Ctx& c);
void f_00184950_lifted(::recomp::Ctx& c);
void f_001EDEC0_lifted(::recomp::Ctx& c);
void f_0032AE70_lifted(::recomp::Ctx& c);

// dev_server.cpp (FFXII_DEVPORT) sets this; f_006234A0 calls it each frame on the game thread.
void (*g_dev_frame)() = nullptr;

namespace {
// Set at startup (0x1EDDC0) from the Frame Rate Limit choice saved by the
// options menu (fps_menu.h), unless --fps (FFXII_FPS) or FFXII_SIM_MULT=k
// (60k fps) gives one.
int g_menu_rate = 0;
// The update rate requested on the command line (60 or more), or 0.
int EnvRate() {
  if (::ffxii::determinism::On()) return 0;  // recording and replay run at 60 fps only
  static const int r = [] {
    int v = 0;
    if (const char* e = recomp::Env("FPS"))
      v = std::atoi(e);
    else if (const char* m = recomp::Env("SIM_MULT"))
      v = 60 * std::atoi(m);
    return v >= 60 ? v : 0;
  }();
  return r;
}
// Set by a live switch (ApplyRate): the rate in 60 fps mode, 60 while the
// game runs at 30 (its 60 fps flag is then off). 0 before any switch.
std::atomic<int> g_live_rate{0};
// Updates (and presented frames) per second in 60 fps mode.
int Rate() {
  if (const int r = g_live_rate.load(std::memory_order_relaxed); r > 0) return r;
  if (const int r = EnvRate(); r > 0) return r;
  return g_menu_rate >= 60 ? g_menu_rate : 60;
}
// Frames per 30 Hz step is rate / 30: 2 at 60 fps, 4.8 at 144. The game keeps
// it as a whole number in 0x1DFE0B4, so that holds the nearest one, and the
// places that turn it into frame counts are corrected (ScaleHook).
double PerF() { return Rate() / 30.0; }
uint32_t Per() { return uint32_t(std::lround(PerF())); }
bool Fractional() { return Rate() % 30 != 0; }
// Whole 30 Hz steps in `frames` frames.
uint64_t Steps(uint64_t frames) { return frames * 30 / uint64_t(Rate()); }
// Whether a 30 Hz step starts at frame count c (c % Per() == 0 at whole rates).
bool StepAt(uint64_t c) { return c == 0 || Steps(c) != Steps(c - 1); }
// Update n (counted from 0) is a tick update when it crosses a 1/60 s
// boundary: at 120 fps every second one, at 90 fps two of every three.
bool TickAt(uint64_t n) { return (n * 60) % uint64_t(Rate()) < 60; }
// FFXII_SKIP_DRIVER=k: the limiter runs k times per 1/60 s, and the per-frame
// driver 0x250540 (update and task lists) runs on every k-th frame only.
int SkipDriver() {
  static const int k = [] {
    const char* e = recomp::Env("SKIP_DRIVER");
    return e ? std::atoi(e) : 1;
  }();
  return k;
}
double LimitDiv() { return Rate() / 60.0 > SkipDriver() ? Rate() / 60.0 : double(SkipDriver()); }
uint64_t g_frames = 0;  // limited frames so far
// Frame body count (g_frame_no) at the last rate switch: the phase helpers
// that count bodies (FrameAdvance60, the 0x22A655 half-rate bit) count from
// here, so a new rate starts on a 1/60 s boundary.
uint64_t g_phase_base = 0;

// With FFXII_SKIP_DRIVER=k > 1, a driver call runs only when a 1/60 s tick of
// wall time is due (fixed-step accumulator, at most 4 ticks behind), so the
// game advances at real speed at any frame rate. Decided once per frame.
bool SkipThisFrame() {
  if (SkipDriver() <= 1) return false;
  using clock = std::chrono::steady_clock;
  static uint64_t decided = ~0ull;
  static bool skip = false;
  static clock::time_point next = clock::now();
  if (decided == g_frames) return skip;
  decided = g_frames;
  const auto now = clock::now();
  const auto tick = std::chrono::nanoseconds(16666667);
  if (now < next) {
    skip = true;
  } else {
    skip = false;
    next += tick;
    if (now - next > 4 * tick) next = now;
  }
  recomp::ffxii::g_skip_frame = skip;
  return skip;
}
uint64_t g_driver_runs = 0, g_driver_skips = 0;
std::atomic<uint64_t> g_render_calls{0};  // 0x60EC80, render thread
std::atomic<uint64_t> g_frame_renders{0};  // 0x60A410, render thread
uint64_t g_calls_250730 = 0, g_calls_22B6E0 = 0, g_calls_22B8C0 = 0;

// FFXII_CAMLOG=1: twice a second, log the tick counter, the camera position
// and yaw (camera world transform at 0x20975A0), to measure game speed.
void MaybeCamLog() {
  static const bool on = recomp::Env("CAMLOG") != nullptr;
  if (!on) return;
  static auto t0 = std::chrono::steady_clock::now();
  static double next = 0;
  float m[16];
  std::memcpy(m, ::ffxii::guest::kCameraWorld.Ptr(), sizeof m);
  // Yaw change per frame, summed by whether the frame that just ended ran
  // the driver (run) or skipped it (skip, FFXII_SKIP_DRIVER only).
  static float prev_yaw = 0;
  static double turn_run = 0, turn_skip = 0;
  static uint64_t skips_seen = 0;
  const float yaw = std::atan2(m[8], m[10]) * 57.29578f;
  float dy = yaw - prev_yaw;
  while (dy > 180) dy -= 360;
  while (dy < -180) dy += 360;
  prev_yaw = yaw;
  (g_driver_skips != skips_seen ? turn_skip : turn_run) += std::fabs(dy);
  skips_seen = g_driver_skips;
  const double t = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  if (t < next) return;
  next = t + 0.5;
  uint32_t ticks;
  ticks = ::ffxii::guest::kTicks.Get();
  std::fprintf(stderr, "[cam] t %.2f fr %llu rend %llu h0 %llu h2 %llu tk %llu drv %llu/%llu frame %llu ticks %u pos %.3f %.3f %.3f yaw %.2f turn %.1f/%.1f\n", t,
               (unsigned long long)g_frame_renders.load(), (unsigned long long)g_render_calls.load(),
               (unsigned long long)g_calls_22B6E0, (unsigned long long)g_calls_22B8C0,
               (unsigned long long)g_calls_250730, (unsigned long long)g_driver_runs, (unsigned long long)g_driver_skips,
               (unsigned long long)g_frames, ticks, m[12], m[13], m[14],
               yaw, turn_run, turn_skip);
}
}  // namespace

namespace {
// 0x1EDDC0 ends with four setters that turn the frame globals into derived
// ones: 0x32AE70 (decay factor), 0x3333D0 ([0x2EC0F90] from B8), 0x337A00
// ([0x2EC0F80], [0x2EC0F84] from B4) and 0x2BDA90 (the 0x209E610 table).
// They ran before the wrapper stored a rate above 60, so they held 60 fps
// values until 2026-12-18; now they run again whenever the globals change.
void RunDerivedSetters(recomp::Ctx& c) {
  const recomp::Ctx keep = c;
  for (const uint64_t va : {0x32AE70ull, 0x3333D0ull, 0x337A00ull, 0x2BDA90ull}) recomp::CallGuest(c, va, {});
  c = keep;
}

// 0x33F020, called by 0x1EDDC0 on the 60 fps path only, converts tables of
// 30 fps durations and rates in .data to 60 fps in place (integers doubled,
// floats scaled by a constant vector). It has no inverse, so the bytes it
// changes are recorded once, with their 30 and 60 fps values, and a live
// switch between 30 and 60+ swaps them (only bytes still holding the other
// value, so state the game wrote since is kept).
constexpr uint64_t kTblLo = 0x1F1F000, kTblHi = 0x1F2B000;
struct TblByte {
  uint32_t off;
  uint8_t v30, v60;
};
std::vector<TblByte> g_tbl;
bool g_tbl_known = false;
std::vector<uint8_t> TblSnap() {
  const uint8_t* B = recomp::g_guest_base;
  return std::vector<uint8_t>(B + kTblLo, B + kTblHi);
}
void TblRecord(const std::vector<uint8_t>& before) {
  const std::vector<uint8_t> after = TblSnap();
  g_tbl.clear();
  for (uint32_t i = 0; i < after.size(); ++i)
    if (before[i] != after[i]) g_tbl.push_back({i, before[i], after[i]});
  g_tbl_known = true;
  std::fprintf(stderr, "[frame_rate] 0x33F020 changed %zu bytes in %06llX-%06llX (first %06llX, last %06llX)\n",
               g_tbl.size(), (unsigned long long)kTblLo, (unsigned long long)kTblHi,
               (unsigned long long)(g_tbl.empty() ? 0 : kTblLo + g_tbl.front().off),
               (unsigned long long)(g_tbl.empty() ? 0 : kTblLo + g_tbl.back().off));
}
void TblSet(bool to60) {
  uint8_t* B = recomp::g_guest_base + kTblLo;
  size_t set = 0, kept = 0;
  for (const TblByte& t : g_tbl) {
    const uint8_t from = to60 ? t.v30 : t.v60, to = to60 ? t.v60 : t.v30;
    if (B[t.off] == from) {
      B[t.off] = to;
      ++set;
    } else if (B[t.off] != to) {
      ++kept;
    }
  }
  std::fprintf(stderr, "[frame_rate] 30/60 fps tables to %s: %zu bytes set, %zu changed by the game kept\n",
               to60 ? "60" : "30", set, kept);
}
// The four frame globals for a rate (30, or 60 and up).
void SetFrameGlobals(int fps) {
  const bool hi = fps >= 60;
  ::ffxii::guest::kFps60Flag.Set(hi ? 1 : 0);
  ::ffxii::guest::kFramesPerTick.Set(hi ? int32_t(std::lround(fps / 30.0)) : 1);
  ::ffxii::guest::kFramesPerTickF.Set(hi ? float(fps / 30.0) : 1.0f);
  ::ffxii::guest::kFrameTimeScale.Set(hi ? float(30.0 / fps) : 1.0f);
}
}  // namespace

namespace {
// The rate asked for by RequestRate or Match Screen, or 0; ApplyRate takes it.
std::atomic<int> g_rate_request{0};
std::mutex g_request_mu;  // the screen watcher against a rate the player just picked

// Match Screen (screen_rate.h): the refresh rate it follows, 0 when it is off.
std::atomic<int> g_match_hz{0};
std::atomic<int> g_fixed{0};  // or the fixed rate above 60 the player picked
std::atomic<int> g_match_slow{0};     // times the PC fell behind at the screen's rate
std::atomic<bool> g_match_low{false};  // running below the screen's rate since then

// Turns Match Screen on and returns the rate to run at.
int StartMatch() {
  int hz = ::ffxii::screen_rate::RefreshHz();
  if (hz <= 0) hz = 60;
  g_match_slow = 0;
  g_match_low = false;
  g_fixed = 0;
  g_match_hz = hz;
  const int rate = ::ffxii::screen_rate::RateFor(hz);
  std::fprintf(stderr, "[frame_rate] match screen: %d Hz, %d fps\n", hz, rate);
  // Follow the window to another screen, or a changed refresh rate. Asking Windows
  // takes milliseconds, so not on the game's threads.
  static std::once_flag once;
  std::call_once(once, [] {
    std::thread([] {
      for (;;) {
        std::this_thread::sleep_for(std::chrono::seconds(2));
        int was = g_match_hz.load();
        if (!was) continue;
        const int now = ::ffxii::screen_rate::RefreshHz();
        if (now <= 0 || now == was) continue;
        std::lock_guard lock(g_request_mu);
        if (!g_match_hz.compare_exchange_strong(was, now)) continue;
        g_match_slow = 0;
        g_match_low = false;
        g_rate_request = ::ffxii::screen_rate::RateFor(now);
        std::fprintf(stderr, "[frame_rate] match screen: now %d Hz, %d fps\n", now, ::ffxii::screen_rate::RateFor(now));
      }
    }).detach();
  });
  return rate;
}

// Every frame body, for Match Screen and for a fixed rate: above 60 fps the game slows down when the PC
// cannot run that many updates a second (analysis/frame-timing.md, "Match Screen"), so
// step down to a rate it can hold. The next area load tries the screen's rate again,
// once; frame counts already in flight keep their old length at a switch, and a load
// has few of them.
void WatchSpeed() {
  // Hidden test runs keep the rate they ask for.
  static const bool on = [] {
    const char* bg = std::getenv("FFXII_BACKGROUND");
    return !(bg && *bg && *bg != '0') || std::getenv("FFXII_SCREEN_RATE");
  }();
  const int match = g_match_hz.load(std::memory_order_relaxed);
  const int hz = match ? match : g_fixed.load(std::memory_order_relaxed);
  if (!hz || !on) return;
  const int full = match ? ::ffxii::screen_rate::RateFor(match) : hz;
  static ::ffxii::screen_rate::SlowGuard guard;
  static uint64_t loads = 0;
  static int last_rate = 0;
  const int rate = Rate();
  const uint64_t l = g_calls_22B8C0 + g_calls_22B6E0;  // the loading and boot handlers
  if (l != loads || rate != last_rate) {
    const bool loading = l != loads;
    loads = l;
    last_rate = rate;
    guard.Reset();
    if (loading && g_match_low && g_match_slow < 2) {
      g_match_low = false;
      g_rate_request = full;
    }
    return;
  }
  const double did = guard.Update(recomp::platform::MonotonicNs(), rate);
  if (did <= 0 || rate <= 60) return;
  const int to = ::ffxii::screen_rate::LowerRate(hz, rate, did);
  if (!g_match_low.exchange(true)) ++g_match_slow;
  g_rate_request = to;
  std::fprintf(stderr, "[frame_rate] too slow: %.0f of %d updates a second, lowering to %d fps\n", did, rate, to);
}
}  // namespace

void f_001EDDC0(::recomp::Ctx& c) {
  const bool fps60 = uint32_t(c.rcx) != 0;
  if (fps60 && EnvRate() <= 0 && !::ffxii::determinism::On()) {
    static const int start = ::ffxii::fps_menu::StartChoice();
    static const int start_rate = start == ::ffxii::fps_menu::kMatchScreen ? StartMatch() : (g_fixed = start > 60 ? start : 0, start);
    g_menu_rate = start_rate;
  }
  std::vector<uint8_t> before;
  if (fps60 && !g_tbl_known) before = TblSnap();
  f_001EDDC0_lifted(c);
  if (fps60 && !g_tbl_known) TblRecord(before);
  if (!fps60 || Rate() <= 60) return;
  SetFrameGlobals(Rate());
  RunDerivedSetters(c);
  std::fprintf(stderr, "[frame_rate] %d fps: %g frames per 30 Hz tick (stored %d), scale %g\n", Rate(), PerF(),
               ::ffxii::guest::kFramesPerTick.Get(), ::ffxii::guest::kFrameTimeScale.Get());
}

namespace {
// Native k*60 fps (SIM_MULT=k in 60 fps mode): only every k-th frame is a
// tick frame, where 1/60 s of tick-counted game time passes.
bool HighRate() {
  return Rate() > 60 && ::ffxii::guest::kFps60Flag.Get() != 0;
}
// A behind game runs 2-3 updates (driver calls) per presented frame, so
// tick frames are counted in updates, not in limited frames.
// Each driver keeps its own count: the field frame runs more than one driver
// (sharing one count made the same driver land on every tick).
enum Driver { kMain, kField, kMode0, kHandler, kDrivers };
uint64_t g_updates = 0;               // all driver calls
uint64_t g_driver_updates[kDrivers] = {};
uint64_t g_driver_frame[kDrivers] = {};  // calls in the current limited frame
uint64_t g_driver_hist[kDrivers][4] = {};  // calls per limited frame: 0/1/2/3+
bool g_tick_now = true;
uint64_t g_limiter_ns = 0, g_limiter_per[4] = {};
// Calls at the 0x32D3D0 filter stores (flagged, plain) and the last value.
uint64_t g_filter_calls[2] = {};
float g_filter_last[2] = {};
// Entry counts for manifest `trace_` hooks (game thread only).
constexpr int kTraceSlots = 16;
uint64_t g_trace_va[kTraceSlots] = {}, g_trace_calls[kTraceSlots] = {};
uint64_t g_field_pre = 0, g_field_loop = 0, g_field_other = 0;
bool TickFrame() { return g_tick_now; }
// Input order trace: FFXII_INPUT_TRACE=<frame> logs 300 events from that
// limited frame on (pad/key reads, pacing, driver calls) with the tick flag.
uint64_t g_frame_no = 0;
// The driver that ran last and the frame it ran in (for the pad drain gate).
Driver g_last_driver = kMain;
uint64_t g_last_driver_frame = ~0ull;
uint64_t TraceStart() {
  static const uint64_t v = [] {
    const char* e = recomp::Env("INPUT_TRACE");
    return e ? std::strtoull(e, nullptr, 10) : ~0ull;
  }();
  return v;
}
void TraceInput(const char* what, int arg) {
  static int left = 300;
  if (g_frame_no < TraceStart() || left <= 0) return;
  --left;
  std::fprintf(stderr, "[input] f%llu %s %d tick %d@", (unsigned long long)g_frame_no, what, arg,
               int(g_tick_now));
}
void BeginUpdate(Driver d) {
  ++g_updates;
  ++g_driver_frame[d];
  g_tick_now = TickAt(g_driver_updates[d]++);
  g_last_driver = d;
  g_last_driver_frame = g_frame_no;
  TraceInput("driver", int(d));
}
// Pad and keyboard reads (SwARc g_input_hold): traced only. Holding the read
// state does not help: the pad samples are queued and drained by 0x36FDF0.
bool InputHold(int kind) {
  TraceInput(kind ? "keys" : "pad", kind);
  return false;
}
const bool kInputHold = (::recomp::hle::g_input_hold = &InputHold, true);

// 0x36FDF0 drains the queued pad samples and ORs them into the game's pad
// words (held 0x2AD9E04, pressed 0x2AD9E08, released 0x2AD9E0C, repeat
// 0x2AD9E10; copies at +0x10). Menus and the field read "pressed" only on
// tick frames, so at k*60 fps a press drained on an in-between frame was
// cleared by the next drain before anything read it: confirm needed several
// presses (owner, 2026-11-26). On in-between frames the drain is skipped and
// the samples wait in the queue for the next tick frame.
// FFXII_PAD_EVERY_FRAME=1 drains every frame (the old behavior, for A/B).
recomp::GuestFn g_pad_update_orig = nullptr;
uint64_t g_pad_runs = 0, g_pad_skips = 0;
uint64_t g_pad_pressed = 0;  // tick-frame drains that left a "pressed" bit
uint64_t g_pad_words[4] = {};  // tick-frame drains with a bit in word +4/+8/+C/+10
bool PadEveryFrame() {
  static const bool v = recomp::Env("PAD_EVERY_FRAME") != nullptr;
  return v;
}
// FFXII_PAD_KEEP_EDGES=1 leaves the edge words set on skipped drains (A/B).
bool PadKeepEdges() {
  static const bool v = recomp::Env("PAD_KEEP_EDGES") != nullptr;
  return v;
}
void PadUpdateHook(::recomp::Ctx& c) {
  if (HighRate() && !g_tick_now && !PadEveryFrame()) {
    ++g_pad_skips;
    TraceInput("padupdate-skip", 0);
    // Do what the drain does with an empty queue: clear the edge words
    // (pressed, released, repeat and their copies; 0x36FE14..0x36FE3D), so an
    // edge lasts one update. Left set, code that runs every update saw each
    // press twice: Y opened the main menu and closed it again, B confirmed
    // twice (2026-11-26, win-lead-in120a/b). Held words stay.
    if (recomp::g_guest_base && !PadKeepEdges())
      for (const uint64_t va : {0x2AD9E08ull, 0x2AD9E0Cull, 0x2AD9E10ull, 0x2AD9E24ull, 0x2AD9E28ull,
                                0x2AD9E2Cull})
        std::memset(recomp::g_guest_base + va, 0, 4);
    c.rsp += 8;  // ret
    return;
  }
  ++g_pad_runs;
  TraceInput("padupdate", 0);
  g_pad_update_orig(c);
  // What tick-frame logic will see: count drains that leave a press.
  if (g_tick_now && recomp::g_guest_base) {
    // Words +4, +8, +C, +10 (two devices each): count drains with any bit.
    uint16_t w[8];
    std::memcpy(w, recomp::g_guest_base + 0x2AD9E04, sizeof w);
    for (int i = 0; i < 4; ++i)
      if (w[2 * i] | w[2 * i + 1]) ++g_pad_words[i];
    if (w[2] | w[3]) ++g_pad_pressed;
  }
}
// 0x35FCA0 (called from the per-frame callback 0x35EC90) queues one pad
// sample per pad in the ring at 0x22CAE90 (write head, read head, 16
// samples of 0x24 bytes, 0x294 bytes per pad). 0x35FF90 then lets the drain
// take at most one sample per tick (0x184950), and the key-repeat and rumble
// timers (pad +4/+5, 0x35FBD0; 0x35F690) count samples. Queued every
// rendered frame at k*60 fps, the backlog sat at 9-13 of 16 samples, so
// presses arrived about 10 ticks late or were overwritten
// (win-lead-ring120.log), and key repeat ran k times faster: one dpdown
// moved the menu cursor two rows (win-lead-fix120b). On in-between frames
// no sample is queued, so the game sees its 60 Hz stream.
recomp::GuestFn g_pad_sample_orig = nullptr;
uint64_t g_pad_samples = 0, g_pad_sample_skips = 0;
// The producer runs on another thread than the drain 0x35FF90 and the
// readers (2026-11-29, win-tid120.log: every 0x2498B0 call, and 2% of them
// while 0x35FCA0 ran). 0x35FCA0 advances the write head (0x35FCEE) before
// it fills the slot, so a drain in between took the slot's sample from 16
// samples earlier: a held button came back for 2-4 updates about 10 ticks
// after a short press, with no press edge (win-holdh120.log calls
// 5781-5784). g_pad_ring_lock keeps the drain out while a sample is being
// written. FFXII_PAD_NO_LOCK=1 turns it off (A/B).
std::mutex g_pad_ring_lock;
recomp::GuestFn g_pad_drain_orig = nullptr;
bool PadLock() {
  static const bool v = recomp::Env("PAD_NO_LOCK") == nullptr;
  return v;
}
void PadDrainHook(::recomp::Ctx& c) {
  std::lock_guard<std::mutex> g(g_pad_ring_lock);
  g_pad_drain_orig(c);
}
void PadSampleHook(::recomp::Ctx& c) {
  if (HighRate() && !g_tick_now && !PadEveryFrame()) {
    ++g_pad_sample_skips;
    TraceInput("padsample-skip", 0);
    c.rsp += 8;  // ret
    return;
  }
  ++g_pad_samples;
  TraceInput("padsample", 0);
  if (PadLock()) {
    std::lock_guard<std::mutex> g(g_pad_ring_lock);
    g_pad_sample_orig(c);
  } else {
    g_pad_sample_orig(c);
  }
}
void InstallPadUpdateHook() {
  static bool done = false;
  if (done) return;
  done = true;
  // The ring lock (sample hook and drain hook) runs at every rate: the race
  // is the original game's, not the frame-rate work's.
  // All three go in at every rate: a live switch can raise the rate later
  // (each hook passes through below k*60 fps). The bodies never touch c.xmm
  // or c.mxcsr, so XMM-clean calls stay on.
  if (!::ffxii::hooks::InstallXmmSafe(0x35FCA0, &PadSampleHook, &g_pad_sample_orig, "frame_rate") || !g_pad_sample_orig)
    std::fprintf(stderr, "[frame_rate] pad sample hook 35FCA0 not installed@");
  if (PadLock())
    if (!::ffxii::hooks::InstallXmmSafe(0x35FF90, &PadDrainHook, &g_pad_drain_orig, "frame_rate") || !g_pad_drain_orig)
      std::fprintf(stderr, "[frame_rate] pad drain hook 35FF90 not installed@");
  if (!::ffxii::hooks::InstallXmmSafe(0x36FDF0, &PadUpdateHook, &g_pad_update_orig, "frame_rate") || !g_pad_update_orig)
    std::fprintf(stderr, "[frame_rate] pad update hook 36FDF0 not installed@");
}
uint64_t g_tick_hist[2][4] = {};  // ticks added per update: [tick update][0/1/2/3+]
uint32_t Ticks() {
  return ::ffxii::guest::kTicks.Get();
}
void SetTicks(uint32_t v) { ::ffxii::guest::kTicks.Set(v); }
void CountUpdate(uint32_t before) {
  const uint32_t d = Ticks() - before;
  g_tick_hist[TickFrame()][d < 3 ? d : 3]++;
}

// Return addresses of the 0x184950 calls whose caller advances tick-counted
// time by the result: the tick counter adds in the drivers (0x250540,
// 0x2506D0, 0x2507C0), the play-time and timeline steps the field driver
// passes it to (0x254CC0, 0x367200) and the timeline module
// 0x35FF90/0x360080. On other frames they get 0. Callers that divide by it
// (0x361170, 0x361200), compare it with 1 and 2 (0x1D7DD0, 0x1D8520,
// 0x22A580) or turn it into seconds per frame (0x1E03F0, 0x1E04F0, see
// FpsHook) keep the original 1.
bool TickGatedCaller(uint64_t ret) {
  switch (ret - 5) {
    case 0x250582: case 0x2506DD: case 0x2507FC: case 0x25080C: case 0x2508B5:
    case 0x35FFE3: case 0x360046: case 0x36008D:
      return true;
    default:
      return false;
  }
}
}  // namespace

// 0x184950 returns the 1/60 s ticks of this frame ([0x1F3DA18], 1 at 60 fps).
void f_00184950(::recomp::Ctx& c) {
  uint64_t ret;
  std::memcpy(&ret, recomp::g_guest_base + c.rsp, 8);
  f_00184950_lifted(c);
  if (HighRate() && !TickFrame() && TickGatedCaller(ret)) c.rax = 0;
}

// 0x32AE70 sets the per-frame decay factor [0x22C3180]: 0.5 at 30 fps and
// sqrt(0.5) at 60, so it halves per 1/30 s. At k*60 fps: 0.5^(1/(2k)).
void f_0032AE70(::recomp::Ctx& c) {
  f_0032AE70_lifted(c);
  if (!HighRate()) return;
  const float f = float(std::pow(0.5, 30.0 / Rate()));
  ::ffxii::guest::kDecayPerFrame.Set(f);
}

// 0x1EDEC0(counter): whether a 30 Hz step falls on this frame for a task
// whose per-frame counter (+0xB4) is `counter`. At 60 fps it is every second
// count (~counter & 1); at k*60 fps it is every 2k-th.
void f_001EDEC0(::recomp::Ctx& c) {
  const uint32_t counter = uint32_t(c.rcx);
  f_001EDEC0_lifted(c);
  const int32_t flag = ::ffxii::guest::kStep30HzFlag.Get();
  if (HighRate() && flag == 0) c.rax = StepAt(counter) ? 1 : 0;
}

// Instruction-level fixes for k*60 fps (manifest `hook` lines, which run
// before the instruction with registers in Ctx). Each site hard-codes the
// 60 fps case as "every second frame" or "half a 30 Hz step".
namespace {
uint64_t g_518_addr = 0;  // the byte 0x519001 changed, restored at 0x519015
uint8_t g_518_byte = 0;
// FFXII_FILTER_LOG=1: one line per 0x32D3D0 store (seconds, site, old, new),
// to compare the filter's response at different --fps.
void LogFilter(uint64_t va, float before, float after) {
  static const bool on = recomp::Env("FILTER_LOG") != nullptr;
  if (!on) return;
  static const uint64_t t0 = recomp::platform::MonotonicNs();
  std::fprintf(stderr, "[filter] %.4f %s %.5g %.5g\n", (recomp::platform::MonotonicNs() - t0) / 1e9,
               va == 0x32D4E3 ? "flagged" : "plain", before, after);
}

// Update u's share of a per-step amount a: shares of consecutive updates add
// up to a per 30 Hz step (a / Per() each at whole rates).
uint64_t DivShare(uint64_t u, uint64_t a) {
  const uint64_t r = uint64_t(Rate());
  u %= r;
  return (u + 1) * a * 30 / r - u * a * 30 / r;
}

// --- Rates that are not multiples of 30 ---------------------------------
// 0x1DFE0B4 holds round(rate / 30) there; hooks generated by
// tools/gen_fps_scale_hooks.py (manifest, "fractional frames per step") fix
// each place that turns it into a frame count:
//   fps_scale_<reg>         after imul/lea/shl: reg = round(reg * F / P)
//   fps_fscale_ss|sd_<xmm>  after cvtsi2ss/sd: the float times F / P
//   fps_pre_<reg> + fps_cscale_<reg> / fps_cfscale_*: the product's operand
//       may hold B4 or another value (cmov, a joining path); the hook before
//       the product records whether it held P, and the one after scales only
//       then (fps_pre_always: the scaled result is reached from elsewhere too)
//   fps_divshare_<reg>, fps_divfloor_<reg>: `div reg` by B4 (fps_div's share,
//       or whole steps with the remainder scaled)
//   fps_tbl_2bda90, fps_byte6_3e2e49: byte tables of B4 multiples
// F = rate / 30, P = the stored whole number. At whole rates F == P and they
// do nothing.
enum ScaleKind : uint8_t {
  kSkNone, kSkScale, kSkCScale, kSkFss, kSkCFss, kSkFsd, kSkCFsd, kSkPre, kSkPreAlways,
  kSkDivShare, kSkDivFloor, kSkTbl2BDA90, kSkByte3E2E49
};
struct ScaleOp {
  ScaleKind kind = kSkNone;
  uint8_t reg = 0, width = 0;
};
bool ParseReg(const char* s, ScaleOp& op) {
  static const struct {
    const char* n;
    uint8_t r, w;
  } kNames[] = {
      {"rax", 0, 8}, {"eax", 0, 4}, {"ax", 0, 2}, {"al", 0, 1}, {"rcx", 1, 8}, {"ecx", 1, 4},
      {"cx", 1, 2},  {"cl", 1, 1},  {"rdx", 2, 8}, {"edx", 2, 4}, {"dx", 2, 2},  {"dl", 2, 1},
      {"rbx", 3, 8}, {"ebx", 3, 4}, {"bx", 3, 2},  {"bl", 3, 1},  {"rbp", 5, 8}, {"ebp", 5, 4},
      {"bp", 5, 2},  {"bpl", 5, 1}, {"rsi", 6, 8}, {"esi", 6, 4}, {"si", 6, 2},  {"sil", 6, 1},
      {"rdi", 7, 8}, {"edi", 7, 4}, {"di", 7, 2},  {"dil", 7, 1},
  };
  for (const auto& e : kNames)
    if (std::strcmp(s, e.n) == 0) {
      op.reg = e.r;
      op.width = e.w;
      return true;
    }
  int n = 0;
  char suffix = 0;
  if (std::sscanf(s, "xmm%d", &n) == 1 && n >= 0 && n < 16) {
    op.reg = uint8_t(n);
    op.width = 16;
    return true;
  }
  if (std::sscanf(s, "r%d%c", &n, &suffix) >= 1 && n >= 8 && n < 16) {
    op.reg = uint8_t(n);
    op.width = suffix == 'd' ? 4 : suffix == 'w' ? 2 : suffix == 'b' ? 1 : 8;
    return true;
  }
  return false;
}
ScaleOp ParseScale(const char* name) {
  static const struct {
    const char* prefix;
    ScaleKind kind;
  } kPrefixes[] = {
      {"fps_scale_", kSkScale},        {"fps_cscale_", kSkCScale},     {"fps_fscale_ss_", kSkFss},
      {"fps_cfscale_ss_", kSkCFss},    {"fps_fscale_sd_", kSkFsd},     {"fps_cfscale_sd_", kSkCFsd},
      {"fps_divshare_", kSkDivShare},  {"fps_divfloor_", kSkDivFloor}, {"fps_pre_", kSkPre},
  };
  ScaleOp op;
  if (std::strcmp(name, "fps_pre_always") == 0) return {kSkPreAlways, 0, 0};
  if (std::strcmp(name, "fps_tbl_2bda90") == 0) return {kSkTbl2BDA90, 0, 0};
  if (std::strcmp(name, "fps_byte6_3e2e49") == 0) return {kSkByte3E2E49, 0, 0};
  for (const auto& p : kPrefixes) {
    const size_t n = std::strlen(p.prefix);
    if (std::strncmp(name, p.prefix, n) == 0 && ParseReg(name + n, op)) {
      op.kind = p.kind;
      return op;
    }
  }
  return {};
}
int64_t ReadReg(const recomp::Ctx& c, const ScaleOp& op) {
  const uint64_t v = (&c.rax)[op.reg];
  switch (op.width) {
    case 1: return int8_t(v);
    case 2: return int16_t(v);
    case 4: return int32_t(v);
    default: return int64_t(v);
  }
}
void WriteReg(recomp::Ctx& c, const ScaleOp& op, int64_t v) {
  uint64_t& r = (&c.rax)[op.reg];
  switch (op.width) {
    case 1: r = (r & ~0xFFull) | uint8_t(v); break;
    case 2: r = (r & ~0xFFFFull) | uint16_t(v); break;
    case 4: r = uint32_t(v); break;
    default: r = uint64_t(v); break;
  }
}
uint64_t g_scale_calls = 0, g_scale_changed = 0;
// 1: the last fps_pre_* on this thread saw P; 2: it saw something else.
thread_local uint8_t tl_pre = 0;

// Returns false when `name` is not one of the kinds above.
bool ScaleHook(recomp::Ctx& c, uint64_t va, const char* name) {
  thread_local std::unordered_map<uint64_t, ScaleOp> cache;
  auto it = cache.find(va);
  if (it == cache.end()) it = cache.emplace(va, ParseScale(name)).first;
  const ScaleOp op = it->second;
  if (op.kind == kSkNone) return false;
  // FFXII_NO_B4_SCALE=1 leaves the stored whole number uncorrected (A/B).
  static const bool off = recomp::Env("NO_B4_SCALE") != nullptr;
  if (off || !HighRate() || !Fractional()) return true;
  // FFXII_B4_SKIP=lo-hi,lo-hi (hex VAs) leaves those sites uncorrected, for
  // bisecting a site that breaks timing.
  static const std::vector<std::pair<uint64_t, uint64_t>> skip = [] {
    std::vector<std::pair<uint64_t, uint64_t>> v;
    const char* e = recomp::Env("B4_SKIP");
    while (e && *e) {
      char* end;
      const uint64_t lo = std::strtoull(e, &end, 16);
      uint64_t hi = lo;
      if (*end == '-') hi = std::strtoull(end + 1, &end, 16);
      v.emplace_back(lo, hi);
      e = *end == ',' ? end + 1 : end;
      if (end == e && *e) break;
    }
    return v;
  }();
  for (const auto& r : skip)
    if (va >= r.first && va <= r.second) return true;
  const uint32_t P = Per();
  const double ratio = PerF() / P;
  ++g_scale_calls;
  switch (op.kind) {
    case kSkPre: {
      const uint64_t mask = op.width >= 8 ? ~0ull : (1ull << (8 * std::min<int>(op.width, 4))) - 1;
      tl_pre = ((&c.rax)[op.reg] & mask) == P ? 1 : 2;
      return true;
    }
    case kSkPreAlways:
      tl_pre = 1;
      return true;
    case kSkCScale:
    case kSkCFss:
    case kSkCFsd: {
      const bool ok = tl_pre == 1;
      tl_pre = 0;
      if (!ok) return true;
      break;
    }
    default:
      break;
  }
  switch (op.kind) {
    case kSkScale:
    case kSkCScale: {
      const int64_t v = ReadReg(c, op);
      const int64_t n = std::llround(double(v) * ratio);
      if (n != v) ++g_scale_changed;
      WriteReg(c, op, n);
      return true;
    }
    case kSkFss:
    case kSkCFss: {
      float f;
      std::memcpy(&f, c.xmm[op.reg].b, 4);
      f = float(f * ratio);
      std::memcpy(c.xmm[op.reg].b, &f, 4);
      return true;
    }
    case kSkFsd:
    case kSkCFsd: {
      double f;
      std::memcpy(&f, c.xmm[op.reg].b, 8);
      f *= ratio;
      std::memcpy(c.xmm[op.reg].b, &f, 8);
      return true;
    }
    case kSkDivShare:
    case kSkDivFloor: {
      // `div reg` with edx:eax / reg; only when reg holds the stored B4.
      if (uint32_t((&c.rax)[op.reg]) != P || uint32_t(c.rdx) != 0) return true;
      const uint64_t x = uint32_t(c.rax);
      if (op.kind == kSkDivShare) {
        static std::atomic<uint64_t> updates{0};
        static uint64_t last_frame = ~0ull;
        if (last_frame != g_frame_no) {
          last_frame = g_frame_no;
          updates.fetch_add(1, std::memory_order_relaxed);
        }
        c.rax = uint32_t(DivShare(updates.load(std::memory_order_relaxed), x) * P);
      } else {
        const uint64_t q = Steps(x);
        const double rem = double(x) - double(q) * PerF();  // frames into the step
        const uint64_t r = std::min<uint64_t>(P - 1, uint64_t(rem * P / PerF()));
        c.rax = uint32_t(q * P + r);
      }
      ++g_scale_changed;
      return true;
    }
    case kSkTbl2BDA90: {
      // 0x2BDA90 fills 0x209E610.. with 12, 15, 20, 25 and 30 times B4.
      static const int kMult[] = {12, 15, 20, 25, 30};
      uint8_t* B = recomp::g_guest_base;
      for (int i = 0; i < 5; ++i)
        B[0x209E610 + i] = uint8_t(std::min<long>(255, std::lround(kMult[i] * PerF())));
      return true;
    }
    case kSkByte3E2E49: {
      // 0x3E2E30's loop stores 6 * B4 in [rbx + 0x14].
      recomp::g_guest_base[c.rbx + 0x14] = uint8_t(std::min<long>(255, std::lround(6 * PerF())));
      return true;
    }
    default:
      return true;
  }
}

// --- Parity with 60 fps (manifest `hook <VA> par_*` lines) ---
// Sites that hard-code the 60 fps case without reading 0x1DFE0B4: a whole
// 1/60 s step per update (x2, sqrt, fixed lengths) or "every second update"
// parity. analysis/frame-timing.md, "Parity sites (2026-11-28)".
// FFXII_NO_PARITY=1 turns all of them off for A/B checks.
namespace {
bool ParityOff() {
  static const bool off = recomp::Env("NO_PARITY") != nullptr;
  return off;
}
// The branch 0x1EDDA0 picks in 60 fps mode: 0 (the 60 fps code) while the
// 30 Hz step flag 0x1DFE0C0 is clear.
bool Path60() {
  return ::ffxii::guest::kFps60Flag.Get() != 0 && ::ffxii::guest::kStep30HzFlag.Get() == 0;
}
// True on the frame bodies (g_frame_no, catch-up bodies included) where a
// 1/60 s frame begins: 60 a second at any rate, the same answer for every
// site and every pass in one body. StepAt(g_frame_no) (a 30 Hz step) implies
// it, so the two share one phase.
bool FrameAdvance60() {
  const uint64_t u = g_frame_no - g_phase_base, R = uint64_t(Rate());
  return u == 0 || (u * 60) / R != ((u - 1) * 60) / R;
}
// Depth of the drivers 0x250540/0x2507C0 on the game thread. On flag-1
// frames (step flag 0x1DFE0C0 set) the drivers run only on tick updates, so
// helper sites inside them already run 60 times a second; the same sites
// reached from the frame handlers outside a driver (the loading handler
// 0x22B8C0 runs them on every body) need their own gate.
int g_driver_depth = 0;
bool Flag1Outside() {
  return ::ffxii::guest::kStep30HzFlag.Get() != 0 && g_driver_depth == 0 &&
         !FrameAdvance60();
}
float XmmF(const recomp::Ctx& c, int r) {
  float f;
  std::memcpy(&f, c.xmm[r].b, 4);
  return f;
}
void SetXmmF(recomp::Ctx& c, int r, float f) { std::memcpy(c.xmm[r].b, &f, 4); }
uint16_t ScaleLen(uint32_t len, double mult) {
  return uint16_t(std::min<long>(0xFFFF, std::lround(len * mult)));
}
thread_local uint64_t t_movie_obj = 0;  // 0x67ABF0: object whose +0x530 changed
thread_local uint8_t t_movie_byte = 0;
thread_local bool t_ramp_fallback = false;  // 0x3E2810/0x3E28F0 took the short-duration fallback
thread_local bool t_age_osc = false;        // inside 0x54B1F0's call of 0x40FEF0 (age-gated body)
// 60 fps values of the frame globals: B4 (0x1DFE0B4, frames per 30 Hz step)
// and BC (0x1DFE0BC, time scale).
constexpr uint32_t kB4At60 = 2;
constexpr float kBcAt60 = 0.5f;

bool ParityHook(recomp::Ctx& c, uint64_t va) {
  uint8_t* B = recomp::g_guest_base;
  // The movie byte goes back on both exits, whatever the switches say now.
  if (va == 0x67AC22 || va == 0x67AC33) {
    if (t_movie_obj) {
      B[t_movie_obj + 0x530] = t_movie_byte;
      t_movie_obj = 0;
    }
    return true;
  }
  if (va == 0x54B379) {  // par_age_osc_off: clear whatever the switches say
    t_age_osc = false;
    return true;
  }
  if (va == 0x67AC19 && !ParityOff()) {
    // 0x67ABF0 (movie player, called from 0x1B8400) counts its calls in
    // [rdi+0x530] and in 60 fps mode takes a decoded frame only on odd
    // counts: 30 movie frames a second. Above 60 fps, make bit 0 mean "a
    // 30 Hz step starts at this count". At every rate, also take a frame
    // while the shown count ([rdi+0x278]) is 2 or more behind 30 a second
    // of wall time since the first frame: retail paces video by calls only,
    // so every slow frame left the picture behind the (wall-clock) audio for
    // the rest of the movie. A frame is taken only if one is decoded, so
    // catching up drops nothing. 0x67AC22/0x67AC33 put the byte back.
    // FFXII_MOVIE_CLOCK=0 turns the catch-up off.
    static const bool clock_on = [] {
      const char* e = std::getenv("FFXII_MOVIE_CLOCK");
      return !(e && e[0] == '0');
    }();
    static thread_local uint64_t t_clock_obj = 0;
    static thread_local std::chrono::steady_clock::time_point t_clock_start;
    uint32_t count, shown;
    std::memcpy(&count, B + c.rdi + 0x530, 4);
    std::memcpy(&shown, B + c.rdi + 0x278, 4);
    t_movie_obj = c.rdi;
    t_movie_byte = B[c.rdi + 0x530];
    bool take = HighRate() ? StepAt(count) : (count & 1u) != 0;
    if (clock_on) {
      const auto now = std::chrono::steady_clock::now();
      if (shown == 0 || t_clock_obj != c.rdi) {
        t_clock_obj = c.rdi;
        t_clock_start = now;
      } else if (double(shown) + 1.0 <
                 std::chrono::duration<double>(now - t_clock_start).count() * 30.0) {
        take = true;
      }
    }
    B[c.rdi + 0x530] = uint8_t((t_movie_byte & ~1u) | (take ? 1u : 0u));
    return true;
  }
  if (!HighRate() || ParityOff()) return true;
  switch (va) {
    case 0x22A655:
      // 0x22A580 has just stored [0x2064AD8] = ![0x2064AD8]: an every-other-
      // frame bit that 0x1EDE80 hands to its 7 callers (0x2507C0 -> 0x3BBA60,
      // 0x28E290 -> 0x3F8B40, 0x3FA790's per-object 0x3FC170, 0x25DF00,
      // 0x32E040, 0x3E00C0, 0x477480). At k*60 fps it still flipped on every
      // body, so those ran 60 instead of 30 times a second. Set it once per
      // 30 Hz step of frame bodies instead.
      ::ffxii::guest::kHalfRateParity.Set(StepAt(g_frame_no - g_phase_base) ? 1 : 0);
      return true;
    case 0x1EDEA7:
      // 0x1EDE80 returns [0x2064AD8] + [0x2064AA8] (eax = AA8, ebx = AD8 at
      // `add eax, ebx`). AA8 is the pass index of the field handler's speed
      // loop (0x22ABA0..0x22AD69, incremented at 0x22AD60): at 60 fps the
      // callers run on every pass after the first, 60 times a second per
      // pass. At R fps let those passes count only on bodies that start a
      // 1/60 s frame.
      if (uint32_t(c.rax) != 0 && !FrameAdvance60()) c.rax &= ~0xFFFFFFFFull;
      return true;
    case 0x3749A2:
      // 0x374950: `add [rbx+0x6C], eax` adds 1 per update on the 60 fps path
      // (2 from 0) and 2 per update on the 30 Hz path, so the counter is in
      // 1/60 s at 30 and 60 fps. Slots (32 at 0x2EBF9E0, created by 0x375900)
      // end when it passes [slot+0x24]; 0x2EFA70 sets that to 2 x edx, and
      // its callers pass constants (8, 0x18, 0x1E) except 0x3939B0 (10 x B4,
      // see 0x393D0D). Add once per 60 fps frame.
      // On flag-1 frames eax is 2 (a 30 Hz step); outside the drivers
      // (0x22B952 in the loading handler, every body) add it 60 times a
      // second, as at 60 fps (win-flag1-120.log: 600 calls per 600 bodies).
      if ((Path60() || Flag1Outside()) && !FrameAdvance60()) c.rax &= ~0xFFFFFFFFull;
      return true;
    case 0x32E049: case 0x32E052:
      // 0x32E040 calls 0x32E070(0) when 0x1EDE80 (0x32E049) or the map-jump
      // test 0x17D930 (0x32E052) returns nonzero. On flag-1 frames outside
      // the drivers that was every body (600 of 600 in the loading handler);
      // keep it to 60 a second. Field frames (flag 0) take the 0x22A655 gate.
      if (Flag1Outside()) c.rax &= ~0xFFFFFFFFull;
      return true;
    case 0x266166: {
      // Actor init 0x265FF0 stores the default turn step pi/20 at record
      // [r14+0xF0] +0x6C (r14+0x18C, `mov qword [r14+0x18C], 0x3E20D97C`)
      // without the time scale; the setter 0x26AAD0 multiplies its step by
      // [0x1DFE0BC] (30/R). Actors that keep the default turned R/60 times
      // as fast, and their turn-ramp length (0x2EBF18: |delta| / step, into
      // 0x2E79A0 -> 0x3E3340 -> 0x3E2F30) did not follow the rate (save 011:
      // 15 frames at 60, 63 at 120). Use pi/20 x 60/R, the 60 fps step.
      float f;
      std::memcpy(&f, B + c.r14 + 0x18C, 4);
      f = float(f * (60.0 / Rate()));
      std::memcpy(B + c.r14 + 0x18C, &f, 4);
      return true;
    }
    case 0x2692C4: case 0x2692FC:
      // 0x2690D0 (actor turn start) passes xmm2 = max(1, |delta| /
      // [rec+0x58] x [obj+0x98 or 0x9C]) to 0x2EC380, which stores
      // w[rec+0x60] = xmm2 / [0x1DFE0BC]. [rec+0x58] already carries the
      // time scale (pi/40 at 60 fps, pi/80 at 120), so xmm2 is in frames and
      // the second division made the turn-ramp length grow with R^2 (save 011:
      // 15 frames at 60 fps, 63 at 120 instead of 31). Pass the 60 fps value,
      // max(1, xmm2 x 60/R): 0x2EC380 then stores R/60 x the 60 fps length.
      SetXmmF(c, 2, std::max(1.0f, float(XmmF(c, 2) * (60.0 / Rate()))));
      return true;
    case 0x393D0D:
      // 0x3939B0 passes edx = 10 x B4 (ebx, already scaled by fps_scale_ebx
      // at 0x393D05) as the 0x2EFA70 slot length. With the 0x3749A2 counter
      // in 1/60 s that must stay 10 x 2: ebx x 60 / R.
      c.rbx = (c.rbx & ~0xFFFFFFFFull) | uint32_t(std::lround(uint32_t(c.rbx) * (60.0 / Rate())));
      return true;
    case 0x3B41D1: {
      // 0x3B4160 queues a timed transition (64 slots at [0x2B404E0], the
      // descriptor rsi copied to slot +0x20). Its cycle length w[rsi+0xA] is
      // in 30 Hz steps; the 60 fps path doubles it (`add ax, ax`) before
      // step = 1.0 / length: at R fps, length * R / 30. The slot's lifetime
      // w[rsi+0x8] (slot +0x28; the consumer 0x3B4840 frees the slot when
      // its per-update count w[slot+4] passes it, 0 = no limit) has no fps
      // branch, so it is in 60 fps frames: at R fps, lifetime * R / 60.
      const uint32_t len = (uint32_t(c.rax) & 0xFFFFu) / 2;
      c.rax = (c.rax & ~0xFFFFull) | ScaleLen(len, PerF());
      uint16_t life;
      std::memcpy(&life, B + c.rsi + 0x8, 2);
      if (life) {
        life = ScaleLen(life, Rate() / 60.0);
        std::memcpy(B + c.rsi + 0x8, &life, 2);
      }
      return true;
    }
    case 0x1EBD14: {
      // 0x1EBCF0 (timing object [0x1F82E18], from 0x181C10) starts a ramp
      // from 200 over [rbx+0x10] = 80 bodies at 60 fps (40 at 30) and then
      // stores the per-body step -200 / length (consumer 0x1EBF90 through
      // 0x181E40). At R fps: 80 * R / 60.
      int32_t len;
      std::memcpy(&len, B + c.rbx + 0x10, 4);
      len = int32_t(std::lround(len * (Rate() / 60.0)));
      std::memcpy(B + c.rbx + 0x10, &len, 4);
      return true;
    }
    case 0x1EBD9F: {
      // 0x1EBD70 starts a second ramp on the same object: [rcx+0x30] = 8
      // bodies from 255.0 ([rcx+0x34]) by -31.875 ([rcx+0x38]), consumed by
      // 0x1EC000 through 0x181E50 once per body. No fps branch: 8 frames at
      // 60. At R fps: 8 * R / 60 bodies, step -255 / that.
      const int32_t len = int32_t(std::lround(8 * (Rate() / 60.0)));
      const float step = -255.0f / float(len);
      std::memcpy(B + c.rcx + 0x30, &len, 4);
      std::memcpy(B + c.rcx + 0x38, &step, 4);
      return true;
    }
    case 0x1EC1F5:    // xmm3: pitch step
    case 0x1EC208: {  // xmm1: yaw step
      // 0x1EC060 turns stick input into a per-body angle step, doubled on
      // the 30 fps path, so the 60 fps value is per 1/60 s. Scale by 60 / R.
      const int r = va == 0x1EC1F5 ? 3 : 1;
      SetXmmF(c, r, float(XmmF(c, r) * (60.0 / Rate())));
      return true;
    }
    case 0x51D157: {
      // 0x51CDE0 multiplies [rbp+0x94] by f = [rbx+0xC] per 30 Hz step: on
      // the 60 fps path by sqrt(f) per update (xmm0, a double from the sqrt
      // call). At R fps: f^(30/R). The 30 Hz path also lands here. Negative
      // f keeps sqrt's NaN.
      if (!Path60()) return true;
      float f;
      std::memcpy(&f, B + c.rbx + 0xC, 4);
      const double v = f >= 0 ? std::pow(double(f), 30.0 / Rate()) : std::sqrt(double(f));
      std::memcpy(c.xmm[0].b, &v, 8);
      return true;
    }
    case 0x2F40B9: {
      // 0x2F4020 blinks: w[rbx+2] counts +1 per call, then `sub w[rbx+2],
      // cx` takes B4 (60 fps path) or 1, and bit 0 of [rbx+1] becomes
      // ((count + 1) >> 1) & 1. At 60 fps the count falls by 1 per body, a
      // 15 Hz blink; at 120 it fell by 3 (30 Hz) and at 144 by 4, which never
      // sets the bit. Keep the 60 fps count: net -1 once per 60 fps frame.
      // Callers 0x441A47/0x441A77 are on a per-body draw path.
      if (!Path60()) return true;
      const uint32_t cx = FrameAdvance60() ? 2 : 1;
      c.rcx = (c.rcx & ~0xFFFFull) | cx;
      return true;
    }
    case 0x5189C4:
      // 0x5188C0 steps the two-value ramps the setters 0x3E2810/0x3E28F0
      // start ([obj+0x2C] = duration, negated on the 60 fps branch; the
      // first call flips it and doubles that step). Each call adds
      // [0x1DFE0BC] x delta and counts [obj+0x2C] down by 1.0, so at R fps
      // the ramp covers 60/R of its 60 fps travel and stops early (halfway at
      // 120). Count down by 60/R instead: the same travel in the same time.
      SetXmmF(c, 3, float(XmmF(c, 3) + 1.0 - 60.0 / Rate()));
      return true;
    case 0x51893F:
      // The flip call's step factor K = 2.0 ([0x1CEBC08]). At 60 fps the
      // ramp adds 1.0 x delta on the first call and 0.5 x delta on each of
      // the other d-1, so it ends at (d + 1)/2 x delta. At R fps the step is
      // 30/R x delta over d x R/60 calls; K = 1 + R/60 gives the same total
      // and matches 60 fps at every 1/60 s point (integer d).
      // 60 fps runs ceil(d) calls, so start the countdown (xmm0 = -d here,
      // flipped next) at -ceil(d).
      if (Path60()) {
        SetXmmF(c, 2, float(1.0 + Rate() / 60.0));
        SetXmmF(c, 0, -std::ceil(-XmmF(c, 0) - 1e-4f));
      }
      return true;
    case 0x518957:
      // Last call: when less than one step h = 60/R of the countdown is left
      // (xmm3), scale the step factor xmm2 by what is left, so d x R/60 need
      // not be whole (2 x 165/60 = 5.5 calls) and float leftovers add nothing.
      if (Path60()) {
        const float h = float(60.0 / Rate()), left = XmmF(c, 3);
        if (left < h) SetXmmF(c, 2, XmmF(c, 2) * (left / h));
      }
      return true;
    case 0x3E2868: case 0x3E2944:
      // Setters 0x3E2810/0x3E28F0: a duration below 1.0 falls back to
      // [0x1DFE0B8], 2.0 at 60 fps but round(R/30) here, which the 60/R
      // countdown above would stretch R/60 times. Use the 60 fps value.
      // The jbe before the fallback (0x3E285E/0x3E293A) records whether it
      // is taken: 1.0 > d (xmm7 > xmm6; false for NaN, as in comiss + jbe).
      if (t_ramp_fallback && Path60()) SetXmmF(c, 6, 2.0f);
      t_ramp_fallback = false;
      return true;
    case 0x3E285E: case 0x3E293A:
      t_ramp_fallback = XmmF(c, 7) > XmmF(c, 6);
      return true;
    case 0x410BDA: case 0x4146BB: {
      // Pose oscillators in 0x40FF30 (phase [rbx-0xC] += step [rbx-0x4]) and
      // 0x413C80 (phase [rbx-0x34] += freq [rbx-0x30] x mult [rbx]): one
      // unscaled step per call, and 0x40ACF0 runs on every frame body (10
      // calls per body per 1,200 bodies at 120 fps, save 009). Each wrap
      // redraws amplitude and offset from the RNG. Scale the step by 60/R
      // so phase, wraps and draws match 60 fps.
      // Not under 0x40FEF0 from the effect body 0x52B5E0, which the age
      // preamble already runs once per 1/60 s frame (see par_age_osc).
      if (t_age_osc) return true;
      const uint64_t at = c.rbx + (va == 0x410BDA ? -0xCll : -0x34ll);
      float ph; std::memcpy(&ph, B + at, 4);
      SetXmmF(c, 0, float(ph + (XmmF(c, 0) - ph) * (60.0 / Rate())));
      return true;
    }
    case 0x472B00: case 0x472B37: case 0x472B6E:
      // 0x472970 (shake pattern, bit 0 of [rcx] set) reads signed bytes from
      // the tables 0x1F24160 + k*0x710 at ((3 - B4) * [0x1E064A8 + k] * row +
      // [rbx+0xC]) * 3 + axis: a row stride of 1x the row length at 60 fps
      // and 2x at 30. Above 90 fps 3 - B4 goes negative, the 32-bit index
      // wraps and the read faults (save 003 at 120 fps, guest 0x101F24618).
      // Keep the 60 fps stride: eax - B4 = 1.
      c.rax = uint32_t(::ffxii::guest::kFramesPerTick.Get() + 1);
      return true;
    case 0x472BE8:
      // Same function: [rbx+0xC] steps through the pattern once per call,
      // 60 a second at 60 fps. On bodies that start no 1/60 s frame step it
      // back first, so the `inc` leaves it where it was.
      if (!FrameAdvance60()) { uint32_t v; std::memcpy(&v, B + c.rbx + 0xC, 4); --v; std::memcpy(B + c.rbx + 0xC, &v, 4); }
      return true;
    case 0x249A57: {
      // 0x2498B0 rebuilds the pad block 0x2F97360 (two pads, 0x14 bytes
      // each: held words +0 and +8, edge words +2 +4 +6 +A +C +E, analog
      // bytes +0x10..+0x13) by ORing the samples 0x35FF90 drained this
      // update, which is none on an in-between frame (0x184950 gives 0
      // there, so the drain takes one sample per tick). The edge words are
      // then rightly 0, but the held words read 0 too, so code that runs
      // every update saw a held button on every second update only
      // (win-holdb120.log: a 2 s hold set +8 on alternate calls). Tick
      // updates can drain none too, when the 60 Hz sample lands after the
      // drain (win-holdd120.log: two-call gaps). At 60 fps every update
      // drains one. So when a pad's drain count (ring +8, 0x22CAE98) is 0,
      // keep its held words from the last update that drained a sample;
      // the analog bytes come from the newest sample and are already right.
      static uint16_t held[2][2] = {};
      for (int p = 0; p < 2; ++p) {
        const uint64_t base = 0x2F97360 + 0x14 * uint64_t(p);
        const bool drained = B[0x22CAE98 + 0x294 * uint64_t(p)] != 0;
        for (int k = 0; k < 2; ++k) {
          if (drained) std::memcpy(&held[p][k], B + base + 8 * k, 2);
          else std::memcpy(B + base + 8 * k, &held[p][k], 2);
        }
      }
      return true;
    }
    case 0x26C348: {
      // 0x26C330: a delay of edx 30 Hz ticks becomes trunc(edx / time scale)
      // frames, and the caller adds B4 = round(R/30). At 144 and 165 fps
      // both round down (edx = 1 gives 4 + 5 instead of 9.6). Make the
      // stored count (B4 + r8w) the rounded exact value (edx + 1) x R/30;
      // at 60 and 120 fps this is the same integer as before.
      const int32_t edx = int32_t(uint32_t(c.rdx));
      const long want = std::lround((edx + 1) * (Rate() / 30.0));
      const long r8 = want - long(::ffxii::guest::kFramesPerTick.Get());
      c.r8 = (c.r8 & ~0xFFFFFFFFull) | uint32_t(int32_t(r8));
      return true;
    }
    case 0x2F40C6:
      // Same function, 30 Hz path (0x1EDDA0 returned 1: flag-1 frames, the
      // loading handler calls it per body): bit 0 of [rbx+1] = !bit on every
      // call, 60 toggles a second at 60 fps and R at R fps. On bodies that
      // start no 1/60 s frame flip the bit first, so `not` puts it back.
      if (!FrameAdvance60()) B[c.rbx + 1] ^= 1;
      return true;
    case 0x3399C4: {
      // 0x3399B0 stores B4 * 150 in the byte timer [r15+0xB4], which counts
      // down by 1 per update (0x33996A). At 60 fps 300 wraps to 44: 0.73 s,
      // not the 5 s of 30 fps. Matching 60 fps means the same 0.73 s: 44 * R
      // / 60 updates (the scaled product wrapped to other lengths: 2.2 s at
      // 90, 1.4 s at 144, 0.35 s at 165). Runs after the fps_scale hook at
      // 0x3399BD.
      recomp::g_guest_base[c.r15 + 0xB4] =
          uint8_t(std::min<long>(255, std::lround(uint8_t(300) * (Rate() / 60.0))));
      return true;
    }
    // 0x4256E0 keeps two signed byte counters per object, +0x456 and +0x457:
    // `inc` per call, capped at 90 x B4 (cmovb), +0x456 reset to 30 x B4,
    // and compared against 3 x B4 (+0x456, 0x425C0D) and 30 x B4 (+0x457,
    // 0x425C50 and 0x424154 in 0x424080). At 60 fps the cap, 180, does not
    // fit the byte: the counters wrap every 256 updates (4.3 s) and read
    // negative on the way, which the unsigned compares treat as large. At
    // R fps the B4 products scale, but the byte still wraps every 256
    // updates, R/60 times as often. Count in 1/60 s and use the 60 fps
    // constants, so the bytes take the same values as at 60 fps.
    case 0x425BDC:  // +0x456: eax = old value, ecx = cap, `inc eax` next
    case 0x425C33:  // +0x457: same
      if (!FrameAdvance60()) c.rax = (c.rax & ~0xFFFFFFFFull) | uint32_t(uint32_t(c.rax) - 1);
      c.rcx = (c.rcx & ~0xFFFFFFFFull) | 180u;
      return true;
    case 0x425BFD:  // after the reset store (edx == 0): 30 x B4 at 60 fps is 60
      if (uint32_t(c.rdx) == 0) B[c.rdi + 0x456] = 60;
      return true;
    case 0x425C0D:  // cmp eax, ecx: 3 x B4
      c.rcx = (c.rcx & ~0xFFFFFFFFull) | 6u;
      return true;
    case 0x425C50:  // cmp eax, ecx: 30 x B4
      c.rcx = (c.rcx & ~0xFFFFFFFFull) | 60u;
      return true;
    case 0x424154:  // cmp ecx, eax: 30 x B4
      c.rax = (c.rax & ~0xFFFFFFFFull) | 60u;
      return true;
    case 0x3A708D:
    case 0x3A713D: {
      // 0x3A7050(dt) (from 0x24B9B0 at 0x24BC16, dt = 2 x [0x1DFE0BC] = 60/R)
      // counts the fade word [[0x2F97348]+0x35A] down by `cvttss2si eax,
      // xmm6` while flag 0x1000 or 0x2000 of +0x368 is set. Above 60 fps dt
      // is below 1, truncates to 0, and the fade never ended. Keep the
      // fraction: one accumulator per site, whole steps go to the `sub`.
      static double acc[2] = {0, 0};
      double& a = acc[va == 0x3A713D ? 1 : 0];
      float dt;
      std::memcpy(&dt, c.xmm[6].b, 4);
      if (!(dt > 0) || dt > 1000.0f) return true;  // leave odd values to the game
      a += dt;
      const double whole = std::floor(a);
      a -= whole;
      c.rax = (c.rax & ~0xFFFFull) | (uint64_t(whole) & 0xFFFF);
      return true;
    }
    // Effect objects advance a float age by dt = 60/R per call, and the
    // preamble 0x2F2530 lets the type body run only when the whole age
    // (1/60 s frames) moves on: once per 1/60 s frame at any rate from 60 up
    // (55 wrappers, 0x442760, 0x45BF10, 0x526970, 0x52ADB0, ...). Bodies
    // that also read B4 or BC then mixed a 60 Hz cadence with R-scaled
    // values: reload timers N x B4 lasted R/60 times as long, and BC-scaled
    // steps and offsets shrank to 60/R. Give them the 60 fps values. Every
    // site below is reached only from an age-gated update or its spawn twin
    // (analysis/parity-open-sites.md, "Age-gated effect bodies").
    case 0x45C82A: case 0x45C870:  // 0x45C450: w[+0x24C]/[+0x24E] = N x B4
    case 0x45D19A: case 0x45D1E0:  // 0x45CDC0
    case 0x45DBAA: case 0x45DBF0:  // 0x45D7D0
    case 0x45E79E: case 0x45E7DA:  // 0x45E3C0
    case 0x45F51E: case 0x45F55A:  // 0x45F140
      c.rax = (c.rax & ~0xFFFFFFFFull) | kB4At60;  // `imul reg, eax` next
      return true;
    case 0x526DD2: case 0x528F4A:
      // 0x526D80/0x528F00: a call counter [rbx+0x230] fires when counter x
      // edx reaches a word; edx = B4 on the 60 fps path, 1 on the 30 Hz one.
      if (uint32_t(c.rdx) == Per()) c.rdx = (c.rdx & ~0xFFFFFFFFull) | kB4At60;
      return true;
    case 0x442C6A:
      // 0x4428F0 (60 fps path of an emitter point): +0x240 = +0x80 +
      // curve(age & ~1) x BC (0x3A2B20 scales by xmm1).
      SetXmmF(c, 1, kBcAt60);
      return true;
    case 0x40AA3A:
      // 0x40AA20 phase += BC x rate; its only caller 0x54B1F0 is reached
      // from the effect body 0x52B5E0 and its spawn warm-up 0x52BBD0.
      SetXmmF(c, 0, kBcAt60);
      return true;
    case 0x54B374:  // 0x54B1F0 calls 0x40FEF0 (0x40FF30, 0x413C80, 0x411650);
      t_age_osc = true;  // 0x54B379 (after it and on the skip path) clears it
      return true;
    case 0x43F1B1: {
      // Particle emitter 0x43EF40 (time [rdi+0x2C] += dt = 60/R, ebx =
      // trunc(time) in 1/60 s frames). On the 60 fps path it emits when
      // time - last [rdi+0x34] >= interval (0x4314E0 on the +0x10 track)
      // and the frame is even. At 60 fps each frame is one call; at R fps
      // R/60 calls share a frame, and with interval 0 every one of them
      // emitted. Emit at most once per frame: skip (set bit 0 of bl for the
      // `test bl, 1; jnz`) when this frame is the last emission's frame.
      if (!Path60()) return true;
      float last;
      std::memcpy(&last, B + c.rdi + 0x34, 4);
      if (int32_t(uint32_t(c.rbx)) == int32_t(std::floor(last))) c.rbx |= 1;
      return true;
    }
    case 0x43F1C2: {
      // Same function: `mov [rdi+0x34], eax` stores the emission time.
      // Store its whole frame, so later interval tests compare whole frames
      // as at 60 fps (time is fractional at R fps).
      if (!Path60()) return true;
      float t;
      const uint32_t bits = uint32_t(c.rax);
      std::memcpy(&t, &bits, 4);
      t = std::floor(t);
      uint32_t out;
      std::memcpy(&out, &t, 4);
      c.rax = (c.rax & ~0xFFFFFFFFull) | out;
      return true;
    }
    case 0x24BCF5:
      // 0x24B9B0 (7 calls per frame body, one per object list 0x1F710F0[1..7])
      // holds a list object in state 1 while its start delay w[rbx+0x364] is
      // nonzero, taking 2 off it per call (`sub ax, 2` here). The function
      // runs once per frame body at any rate (parcount: 4,200 calls per 600
      // bodies at 60 and at 120 fps), so at R fps the delay ran out R/60 times
      // as fast. Subtract only on bodies that start a 1/60 s frame.
      if (!FrameAdvance60()) c.rax = (c.rax & ~0xFFFFull) | ((c.rax + 2) & 0xFFFF);
      return true;
    default:
      return true;
  }
}
}  // namespace

// Frames where the 30 Hz step flag 0x1DFE0C0 stays 1 in 60 fps mode take a
// whole 30 Hz step in every 1EDDA0/1EDE80/1EDEC0 system on every update, so
// at R fps they ran R/60 times as fast as at 60. 0x184960(n) keeps the flag
// when n == 1, ([0x2092748] == 0 or mode [0x2064AD3] == 1) and timing object
// [0x1F82E18]+0x118 == 0. The main driver 0x250540 always passes n = 1 with
// [0x2092748] == 0; the field driver 0x2507C0 sets [0x2092748] = 1 and passes
// n = 1 only during a map jump ([[0x1F82CF0]+0x88], 0x17D930). On those
// frames the driver runs only on tick updates (60 a second), as
// FFXII_SKIP_DRIVER does. FFXII_NO_FLAG1_SKIP=1 (or FFXII_NO_PARITY=1) keeps
// every update.
bool Flag1SkipOff() {
  static const bool off = recomp::Env("NO_FLAG1_SKIP") != nullptr;
  return off || ParityOff();
}
bool TimingObjIdle() {
  const uint64_t o = ::ffxii::guest::kTimingObjB.Get();
  return o == 0 || recomp::g_guest_base[o + 0x118] == 0;
}
bool Flag1Main() { return TimingObjIdle(); }
bool Flag1Field() {
  const uint64_t a = ::ffxii::guest::kTimingObjA.Get();
  const bool map_jump = a != 0 && recomp::g_guest_base[a + 0x88] != 0;
  return map_jump && ::ffxii::guest::kFrameMode.Get() == 1 && TimingObjIdle();
}
uint64_t g_flag1_skips = 0;

bool FpsHook(recomp::Ctx& c, uint64_t va, const char* name) {
  uint8_t* B = recomp::g_guest_base;
  const uint32_t per = Per();  // frames per 30 Hz step (stored, whole)
  if (name && std::strcmp(name, "movie51_67980d") == 0) {
    static std::atomic<bool> logged = false;
    const uint64_t before = c.r8;
    const bool handled = ::ffxii::audio::CorrectMovie51SourceIndex(c.rcx, c.r8);
    if (c.rcx == 6 && before != c.r8 && !logged.exchange(true))
      std::fprintf(stderr, "[movie_audio] correcting 5.1 Vorbis BR/LFE routing\n");
    return handled;
  }
  if (name && std::strncmp(name, "par_", 4) == 0) return ParityHook(c, va);
  if (name && std::strncmp(name, "fps_", 4) == 0 && ScaleHook(c, va, name)) return true;
  if (va == 0x1D4965) {
    // Config > Graphics Settings > Frame Rate Limit. The retail row flips
    // FrameLimit (esi = new value, about to be stored); step through
    // fps_menu::kRates and Match Screen instead (bl != 0 steps down, as the
    // handler's other rows do). The game field is 1 for every choice from 60 up;
    // fps_menu saves the choice and relabels "60 FPS".
    const bool field60 = ::ffxii::guest::kSettings.Get() &&
                         *::ffxii::guest::At<uint32_t>(::ffxii::guest::kSettings.Get() +
                                                       ::ffxii::guest::kSettingFrameLimit) == 1;
    const int next = ::ffxii::fps_menu::Next(::ffxii::fps_menu::Choice(field60), uint8_t(c.rbx) != 0);
    c.rsi = next != 30 ? 1 : 0;
    ::ffxii::fps_menu::SetChoice(next);
    // Applies at the next frame body (ApplyRate); --fps only picks the start rate.
    if (next == ::ffxii::fps_menu::kMatchScreen)
      ::ffxii::frame_rate::RequestMatchScreen();
    else
      ::ffxii::frame_rate::RequestRate(next);
    return true;
  }
  if (name && std::strcmp(name, "fps_div") == 0) {
    // `div dword [0x1DFE0B4]` sites turn a per-tick amount (edx:eax) into a
    // per-update step. Integer division truncates: at k*60 fps `2 / 4` is 0,
    // so a fade or counter with that step never moves (the save-crystal
    // glow stayed on the party, 2026-11-26). Rewrite the dividend so this
    // update's quotient is its share of the amount, so that every `per`
    // consecutive updates add up to the amount exactly. The share is picked
    // by how many distinct updates have run this site, so all objects
    // handled by it in one update get the same step, and a site that only
    // runs on tick frames still cycles through every share.
    if (!HighRate() || uint32_t(c.rdx) != 0) return true;
    struct Site {
      uint64_t va, last_frame, updates;
    };
    static Site sites[64];
    Site* s = nullptr;
    for (Site& e : sites) {
      if (e.va == va || e.va == 0) {
        if (e.va == 0) e = Site{va, ~0ull, 0};
        s = &e;
        break;
      }
    }
    if (!s) return true;
    if (s->last_frame != g_frame_no) {
      s->last_frame = g_frame_no;
      ++s->updates;
    }
    c.rax = uint32_t(DivShare(s->updates, uint32_t(c.rax)) * per);
    return true;
  }
  if (name && std::strncmp(name, "trace_", 6) == 0) {
    // Manifest `hook <VA> trace_<VA>` lines: count entries, printed with
    // the FFXII_SPEEDLOG stats.
    for (int i = 0; i < kTraceSlots; ++i) {
      if (g_trace_va[i] == va || g_trace_va[i] == 0) {
        g_trace_va[i] = va;
        g_trace_calls[i]++;
        break;
      }
    }
    return true;
  }
  switch (va) {
    case 0x519001: {
      // 0x518F50 counts [rbx] down from a scaled frame count and, at 60
      // fps, adds the acceleration [rbx+4] to the velocity [rbx-8] on odd
      // counts only (once per 30 Hz step); `test byte [rbx], 1` decides.
      // At k*60 the add belongs on every 2k-th count: set bit 0 of the
      // tested byte to that answer and put the byte back at 0x519015.
      if (!HighRate()) return true;
      uint32_t count;
      std::memcpy(&count, B + c.rbx, 4);
      g_518_addr = c.rbx;
      g_518_byte = B[c.rbx];
      B[c.rbx] = uint8_t((g_518_byte & ~1u) | (count >= 1 && StepAt(count - 1) ? 1u : 0u));
      return true;
    }
    case 0x519015:
      if (g_518_addr) {
        B[g_518_addr] = g_518_byte;
        g_518_addr = 0;
      }
      return true;
    case 0x3E5E03:
      // 0x3E5D60 sets up a fixed-point oscillator: its step [+0x4C6] is a
      // 30 Hz rate divided by frames per tick (2k), and in 60 fps mode
      // (0x3E5DF2) `add [+0x4C4], ax` advances the phase by one step, 1/60
      // s at k=1. Keep that 1/60 s at k*60: add k steps.
      if (HighRate()) {
        const uint32_t step = uint32_t(c.rax) & 0xFFFFu;
        c.rax = (c.rax & ~0xFFFFull) | (uint32_t(std::lround(step * (Rate() / 60.0))) & 0xFFFFu);
        static const bool log = recomp::Env("SPEEDLOG") != nullptr;
        static int logged = 0;
        if (log && logged < 8) {
          ++logged;
          std::fprintf(stderr, "[frame_rate] phase offset: step %u -> %u\n", step,
                       unsigned(c.rax & 0xFFFFu));
        }
      }
      return true;
    case 0x51B1A5:
      // 0x51B150 samples a 30-entry table by the frame counter [rbx+0x30]
      // (which wraps at 30 * [0x1DFE0B4]): at 60 fps entry counter / 2,
      // `shr r8d, 1` here, blended by (counter & 1) / 2. At k*60 the entry
      // is counter / 2k; make the shift produce it.
      if (HighRate()) c.r8 = uint32_t(Steps(uint32_t(c.r8)) * 2);
      return true;
    case 0x51B1CF: {
      // xmm5 holds the blend fraction before `subss xmm8, xmm5`.
      if (!HighRate()) return true;
      const uint16_t counter = ::ffxii::guest::At<::ffxii::guest::CountedTable>(c.rbx)->frame_counter;
      const float f = float(counter / PerF() - double(Steps(counter)));
      std::memcpy(c.xmm[5].b, &f, 4);
      return true;
    }
    case 0x32D4E3:
    case 0x32D505: {
      {
        const int i = va == 0x32D4E3 ? 0 : 1;
        g_filter_calls[i]++;
        g_filter_last[i] = ::ffxii::guest::At<::ffxii::guest::AxisInput>(c.rdi)->filtered_x;
      }
      // 0x32D3D0 smooths [rdi+0xF8] toward x, a per-frame value (it is
      // divided by [0x1DFE0B4]). At 60 fps with flags 0x40300000 the step
      // is F = (x/2 + 5F)/6 (stored at 0x32D4E3 from xmm6), otherwise
      // F = (2F + x)/3 (stored at 0x32D505 from xmm0). At k*60, keep each
      // filter's retention per 1/60 s: (5/6)^(1/k) and (2/3)^(1/k) a frame.
      if (!HighRate()) {
        const float f0 = ::ffxii::guest::At<::ffxii::guest::AxisInput>(c.rdi)->filtered_x;
        float v0;
        std::memcpy(&v0, c.xmm[va == 0x32D4E3 ? 6 : 0].b, 4);
        LogFilter(va, f0, v0);
        return true;
      }
      const float f = ::ffxii::guest::At<::ffxii::guest::AxisInput>(c.rdi)->filtered_x;
      float v;
      const int reg = va == 0x32D4E3 ? 6 : 0;
      std::memcpy(&v, c.xmm[reg].b, 4);
      const double keep = va == 0x32D4E3 ? 5.0 / 6.0 : 2.0 / 3.0;
      const double target = va == 0x32D4E3 ? 6.0 * v - 5.0 * f : 3.0 * v - 2.0 * f;
      const double a = 1.0 - std::pow(keep, 60.0 / Rate());
      v = float(f + (target - f) * a);
      std::memcpy(c.xmm[reg].b, &v, 4);
      LogFilter(va, f, v);
      return true;
    }
    case 0x1E043A:
    case 0x1E0528:
      // 0x1E03F0 (time debt: wall time minus ticks * 1/60 s, in 0x1F82D28)
      // and 0x1E04F0 (this frame's time) have loaded the 1/60 s interval
      // into xmm6 and now ask 0x184950 for this frame's ticks. When the debt
      // passes one frame, 0x17D6E0 runs the frame body again (0x1E05F0,
      // flag 0x1F82D30). At k*60 a frame is 1/(60k) s: keep its tick count
      // (not tick-gated) and divide the interval. Gating these to 0 made
      // every frame look late, so each present ran two frame bodies.
      if (HighRate()) {
        double v;
        std::memcpy(&v, c.xmm[6].b, 8);
        v *= 60.0 / Rate();
        std::memcpy(c.xmm[6].b, &v, 8);
      }
      return true;
    case 0x62369C: {
      // The limiter 0x6234A0 has loaded its 1/60 s interval (0x9010A0 or
      // 0x900378) into xmm0; at k*60 fps it waits 1/(60k) s.
      const double k = LimitDiv();
      if (k > 1) {
        double v;
        std::memcpy(&v, c.xmm[0].b, 8);
        v /= k;
        std::memcpy(c.xmm[0].b, &v, 8);
      }
      return true;
    }
    default:
      return false;
  }
}
const bool g_fps_hook = (recomp::SetProbeHook(FpsHook), true);
}  // namespace

// FFXII_SNAP=start,count,interval (wall seconds since the first limited
// frame): writes the image's .data section (0x1DF0000, 0x11A7530 bytes) to
// snap-NN-<frame>.bin, for finding camera and object state by diffing.
void MaybeSnap() {
  static const char* e = recomp::Env("SNAP");
  if (!e) return;
  static double start = 0, interval = 1;
  static int count = 0, taken = 0;
  static uint64_t frame = 0;
  static auto t0 = std::chrono::steady_clock::now();
  static const bool parsed = std::sscanf(e, "%lf,%d,%lf", &start, &count, &interval) >= 2;
  ++frame;
  if (!parsed || taken >= count) return;
  const double t = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  if (t < start + taken * interval) return;
  char name[64];
  std::snprintf(name, sizeof name, "snap-%02d-%06llu.bin", taken, (unsigned long long)frame);
  if (FILE* f = std::fopen(name, "wb")) {
    std::fwrite(recomp::g_guest_base + ::ffxii::guest::kDataSectionVa, 1, ::ffxii::guest::kDataSectionSize, f);
    std::fclose(f);
  }
  std::fprintf(stderr, "[snap] %s at %.2f s\n", name, t);
  ++taken;
}

void f_006234A0(::recomp::Ctx& c) {
  // Settings written while the dev port holds this frame apply at once.
  ::ffxii::settings::BeginFrame(c);
  if (g_dev_frame) g_dev_frame();
  ::ffxii::settings::EndFrame();
  ::ffxii::quickstart::Frame();
  MaybeSnap();
  ++g_frames;
  recomp::ffxii::MaybeStartWatch(g_frames);
  recomp::ffxii::CbScanFrame();
  MaybeCamLog();
  recomp::ffxii::SpeedLog();
  const double k = LimitDiv();
  uint8_t* B = recomp::g_guest_base;
  if (k <= 1) {
    f_006234A0_lifted(c);
    // The frame statistics below also serve as the 60 fps baseline
    // (FFXII_SPEEDLOG=1); otherwise nothing more to do.
    static const bool stats = recomp::Env("SPEEDLOG") != nullptr;
    if (!stats) return;
  } else {
    // The interval is divided by k at 0x62369C (FpsHook), not in memory:
    // game-thread code (0x1E03F0, 0x1D8240) reads the same constants while
    // this render-thread call sleeps.
    const uint64_t t0 = recomp::platform::MonotonicNs();
    f_006234A0_lifted(c);
    g_limiter_ns += recomp::platform::MonotonicNs() - t0;
    uint32_t per;
    per = ::ffxii::guest::kFramesPerPresent.Get();
    g_limiter_per[per < 3 ? per : 3]++;
  }
  static auto t0 = std::chrono::steady_clock::now();
  static uint32_t ticks0 = 0, frames = 0;
  ++frames;
  // Ticks added per update (0, 1, 2, 3+; g_tick_hist), split by tick update
  // or not: at k*60 fps a tick update should add 1 and any other 0. Also
  // the presented frames that ran more than one update (the game catching up).
  auto& hist = g_tick_hist;
  static uint64_t prev_updates = 0, multi_driver = 0;
  if (g_updates - prev_updates > 1) ++multi_driver;
  prev_updates = g_updates;
  for (int d = 0; d < kDrivers; ++d) {
    g_driver_hist[d][g_driver_frame[d] < 3 ? g_driver_frame[d] : 3]++;
    g_driver_frame[d] = 0;
  }
  const auto now = std::chrono::steady_clock::now();
  const double dt = std::chrono::duration<double>(now - t0).count();
  if (dt >= 5.0) {
    uint32_t ticks;
    ticks = ::ffxii::guest::kTicks.Get();
    std::fprintf(stderr,
                 "[frame_rate] %.1f fps, %.1f ticks/s; ticks per update: tick updates %llu/%llu/%llu/%llu, "
                 "others %llu/%llu/%llu/%llu (0/1/2/3+); frames with 2+ driver calls %llu\n",
                 frames / dt, (ticks - ticks0) / dt, (unsigned long long)hist[1][0], (unsigned long long)hist[1][1],
                 (unsigned long long)hist[1][2], (unsigned long long)hist[1][3], (unsigned long long)hist[0][0],
                 (unsigned long long)hist[0][1], (unsigned long long)hist[0][2], (unsigned long long)hist[0][3],
                 (unsigned long long)multi_driver);
    static const char* kName[kDrivers] = {"250540", "2507C0", "250730", "handler 22A770"};
    for (int d = 0; d < kDrivers; ++d)
      std::fprintf(stderr, "[frame_rate]   driver %s calls per frame %llu/%llu/%llu/%llu (0/1/2/3+)\n", kName[d],
                   (unsigned long long)g_driver_hist[d][0], (unsigned long long)g_driver_hist[d][1],
                   (unsigned long long)g_driver_hist[d][2], (unsigned long long)g_driver_hist[d][3]);
    std::fprintf(stderr, "[frame_rate]   2507C0 from 22AB88 %llu, 22AC1C %llu, other %llu\n",
                 (unsigned long long)g_field_pre, (unsigned long long)g_field_loop, (unsigned long long)g_field_other);
    g_field_pre = g_field_loop = g_field_other = 0;
    std::fprintf(stderr, "[frame_rate]   limiter %.2f ms per present; frames per present 0/1/2/3+: %llu/%llu/%llu/%llu"
                 "%c", frames ? g_limiter_ns / 1e6 / frames : 0.0, (unsigned long long)g_limiter_per[0],
                 (unsigned long long)g_limiter_per[1], (unsigned long long)g_limiter_per[2],
                 (unsigned long long)g_limiter_per[3], 10);
    std::fprintf(stderr, "[frame_rate]   filter 32D3D0 calls flagged %llu plain %llu, last %.4g %.4g\n",
                 (unsigned long long)g_filter_calls[0], (unsigned long long)g_filter_calls[1], g_filter_last[0],
                 g_filter_last[1]);
    g_filter_calls[0] = g_filter_calls[1] = 0;
    std::fprintf(stderr, "[frame_rate]   pad update 36FDF0 runs %llu skipped %llu, presses seen on tick frames %llu\n",
                 (unsigned long long)g_pad_runs, (unsigned long long)g_pad_skips,
                 (unsigned long long)g_pad_pressed);
    std::fprintf(stderr, "[frame_rate]   pad samples 35FCA0 queued %llu skipped %llu\n",
                 (unsigned long long)g_pad_samples, (unsigned long long)g_pad_sample_skips);
    if (Fractional())
      std::fprintf(stderr, "[frame_rate]   B4 scale hooks %llu calls, %llu changed\n",
                   (unsigned long long)g_scale_calls, (unsigned long long)g_scale_changed);
    std::fprintf(stderr, "[frame_rate]   pad words on tick frames +4 %llu +8 %llu +C %llu +10 %llu\n",
                 (unsigned long long)g_pad_words[0], (unsigned long long)g_pad_words[1],
                 (unsigned long long)g_pad_words[2], (unsigned long long)g_pad_words[3]);
    g_pad_runs = g_pad_skips = g_pad_pressed = 0;
    for (auto& n : g_pad_words) n = 0;
    for (int i = 0; i < kTraceSlots && g_trace_va[i]; ++i) {
      std::fprintf(stderr, "[frame_rate]   trace %06llX calls %llu\n", (unsigned long long)g_trace_va[i],
                   (unsigned long long)g_trace_calls[i]);
      g_trace_calls[i] = 0;
    }
    g_limiter_ns = 0;
    std::memset(g_limiter_per, 0, sizeof g_limiter_per);
    std::memset(g_driver_hist, 0, sizeof g_driver_hist);
    std::memset(hist, 0, sizeof hist);
    multi_driver = 0;
    ticks0 = ticks;
    frames = 0;
    t0 = now;
  }
}

// FFXII_TICKLOG=<first frame>,<count>: after each field-driver call, log the
// driver argument and the per-frame timing state the update leaves behind:
// 0x1DFE0C0 (30 Hz step flag), 0x1F3DA18 (ticks this frame), the tick
// counter 0x208F570, [[0x1F82CF0]+0x88] (0x17D930) and [[0x1F82E18]+0x118]
// (0x181DD0).
void MaybeTickLog(uint32_t arg) {
  static const char* e = recomp::Env("TICKLOG");
  if (!e) return;
  static uint64_t first = 0, count = 0;
  static bool parsed = false;
  if (!parsed) {
    parsed = true;
    std::sscanf(e, "%llu,%llu", (unsigned long long*)&first, (unsigned long long*)&count);
  }
  uint8_t* B = recomp::g_guest_base;
  auto rd32 = [&](uint64_t a) { uint32_t v; std::memcpy(&v, B + a, 4); return v; };
  auto rd64 = [&](uint64_t a) { uint64_t v; std::memcpy(&v, B + a, 8); return v; };
  const uint64_t o1 = ::ffxii::guest::kTimingObjA.Get(), o2 = ::ffxii::guest::kTimingObjB.Get();
  const unsigned f88 = o1 ? B[o1 + 0x88] : 255, f118 = o2 ? B[o2 + 0x118] : 255;
  static uint64_t calls = 0;
  ++calls;
  if (g_frames >= first && count) {
    --count;
    std::fprintf(stderr, "[ticklog] frame %llu arg %u flag %u n %u ticks %u o88 %u o118 %u\n",
                 (unsigned long long)g_frames, arg, unsigned(::ffxii::guest::kStep30HzFlag.Get()), unsigned(::ffxii::guest::kTicksThisFrame.Get()), ::ffxii::guest::kTicks.Get(), f88, f118);
  }
}

void f_00250540(::recomp::Ctx& c) {
  if (::ffxii::direct::Enter<0x00250540>(c)) return;
  if (SkipThisFrame()) {
    ++g_driver_skips;
    c.rsp += 8;  // ret
    return;
  }
  BeginUpdate(kMain);
  if (HighRate() && !g_tick_now && !Flag1SkipOff() && Flag1Main()) {
    ++g_flag1_skips;
    c.rsp += 8;  // ret
    return;
  }
  ++g_driver_runs;
  // At k*60 fps only tick updates advance the tick counter (its 0x2505C9 add
  // takes a register, not 0x184950).
  const bool hold = HighRate() && !TickFrame();
  const uint32_t ticks = Ticks();
  ++g_driver_depth;
  f_00250540_lifted(c);
  --g_driver_depth;
  if (hold) SetTicks(ticks);
  CountUpdate(ticks);
}

// 0x2507C0 is the field driver (called from the frame handlers 0x22A770 and
// 0x22B7E0): update 0x184960, the tick add, four task lists, then 0x367200.
// FFXII_SKIP_DRIVER skips it the same way.
void f_002507C0(::recomp::Ctx& c) {
  if (::ffxii::direct::Enter<0x002507C0>(c)) return;
  if (SkipThisFrame()) {
    ++g_driver_skips;
    c.rsp += 8;  // ret
    return;
  }
  BeginUpdate(kField);
  if (HighRate() && !g_tick_now && !Flag1SkipOff() && Flag1Field()) {
    ++g_flag1_skips;
    c.rsp += 8;  // ret
    return;
  }
  ++g_driver_runs;
  {
    // Which call site in the field handler (0x22AB88 before its step loop,
    // 0x22AC1C inside it), for the 5 s log.
    uint64_t ret;
    std::memcpy(&ret, recomp::g_guest_base + c.rsp, 8);
    ++(ret == 0x22AB88 ? g_field_pre : ret == 0x22AC1C ? g_field_loop : g_field_other);
  }
  const uint32_t arg = uint32_t(c.rcx);
  const bool hold = HighRate() && !TickFrame();
  const uint32_t ticks = Ticks();
  ++g_driver_depth;
  f_002507C0_lifted(c);
  --g_driver_depth;
  if (hold) SetTicks(ticks);
  CountUpdate(ticks);
  MaybeTickLog(arg);
}

// 0x3820C0 is the scene camera step (reached through 0x36F510 from the frame
// handlers, once per rendered frame, outside the driver). It reads the
// camera stick, so with FFXII_SKIP_DRIVER it also runs on tick frames only.
uint64_t g_camera_skips = 0;
void f_003820C0(::recomp::Ctx& c) {
  if (SkipThisFrame()) {
    ++g_camera_skips;
    c.rsp += 8;  // ret
    return;
  }
  f_003820C0_lifted(c);
}

namespace {
// Live rate switch. RequestRate (menu row, dev port) stores the wish; the
// game thread applies it at the start of the next frame body that is not a
// catch-up body (f_0022A580), where no update is under way.
uint64_t g_body_frames = 0;  // 0x22A580 bodies since the last switch (tick phase)
uint64_t g_pace_next = 0;    // 0x22A580 fixed-step deadline (ns)
// Called before ++g_frame_no: the next body is phase 0 for every counter
// that decides tick updates and 1/60 s frames, as at a fresh start.
void ResetTickPhase() {
  g_phase_base = g_frame_no + 1;
  for (auto& n : g_driver_updates) n = 0;
  g_last_driver_frame = ~0ull;
  g_body_frames = 0;
  g_pace_next = 0;
  g_tick_now = true;
}
void ApplyRate(recomp::Ctx& c, int fps) {
  const uint64_t settings = ::ffxii::guest::kSettings.Get();
  if (!settings) {
    int none = 0;  // too early in the boot: ask again at the next frame body
    g_rate_request.compare_exchange_strong(none, fps);
    return;
  }
  const bool hi = fps >= 60;
  const int was = ::ffxii::guest::kFps60Flag.Get() == 0 ? 30 : Rate();
  if (fps == was) return;
  const bool was_hi = was >= 60;
  g_live_rate.store(hi ? fps : 60, std::memory_order_relaxed);
  *::ffxii::guest::At<uint32_t>(settings + ::ffxii::guest::kSettingFrameLimit) = hi ? 1 : 0;
  SetFrameGlobals(fps);
  if (hi != was_hi) {
    if (g_tbl_known) {
      TblSet(hi);
    } else if (hi) {
      // Started at 30: convert the tables now, as a 60 fps start would have.
      const std::vector<uint8_t> before = TblSnap();
      const recomp::Ctx keep = c;
      recomp::CallGuest(c, 0x33F020, {});
      c = keep;
      TblRecord(before);
    }
  }
  RunDerivedSetters(c);
  ResetTickPhase();
  std::fprintf(stderr, "[frame_rate] live switch %d -> %d fps at body %llu, ticks %u: B4 %d B8 %g BC %g\n", was, fps,
               (unsigned long long)g_frame_no, Ticks(), ::ffxii::guest::kFramesPerTick.Get(),
               ::ffxii::guest::kFramesPerTickF.Get(), ::ffxii::guest::kFrameTimeScale.Get());
}
}  // namespace

namespace {
bool RequestRateImpl(int fps) {
  if (fps != 30 && (fps < 60 || fps > 1000)) return false;
  if (::ffxii::determinism::On() && fps != 60) {
    std::fprintf(stderr, "[frame_rate] %d fps not applied: recording and replay run at 60 fps only\n", fps);
    return false;
  }
  std::lock_guard lock(g_request_mu);
  g_match_hz = 0;
  g_fixed = fps > 60 ? fps : 0;
  g_match_slow = 0;
  g_match_low = false;
  g_rate_request.store(fps, std::memory_order_relaxed);
  return true;
}
bool RequestMatchScreenImpl() {
  if (::ffxii::determinism::On()) {
    std::fprintf(stderr, "[frame_rate] match screen not applied: recording and replay run at 60 fps only\n");
    return false;
  }
  g_rate_request = StartMatch();
  return true;
}
int CurrentRateImpl() {
  if (::ffxii::guest::kFps60Flag.Get() == 0) return 30;
  return Rate();
}
}  // namespace
// FFXII_SKIP_HANDLER=1 (with FFXII_SKIP_DRIVER): skip the whole field frame
// handler 0x22A770 on in-between frames, to see what the render side then
// presents.
uint64_t g_handler_skips = 0;
// 0x22A580 is the frame body (one game frame: the mode handler, update and
// draw preparation). The frame limiter runs on the render thread, and at
// k*60 fps it does not hold the game thread to one frame per present (it ran
// two per present, so twice the game speed: win-sp120b.log). So at k*60 the
// game thread keeps its own fixed step of 1/(60k) s here, up to 4 frames
// behind before it drops the backlog.
void f_0022A580(::recomp::Ctx& c) {
  // A requested rate switch, between two updates; never in a catch-up body,
  // which pays back time at the old rate.
  if (g_rate_request.load(std::memory_order_relaxed) != 0 && ::ffxii::guest::kFrameRepeat.Get() == 0)
    if (const int want = g_rate_request.exchange(0); want != 0) ApplyRate(c, want);
  if (HighRate()) {
    uint64_t& next = g_pace_next;
    const uint64_t step = 1000000000ull / uint64_t(Rate());
    // 0x17D6E0 runs its body 0x22A490 (which calls this) a second time when
    // the frame-time debt reaches one frame, with [0x1F7F4B8] = 1. That
    // catch-up body must not wait a step: when it did, it took as long as
    // the time it was paying back, the debt never fell, and every present
    // ran two bodies (90 fps presented 45, win-any90b.log).
    const bool catch_up = ::ffxii::guest::kFrameRepeat.Get() != 0;
    if (!catch_up) {
      const uint64_t now = recomp::platform::MonotonicNs();
      if (next == 0 || now > next + 4 * step) next = now;
      if (now < next) recomp::platform::SleepUntilNs(next);
      next += step;
    }
    // Frames that run no driver (pause, and the fade out of it) still need
    // every k-th frame to be a tick frame: the timeline module's 0x184950
    // calls are gated by TickFrame(). Without this the flag kept whatever
    // the last driver call left; when that was "no tick", the pause fade got
    // 0 ticks forever and the game stayed dimmed (alt-tab, 2026-11-26).
    // A driver called in this frame overrides it in BeginUpdate.
    //
    // When a driver ran in the last frame, predict its next call instead:
    // the pad drain 0x36FDF0 runs before the driver in each frame and gates
    // on this flag, so with the frame counter out of phase with the driver's
    // own count it drained on in-between updates and skipped tick updates
    // (presses then reached tick-frame logic only by luck; the main menu's
    // Y was lost in 2 of 3 runs, 2026-11-26, win-lead-intrace.log).
    uint64_t& frames = g_body_frames;
    if (g_last_driver_frame == g_frame_no)
      g_tick_now = TickAt(g_driver_updates[g_last_driver]);
    else
      g_tick_now = TickAt(frames);
    ++frames;
  }
  ::ffxii::determinism::BeginBody();
  ++g_frame_no;
  WatchSpeed();
  TraceInput("pace", 0);
  InstallPadUpdateHook();
  f_0022A580_lifted(c);
}

void f_0022A770(::recomp::Ctx& c) {
  if (::ffxii::direct::Enter<0x0022A770>(c)) return;
  static const bool on = recomp::Env("SKIP_HANDLER") != nullptr;
  if (on && SkipThisFrame()) {
    ++g_handler_skips;
    c.rsp += 8;  // ret
    return;
  }
  ++g_driver_frame[kHandler];
  f_0022A770_lifted(c);
}

// 0x60A410(renderer, a, b) runs one render-ring command on the render thread
// (the loop 0x6106A0 calls it for command 1 with the slot's +0x30/+0x38
// words); about 5.4 per presented frame in the field. Counted for the log.
void f_0060A410(::recomp::Ctx& c) {
  g_frame_renders.fetch_add(1, std::memory_order_relaxed);
  f_0060A410_lifted(c);
}

// 0x60EC80 runs the render packet consumer 0x629970 (render thread).
void f_0060EC80(::recomp::Ctx& c) {
  g_render_calls.fetch_add(1, std::memory_order_relaxed);
  f_0060EC80_lifted(c);
}

// Call counters for the camera log: frame handlers for modes 0 and 2, and
// 0x250730, the mode-0 tick driver.
void f_00250730(::recomp::Ctx& c) {
  ++g_calls_250730;
  BeginUpdate(kMode0);
  // The boot handler 0x22B6E0 runs with the 30 Hz step flag set and calls
  // this driver on every body, so its task runner (0x248030 at 0x248049) and
  // 0x2BE490 ran R times a second: boot took 169 bodies at 120 fps (1.41 s)
  // against 140 at 60 (2.33 s) (`win-boot120.log`). On those frames run it
  // only on tick updates, as 0x250540 does.
  if (HighRate() && !g_tick_now && !Flag1SkipOff() &&
      ::ffxii::guest::kStep30HzFlag.Get() != 0) {
    ++g_flag1_skips;
    c.rsp += 8;  // ret
    return;
  }
  // This driver adds 2 / [0x1DFE0B4] ticks a frame: 1 at 60 fps, but 0 in
  // integer division at k*60. Add the tick on tick updates instead.
  const uint32_t ticks = Ticks();
  ++g_driver_depth;
  f_00250730_lifted(c);
  --g_driver_depth;
  if (HighRate()) SetTicks(ticks + (TickFrame() ? 1 : 0));
  CountUpdate(ticks);
}
void f_0022B6E0(::recomp::Ctx& c) {
  ++g_calls_22B6E0;
  f_0022B6E0_lifted(c);
}
void f_0022B8C0(::recomp::Ctx& c) {
  ++g_calls_22B8C0;
  f_0022B8C0_lifted(c);
}

// FFXII_TASKS=<call>[,<call>...]: on those calls of the task runner 0x248030 per list
// head, walk the task tree (callback +0, parent +0x10, first child +0x18, next sibling +0x20; 0x2482E0 unlinks) and
// log each distinct callback with its count.
void f_00248030(::recomp::Ctx& c) {
  if (::ffxii::direct::Enter<0x00248030>(c)) return;
  ::ffxii::determinism::TaskRun(c);
  static const char* e = recomp::Env("TASKS");
  if (e) {
    static std::map<uint64_t, int> calls;
    const uint64_t head = c.rcx;
    const int k = ++calls[head];
    bool hit = false;
    for (const char* p = e; *p;) {  // comma-separated call numbers
      if (std::atoi(p) == k) hit = true;
      while (*p && *p != ',') ++p;
      if (*p) ++p;
    }
    if (hit) {
      std::map<uint64_t, int> cb;
      std::vector<uint64_t> stack{head};
      std::set<uint64_t> seen;
      while (!stack.empty() && seen.size() < 20000) {
        const uint64_t n = stack.back();
        stack.pop_back();
        if (!n || n >= 0x100000000ull || !seen.insert(n).second) continue;
        const auto* node = ::ffxii::guest::At<::ffxii::guest::TaskNode>(n);
        ++cb[node->handler];
        stack.push_back(node->link_18);
        stack.push_back(node->link_20);
      }
      std::fprintf(stderr, "[tasks] list 0x%llx: %zu nodes\n",(unsigned long long)head, seen.size());
      for (auto& [f, k] : cb) std::fprintf(stderr, "[tasks]   cb 0x%llx x%d\n",(unsigned long long)f, k);
    }
  }
  f_00248030_lifted(c);
}

// The frame body 0x22A580 calls 0x259240, then switches on the signed byte
// at 0x2064AD3 (cases 0-6). FFXII_MODE_LOG=1 logs each change of that byte
// with the call count.
void f_00259240(::recomp::Ctx& c) {
  if (::ffxii::direct::Enter<0x00259240>(c)) return;
  f_00259240_lifted(c);
  static const bool on = recomp::Env("MODE_LOG") != nullptr;
  if (!on) return;
  static uint32_t prev = ~0u;
  static uint64_t calls = 0;
  ++calls;
  const uint32_t mode = uint32_t(int32_t(::ffxii::guest::kFrameMode.Get()));
  if (mode != prev) {
    prev = mode;
    std::fprintf(stderr, "[mode] %u at call %llu\n",prev, (unsigned long long)calls);
  }
}
}  // namespace recomp::gen

namespace recomp::ffxii {
uint64_t LimitedFrames() { return recomp::gen::g_frames; }
}  // namespace recomp::ffxii

namespace ffxii::frame_rate {
bool RequestRate(int fps) { return recomp::gen::RequestRateImpl(fps); }
bool RequestMatchScreen() { return recomp::gen::RequestMatchScreenImpl(); }
int CurrentRate() { return recomp::gen::CurrentRateImpl(); }
}  // namespace ffxii::frame_rate
