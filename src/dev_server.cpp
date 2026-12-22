// Live dev port (FFXII_DEVPORT=<port>): lets a tool drive a running game
// instead of replaying long input scripts. tools/ffxii-dev is the client
// (command line and MCP server). Off unless the variable is set.
//
// TCP on 127.0.0.1 only, one client at a time. A request is one line,
// `<command> <args...>`; `lua <n>` is followed by n bytes of Luau source.
// Each reply is `ok <n>\n` or `err <n>\n` and n bytes of text.
//
//   ping                      version, frame count, paused or not
//   ftimes <from>             steady-clock microseconds of each frame since <from> (benchmarks)
//   lua <n>                   runs Luau on the game thread, in a mod state
//                             ("dev") whose globals persist between calls;
//                             the ffxii API of script mods (luau_mods.h),
//                             including ffxii.hook; replies with what the
//                             chunk printed and the values it returned
//   read <va> <len>           guest bytes as hex (va hex, len decimal)
//   write <va> <hex>          writes guest bytes (game thread)
//   hooks [va]                installed hooks: VA, install order, via, owner, how
//   hookprof [on|off|reset]  script hook profiler: VA owner via calls total_ns self_ns
//   view <cmd>                model viewer: on|off, set yaw= pitch= dist= height=, target, hud on|off
//   pad <buttons> <lx> <ly> <rx> <ry> <lt> <rt>
//                             virtual pad state (buttons hex, XINPUT bits;
//                             sticks -32768..32767; triggers 0..255)
//   press <buttons> <secs>    holds pad buttons for secs, then releases them
//   pos                       player x y z (field only)
//   tap <buttons> [hold] [gap] holds pad buttons for hold game frames (3), releases,
//                             waits gap frames (4); reliable at any frame rate
//   npcs                      actors the talk search sees, nearest first
//   find <lo> <hi> <hex> [al] guest addresses of a byte pattern (64 max)
//   key <name> <secs>         presses an SDL-named key ("Return", "Escape")
//   shot <path>               writes the next presented frame as PPM
//   trace <path>              starts all-entry tracing and snapshots to path
//   pause | resume | step <n> holds the game thread at the frame limiter;
//                             step runs n frames, then holds again; a pause
//                             with no request for 60 s resumes on its own
//
// Game-thread work runs at the frame limiter (frame_rate.cpp, f_006234A0),
// which runs every frame in every game mode. While paused the thread waits
// there and still serves requests; a shot while paused steps two frames.

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#if defined(_WIN32)
#include <winsock2.h>
#include <ws2tcpip.h>
using Sock = SOCKET;
#define CLOSESOCK closesocket
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
using Sock = int;
#define CLOSESOCK close
#define INVALID_SOCKET (-1)
#endif

#include "ffxii_mod.h"
#include "entry_trace.h"
#include "fps_menu.h"
#include "frame_rate.h"
#include "audio_options.h"
#include "hook_registry.h"
#include "mods_live.h"
#include "luau_mods.h"
#include "config_rows.h"
#include "display_opts.h"
#include "render_fx.h"
#include "viewer.h"
#include "runtime/env.h"
#include "runtime/log.h"

// Platform input and frame capture (SwARc win32/input_state.h).
namespace recomp {
struct TestPadState {
  uint16_t buttons = 0;
  uint8_t left_trigger = 0, right_trigger = 0;
  int16_t lx = 0, ly = 0, rx = 0, ry = 0;
};
void SetTestPad(const TestPadState& state);
bool GetTestPad(TestPadState* out);
bool PushTestKey(const char* name, double secs);
void RequestFrameDump(const char* path);
uint64_t FrameDumpsDone();
}  // namespace recomp

namespace recomp::ffxii {
uint64_t PlayerPosVa();  // probe.cpp
std::vector<std::pair<uint64_t, uint64_t>> TalkCandidates();
uint64_t TalkTarget();
}

namespace recomp::gen {
extern void (*g_dev_frame)();
}

namespace ffxii {
bool GuestRangeOk(uint64_t va, uint64_t len, bool write);
}

