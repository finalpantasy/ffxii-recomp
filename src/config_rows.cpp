// Extra rows on Config > Graphics Settings. See analysis/config-menu-rows.md.
//
// The page is built from a static 24-slot table in the exe (VA 0x914710,
// five dwords a slot: id, kind, caption, label string, help string) and the
// slot count is a constant in the builder, so a row cannot be appended. Slots
// 2, 3 and 4 are section captions and the Display Adapter row, which the
// recomp does not use; the builder hook below rewrites them into option rows
// before the page is built. The row handlers (step 0x17DB90, get 0x17E070, set
// 0x17E540, value text 0x23B530) are keyed by the row id, so hooks at their
// entries serve the new ids and pass every other id to the original.
#include "config_rows.h"

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <functional>
#include <string>
#include <vector>

#include "render_scale.h"
#include "runtime/platform.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace recomp::hle {
// SwARc dxgi.cpp: 1 shows the frame-rate overlay, 0 hides it, -1 follows FFXII_FPS_OVERLAY.
extern int g_fps_overlay_live;
}  // namespace recomp::hle

namespace ffxii::config_rows {
namespace {

using recomp::Ctx;

constexpr uint64_t kBuildPage = 0x23BD40, kStep = 0x17DB90, kGet = 0x17E070, kSet = 0x17E540,
                   kText = 0x23B530;
constexpr uint64_t kSlotTable = 0x914710, kChoiceTable = 0x914900;

struct Row {
  uint32_t id;                    // slot and row id (2..4 here)
  uint32_t label;                 // menu_command string id (1000 + index)
  uint32_t help;                  // help_menu string id (3000 + index)
  int count;
  std::function<int()> get;
  std::function<void(int)> set;   // apply and save
  std::function<std::string(int)> text;
};

recomp::GuestFn g_build = nullptr, g_step = nullptr, g_get = nullptr, g_set = nullptr,
                g_text = nullptr;

std::string IniPath() { return recomp::platform::ExeDir() + "/ffxii_recomp.ini"; }

std::string IniGet(const std::string& key) {
  std::ifstream in(IniPath());
  std::string line;
  while (std::getline(in, line)) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    const size_t eq = line.find('=');
    if (eq == std::string::npos) continue;
    std::string k = line.substr(0, eq);
    while (!k.empty() && (k.back() == ' ' || k.back() == '\t')) k.pop_back();
    if (k != key) continue;
    std::string v = line.substr(eq + 1);
    while (!v.empty() && (v.front() == ' ' || v.front() == '\t')) v.erase(v.begin());
    return v;
  }
  return {};
}

void IniSet(const std::string& key, const std::string& value) {
  std::vector<std::string> lines;
  {
    std::ifstream in(IniPath());
    std::string line;
    while (std::getline(in, line)) {
      if (!line.empty() && line.back() == '\r') line.pop_back();
      const size_t eq = line.find('=');
      std::string k = eq == std::string::npos ? "" : line.substr(0, eq);
      while (!k.empty() && (k.back() == ' ' || k.back() == '\t')) k.pop_back();
      if (k != key) lines.push_back(line);
    }
  }
  lines.push_back(key + " = " + value);
  std::ofstream out(IniPath(), std::ios::binary | std::ios::trunc);
  for (const std::string& l : lines) out << l << "\n";
  if (!out) std::fprintf(stderr, "[config_rows] cannot write %s\n", IniPath().c_str());
}

// The switch (command line or environment) wins over the ini, as everywhere.
const char* Env(const char* name) {
  const char* e = std::getenv(name);
  return e && *e ? e : nullptr;
}

int g_renderer = -1, g_overlay = -1;

int Renderer() {
  if (g_renderer < 0) {
    const char* e = Env("FFXII_RENDERER");
    g_renderer = (e ? std::string(e) : IniGet("Renderer")) == "vulkan" ? 1 : 0;
  }
  return g_renderer;
}

int Overlay() {
  if (g_overlay < 0) {
    const char* e = Env("FFXII_FPS_OVERLAY");
    g_overlay = e ? (*e != '0') : (IniGet("FpsOverlay") == "1");
  }
  return g_overlay;
}

const Row* Rows(size_t* n) {
  static const Row rows[] = {
      {2, 0x507, 0xCE9, 2, Overlay,
       [](int v) {
         g_overlay = v;
         ::recomp::hle::g_fps_overlay_live = v;
         IniSet("FpsOverlay", v ? "1" : "0");
       },
       [](int v) { return std::string(v ? "On" : "Off"); }},
      {3, 0x506, 0xCE8, 6, render_scale::Choice, render_scale::SetChoice,
       [](int) { return render_scale::MenuLabel(); }},
      {4, 0x50C, 0xD0B, 2, Renderer,
       [](int v) {
         g_renderer = v;
         IniSet("Renderer", v ? "vulkan" : "d3d11");
       },
       [](int v) { return std::string(v ? "Vulkan" : "D3D11"); }},
  };
  *n = sizeof rows / sizeof rows[0];
  return rows;
}

const Row* Find(uint32_t id) {
  size_t n;
  const Row* r = Rows(&n);
  for (size_t i = 0; i < n; i++)
    if (r[i].id == id) return &r[i];
  return nullptr;
}

uint32_t* Guest32(uint64_t va) { return reinterpret_cast<uint32_t*>(recomp::g_guest_base + va); }

void BuildPage(Ctx& c) {
  size_t n;
  const Row* rows = Rows(&n);
  for (size_t i = 0; i < n; i++) {
    uint32_t* e = Guest32(kSlotTable + 20ull * rows[i].id);
    e[0] = rows[i].id;
    e[1] = 2;     // option row
    e[2] = 0x10;  // as the other option rows
    e[3] = rows[i].label;
    e[4] = rows[i].help;
    *Guest32(kChoiceTable + 36ull * rows[i].id) = uint32_t(rows[i].count);
  }
  // The page greys the widget in slot 4 (the old Display Adapter row) by sending the event at
  // 0x914CB0 when there is one adapter; make that event the enable event (0x914CC0).
  std::memcpy(recomp::g_guest_base + 0x914CB0, recomp::g_guest_base + 0x914CC0, 16);
  g_build(c);
}

void Step(Ctx& c) {
  const Row* r = Find(uint32_t(c.ecx));
  if (!r) return g_step(c);
  const int v = int(c.edx), n = r->count;
  const int next = c.r8 & 0xFFFFFFFF ? (v + n - 1) % n : (v + 1) % n;
  r->set(next);
  c.rax = uint32_t(next);
  c.rsp += 8;  // the hook replaces the function: pop its return address
}

void Get(Ctx& c) {
  const Row* r = Find(uint32_t(c.ecx));
  if (!r) return g_get(c);
  c.rax = uint32_t(r->get());
  c.rsp += 8;
}

void Set(Ctx& c) {
  const Row* r = Find(uint32_t(c.ecx));
  if (!r) return g_set(c);
  const int v = int(c.edx);
  if (v >= 0 && v < r->count && v != r->get()) r->set(v);
  c.rsp += 8;
}

void Text(Ctx& c) {
  const Row* r = Find(uint32_t(c.ecx));
  if (!r) return g_text(c);
  text::Bytes enc;
  std::string err;
  if (!text::Encode(r->text(int(c.edx)), false, enc, err)) {
    c.rax = 0;
    c.rsp += 8;
    return;
  }
  uint8_t* p = recomp::g_guest_base + c.r8;
  std::memcpy(p, enc.data(), enc.size());
  p[enc.size()] = 0;
  c.rax = 1;
  c.rsp += 8;
}

}  // namespace

text::Replacements MenuStrings() {
  return {{"s 286", "Render Scale"}, {"s 287", "FPS Overlay"}, {"s 292", "Renderer"}};
}

text::Replacements HelpStrings() {
  return {{"s 339", "Choose the graphics API. Takes effect at the next start."},
          {"s 304", "Draw the game at a lower or higher resolution than the window. "
                    "Above 100% takes effect at the next start."},
          {"s 305", "Show the frame rate in the top-left corner."}};
}

bool DxvkPresent() {
  std::vector<std::string> dirs;
  if (const char* d = Env("FFXII_DXVK_DIR"); d && *d) dirs.push_back(d);
  dirs.push_back(recomp::platform::ExeDir() + "/dxvk");
  dirs.push_back(recomp::platform::ExeDir());
  for (const std::string& d : dirs)
    if (std::ifstream(d + "/dxvk_d3d11.dll").good() && std::ifstream(d + "/dxvk_dxgi.dll").good()) return true;
  return false;
}

void ApplyIni() {
  auto put = [](const char* name, const std::string& v) { _putenv_s(name, v.c_str()); };
  if (!Env("FFXII_RENDERER")) {
    const std::string r = IniGet("Renderer");
    // A menu choice of Vulkan must never stop the game from starting: without the
    // DXVK DLLs (same search as SwARc dxvk.cpp) stay on D3D11. --renderer vulkan
    // on the command line is explicit and still fails loudly.
    if (r == "vulkan" && !DxvkPresent()) {
      std::fprintf(stderr, "[config] Renderer = vulkan in ffxii_recomp.ini, but dxvk_d3d11.dll/dxvk_dxgi.dll are missing; using d3d11\n");
    } else if (r == "vulkan" || r == "d3d11") {
      put("FFXII_RENDERER", r);
    }
  }
  if (!Env("FFXII_FPS_OVERLAY") && IniGet("FpsOverlay") == "1") put("FFXII_FPS_OVERLAY", "1");
}

void Install() {
  const bool ok = recomp::SetEntryHook(kBuildPage, BuildPage, &g_build) &&
                  recomp::SetEntryHook(kStep, Step, &g_step) &&
                  recomp::SetEntryHook(kGet, Get, &g_get) &&
                  recomp::SetEntryHook(kSet, Set, &g_set) &&
                  recomp::SetEntryHook(kText, Text, &g_text);
  std::fprintf(stderr, "[config_rows] %s\n", ok ? "Renderer, Render Scale, FPS Overlay rows" : "not installed");
}

}  // namespace ffxii::config_rows