namespace ffxii::dev {
namespace {

const ffxii_api* g_api = nullptr;
std::shared_ptr<luau::Mod> g_mod;

struct Job {
  std::function<void()> fn;
  bool done = false;
};
std::mutex g_mu;
std::condition_variable g_cv;
std::deque<std::shared_ptr<Job>> g_jobs;
std::atomic<bool> g_paused{false};
std::atomic<int64_t> g_step{0};
std::atomic<uint64_t> g_frames{0};
// Steady-clock ms of the newest request. A client that pauses (tp, talk) and is then
// killed would leave the game paused for good, so the pause loop resumes on its own
// after kPauseIdleMs with no request (c7600: a caller timeout looked like a game hang).
std::atomic<int64_t> g_last_req_ms{0};
constexpr int64_t kPauseIdleMs = 60000;
int64_t NowMs() {
  return std::chrono::duration_cast<std::chrono::milliseconds>(
             std::chrono::steady_clock::now().time_since_epoch()).count();
}
std::mutex g_pad_mu;  // press releases
// Steady-clock microseconds of each frame, by frame number, for `ftimes`. A
// benchmark that polled `ping` in a tight loop cost the game two thirds of its
// frame rate (36 fps against 113 in the Golmore bench scene); now it reads
// these every 50 ms. Only the game thread writes.
constexpr uint64_t kFtRing = 16384;
std::atomic<int64_t> g_ft[kFtRing];

void Drain() {
  std::deque<std::shared_ptr<Job>> jobs;
  {
    std::lock_guard<std::mutex> l(g_mu);
    jobs.swap(g_jobs);
  }
  if (jobs.empty()) return;
  for (auto& j : jobs) j->fn();
  {
    std::lock_guard<std::mutex> l(g_mu);
    for (auto& j : jobs) j->done = true;
  }
  g_cv.notify_all();
}

// Called by the frame limiter on the game thread.
void Frame() {
  const uint64_t n = g_frames.load(std::memory_order_relaxed);
  g_ft[n % kFtRing].store(std::chrono::duration_cast<std::chrono::microseconds>(
                              std::chrono::steady_clock::now().time_since_epoch()).count(),
                          std::memory_order_relaxed);
  g_frames.store(n + 1, std::memory_order_release);
  Drain();
  if (g_step.load() > 0) {
    g_step.fetch_sub(1);
    return;
  }
  while (g_paused.load() && g_step.load() == 0) {
    Drain();
    if (NowMs() - g_last_req_ms.load() > kPauseIdleMs) {
      g_paused.store(false);
      std::fprintf(stderr, "[dev] paused with no request for %lld s, resuming\n", (long long)(kPauseIdleMs / 1000));
      break;
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(2));
  }
  if (g_step.load() > 0) g_step.fetch_sub(1);
}

// Runs fn on the game thread; false if no frame took it within the timeout
// (it is then dropped, so fn may hold references to the caller's locals).
bool OnGame(std::function<void()> fn, int timeout_ms = 15000) {
  auto j = std::make_shared<Job>();
  j->fn = std::move(fn);
  std::unique_lock<std::mutex> l(g_mu);
  g_jobs.push_back(j);
  if (g_cv.wait_for(l, std::chrono::milliseconds(timeout_ms), [&] { return j->done; })) return true;
  for (auto it = g_jobs.begin(); it != g_jobs.end(); ++it)
    if (*it == j) {
      g_jobs.erase(it);
      return false;
    }
  g_cv.wait(l, [&] { return j->done; });  // already running: let it finish
  return true;
}

bool SendAll(Sock s, const char* p, size_t n) {
  while (n) {
    const int k = send(s, p, int(n > (1 << 20) ? (1 << 20) : n), 0);
    if (k <= 0) return false;
    p += k;
    n -= size_t(k);
  }
  return true;
}
bool Reply(Sock s, bool ok, const std::string& body) {
  const std::string head = (ok ? "ok " : "err ") + std::to_string(body.size()) + "\n";
  return SendAll(s, head.data(), head.size()) && SendAll(s, body.data(), body.size());
}

// Buffered reads from one client.
struct Reader {
  Sock s;
  std::string buf;
  bool Fill() {
    char tmp[4096];
    const int k = recv(s, tmp, sizeof tmp, 0);
    if (k <= 0) return false;
    buf.append(tmp, size_t(k));
    return true;
  }
  bool Line(std::string& out) {
    for (;;) {
      const size_t nl = buf.find('\n');
      if (nl != std::string::npos) {
        out = buf.substr(0, nl);
        if (!out.empty() && out.back() == '\r') out.pop_back();
        buf.erase(0, nl + 1);
        return true;
      }
      if (buf.size() > 65536 || !Fill()) return false;
    }
  }
  bool Bytes(size_t n, std::string& out) {
    while (buf.size() < n)
      if (!Fill()) return false;
    out = buf.substr(0, n);
    buf.erase(0, n);
    return true;
  }
};

std::string Hex(const uint8_t* p, size_t n) {
  static const char* d = "0123456789abcdef";
  std::string s(n * 2, '0');
  for (size_t i = 0; i < n; i++) {
    s[2 * i] = d[p[i] >> 4];
    s[2 * i + 1] = d[p[i] & 15];
  }
  return s;
}
bool Unhex(const std::string& h, std::string& out) {
  if (h.size() % 2) return false;
  out.resize(h.size() / 2);
  for (size_t i = 0; i < out.size(); i++) {
    char b[3] = {h[2 * i], h[2 * i + 1], 0};
    char* end = nullptr;
    out[i] = char(std::strtoul(b, &end, 16));
    if (end != b + 2) return false;
  }
  return true;
}

// Guest address of the player's x, y, z. The field keeps the object the player
// controls at [0x2099D78] (the talk-search caller reads it at 0x25B849) and its
// position at [obj + 0xB8]; that follows a rented chocobo, where the talk
// search (and so the probe) stops running. Falls back to the probe.
uint64_t PlayerPos() {
  uint64_t o = 0, q = 0;
  if (GuestRangeOk(0x2099D78, 8, false)) std::memcpy(&o, g_api->guest_ptr(0x2099D78), 8);
  if (o && GuestRangeOk(o + 0xB8, 8, false)) std::memcpy(&q, g_api->guest_ptr(o + 0xB8), 8);
  // While a map loads the object exists at 0, 0, 0 before it is placed; scripts
  // take a `pos` answer to mean field control, so wait for a real position.
  float p[3] = {};
  if (q && GuestRangeOk(q, 12, false)) std::memcpy(p, g_api->guest_ptr(q), sizeof p);
  if (p[0] != 0 || p[1] != 0 || p[2] != 0) return q;
  return ::recomp::ffxii::PlayerPosVa();
}

// One request; false when the connection should close.
bool Handle(Reader& r, const std::string& line) {
  g_last_req_ms.store(NowMs());
  char cmd[16] = {};
  std::sscanf(line.c_str(), "%15s", cmd);
  const char* args = line.c_str() + std::strlen(cmd);
  while (*args == ' ') args++;
  const std::string c = cmd;
  Sock s = r.s;

  if (c == "trace") {
    if (!*args) return Reply(s, false, "usage: trace <path>\n");
    return ffxii::entry_trace::Start(args) ? Reply(s, true, "tracing\n")
                                    : Reply(s, false, "trace already active or unsupported\n");
  }
  if (c == "ping") {
    char b[160];
    std::snprintf(b, sizeof b, "ffxii-dev 1 frames %llu paused %d\n",
                  (unsigned long long)g_frames.load(), g_paused.load() ? 1 : 0);
    return Reply(s, true, b);
  }
  if (c == "ftimes") {
    // ftimes <from>: "ftimes <from> <count> <us>..." with the time of frames from..count-1
    // (at most the last kFtRing - 64 frames).
    const uint64_t cur = g_frames.load(std::memory_order_acquire);
    uint64_t from = std::strtoull(args, nullptr, 10);
    if (cur > kFtRing - 64 && from < cur - (kFtRing - 64)) from = cur - (kFtRing - 64);
    if (from > cur) from = cur;
    std::string o = "ftimes " + std::to_string(from) + " " + std::to_string(cur);
    for (uint64_t i = from; i < cur; ++i) o += " " + std::to_string(g_ft[i % kFtRing].load(std::memory_order_relaxed));
    return Reply(s, true, o + "\n");
  }
  if (c == "pos") {
    // Player x, y, z (floats; y is up), see PlayerPos. Read off
    // the game thread: three floats, a torn read only costs one sample.
    const uint64_t va = PlayerPos();
    if (!va || !GuestRangeOk(va, 12, false)) return Reply(s, false, "no player position yet (field only)\n");
    float p[3];
    std::memcpy(p, g_api->guest_ptr(va), sizeof p);
    char b[128];
    std::snprintf(b, sizeof b, "%.2f %.2f %.2f @%llX\n", p[0], p[1], p[2], (unsigned long long)va);
    return Reply(s, true, b);
  }
  if (c == "npcs") {
    // Actors the talk search compared with the player in the last 2 s,
    // nearest first: actor, address of its x y z, position, distance.
    const uint64_t pva = PlayerPos();
    if (!pva || !GuestRangeOk(pva, 12, false)) return Reply(s, false, "no player position yet (field only)\n");
    std::string out;
    const bool ran = OnGame([&] {
      float p[3];
      std::memcpy(p, g_api->guest_ptr(pva), sizeof p);
      struct Row { double d; uint64_t b, pb; float q[3]; };
      std::vector<Row> rows;
      for (const auto& [b, pb] : ::recomp::ffxii::TalkCandidates()) {
        // The actor's x y z sit at +0xB0; the fifth search argument is not a
        // position.
        (void)pb;
        if (!GuestRangeOk(b + 0xB0, 12, false)) continue;
        Row r{0, b, b + 0xB0, {}};
        std::memcpy(r.q, g_api->guest_ptr(b + 0xB0), sizeof r.q);
        const double dx = r.q[0] - p[0], dz = r.q[2] - p[2];
        r.d = std::sqrt(dx * dx + dz * dz);
        rows.push_back(r);
      }
      std::sort(rows.begin(), rows.end(), [](const Row& x, const Row& y) { return x.d < y.d; });
      char b[160];
      std::snprintf(b, sizeof b, "player %.2f %.2f %.2f talk-target %llx\n", p[0], p[1], p[2],
                    (unsigned long long)::recomp::ffxii::TalkTarget());
      out = b;
      for (const Row& r : rows) {
        std::snprintf(b, sizeof b, "%llx @%llx %.2f %.2f %.2f d=%.2f\n", (unsigned long long)r.b,
                      (unsigned long long)r.pb, r.q[0], r.q[1], r.q[2], r.d);
        out += b;
      }
    });
    return ran ? Reply(s, true, out) : Reply(s, false, "game thread reached no frame in 15 s\n");
  }
  if (c == "find") {
    // find <lo hex> <hi hex> <hex bytes> [align]: searches committed guest
    // pages in [lo, hi) for the bytes; up to 64 hits, at multiples of align.
    unsigned long long lo = 0, hi = 0;
    unsigned align = 1;
    char pat[1024] = {};
    std::string needle;
    if (std::sscanf(args, "%llx %llx %1023s %u", &lo, &hi, pat, &align) < 3 || hi <= lo ||
        !Unhex(pat, needle) || needle.empty())
      return Reply(s, false, "usage: find <lo hex> <hi hex> <hex bytes> [align]\n");
    if (!align) align = 1;
    std::string out;
    int hits = 0;
    const bool ran = OnGame([&] {
      constexpr uint64_t kPg = 0x1000;
      const std::boyer_moore_horspool_searcher se(needle.begin(), needle.end());
      for (uint64_t a = lo & ~(kPg - 1); a < hi && hits < 64;) {
        if (!GuestRangeOk(a, kPg, false)) {
          a += kPg;
          continue;
        }
        uint64_t e = a;
        while (e < hi && GuestRangeOk(e, kPg, false)) e += kPg;
        const char* base = static_cast<const char*>(g_api->guest_ptr(a));
        const char* end = base + (e - a);
        for (const char* q = base; hits < 64;) {
          q = std::search(q, end, se);
          if (q == end) break;
          const uint64_t va = a + uint64_t(q - base);
          if (va >= lo && va < hi && va % align == 0) {
            char b[32];
            std::snprintf(b, sizeof b, "%llX\n", (unsigned long long)va);
            out += b;
            ++hits;
          }
          ++q;
        }
        a = e;
      }
    });
    if (!ran) return Reply(s, false, "game thread reached no frame in 15 s\n");
    return Reply(s, true, out.empty() ? "no hits\n" : out);
  }
  if (c == "view") {
    // view ...: the model viewer (viewer.h), run on the game thread.
    std::string out;
    bool ok = false;
    const std::string a = args;
    const bool ran = OnGame([&] { out = ::ffxii::viewer::Command(a, ok); });
    return Reply(s, ran && ok, ran ? out : "game thread reached no frame in 15 s\n");
  }
  if (c == "hookprof") {
    // hookprof [on|off|reset]: per-hook counters of Luau and WASM hooks (src/hook_registry.h).
    char what[16] = "";
    std::sscanf(args, "%15s", what);
    const std::string w = what;
    if (w == "on" || w == "off") {
      ::ffxii::hooks::g_prof_on.store(w == "on");
      return Reply(s, true, "hookprof " + w + "\n");
    }
    if (w == "reset") {
      ::ffxii::hooks::ProfReset();
      return Reply(s, true, "hookprof reset\n");
    }
    return Reply(s, true, ::ffxii::hooks::ProfText());
  }
  if (c == "hooks") {
    // hooks [va hex]: installed hooks, one per line: VA order via owner how.
    unsigned long long want = 0;
    const bool one = std::sscanf(args, "%llx", &want) == 1;
    std::vector<ffxii_hook_info> all(g_api->hooks_list ? g_api->hooks_list(nullptr, 0) : 0);
    if (!all.empty()) all.resize(std::min<size_t>(all.size(), g_api->hooks_list(all.data(), uint32_t(all.size()))));
    std::string out;
    char line[256];
    for (const ffxii_hook_info& h : all) {
      if (one && h.va != want) continue;
      std::snprintf(line, sizeof line, "%08llX %u %s %s %s\n", (unsigned long long)h.va, h.order, h.via, h.owner, h.how);
      out += line;
    }
    return Reply(s, true, out.empty() ? "no hooks\n" : out);
  }
  if (c == "lua") {
    const size_t n = std::strtoull(args, nullptr, 10);
    std::string src;
    if (n > (8u << 20) || !r.Bytes(n, src)) return false;
    std::string out, err;
    bool ok = false;
    const bool ran = OnGame([&, src] { ok = luau::Eval(g_mod, "dev", src, out, err); });
    if (!ran) return Reply(s, false, "game thread reached no frame in 15 s\n");
    return Reply(s, ok, ok ? out : out + err + "\n");
  }
  if (c == "read") {
    unsigned long long va = 0, len = 0;
    if (std::sscanf(args, "%llx %llu", &va, &len) != 2 || len > (16u << 20))
      return Reply(s, false, "usage: read <va hex> <len>\n");
    if (!GuestRangeOk(va, len, false)) return Reply(s, false, "range not committed\n");
    std::string hex;
    const bool ran = OnGame([&] {
      hex = Hex(static_cast<const uint8_t*>(g_api->guest_ptr(va)), size_t(len)) + "\n";
    });
    return ran ? Reply(s, true, hex) : Reply(s, false, "game thread reached no frame in 15 s\n");
  }
  if (c == "write") {
    unsigned long long va = 0;

    const char* sp = std::strchr(args, ' ');
    std::string bytes;
    if (std::sscanf(args, "%llx", &va) != 1 || !sp || !Unhex(sp + 1, bytes))
      return Reply(s, false, "usage: write <va hex> <hex bytes>\n");
    if (!GuestRangeOk(va, bytes.size(), true)) return Reply(s, false, "range not writable\n");
    const bool ran = OnGame([&] { std::memcpy(g_api->guest_ptr(va), bytes.data(), bytes.size()); });
    return ran ? Reply(s, true, "") : Reply(s, false, "game thread reached no frame in 15 s\n");
  }
  if (c == "pad") {
    unsigned b = 0;
    int lx = 0, ly = 0, rx = 0, ry = 0, lt = 0, rt = 0;
    if (std::sscanf(args, "%x %d %d %d %d %d %d", &b, &lx, &ly, &rx, &ry, &lt, &rt) < 1)
      return Reply(s, false, "usage: pad <buttons hex> [lx ly rx ry lt rt]\n");
    recomp::TestPadState p;
    p.buttons = uint16_t(b);
    p.lx = int16_t(lx);
    p.ly = int16_t(ly);
    p.rx = int16_t(rx);
    p.ry = int16_t(ry);
    p.left_trigger = uint8_t(lt);
    p.right_trigger = uint8_t(rt);
    std::lock_guard<std::mutex> l(g_pad_mu);
    recomp::SetTestPad(p);
    return Reply(s, true, "");
  }
  if (c == "press") {
    unsigned b = 0;
    double secs = 0.15;
    if (std::sscanf(args, "%x %lf", &b, &secs) < 1) return Reply(s, false, "usage: press <buttons hex> [secs]\n");
    {
      std::lock_guard<std::mutex> l(g_pad_mu);
      recomp::TestPadState p;
      recomp::GetTestPad(&p);
      p.buttons |= uint16_t(b);
      recomp::SetTestPad(p);
    }
    std::thread([b, secs] {
      std::this_thread::sleep_for(std::chrono::duration<double>(secs));
      std::lock_guard<std::mutex> l(g_pad_mu);
      recomp::TestPadState p;
      recomp::GetTestPad(&p);
      p.buttons &= uint16_t(~b);
      recomp::SetTestPad(p);
    }).detach();
    return Reply(s, true, "");
  }
  if (c == "tap") {
    // Frame-counted press: hold the buttons for <hold> game frames, release,
    // then wait <gap> frames. Wall-time presses get dropped or auto-repeat
    // when the game runs slowly (11 fps under load); this does not. Works
    // while paused (it steps the frames it needs).
    unsigned b = 0;
    long long hold = 3, gap = 4;
    if (std::sscanf(args, "%x %lld %lld", &b, &hold, &gap) < 1)
      return Reply(s, false, "usage: tap <buttons hex> [hold frames] [gap frames]\n");
    if (hold < 1) hold = 1;
    if (gap < 0) gap = 0;
    auto set = [b](bool down) {
      std::lock_guard<std::mutex> l(g_pad_mu);
      recomp::TestPadState p;
      recomp::GetTestPad(&p);
      if (down) p.buttons |= uint16_t(b); else p.buttons &= uint16_t(~b);
      recomp::SetTestPad(p);
    };
    auto wait = [](long long n) {
      if (n == 0) return true;
      const uint64_t target = g_frames.load() + uint64_t(n);
      if (g_paused.load()) g_step.fetch_add(n);
      const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(60);
      while (g_frames.load() < target && std::chrono::steady_clock::now() < end)
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
      return g_frames.load() >= target;
    };
    set(true);
    const bool held = wait(hold);
    set(false);
    const bool ok = held && wait(gap);
    return Reply(s, ok, ok ? "" : "game thread reached no frame in 60 s\n");
  }
  if (c == "key") {
    char name[64] = {};
    double secs = 0.15;
    if (std::sscanf(args, "%63s %lf", name, &secs) < 1) return Reply(s, false, "usage: key <name> [secs]\n");
    return recomp::PushTestKey(name, secs) ? Reply(s, true, "") : Reply(s, false, "unknown key name\n");
  }
  if (c == "fx" || c == "opt") {
    // Live option switch for same-frame before/after shots: opt <IniKey> <value>, the key as
    // in ffxii_recomp.ini. Render effects, our Config rows and draw distance apply here;
    // the game's own settings (Shadow, MSAA, ...) go through Luau ffxii.settings.set, which
    // the ffxii-dev client tries when this answers "unknown option". No args lists them.
    char key[64] = {}, val[64] = {};
    if (std::sscanf(args, "%63s %63s", key, val) < 2) {
      std::string out;
      for (int i = 0; i < render_fx::kCount; i++)
        out += std::string(render_fx::At(i).key) + " " + std::to_string(render_fx::Value(i)) +
               (render_fx::At(i).live ? "\n" : " (next start)\n");
      out += "DrawDistance " + std::to_string(display_opts::DrawDistance()) + "\n";
      out += "also: " + config_rows::LiveKeys() + "\n";
      return Reply(s, true, out);
    }
    for (int i = 0; i < render_fx::kCount; i++) {
      if (std::string(render_fx::At(i).key) != key) continue;
      if (!render_fx::At(i).live) return Reply(s, false, "applies at the next start only\n");
      render_fx::Set(i, std::atoi(val));
      return Reply(s, true, std::string(key) + " " + std::to_string(render_fx::Value(i)) + "\n");
    }
    if (std::string(key) == "DrawDistance") {
      display_opts::SetDrawDistance(std::strtof(val, nullptr));
      return Reply(s, true, "DrawDistance " + std::to_string(display_opts::DrawDistance()) + "\n");
    }
    std::string msg;
    if (config_rows::SetLive(key, val, msg)) return Reply(s, true, msg);
    return Reply(s, false, "unknown option\n");
  }
  if (c == "fps") {
    // fps: the running rate; fps <R>|screen: switch live (30, 60 and up, or the screen's), not saved.
    if (!*args) return Reply(s, true, std::to_string(::ffxii::frame_rate::CurrentRate()) + "\n");
    const int choice = ::ffxii::fps_menu::ParseChoice(args);
    const bool match = choice == ::ffxii::fps_menu::kMatchScreen;
    if (!choice || !(match ? ::ffxii::frame_rate::RequestMatchScreen() : ::ffxii::frame_rate::RequestRate(choice)))
      return Reply(s, false, "rate must be screen, 30, or 60 to 1000 (only 60 while recording or replaying)\n");
    const int want = ::ffxii::fps_menu::RateOf(choice);
    ::ffxii::fps_menu::ShowChoice(choice);
    if (g_paused.load()) g_step.fetch_add(1);
    const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(15);
    while (::ffxii::frame_rate::CurrentRate() != want && std::chrono::steady_clock::now() < end)
      std::this_thread::sleep_for(std::chrono::milliseconds(5));
    const int now = ::ffxii::frame_rate::CurrentRate();
    return Reply(s, now == want, std::to_string(now) + (now == want ? "\n" : " (not switched in 15 s)\n"));
  }
  if (c == "audio") {
    // audio [speakers auto|stereo|5.1|7.1|headphones] [night on|off]: live sound options.
    // With no arguments, the state: layout, night mode, the game's mix and the device stream.
    char a[32] = {}, b[32] = {};
    const int n = std::sscanf(args, "%31s %31s", a, b);
    std::string out;
    if (n == 2 && std::string(a) == "speakers") {
      const int v = audio_options::FromName(b);
      if (v < 0) return Reply(s, false, "speakers: auto, stereo, 5.1, 7.1 or headphones\n");
      audio_options::SetSpeakers(audio_options::Speakers(v));
    } else if (n == 2 && std::string(a) == "night") {
      const std::string v = b;
      if (v != "on" && v != "off" && v != "1" && v != "0") return Reply(s, false, "night: on or off\n");
      audio_options::SetNightMode(v == "on" || v == "1");
    } else if (n != 0) {
      return Reply(s, false, "usage: audio [speakers <layout>] [night on|off]\n");
    }
    return Reply(s, true, audio_options::Describe() + "\n");
  }
  if (c == "mod") {
    // mod list | mod reload <id> | mod sync: Luau and WebAssembly mods while the game runs.
    // Turning one on or off is the mods menu's job; reload runs its scripts again.
    char w[16] = {}, id[128] = {};
    std::sscanf(args, "%15s %127s", w, id);
    const std::string what = w;
    if (what == "list" || what.empty()) return Reply(s, true, mods::ScriptModList());
    if (what == "reload" && *id) {
      const std::string r = mods::SyncScriptMods(id, true);
      return Reply(s, true, r.empty() ? "nothing to reload\n" : r);
    }
    if (what == "sync") {
      const std::string r = mods::SyncScriptMods();
      return Reply(s, true, r.empty() ? "no changes\n" : r);
    }
    return Reply(s, false, "usage: mod list | mod reload <id> | mod sync\n");
  }
  if (c == "shot") {
    if (!*args) return Reply(s, false, "usage: shot <path>\n");
    const uint64_t before = recomp::FrameDumpsDone();
    recomp::RequestFrameDump(args);
    if (g_paused.load()) g_step.fetch_add(2);
    const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(20);
    while (recomp::FrameDumpsDone() == before && std::chrono::steady_clock::now() < end)
      std::this_thread::sleep_for(std::chrono::milliseconds(5));
    if (recomp::FrameDumpsDone() == before) return Reply(s, false, "no frame presented in 20 s\n");
    return Reply(s, true, std::string(args) + "\n");
  }
  if (c == "trace") {
    const bool enabled = std::atoi(args) != 0;
    const bool ran = OnGame([enabled] { recomp::g_trace = enabled; });
    return Reply(s, ran, ran ? "" : "game thread reached no frame in 15 s\n");
  }
  if (c == "pause") {
    g_paused.store(true);
    g_step.store(0);
    return Reply(s, true, "");
  }
  if (c == "resume") {
    g_paused.store(false);
    return Reply(s, true, "");
  }
  if (c == "step") {
    const long long n = *args ? std::atoll(args) : 1;
    if (n <= 0) return Reply(s, false, "usage: step <frames>\n");
    const uint64_t target = g_frames.load() + uint64_t(n);
    g_step.fetch_add(n);
    const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(60);
    while (g_frames.load() < target && std::chrono::steady_clock::now() < end)
      std::this_thread::sleep_for(std::chrono::milliseconds(2));
    return Reply(s, true, "frames " + std::to_string(g_frames.load()) + "\n");
  }
  if (c == "quit") return false;
  return Reply(s, false, "unknown command: " + c + "\n");
}

void Serve(int port) {
#if defined(_WIN32)
  WSADATA w;
  WSAStartup(MAKEWORD(2, 2), &w);
#endif
  Sock ls = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
  sockaddr_in a{};
  a.sin_family = AF_INET;
  a.sin_port = htons(uint16_t(port));
  a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  // A game stopped just before this one can hold the port for a few seconds
  // (c312, c501 ran with no dev port): retry the bind for up to 30 s.
  bool bound = false;
  for (int i = 0; ls != INVALID_SOCKET && i < 60; ++i) {
    if (bind(ls, reinterpret_cast<sockaddr*>(&a), sizeof a) == 0 && listen(ls, 4) == 0) {
      bound = true;
      break;
    }
    if (i == 0) std::fprintf(stderr, "[dev] port %d busy, retrying\n", port);
    std::this_thread::sleep_for(std::chrono::milliseconds(500));
  }
  if (!bound) {
    std::fprintf(stderr, "[dev] cannot listen on 127.0.0.1:%d\n", port);
    return;
  }
  std::fprintf(stderr, "[dev] listening on 127.0.0.1:%d\n", port);
  for (;;) {
    Sock cs = accept(ls, nullptr, nullptr);
    if (cs == INVALID_SOCKET) continue;
    Reader r{cs, {}};
    std::string line;
    while (r.Line(line))
      if (!line.empty() && !Handle(r, line)) break;
    CLOSESOCK(cs);
  }
}

}  // namespace

void Start(const ffxii_api* api) {
  const char* e = recomp::Env("DEVPORT");
  if (!e || !*e) return;
  const int port = std::atoi(e);
  if (port <= 0 || port > 65535) return;
  g_api = api;
  std::string err;
  luau::Options opt;
  luau::SetRangeCheck(GuestRangeOk);
  g_mod = luau::LoadSource(api, "dev", "", opt, err);
  if (!g_mod) {
    std::fprintf(stderr, "[dev] Luau state failed: %s\n", err.c_str());
    return;
  }
  // Plug the virtual pad in before the game enumerates devices.
  recomp::SetTestPad(recomp::TestPadState{});
  recomp::gen::g_dev_frame = Frame;
  std::thread(Serve, port).detach();
}

}  // namespace ffxii::dev
