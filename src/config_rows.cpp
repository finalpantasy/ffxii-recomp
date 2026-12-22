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
#include "hook_registry.h"
#include "config_rows.h"
#include "render_fx.h"

#include <algorithm>
#include <array>
#include <filesystem>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <functional>
#include <mutex>
#include <sstream>
#include <string>
#include <vector>

#ifdef _WIN32
#include <windows.h>
#include <dxgi.h>
#endif

#include "render_scale.h"
#include "safe_write.h"
#include "retail_fixes.h"
#include "button_icons.h"
#include "dxvk_embed.h"
#include "fps_menu.h"
#include "guest_globals.h"
#include "guest_types.h"
#include "settings.h"
#include "runtime/platform.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace recomp {
// SwARc kernel32: HeapAlloc on the guest process heap (win32/kernel32_state.h).
uint64_t HeapAllocProcess(uint64_t size, bool zero);
}  // namespace recomp

namespace recomp::hle {
// SwARc dxgi.cpp: 1 shows the frame-rate overlay, 0 hides it, -1 follows FFXII_FPS_OVERLAY.
extern int g_fps_overlay_live;
// SwARc d3d11.cpp: 1 skips the story-scene black bars, 0 draws them, -1 follows FFXII_D3D_NO_LETTERBOX.
extern int g_no_letterbox;
// SwARc d3d11.cpp: story-scene subtitle size 0-2, dark box 0/1, strong outline 0/1; -1 follows
// FFXII_SUBTITLE_SIZE, FFXII_SUBTITLE_BG and FFXII_SUBTITLE_OUTLINE.
extern int g_subtitle_size, g_subtitle_bg, g_subtitle_outline;
// SwARc d3d11.cpp: shadow-atlas scale for atlases created from now on; 0 follows
// FFXII_D3D_SHADOW_SCALE.
extern std::atomic<float> g_shadow_scale_live;
// SwARc dxgi.cpp: sharpening strength 0-1 from now on; -1 follows FFXII_SHARPEN.
extern std::atomic<float> g_sharpen_live;
// SwARc motion.cpp: temporal anti-aliasing of the 3D picture, at once.
namespace motion { void SetTaa(bool on); }
// SwARc d3d11.cpp: shadow edge sharpness 0-2 from now on; -1 follows FFXII_D3D_SHADOW_SHARP.
extern std::atomic<int> g_shadow_sharp_live;
// SwARc d3d11.cpp: 1 or 0 switches interpolated frames at the end of the next present;
// -1 leaves them to FFXII_D3D_INTERP and FFXII_D3D_RECORD at device creation.
extern std::atomic<int> g_interp_live;
// SwARc xinput.cpp: filters each fresh pad button word before the game sees it.
extern uint16_t (*g_pad_buttons_filter)(uint16_t buttons);
extern std::string (*g_text_panel)();
}  // namespace recomp::hle

namespace recomp::hle::charpbr {
// SwARc char_pbr.cpp: 1 draws the GGX character shaders, 0 the originals (F8 flips it);
// strength is read when the first character shader is created, -1 for the default.
extern std::atomic<int> g_setting_on;
extern std::atomic<float> g_setting_strength;
extern std::atomic<float> g_setting_parallax;
// Companion maps: 0 ORM and height (parallax), 1 ORM only, 2 none.
int CompanionMode();
void SetCompanionMode(int m);
}  // namespace recomp::hle::charpbr

namespace recomp::hle::waterfx {
// SwARc water_fx.cpp: 1 draws the replacement map water shader, 0 the original,
// -1 (unset) the replacement unless FFXII_WATERFX says otherwise; F6 flips it.
extern std::atomic<int> g_setting;
}  // namespace recomp::hle::waterfx

namespace recomp {
// SwARc input_state.h: host key state by virtual key.
extern std::atomic<uint8_t> g_key_down[256];
}  // namespace recomp

namespace ffxii::config_rows {
namespace {
void PatchResidentText();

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
  std::ifstream in(std::filesystem::u8path(IniPath()));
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
  static std::mutex mu;  // the menus, hotkeys and the dev port may save at the same moment
  std::lock_guard<std::mutex> lock(mu);
  const std::filesystem::path path = std::filesystem::u8path(IniPath());
  std::string old;
  if (!ffxii::ReadForRewrite(path, old)) {
    std::fprintf(stderr, "[config_rows] cannot read %s, so %s is not saved\n", IniPath().c_str(), key.c_str());
    return;
  }
  std::vector<std::string> lines;
  {
    std::istringstream in(old);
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
  std::string text;
  for (const std::string& l : lines) text += l + "\n";
  if (!ffxii::WriteFileSafely(path, text))
    std::fprintf(stderr, "[config_rows] cannot write %s\n", IniPath().c_str());
}

// The switch (command line or environment) wins over the ini, as everywhere.
const char* Env(const char* name) {
  const char* e = std::getenv(name);
  return e && *e ? e : nullptr;
}

int g_renderer = -1, g_overlay = -1;

// Host GPUs, in DXGI order, for the Renderer row. The game picks its adapter from the
// DeviceID/LUIDLow/LUIDHigh settings (GameSetting.ini), at start, as in retail; the old
// Display Adapter row that set them shares slot 4 with Renderer, so on a PC with more
// than one GPU the Renderer row lists every API on every GPU. Software adapters and the
// Microsoft basic display driver are left out (FFXII_ADAPTERS_ALL=1 keeps them and duplicates, for tests).
struct Adapter {
  std::string name;
  int32_t device = 0, luid_low = 0, luid_high = 0;
};

const std::vector<Adapter>& Adapters() {
  static const std::vector<Adapter> list = [] {
    std::vector<Adapter> out;
#ifdef _WIN32
    const bool all = Env("FFXII_ADAPTERS_ALL") != nullptr;
    HMODULE dxgi = LoadLibraryA("dxgi.dll");
    using Create = HRESULT(WINAPI*)(REFIID, void**);
    auto create = dxgi ? reinterpret_cast<Create>(GetProcAddress(dxgi, "CreateDXGIFactory1")) : nullptr;
    IDXGIFactory1* factory = nullptr;
    if (create && SUCCEEDED(create(__uuidof(IDXGIFactory1), reinterpret_cast<void**>(&factory)))) {
      IDXGIAdapter1* a = nullptr;
      for (UINT i = 0; factory->EnumAdapters1(i, &a) != DXGI_ERROR_NOT_FOUND; i++) {
        DXGI_ADAPTER_DESC1 d{};
        if (SUCCEEDED(a->GetDesc1(&d)) &&
            (all || (!(d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) && d.VendorId != 0x1414))) {
          Adapter e;
          for (const wchar_t* p = d.Description; *p; p++) e.name += (*p >= 0x20 && *p < 0x7F) ? char(*p) : ' ';
          e.device = int32_t(d.DeviceId);
          e.luid_low = int32_t(d.AdapterLuid.LowPart);
          e.luid_high = int32_t(d.AdapterLuid.HighPart);
          // A GPU can be listed twice (a virtual display driver adds a second entry with its own
          // LUID); retail counts it once, so keep the first entry for each device.
          bool dup = false;
          for (const Adapter& o : out) dup |= o.device == e.device && o.name == e.name;
          if (!dup || all) out.push_back(e);
        }
        a->Release();
      }
      factory->Release();
    }
#endif
    if (out.size() > 1)
      for (size_t i = 0; i < out.size(); i++)
        std::fprintf(stderr, "[config_rows] GPU %zu: %s (device %04X, LUID %08X:%08X)\n", i + 1,
                     out[i].name.c_str(), unsigned(out[i].device), unsigned(out[i].luid_high),
                     unsigned(out[i].luid_low));
    return out;
  }();
  return list;
}

// Number of GPUs the Renderer row offers (1 means the row is just D3D11 / Vulkan).
int GpuCount() { return Adapters().size() > 1 ? int(Adapters().size()) : 1; }

int32_t* SettingPtr(const char* name) {
  const int32_t* p = nullptr;
  std::string err;
  return settings::Read(name, p, err) && p ? const_cast<int32_t*>(p) : nullptr;
}

int CurrentGpu() {
  const int n = GpuCount();
  if (n == 1) return 0;
  const int32_t *lo = SettingPtr("LUIDLow"), *hi = SettingPtr("LUIDHigh"), *dev = SettingPtr("DeviceID");
  const auto& list = Adapters();
  if (lo && hi)
    for (int i = 0; i < n; i++)
      if (list[i].luid_low == *lo && list[i].luid_high == *hi) return i;
  if (dev)
    for (int i = 0; i < n; i++)
      if (list[i].device == *dev) return i;
  return 0;
}

void SetGpu(int i) {
  if (GpuCount() == 1) return;
  const Adapter& a = Adapters()[size_t(i)];
  if (int32_t* p = SettingPtr("DeviceID")) *p = a.device;
  if (int32_t* p = SettingPtr("LUIDLow")) *p = a.luid_low;
  if (int32_t* p = SettingPtr("LUIDHigh")) *p = a.luid_high;
}

std::string GpuLabel(int i) {
  std::string s = Adapters()[size_t(i)].name;
  for (const char* drop : {"NVIDIA ", "GeForce ", "AMD ", "Radeon(TM) ", "Intel(R) ", "Microsoft "})
    if (s.rfind(drop, 0) == 0) s.erase(0, std::strlen(drop));
  if (s.size() > 22) s.resize(22);
  return s;
}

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

// Value labels the recomp writes itself, in the game's text language. The language comes
// from Steam's language string, which SwARc steam.cpp takes from FFXII_LANGUAGE (english
// when unset), so the same switch picks these.
struct ValueWords { const char *lang, *on, *off, *sharpen, *minimum, *maximum, *story, *subtle; };
const ValueWords& Words() {
  static const ValueWords kW[] = {{"english", "On", "Off", "Sharpen", "Minimum", "Maximum", "Story Scenes", "Subtle"},
                                  {"french", "Oui", "Non", "Netteté", "Minimale", "Maximale", "Scènes", "Léger"},
                                  {"german", "an", "aus", "Schärfe", "Minimal", "Maximal", "Szenen", "Leicht"},
                                  {"spanish", "Sí", "No", "Nitidez", "Mínima", "Máxima", "Escenas", "Suave"},
                                  {"italian", "On", "Off", "Nitidezza", "Minima", "Massima", "Scene", "Leggero"}};
  static const ValueWords* w = [] {
    const char* l = std::getenv("FFXII_LANGUAGE");
    for (const ValueWords& x : kW)
      if (l && std::string(l) == x.lang) return &x;
    return &kW[0];
  }();
  return *w;
}

const Row* Rows(size_t* n) {
  static const Row rows[] = {
      {2, 0x507, 0xCE9, 2, Overlay,
       [](int v) {
         g_overlay = v;
         ::recomp::hle::g_fps_overlay_live = v;
         IniSet("FpsOverlay", v ? "1" : "0");
       },
       [](int v) { return std::string(v ? Words().on : Words().off); }},
      {3, 0x506, 0xCE8, 6, render_scale::Choice, render_scale::SetChoice,
       [](int) { return render_scale::MenuLabel(); }},
      // value = renderer * GpuCount() + GPU index (one GPU: 0 D3D11, 1 Vulkan)
      {4, 0x50C, 0xD0B, 2 * GpuCount(), [] { return Renderer() * GpuCount() + CurrentGpu(); },
       [](int v) {
         const int n = GpuCount();
         g_renderer = v / n;
         IniSet("Renderer", g_renderer ? "vulkan" : "d3d11");
         SetGpu(v % n);
       },
       [](int v) {
         const int n = GpuCount();
         std::string api = v / n ? "Vulkan" : "D3D11";
         return n == 1 ? api : api + " - " + GpuLabel(v % n);
       }},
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

// ---- Shadows row (id 0xF): two more choices ----
// The menu shows 0 Lowest (Low atlas at half size), 1-3 the retail Low/Medium/High and
// 4 Ultra (High atlas at twice the size). The game setting stays Low/Medium/High; the
// atlas scale is saved as ShadowScale in ffxii_recomp.ini and applied by SwARc's D3D11
// layer (FFXII_D3D_SHADOW_SCALE, which --shadow-scale sets and which wins at start).
constexpr uint32_t kShadowRow = 0xF;
float g_shadow_scale = -1.0f;

float ShadowScale() {
  if (g_shadow_scale < 0.0f) {
    const char* e = Env("FFXII_D3D_SHADOW_SCALE");
    const std::string v = e ? std::string(e) : IniGet("ShadowScale");
    g_shadow_scale = v.empty() ? 1.0f : float(std::atof(v.c_str()));
    if (!(g_shadow_scale >= 0.5f && g_shadow_scale <= 4.0f)) g_shadow_scale = 1.0f;
  }
  return g_shadow_scale;
}
int ShadowDisplay(int game) {
  const float s = ShadowScale();
  if (game == 0 && s < 1.0f) return 0;
  if (game == 2 && s > 1.0f) return 4;
  return game + 1;
}
int ShadowGame(int d) { return d <= 1 ? 0 : d >= 3 ? 2 : 1; }
float ShadowScaleFor(int d) { return d == 0 ? 0.5f : d == 4 ? 2.0f : 1.0f; }

// ---- Water Shader row (id 0xD): a third choice ----
// The menu shows 0 Minimum (retail Low), 1 the retail High and 2 Maximum: High with SwARc
// water_fx.cpp's replacement map water shader. The game setting stays Low/High;
// the replacement is saved as EnhancedWater in ffxii_recomp.ini (--water-fx wins at start).
constexpr uint32_t kWaterFxRow = 0xD;
bool WaterFx() { return ::recomp::hle::waterfx::g_setting.load() != 0; }
int WaterDisplay(int game) { return game == 0 ? 0 : WaterFx() ? 2 : 1; }
int WaterGame(int d) { return d == 0 ? 0 : 1; }
void SetWaterFx(bool on) {
  if (::recomp::hle::waterfx::g_setting.load() == (on ? 1 : 0)) return;
  ::recomp::hle::waterfx::g_setting.store(on ? 1 : 0);
  IniSet("EnhancedWater", on ? "1" : "0");
  std::fprintf(stderr, "[config_rows] enhanced water %s\n", on ? "on" : "off");
}
// --water-fx (FFXII_WATER_FX) over the ini; default on.
void ApplyWaterFx() {
  const char* e = Env("FFXII_WATER_FX");
  const std::string v = e ? std::string(e) : IniGet("EnhancedWater");
  const bool on = !(v == "0" || v == "off");
  ::recomp::hle::waterfx::g_setting.store(on ? 1 : 0);
  std::fprintf(stderr, "[config_rows] enhanced water %s\n", on ? "on" : "off");
}
// The shadow object (0x1F0850 makes it; global 0x1F82EA8) rebuilds its atlas on the
// next shadow update 0x1F0AD0 when byte +0xAFE is set: it waits for the render thread,
// resizes both cascade targets to 3 * [+0xB00] x [+0xB04] (new D3D11 textures, which
// SwARc creates at the live scale) and copies the size to +0x844/+0x848. The game's own
// Shadows step asks for it the same way (0x1EF520, from the menu at 0x1D4A1E).
constexpr uint64_t kShadowObjPtr = 0x1F82EA8;
bool RequestShadowRebuild() {
  uint64_t obj = 0;
  std::memcpy(&obj, recomp::g_guest_base + kShadowObjPtr, 8);
  if (!obj) return false;
  uint8_t* p = recomp::g_guest_base + obj;
  uint32_t w, h;
  std::memcpy(&w, p + 0x844, 4);
  std::memcpy(&h, p + 0x848, 4);
  if (!w || !h) return false;
  if (!p[0xAFE]) {  // a pending retail request keeps its own size
    std::memcpy(p + 0xB00, &w, 4);
    std::memcpy(p + 0xB04, &h, 4);
  }
  p[0xAFE] = 1;
  return true;
}
void SetShadowScale(float s) {
  if (s == ShadowScale()) return;
  g_shadow_scale = s;
  ::recomp::hle::g_shadow_scale_live.store(s);
  char buf[16];
  std::snprintf(buf, sizeof buf, "%g", s);
  IniSet("ShadowScale", buf);
  const bool now = RequestShadowRebuild();
  std::fprintf(stderr, "[config_rows] shadow atlas scale %g (%s)\n", s,
               now ? "atlas rebuilt at the next shadow update" : "no atlas yet");
}

// ---- Depth of Field row (id 0x15): four choices ----
// The menu shows 0 Off, 1 Story Scenes (the game's depth of field only while an event or
// dialog holds the player), 2 Subtle (always on, aperture stopped down 3x so less of the
// picture blurs) and 3 On (retail). The game setting stays Off/On; the mode is saved as
// DepthOfField in ffxii_recomp.ini (--dof off|story|subtle|on, FFXII_DOF, wins at start)
// and applied each frame by a hook on the lens setup 0x6CC090 (enable in dl, aperture
// F-number in xmm3; analysis/re-2026-12-10/post-effects.md).
constexpr uint32_t kDofRow = 0x15;
constexpr uint64_t kDofSetup = 0x6CC090;
recomp::GuestFn g_dof_setup = nullptr;
int g_dof = -1;  // 0-3 as the menu shows; -1 until read

int DofMode() {
  if (g_dof < 0) {
    const char* e = Env("FFXII_DOF");
    const std::string v = e ? std::string(e) : IniGet("DepthOfField");
    g_dof = v == "off" ? 0 : v == "story" ? 1 : v == "subtle" ? 2 : 3;
  }
  return g_dof;
}
void SetDofMode(int d) {
  if (d < 0 || d > 3 || d == DofMode()) return;
  g_dof = d;
  static const char* const kNames[] = {"off", "story", "subtle", "on"};
  IniSet("DepthOfField", kNames[d]);
  std::fprintf(stderr, "[config_rows] depth of field %s\n", kNames[d]);
}
int DofGame(int d) { return d == 0 ? 0 : 1; }
int DofDisplay(int game) { return game == 0 ? 0 : (DofMode() == 0 ? 3 : DofMode()); }

bool InEvent() {
  uint32_t f = 0;
  for (uint64_t va = 0x215F1C0; va <= 0x215F200; va += 4) f |= *Guest32(va);
  return (f & 0x10000) != 0;
}

void DofSetup(Ctx& c) {
  const int m = DofMode();
  if (m == 1 && (c.rdx & 0xFF) && !InEvent()) c.rdx &= ~uint64_t(0xFF);
  if (m == 2) {
    float f;
    std::memcpy(&f, c.xmm[3].b, 4);
    f *= 3.0f;
    std::memcpy(c.xmm[3].b, &f, 4);
  }
  g_dof_setup(c);
}

// ---- Post-Process AA row (id 0x13): sharpening choices ----
// The menu shows 0 FXAA and 1 SMAA 1x (retail), 2 FXAA + Sharpen, 3 SMAA 1x + Sharpen,
// 4 Temporal and 5 Temporal + Sharpen (saved as TemporalAA; the game itself stays on SMAA 1x). The sharpening strength is saved as Sharpen in
// ffxii_recomp.ini (0 off) and applied at once by SwARc's dxgi.cpp (FFXII_SHARPEN, which
// --sharpen sets and which wins at start).
constexpr uint32_t kAaRow = 0x13;
float g_sharpen = -1.0f, g_sharpen_on = 0.5f;  // current strength; strength used when turned on

float Sharpen() {
  if (g_sharpen < 0.0f) {
    const char* e = Env("FFXII_SHARPEN");
    const std::string v = e ? std::string(e) : IniGet("Sharpen");
    g_sharpen = v.empty() ? 0.0f : float(std::atof(v.c_str()));
    if (!(g_sharpen >= 0.0f && g_sharpen <= 1.0f)) g_sharpen = 0.0f;
    if (g_sharpen > 0.0f) g_sharpen_on = g_sharpen;
  }
  return g_sharpen;
}
void SetSharpen(bool on) {
  if (on == (Sharpen() > 0.0f)) return;
  g_sharpen = on ? g_sharpen_on : 0.0f;
  ::recomp::hle::g_sharpen_live.store(g_sharpen);
  char buf[16];
  std::snprintf(buf, sizeof buf, "%g", g_sharpen);
  IniSet("Sharpen", buf);
  std::fprintf(stderr, "[config_rows] sharpen %g\n", g_sharpen);
}

int g_taa = -1;
bool Taa() {
  if (g_taa < 0) {
    const char* e = Env("FFXII_TAA");
    g_taa = (e ? std::string(e) : IniGet("TemporalAA")) == "1";
  }
  return g_taa != 0;
}
void SetTaa(bool on) {
  if (on == Taa()) return;
  g_taa = on;
  ::recomp::hle::motion::SetTaa(on);
  IniSet("TemporalAA", on ? "1" : "0");
  std::fprintf(stderr, "[config_rows] temporal AA %d\n", int(on));
}
constexpr int kAaCount = 6;
int AaGame(int d) { return d < 4 ? d % 2 : 1; }
bool AaSharp(int d) { return d == 2 || d == 3 || d == 5; }
int AaDisplay(int game) { return Taa() ? 4 + (Sharpen() > 0.0f) : game + (Sharpen() > 0.0f ? 2 : 0); }

void BuildPage(Ctx& c) {
  PatchResidentText();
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
  // Shadows row: Minimum and Maximum around the retail Low/Medium/High (see ShadowDisplay).
  *Guest32(kChoiceTable + 36ull * kShadowRow) = 5;
  // Water Shader row: Minimum, High, Maximum (High with the replacement shaders).
  *Guest32(kChoiceTable + 36ull * kWaterFxRow) = 3;
  // Post-Process AA row: the retail FXAA/SMAA 1x, each with sharpening, and temporal.
  *Guest32(kChoiceTable + 36ull * kAaRow) = kAaCount;
  // Depth of Field row: Off, Story Scenes, Subtle, On.
  *Guest32(kChoiceTable + 36ull * kDofRow) = 4;
  g_build(c);
}

void Step(Ctx& c) {
  if (uint32_t(c.ecx) == kDofRow) {
    const bool back = (c.r8 & 0xFFFFFFFF) != 0;
    const int d = int(c.edx) & 3, next = back ? (d + 3) % 4 : (d + 1) % 4;
    if (next) SetDofMode(next);
    if (DofGame(next) == DofGame(d)) {
      c.rax = uint32_t(next);
      c.rsp += 8;
      return;
    }
    c.rdx = uint32_t(DofGame(d));
    g_step(c);
    c.rax = uint32_t(next);
    return;
  }
  if (uint32_t(c.ecx) == kAaRow) {
    // Where the game value changes too, it is one retail step from the old value toward the
    // new one, which applies it.
    const bool back = (c.r8 & 0xFFFFFFFF) != 0;
    const int d = std::clamp(int(c.edx), 0, kAaCount - 1), next = (d + (back ? kAaCount - 1 : 1)) % kAaCount;
    SetTaa(next >= 4);
    SetSharpen(AaSharp(next));
    if (AaGame(next) == AaGame(d)) {
      c.rax = uint32_t(next);
      c.rsp += 8;
      return;
    }
    c.rdx = uint32_t(AaGame(d));
    c.r8 = AaGame(next) < AaGame(d) ? 1 : 0;
    g_step(c);
    c.rax = uint32_t(next);
    return;
  }
  if (uint32_t(c.ecx) == kWaterFxRow) {
    const bool back = (c.r8 & 0xFFFFFFFF) != 0;
    const int d = int(c.edx), next = back ? (d > 0 ? d - 1 : 0) : (d < 2 ? d + 1 : 2);
    SetWaterFx(next == 2);
    if (WaterGame(next) == WaterGame(d)) {
      c.rax = uint32_t(next);
      c.rsp += 8;
      return;
    }
    c.rdx = uint32_t(WaterGame(d));
    g_step(c);
    c.rax = uint32_t(next);
    return;
  }
  if (uint32_t(c.ecx) == kShadowRow) {
    // No wrap at the ends, so every game-value change is one retail step in the same
    // direction, which the original step makes (and applies) from the game value.
    const bool back = (c.r8 & 0xFFFFFFFF) != 0;
    const int d = int(c.edx), next = back ? (d > 0 ? d - 1 : 0) : (d < 4 ? d + 1 : 4);
    SetShadowScale(ShadowScaleFor(next));
    if (ShadowGame(next) == ShadowGame(d)) {
      c.rax = uint32_t(next);
      c.rsp += 8;
      return;
    }
    c.rdx = uint32_t(ShadowGame(d));
    g_step(c);
    c.rax = uint32_t(next);
    return;
  }
  const Row* r = Find(uint32_t(c.ecx));
  if (!r) return g_step(c);
  const int v = int(c.edx), n = r->count;
  const int next = c.r8 & 0xFFFFFFFF ? (v + n - 1) % n : (v + 1) % n;
  r->set(next);
  c.rax = uint32_t(next);
  c.rsp += 8;  // the hook replaces the function: pop its return address
}

void Get(Ctx& c) {
  if (uint32_t(c.ecx) == kDofRow) {
    g_get(c);
    c.rax = uint32_t(DofDisplay(int(uint32_t(c.rax))));
    return;
  }
  if (uint32_t(c.ecx) == kAaRow) {
    g_get(c);
    c.rax = uint32_t(AaDisplay(int(uint32_t(c.rax))));
    return;
  }
  if (uint32_t(c.ecx) == kShadowRow) {
    g_get(c);
    c.rax = uint32_t(ShadowDisplay(int(uint32_t(c.rax))));
    return;
  }
  if (uint32_t(c.ecx) == kWaterFxRow) {
    g_get(c);
    c.rax = uint32_t(WaterDisplay(int(uint32_t(c.rax))));
    return;
  }
  const Row* r = Find(uint32_t(c.ecx));
  if (!r) return g_get(c);
  c.rax = uint32_t(r->get());
  c.rsp += 8;
}

void Set(Ctx& c) {
  if (uint32_t(c.ecx) == kDofRow) {
    const int d = int(c.edx);
    if (d >= 0 && d <= 3) {
      if (d) SetDofMode(d);
      c.rdx = uint32_t(DofGame(d));
    }
    return g_set(c);
  }
  if (uint32_t(c.ecx) == kAaRow) {
    const int d = int(c.edx);
    if (d >= 0 && d < kAaCount) {
      SetTaa(d >= 4);
      SetSharpen(AaSharp(d));
      c.rdx = uint32_t(AaGame(d));
    }
    return g_set(c);
  }
  if (uint32_t(c.ecx) == kShadowRow) {
    const int d = int(c.edx);
    if (d >= 0 && d <= 4) {
      SetShadowScale(ShadowScaleFor(d));
      c.rdx = uint32_t(ShadowGame(d));
    }
    return g_set(c);
  }
  if (uint32_t(c.ecx) == kWaterFxRow) {
    const int d = int(c.edx);
    if (d >= 0 && d <= 2) {
      SetWaterFx(d == 2);
      c.rdx = uint32_t(WaterGame(d));
    }
    return g_set(c);
  }
  const Row* r = Find(uint32_t(c.ecx));
  if (!r) return g_set(c);
  const int v = int(c.edx);
  if (v >= 0 && v < r->count && v != r->get()) r->set(v);
  c.rsp += 8;
}

// Retail quality rows whose ends are renamed: Graphical Quality (Low, Medium, High) and
// Water Shader (Low, High). Off-style choices are never renamed; only word ladders are.
constexpr uint32_t kQualityRow = 0x1, kWaterRow = 0xD;
const char* TierWord(uint32_t row, int v) {
  const int n = int(*Guest32(kChoiceTable + 36ull * row));
  if (n < 2) return nullptr;
  const int top = row == kQualityRow ? 2 : n - 1;  // Graphical Quality may end in Custom
  if (v == 0) return Words().minimum;
  if (v == top) return Words().maximum;
  return nullptr;
}

void Text(Ctx& c) {
  const Row* r = Find(uint32_t(c.ecx));
  std::string label;
  if (uint32_t(c.ecx) == kShadowRow) {
    const int d = int(c.edx);
    // The retail labels (localized) for Low/Medium/High.
    if (d >= 1 && d <= 3) {
      c.rdx = uint32_t(d - 1);
      return g_text(c);
    }
    label = std::string(d == 0 ? Words().minimum : Words().maximum) + (d == 0 ? " (256 x 256)" : " (4096 x 4096)");
  } else if (uint32_t(c.ecx) == kWaterFxRow) {
    const int d = int(c.edx);
    if (d == 1) return g_text(c);  // the retail High label
    label = d == 0 ? Words().minimum : Words().maximum;
  } else if ((uint32_t(c.ecx) == kQualityRow || uint32_t(c.ecx) == kWaterRow) && TierWord(uint32_t(c.ecx), int(c.edx))) {
    // The lowest and highest steps of a quality ladder read Minimum and Maximum on every row.
    label = TierWord(uint32_t(c.ecx), int(c.edx));
  } else if (uint32_t(c.ecx) == kDofRow) {
    const int d = int(c.edx);
    if (d == 0 || d == 3) {
      c.rdx = uint32_t(d == 0 ? 0 : 1);
      return g_text(c);
    }
    label = d == 1 ? Words().story : Words().subtle;
  } else if (uint32_t(c.ecx) == kAaRow) {
    const int d = int(c.edx);
    if (d >= 0 && d <= 1) return g_text(c);
    label = d >= 4 ? "TAA" : d == 2 ? "FXAA" : "SMAA 1x";
    if (AaSharp(d)) label += std::string(" + ") + Words().sharpen;
  } else if (!r) {
    return g_text(c);
  } else {
    label = r->text(int(c.edx));
  }
  text::Bytes enc;
  std::string err;
  if (!text::Encode(label, false, enc, err)) {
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


// ---- Main Config page (analysis/config-main-page.md) ----
// The Graphics page has no free slot left, so further rows go on the main page. Its rows
// come from records: a table of 45 record pointers at 0x1E0BF60 (moved to 0x2F97800 by the
// manifest's `patch` lines, with room for ids 0x2D and 0x2E; MoveMainTable copies it), each record
// [type u8, cursor slot u8, count u16, entries of 6 bytes {id, 0, label u16, help u16}],
// at most 28 entries. Record 0 is the field page, record 1 the title-screen page and record 2
// the field page without the last three rows. Row id 0x1B has a record (type 0x0C, no entries) but sits in no list and has
// no get/set case, so it becomes an option row: its record gets the choices (Off/On labels
// 1058/1057, as row 0x1C uses), and it is inserted after Speed Mode Multiplier (0x0E) in
// records 0, 1 and 2. Get 0x2403F0 and set 0x2407F0 (ecx = id, rdx = int*) are keyed by id.
constexpr uint64_t kRetailMainTable = 0x1E0BF60, kMainTable = 0x2F97800, kMainGet = 0x2403F0, kMainSet = 0x2407F0;
constexpr uint8_t kInterpRow = 0x1B, kInsertAfter = 0x0E;
constexpr uint16_t kInterpLabel = 1240, kInterpHelp = 3306;  // "s 240", "s 306": empty in retail
recomp::GuestFn g_main_get = nullptr, g_main_set = nullptr;
int g_interp = -1;

int Interp() {
  if (g_interp < 0) {
    const char* e = Env("FFXII_D3D_INTERP");
    g_interp = e ? (*e != '0') : (IniGet("Interpolation") == "1");
  }
  return g_interp;
}

// The frame rate this run targets: interpolation blends 60 Hz game frames and is only
// offered at 60 fps or less.
// The game's own FrameLimit setting, which wins over every rate from 60 up when it is
// 30: its live value, or before the start --set and GameSetting.ini.
bool LimitedTo30() {
  if (recomp::g_guest_base)
    if (const uint64_t s = ::ffxii::guest::kSettings.Get())
      return *::ffxii::guest::At<uint32_t>(s + ::ffxii::guest::kSettingFrameLimit) == 0;
  uint32_t index = 0;
  if (::ffxii::settings::IndexOf("FrameLimit", index))
    for (const auto& o : *::ffxii::settings::Overrides())
      if (o.index == index) return o.value == 0;
  // recomp::DataDir needs the process, which does not exist yet (launcher.cpp does the same).
  const char* x = Env("XDG_DATA_HOME");
  const std::string data = x && *x ? std::string(x) + "/ffxii" : recomp::platform::ExeDir() + "/data/ffxii";
  std::ifstream in(std::filesystem::u8path(SaveFolder(data) + "/GameSetting.ini"));
  for (std::string line; std::getline(in, line);)
    if (line.rfind("FrameLimit=", 0) == 0) return std::atoi(line.c_str() + 11) == 30;
  return false;
}

int InterpRate() {
  return LimitedTo30() ? 30 : fps_menu::RateOf(fps_menu::StartChoice());
}

int InterpWanted() { return Interp() && InterpRate() <= 60 ? 1 : 0; }

uint8_t* Guest(uint64_t va) { return recomp::g_guest_base + va; }

// ---- Resident text served from the process heap ----
// The game's text getter 0x2F9860(id) finds string i of table t = id / 1000 through
// [0x2F973C0 + 8t] -> header (string count at +4, block offset at +0x14) -> block
// (+4: offset of the string offsets) -> u32 offsets at +4 + 4i, each relative to the
// base u64 at 0x1F83530 (0x20E600 adds it). menu_command.bin (t = 1) and help_menu.bin
// (t = 3) are read into buffers of the original size, so strings that do not fit there
// (fps_menu RebuildFitting) live on the process heap and their offset entries point at
// them. The entries are checked every frame, because a language change reads the
// tables again.
constexpr uint64_t kTextTables = 0x2F973C0, kTextPresent = 0x2EC3D80, kTextBase = 0x1F83530;
constexpr uint64_t kGuestLimit = 1ull << 36;  // sanity bound for pointers read from guest data
struct Served {
  int table;
  uint32_t index;
  uint64_t va;
};
std::mutex g_served_mu;
std::vector<Served> g_served;
std::atomic<bool> g_served_any{false};

uint64_t Load64(uint64_t va) {
  uint64_t v;
  std::memcpy(&v, Guest(va), 8);
  return v;
}

uint32_t Load32(uint64_t va) {
  uint32_t v;
  std::memcpy(&v, Guest(va), 4);
  return v;
}

void PatchResidentText() {
  if (!g_served_any.load(std::memory_order_relaxed)) return;
  std::lock_guard<std::mutex> lock(g_served_mu);
  const uint64_t base = Load64(kTextBase);
  if (base >= kGuestLimit) return;  // 0 in this build: the offsets are guest addresses
  for (const Served& s : g_served) {
    if (!Load64(kTextPresent + 8ull * s.table)) continue;
    const uint64_t hdr = Load64(kTextTables + 8ull * s.table);
    if (!hdr || hdr >= kGuestLimit || s.index >= Load32(hdr + 4)) continue;
    const uint64_t blk = base + Load32(hdr + 0x14);
    const uint64_t offs = base + Load32(blk + 4);
    if (blk >= kGuestLimit || offs >= kGuestLimit) continue;
    const uint64_t slot = offs + 4 + 4ull * s.index;
    if (s.va < base || s.va - base > 0xFFFFFFFFull) {
      static bool warned = false;
      if (!warned) std::fprintf(stderr, "[config_rows] text %d:%u out of the text base's reach\n", s.table, s.index);
      warned = true;
      continue;
    }
    const uint32_t want = uint32_t(s.va - base);
    if (Load32(slot) != want) std::memcpy(Guest(slot), &want, 4);
  }
}

// ---- Field of View row (borrowed main-page id 0x1C) ----
// Every camera the renderer draws with is copied into one of eight slots at 0x2097300
// (stride 0x110, fov angles in radians at +0x28 and +0x2C) or the single camera at 0x2097B80
// (+0x08, +0x0C). Widening those values widens the 3D view, and the HUD markers over the
// characters follow, because they are projected from the same slots (analysis/camera-fov.md).
// The game does not rewrite a slot every frame, so each value is shadowed: a value other than
// the one written here is the game's new angle, and the scaled angle 2*atan(k*tan(a/2)) goes
// back in its place. k = 1 puts the game's own angles back.
constexpr uint8_t kFovRow = 0x1C;
constexpr uint16_t kFovLabel = 1241, kFovHelp = 3319;  // "s 241", help "s 319": empty in retail
constexpr uint16_t kFovChoiceLabel[] = {1235, 1236, 1237, 1238};  // "s 235".."s 238"
// Four choices: a fifth would run off the right edge of the page.
constexpr float kFovSteps[] = {1.0f, 1.15f, 1.3f, 1.5f};
constexpr int kFovCount = 4;
constexpr uint64_t kFovFrame = 0x259820, kMainGetWrap = 0x240330, kMainSetWrap = 0x240750;
std::atomic<float> g_fov{-1.0f};
recomp::GuestFn g_fov_frame = nullptr, g_get_wrap = nullptr, g_set_wrap = nullptr;

float FovScale() {
  float k = g_fov.load();
  if (k < 0) {
    const char* e = Env("FFXII_FOV");
    const std::string v = e ? std::string(e) : IniGet("FieldOfView");
    k = v.empty() ? 1.0f : float(std::atof(v.c_str()));
    if (!(k >= 0.5f && k <= 2.0f)) k = 1.0f;
    g_fov = k;
  }
  return k;
}

int FovIndex() {
  const float k = FovScale();
  int best = 0;
  for (int i = 1; i < kFovCount; i++)
    if (std::fabs(kFovSteps[i] - k) < std::fabs(kFovSteps[best] - k)) best = i;
  return best;
}

void SetFov(int i) {
  if (i < 0 || i >= kFovCount) return;
  g_fov = kFovSteps[i];
  char buf[16];
  std::snprintf(buf, sizeof buf, "%g", kFovSteps[i]);
  IniSet("FieldOfView", buf);
  std::fprintf(stderr, "[config_rows] field of view %s\n", buf);
}

struct FovShadow {
  float base = 0, put = 0;
  bool have = false;
};
FovShadow g_fov_shadow[18];

uint64_t FovAddr(int i) {
  return i < 16 ? 0x2097300ull + 0x110ull * (i / 2) + 0x28 + 4 * (i % 2) : 0x2097B88ull + 4 * (i - 16);
}

void ApplyFov() {
  const float k = FovScale();
  for (int i = 0; i < 18; i++) {
    float* p = reinterpret_cast<float*>(recomp::g_guest_base + FovAddr(i));
    FovShadow& s = g_fov_shadow[i];
    const float v = *p;
    if (!(v > 0.05f && v < 3.0f)) {
      s.have = false;
      continue;
    }
    if (!s.have || v != s.put) {
      if (!s.have && k == 1.0f) continue;  // nothing written here yet
      s.base = v;
      s.have = true;
    }
    float w = k == 1.0f ? s.base : 2.0f * std::atan(k * std::tan(s.base * 0.5f));
    if (w > 3.0f) w = 3.0f;
    s.put = w;
    if (v != w) *p = w;
  }
}

// Live hotkeys: F9 narrower, F10 wider (held keys repeat); on a pad, hold Back and press
// D-pad Up (wider), Down (narrower) or Left (back to 100%). Steps of 5%, 50% to 200%,
// saved like the menu choice.
void FovStepTo(float k) {
  k = std::round(k * 20.0f) / 20.0f;
  k = std::clamp(k, 0.5f, 2.0f);
  if (k == FovScale()) return;
  g_fov = k;
  char buf[16];
  std::snprintf(buf, sizeof buf, "%g", k);
  IniSet("FieldOfView", buf);
  std::fprintf(stderr, "[config_rows] field of view %s (hotkey)\n", buf);
}
void FovStep(int dir) { FovStepTo(FovScale() + 0.05f * float(dir)); }

int64_t NowMs() {
  return std::chrono::duration_cast<std::chrono::milliseconds>(
             std::chrono::steady_clock::now().time_since_epoch()).count();
}

void FovKeys() {
  static int64_t next[2] = {0, 0};
  static bool was[2] = {false, false};
  const uint8_t vk[2] = {0x78, 0x79};  // VK_F9, VK_F10
  const int64_t now = NowMs();
  for (int i = 0; i < 2; i++) {
    const bool down = recomp::g_key_down[vk[i]].load() != 0;
    if (down && (!was[i] || now >= next[i])) {
      FovStep(i ? 1 : -1);
      next[i] = now + (was[i] ? 90 : 400);
    }
    was[i] = down;
  }
}

// XInput filter (SwARc xinput.cpp): while Back is held the game sees neither Back nor the
// D-pad; a Back press with no D-pad reaches the game for 120 ms after its release.
uint16_t FovPadFilter(uint16_t b) {
  constexpr uint16_t kBack = 0x20, kUp = 0x1, kDown = 0x2, kLeft = 0x4, kPad = 0xF;
  static bool held = false, chord = false;
  static uint16_t prev = 0;
  static int64_t pass_until = 0;
  if (b & kBack) {
    if (!held) held = true, chord = false, prev = b & kPad;
    const uint16_t press = (b & kPad) & ~prev;
    prev = b & kPad;
    if (press & kUp) FovStep(1), chord = true;
    if (press & kDown) FovStep(-1), chord = true;
    if (press & kLeft) FovStepTo(1.0f), chord = true;
    return b & ~(kBack | kPad);
  }
  if (held) {
    held = false;
    if (!chord) pass_until = NowMs() + 120;
  }
  if (pass_until && NowMs() < pass_until) return b | kBack;
  pass_until = 0;
  return b;
}

// ---- Keyboard controls card ----
// F4 shows or hides a panel listing the keyboard bindings, read from the game's own
// keymap.ini (so rebinding shows up), drawn by SwARc TextPanelDraw over the frame. The
// first time the field appears it opens by itself for 30 s; ffxii_recomp.ini then gets
// ControlsCard = 0. Key codes are the game's (A = 28 ... Z = 53, 1-9 0 = 54-63, Esc 64,
// F1-F12 65-76, arrows 91-94, numpad 1-9 0 = 101-110, Left Ctrl 117, Left Shift 118),
// decoded from the retail defaults (analysis/keyboard-controls.md).
std::string KeyName(int code) {
  static const char* const kOther[] = {
      "Esc", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
      "Enter", "Backspace", "Tab", "Space", "-", "=", "[", "]", "\\", ";", "'", ",", ".", "/",
      "Left", "Right", "Up", "Down", "Home", "End", "Page Up", "Page Down", "Insert", "Delete"};
  static const char* const kHigh[] = {"Num /", "Num *", "Num -", "Num +", "Num Enter", "Num .",
                                      "Left Ctrl", "Left Shift", "Left Alt", "Right Ctrl",
                                      "Right Shift", "Right Alt", "`", "Caps Lock", "Left Win",
                                      "Num Lock", "Scroll Lock", "Pause", "Print Screen"};
  if (code == 1) return "Left click";
  if (code == 2) return "Middle click";
  if (code == 3) return "Right click";
  if (code >= 28 && code <= 53) return std::string(1, char('A' + code - 28));
  if (code >= 54 && code <= 62) return std::string(1, char('1' + code - 54));
  if (code == 63) return "0";
  if (code >= 64 && code <= 100) return kOther[code - 64];
  if (code >= 101 && code <= 109) return "Num " + std::string(1, char('1' + code - 101));
  if (code == 110) return "Num 0";
  if (code >= 111 && code <= 129) return kHigh[code - 111];
  return code ? "key " + std::to_string(code) : "";
}

std::string KeymapPath() {
  return recomp::DataDir() +
         "/drive_c/Documents and Settings/Player/My Documents/My Games/FINAL FANTASY XII THE ZODIAC AGE/0/keymap.ini";
}

// The game's keymap.ini, three sets of these names in this order (key codes: KeyName).
constexpr const char* kKeyNames[] = {"Select", "L3", "R3", "Start", "Up", "Right", "Down", "Left",
                                     "L2", "R2", "L1", "R1", "Triangle", "Circle", "Cross", "Square",
                                     "RX_P", "RX_N", "RY_P", "RY_N", "LX_P", "LX_N", "LY_P", "LY_N",
                                     "Speed1", "Speed2", "Speed3", "WalkMode"};
constexpr int kKeyCount = 28;
using KeySets = std::array<std::array<int, kKeyCount>, 3>;
// Retail defaults (what the game writes when keymap.ini is missing).
constexpr KeySets kRetailKeys = {{
    {40, 79, 35, 64, 36, 39, 38, 37, 55, 117, 54, 56, 45, 80, 30, 33, 92, 91, 94, 93, 31, 28, 46, 50, 65, 66, 67, 118},
    {114, 0, 110, 0, 108, 106, 102, 104, 0, 0, 0, 0, 0, 77, 78, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
    {53, 0, 51, 0, 0, 32, 0, 44, 0, 0, 0, 0, 0, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}}};
// Recomp defaults: left hand on WASD (move, Q/E and R/F camera, Space confirm, C cancel,
// Tab main menu, 1-4 shoulders, Z/X sticks, Left Shift walk), right hand on the arrows
// (menu cursor, Enter confirm, Backspace cancel, Right Shift Square, Right Ctrl main menu,
// Page Up/Down L1/R1, Home/End L2/R2), mouse buttons confirm and cancel.
constexpr KeySets kRecompKeys = {{
    // Select M, L3 Z, R3 X, Start Esc, D-pad arrows, L2 3, R2 4, L1 1, R1 2, Triangle Tab,
    // Circle Enter, Cross Backspace, Square Right Shift, camera E/Q/F/R, move D/A/S/W.
    {40, 53, 51, 64, 93, 92, 94, 91, 56, 57, 54, 55, 79, 77, 78, 121, 32, 44, 33, 45, 31, 28, 46, 50, 65, 66, 67, 118},
    // Triangle Right Ctrl, Circle Space, Cross C, L2 Home, R2 End, L1 Page Up, R1 Page Down,
    // Square G, Select Num +, D-pad numpad 8 6 2 4.
    {114, 0, 0, 0, 108, 106, 102, 104, 95, 96, 97, 98, 120, 80, 30, 34, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0},
    // Mouse: left click confirms, right click cancels.
    {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}}};

bool ReadKeymap(KeySets& k, const std::string& path = KeymapPath()) {
  std::ifstream in(std::filesystem::u8path(path));
  if (!in) return false;
  for (auto& set : k) set.fill(0);
  int set = -1;
  std::string line;
  while (std::getline(in, line)) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    if (line.rfind("[Keyboard", 0) == 0) {
      set = line.size() > 9 ? line[9] - '1' : -1;
      continue;
    }
    const size_t eq = line.find('=');
    if (set < 0 || set > 2 || eq == std::string::npos) continue;
    for (int i = 0; i < kKeyCount; i++)
      if (line.compare(0, eq, kKeyNames[i]) == 0) k[set][i] = std::atoi(line.c_str() + eq + 1);
  }
  return true;
}

// A missing keymap.ini, or one still holding the retail defaults, gets the recomp layout.
// The game drops a whole keymap for its defaults when a code repeats or is on its list of
// refused keys at 0x1DF13E0 (middle click, - = ] backslash , . / grave, Alt, Win, codes 130 up;
// checks 0x196550 and 0x1965E0).
// A keymap the player changed is left alone. FFXII_RETAIL_KEYS=1 keeps the retail one.
bool WriteKeys(const std::string& path, const KeySets& keys) {
  std::error_code ec;
  std::filesystem::create_directories(std::filesystem::u8path(path).parent_path(), ec);
  std::string text;
  for (int s = 0; s < 3; s++) {
    text += "[Keyboard" + std::to_string(s + 1) + "]\r\n";
    for (int i = 0; i < kKeyCount; i++) text += std::string(kKeyNames[i]) + '=' + std::to_string(keys[s][i]) + "\r\n";
  }
  return ffxii::WriteFileSafely(std::filesystem::u8path(path), text);
}

// ffxii_recomp.ini KeyLayout = original (the launcher's choice) also keeps the retail one.
void WriteDefaultKeymap() {
  if (Env("FFXII_RETAIL_KEYS") || IniGet("KeyLayout") == "original") return;
  KeySets now{};
  if (ReadKeymap(now) ? now != kRetailKeys : ffxii::Unreadable(std::filesystem::u8path(KeymapPath()))) return;
  if (WriteKeys(KeymapPath(), kRecompKeys)) std::fprintf(stderr, "[keys] keymap.ini: recomp layout (WASD move, arrows menus, Enter/Backspace)\n");
}

// Why the game would drop this keymap for its defaults, or "" if it takes it. The same
// rules as 0x196550 and 0x1965E0: no nonzero code twice in any of the three sets, no code
// on the refused list (35 dwords at 0x1DF13E0), and every action of [Keyboard1] bound to
// a code from 1 to 152. (0x1965E0 means to check each set but tests the first one three
// times, so the second and third sets may leave actions empty.)
std::string KeymapProblem(const KeySets& k) {
  auto where = [](int s, int i) { return std::string("[Keyboard") + char('1' + s) + "] " + kKeyNames[i]; };
  auto key = [](int code) {
    const std::string n = KeyName(code);
    return n.rfind("key ", 0) == 0 ? n : n + " (code " + std::to_string(code) + ")";
  };
  for (int i = 0; i < kKeyCount; i++)
    if (k[0][i] < 1 || k[0][i] > 152) return where(0, i) + " has no key; every action in [Keyboard1] needs one";
  const uint8_t* refused = Guest(0x1DF13E0);
  for (int s = 0; s < 3; s++)
    for (int i = 0; i < kKeyCount; i++) {
      const int code = k[s][i];
      for (int r = 0; r < 35; r++) {
        int32_t v;
        std::memcpy(&v, refused + 4 * r, 4);
        if (v == code) return where(s, i) + ": the game does not accept " + key(code);
      }
      if (!code) continue;
      for (int s2 = s, i2 = i + 1; s2 < 3; s2++, i2 = 0)
        for (; i2 < kKeyCount; i2++)
          if (k[s2][i2] == code)
            return key(code) + " is on both " + where(s, i) + " and " + where(s2, i2) + "; a key can be used once";
    }
  return {};
}

// keymap.ini as the game took it: problem is empty, or says why the game uses its
// original keys instead. Worked out once; the game reads the file only at start.
struct Keymap {
  KeySets keys{};
  bool file = false;
  std::string problem;
};
const Keymap& LoadedKeymap() {
  static const Keymap m = [] {
    Keymap m;
    m.file = ReadKeymap(m.keys);
    if (m.file) m.problem = KeymapProblem(m.keys);
    if (!m.problem.empty()) {
      std::fprintf(stderr, "[keys] keymap.ini not accepted, the game uses its original keys: %s\n", m.problem.c_str());
      m.keys = kRetailKeys;
    }
    return m;
  }();
  return m;
}

// The bindings the game uses: keymap.ini, its original keys when it refused the file, or
// the recomp defaults when the file is missing.
std::string ControlsText() {
  std::vector<std::pair<std::string, std::vector<int>>> keys;
  auto add = [&](const std::string& name, int code) {
    for (auto& k : keys)
      if (k.first == name) return k.second.push_back(code);
    keys.push_back({name, {code}});
  };
  const Keymap& map = LoadedKeymap();
  for (const auto& set : map.file ? map.keys : kRecompKeys)
    for (int n = 0; n < kKeyCount; n++)
      if (set[n]) add(kKeyNames[n], set[n]);
  auto list = [&](std::initializer_list<const char*> names, const char* sep) {
    std::string out;
    std::vector<std::string> seen;
    for (const char* n : names)
      for (const auto& k : keys)
        if (k.first == n)
          for (int code : k.second) {
            const std::string name = KeyName(code);
            if (name.empty() || std::find(seen.begin(), seen.end(), name) != seen.end()) continue;
            seen.push_back(name);
            if (!out.empty()) out += sep;
            out += name;
          }
    return out.empty() ? std::string("(none)") : out;
  };
  int decide = 0;
  {
    const std::int32_t* v = nullptr;
    std::string error;
    if (settings::Read("DecideButton", v, error) && v) decide = *v;
  }
  const char* ok = decide ? "Cross" : "Circle";
  const char* back = decide ? "Circle" : "Cross";
  auto row = [](const std::string& what, const std::string& how) {
    std::string r = what;
    r.resize(std::max<size_t>(r.size() + 2, 34), ' ');
    return r + how + "\n";
  };
  std::string t = "Keyboard controls                      F4 hides this\n\n";
  if (!map.problem.empty()) {
    // Wrapped by hand: the panel does not wrap.
    std::string note = "keymap.ini was not accepted, so these are the game's original keys. " + map.problem + ".";
    for (size_t at = 0; at < note.size();) {
      size_t end = std::min(note.size(), at + 72);
      if (end < note.size()) {
        const size_t sp = note.rfind(' ', end);
        if (sp != std::string::npos && sp > at) end = sp;
      }
      t += note.substr(at, end - at) + "\n";
      at = end + (end < note.size() && note[end] == ' ');
    }
    t += "\n";
  }
  t += row("Move", list({"LY_N", "LX_N", "LY_P", "LX_P"}, " ")) ;
  t += row("Walk (hold)", list({"WalkMode"}, " / "));
  t += row("Camera", list({"RX_N", "RX_P"}, " ") + " turn, " + list({"RY_N", "RY_P"}, " ") + " tilt, or the mouse");
  t += row("Confirm, talk, battle menu", list({ok}, " / "));
  t += row("Cancel, back", list({back}, " / "));
  t += row("Main menu (Triangle)", list({"Triangle"}, " / "));
  t += row("Map (Select)", list({"Select"}, " / "));
  t += row("Pause (Start)", list({"Start"}, " / "));
  t += row("Square", list({"Square"}, " / "));
  t += row("Menu cursor (D-pad)", list({"Up", "Left", "Down", "Right"}, " "));
  t += row("L1  /  R1", list({"L1"}, " ") + "  /  " + list({"R1"}, " "));
  t += row("L2  /  R2", list({"L2"}, " ") + "  /  " + list({"R2"}, " "));
  t += row("L3  /  R3", list({"L3"}, " ") + "  /  " + list({"R3"}, " "));
  t += row("Game speed modes", list({"Speed1", "Speed2", "Speed3"}, " / "));
  t += row("Field of view", "F9 narrower, F10 wider");
  t += row("Mods menu", "F5, or pad Back + Y");
  t += "\nOn screen, the game names pad buttons; this card says which key is which.\n";
  t += "Keys can be changed in keymap.ini next to the saves.";
  return t;
}

std::mutex g_card_mu;
std::string g_card;  // empty: hidden

std::string CardText() {
  std::lock_guard<std::mutex> lock(g_card_mu);
  return g_card;
}

void CardKeys() {
  static bool was = false, auto_checked = false;
  static int64_t auto_until = 0;
  const int64_t now = NowMs();
  bool toggle = false;
  const bool down = recomp::g_key_down[0x73].load() != 0;  // VK_F4
  if (down && !was) toggle = true;
  was = down;
  if (!auto_checked) {
    auto_checked = true;
    // A refused keymap opens the card every start, so the player learns why keys fail.
    if (!LoadedKeymap().problem.empty()) {
      auto_until = now + 30000;
      toggle = true;
    } else if (IniGet("ControlsCard") != "0") {
      auto_until = now + 30000;
      IniSet("ControlsCard", "0");
      toggle = true;
    }
  }
  if (auto_until && now >= auto_until) {
    auto_until = 0;
    std::lock_guard<std::mutex> lock(g_card_mu);
    g_card.clear();
    return;
  }
  if (!toggle) return;
  const bool show = CardText().empty();
  if (!show) auto_until = 0;
  std::string text = show ? ControlsText() : std::string();
  std::lock_guard<std::mutex> lock(g_card_mu);
  g_card = std::move(text);
}

void FovFrame(Ctx& c) {
  PatchResidentText();
  CardKeys();
  FovKeys();
  ApplyFov();
  g_fov_frame(c);
  ApplyFov();
}

// ---- Shadow Sharpness row (borrowed main-page id 0x26) ----
// Id 0x26 has a type-8 record and get/set cases (settings getter 0x17E210) but is in no
// list, like 0x1C. SwARc d3d11.cpp applies the choice at once to the shadow-receiving
// constant buffer: 0 the game's Poisson filter, 1 half its radius, 2 one filtered sample
// (analysis/config-menu-rows.md, "Shadow Sharpness").
constexpr uint8_t kSharpRow = 0x26;
constexpr uint16_t kSharpLabel = 1242, kSharpHelp = 3322;  // "s 242", help "s 322": empty in retail
// Menu order Soft, Original, Sharp, Sharpest ("s 231".."s 234"); the saved value keeps
// 0 Original, 1 Sharp, 2 Sharpest and adds 3 Soft, so older ini files still read the same.
constexpr uint16_t kSharpChoiceLabel[] = {1231, 1232, 1233, 1234};
constexpr int kSharpCount = 4;
int SharpToMenu(int v) { return v == 3 ? 0 : v + 1; }
int MenuToSharp(int m) { return m == 0 ? 3 : m - 1; }
int g_shadow_sharp = -1;

int ShadowSharp() {
  if (g_shadow_sharp < 0) {
    const char* e = Env("FFXII_D3D_SHADOW_SHARP");
    const std::string v = e ? std::string(e) : IniGet("ShadowSharpness");
    g_shadow_sharp = v.empty() ? 0 : std::atoi(v.c_str());
    if (g_shadow_sharp < 0 || g_shadow_sharp >= kSharpCount) g_shadow_sharp = 0;
  }
  return g_shadow_sharp;
}

void SetShadowSharp(int v) {
  if (v < 0 || v >= kSharpCount || v == ShadowSharp()) return;
  g_shadow_sharp = v;
  ::recomp::hle::g_shadow_sharp_live.store(v);
  IniSet("ShadowSharpness", std::to_string(v));
  std::fprintf(stderr, "[config_rows] shadow sharpness %d\n", v);
}

// ---- Cinematic Black Bars row (borrowed main-page id 0x1D) ----
// Id 0x1D (type 7 record, settings getter 0x17E420) is in no list, like 0x1C and 0x26. The row
// gets its own record on the process heap. SwARc d3d11.cpp skips the bar draws at once
// (FFXII_D3D_NO_LETTERBOX, recomp::hle::g_no_letterbox; analysis/cinema-bars.md).
constexpr uint8_t kBarsRow = 0x1D;
constexpr uint16_t kBarsLabel = 1243, kBarsHelp = 3303;  // "s 243", help "s 303": empty in retail
int g_bars = -1;  // 1 shown (the game's own), 0 removed

int Bars() {
  if (g_bars < 0) {
    const char* e = Env("FFXII_D3D_NO_LETTERBOX");
    g_bars = e ? (*e && *e != '0' ? 0 : 1) : (IniGet("CinemaBars") == "0" ? 0 : 1);
  }
  return g_bars;
}

void SetBars(int v) {
  if ((v != 0 && v != 1) || v == Bars()) return;
  g_bars = v;
  ::recomp::hle::g_no_letterbox = v ? 0 : 1;
  IniSet("CinemaBars", std::to_string(v));
  std::fprintf(stderr, "[config_rows] cinematic black bars %s\n", v ? "on" : "off");
}

// 0x240330 and 0x240750 turn some ids' values around (0x1C's among them), so the rows are
// served at those wrappers, the only callers of get and set.
// ---- Character Shading row (borrowed main-page id 0x1E) ----
// Id 0x1E (type 7 record, settings getter 0x17E430) is in no list, like 0x1D. The row picks
// the original character pixel shaders or SwARc char_pbr.cpp's GGX replacements, at once
// (F8 flips the same switch). Choices Off (the original), On (GGX, plus ORM maps from mods) and
// High (also parallax from mod height maps; F7 cycles the same companion mode).
constexpr uint8_t kPbrRow = 0x1E;
constexpr uint16_t kPbrLabel = 1239, kPbrHelp = 3300;  // "s 239", help "s 300": empty in retail

namespace cp = ::recomp::hle::charpbr;

// Menu index: 0 Off, 1 On, 2 High.
int CharPbr() {
  if (cp::g_setting_on.load() != 1) return 0;
  return cp::CompanionMode() == 0 ? 2 : 1;
}

const char* CharPbrName(int v) { return v == 2 ? "high" : v == 1 ? "on" : "off"; }

void SetCharPbr(int v) {
  if (v < 0 || v > 2 || v == CharPbr()) return;
  cp::g_setting_on.store(v ? 1 : 0);
  if (v) cp::SetCompanionMode(v == 2 ? 0 : 1);
  IniSet("CharacterPBR", std::to_string(v));
  std::fprintf(stderr, "[config_rows] character shading %s\n", CharPbrName(v));
}

// --char-pbr / --char-pbr-strength (FFXII_CHAR_PBR, FFXII_CHAR_PBR_STRENGTH) over the ini.
void ApplyCharPbr() {
  const char* e = Env("FFXII_CHAR_PBR");
  const std::string on = e ? std::string(e) : IniGet("CharacterPBR");
  const int v = on == "2" || on == "high" ? 2 : on == "1" || on == "on" ? 1 : 0;
  cp::g_setting_on.store(v ? 1 : 0);
  // FFXII_CHARPBR_COMPANIONS (a debug switch) keeps its say at start.
  if (v && !std::getenv("FFXII_CHARPBR_COMPANIONS")) cp::SetCompanionMode(v == 2 ? 0 : 1);
  const char* px = Env("FFXII_CHAR_PBR_PARALLAX");
  const std::string pk = px ? std::string(px) : IniGet("CharacterPBRParallax");
  if (!pk.empty()) {
    const float f = float(std::atof(pk.c_str()));
    if (f >= 0.0f && f <= 4.0f) cp::g_setting_parallax.store(f);
    else std::fprintf(stderr, "[config_rows] character parallax %s out of 0-4, using the default\n", pk.c_str());
  }
  const char* s = Env("FFXII_CHAR_PBR_STRENGTH");
  const std::string k = s ? std::string(s) : IniGet("CharacterPBRStrength");
  if (!k.empty()) {
    const float f = float(std::atof(k.c_str()));
    if (f >= 0.0f && f <= 4.0f) ::recomp::hle::charpbr::g_setting_strength.store(f);
    else std::fprintf(stderr, "[config_rows] character shading strength %s out of 0-4, using the default\n", k.c_str());
  }
  std::fprintf(stderr, "[config_rows] character shading %s, strength %s\n", CharPbrName(CharPbr()),
               k.empty() ? "default" : k.c_str());
}

// ---- Bug Fixes row (main-page id 0x2D, one past the retail table) ----
// Every id in 0x18-0x1E and 0x26 is taken, so this row uses id 0x2D, the first past the 45
// retail ones: the manifest's `patch` lines move the table (kMainTable) and raise the menu code's
// `cmp id, 0x2d` bounds to 0x2f; the table is read only as table[id], and get/set reach the
// wrappers below first. Off/On switch src/retail_fixes.cpp at once; ini RetailFixes, --retail-fixes.
constexpr uint8_t kFixRow = 0x2D;
constexpr uint16_t kFixLabel = 1229, kFixHelp = 3290;  // "s 229", help "s 290": empty in retail

int Fixes() { return ::ffxii::retail_fixes::Enabled() ? 1 : 0; }

void SetFixes(int v) {
  if ((v != 0 && v != 1) || v == Fixes()) return;
  ::ffxii::retail_fixes::SetEnabled(v == 1);
  IniSet("RetailFixes", std::to_string(v));
}

// --retail-fixes / --no-retail-fixes (FFXII_RETAIL_FIXES, FFXII_NO_RETAIL_FIXES) over the ini.
void ApplyFixes() {
  const char* e = Env("FFXII_RETAIL_FIXES");
  const char* no = Env("FFXII_NO_RETAIL_FIXES");
  const bool on = e ? (*e && *e != '0') : no && *no && *no != '0' ? false : IniGet("RetailFixes") != "0";
  ::ffxii::retail_fixes::SetEnabled(on);
  std::fprintf(stderr, "[config_rows] bug fixes %s\n", on ? "on" : "off");
}

// ---- Button Icons row (main-page id 0x2E) ----
// Xbox (the game's pictures), PlayStation, Nintendo: src/button_icons.cpp, at once.
// ini ButtonIcons (xbox, playstation, nintendo), --button-icons.
constexpr uint8_t kIconRow = 0x2E;
constexpr uint16_t kIconLabel = 1219, kIconHelp = 3294;  // "s 219", help "s 294": empty in retail
constexpr uint16_t kIconChoice[] = {1216, 1217, 1218};    // "s 216"-"s 218": empty in retail

int Icons() { return ::ffxii::button_icons::Get(); }

void SetIcons(int v) {
  if (v < 0 || v >= ::ffxii::button_icons::kSetCount || v == Icons()) return;
  ::ffxii::button_icons::Set(v);
  IniSet("ButtonIcons", ::ffxii::button_icons::Name(v));
}

// --button-icons (FFXII_BUTTON_ICONS) over the ini.
void ApplyIcons() {
  const char* e = Env("FFXII_BUTTON_ICONS");
  const std::string v = e ? std::string(e) : IniGet("ButtonIcons");
  int set = v.empty() ? 0 : ::ffxii::button_icons::FromName(v.c_str());
  if (set < 0) {
    std::fprintf(stderr, "[config_rows] button icons \"%s\" unknown, using xbox\n", v.c_str());
    set = 0;
  }
  ::ffxii::button_icons::Set(set);
  std::fprintf(stderr, "[config_rows] button icons %s\n", ::ffxii::button_icons::Name(set));
}

// The manifest points every reader of the main-page table at kMainTable; fill it once from the
// retail table. False if the new place is not the zeroed page tail the patches expect.
bool MoveMainTable() {
  for (int i = 0; i < 0x30; i++) {
    uint64_t v;
    std::memcpy(&v, Guest(kMainTable + 8ull * i), 8);
    if (v) return i == 0;  // already moved
  }
  std::memcpy(Guest(kMainTable), Guest(kRetailMainTable), 45 * 8);
  return true;
}

// ---- Subtitle rows (borrowed main-page ids 0x18, 0x19, 0x1A) ----
// Ids 0x18-0x1A are in list 1 only (not the page the game shows) and have no get or set case.
// Their confirm case in 0x240050's switch plays a sound and opens another screen, so
// SubConfirm hides our rows from it and the press takes the default path. SwARc d3d11.cpp
// draws the story-scene subtitle strips larger, on a dark box, or with a strong outline.
constexpr uint8_t kSubSizeRow = 0x18, kSubBgRow = 0x19, kSubOutlineRow = 0x1A;
constexpr uint16_t kSubSizeLabel = 1225, kSubBgLabel = 1226, kSubOutlineLabel = 1227, kStrongLabel = 1228;
constexpr uint16_t kSubSizeHelp = 3301, kSubBgHelp = 3302, kSubOutlineHelp = 3307;  // empty in retail
constexpr uint64_t kEntryLookup = 0x2405B0, kConfirmReturn = 0x240055;
recomp::GuestFn g_entry_lookup = nullptr;

int SubSetting(int& live, const char* env, const char* key, int max) {
  if (live < 0) {
    const char* e = Env(env);
    const std::string v = e ? std::string(e) : IniGet(key);
    live = std::clamp(v.empty() ? 0 : std::atoi(v.c_str()), 0, max);
  }
  return live;
}
int SubSize() { return SubSetting(::recomp::hle::g_subtitle_size, "FFXII_SUBTITLE_SIZE", "SubtitleSize", 2); }
int SubBg() { return SubSetting(::recomp::hle::g_subtitle_bg, "FFXII_SUBTITLE_BG", "SubtitleBackground", 1); }
int SubOutline() {
  return SubSetting(::recomp::hle::g_subtitle_outline, "FFXII_SUBTITLE_OUTLINE", "SubtitleOutline", 1);
}

void SetSub(uint32_t id, int v) {
  const int max = id == kSubSizeRow ? 2 : 1;
  int& live = id == kSubSizeRow ? ::recomp::hle::g_subtitle_size
            : id == kSubBgRow   ? ::recomp::hle::g_subtitle_bg
                                : ::recomp::hle::g_subtitle_outline;
  if (v < 0 || v > max || v == live) return;
  live = v;
  const char* key = id == kSubSizeRow ? "SubtitleSize" : id == kSubBgRow ? "SubtitleBackground" : "SubtitleOutline";
  IniSet(key, std::to_string(v));
  std::fprintf(stderr, "[config_rows] %s %d\n", key, v);
}

void SubConfirm(Ctx& c) {
  const uint64_t ret = Load64(c.rsp);
  g_entry_lookup(c);
  if (ret == kConfirmReturn && c.rax) {
    const uint8_t id = Guest(c.rax)[0];
    if (id == kSubSizeRow || id == kSubBgRow || id == kSubOutlineRow) c.rax = 0;
  }
}

bool SubRow(uint32_t id) { return id == kSubSizeRow || id == kSubBgRow || id == kSubOutlineRow; }

bool OurRow(uint32_t id) {
  return id == kFovRow || id == kSharpRow || id == kBarsRow || id == kPbrRow || id == kFixRow || id == kIconRow ||
         SubRow(id);
}

void GetWrap(Ctx& c) {
  PatchResidentText();
  const uint32_t id = uint32_t(c.ecx);
  if (!OurRow(id)) return g_get_wrap(c);
  const int32_t v = id == kSubSizeRow ? SubSize() : id == kSubBgRow ? SubBg() : id == kSubOutlineRow ? SubOutline()
                  : id == kFovRow ? FovIndex() : id == kBarsRow ? (Bars() ? 0 : 1)
                  : id == kPbrRow ? CharPbr() : id == kFixRow ? Fixes() : id == kIconRow ? Icons()
                  : SharpToMenu(ShadowSharp());
  std::memcpy(recomp::g_guest_base + c.rdx, &v, 4);
  c.rsp += 8;
}

void SetWrap(Ctx& c) {
  const uint32_t id = uint32_t(c.ecx);
  if (!OurRow(id)) return g_set_wrap(c);
  int32_t v;
  std::memcpy(&v, recomp::g_guest_base + c.rdx, 4);
  if (SubRow(id)) {
    SetSub(id, v);
  } else if (id == kPbrRow) {
    SetCharPbr(v);
  } else if (id == kFixRow) {
    SetFixes(v);
  } else if (id == kIconRow) {
    SetIcons(v);
  } else if (id == kBarsRow) {
    if (v == 0 || v == 1) SetBars(v == 0 ? 1 : 0);
  } else if (id == kSharpRow) {
    if (v >= 0 && v < kSharpCount) SetShadowSharp(MenuToSharp(v));
  }
  else if (v != FovIndex()) SetFov(v);
  c.rsp += 8;
}


void PutEntry(uint8_t* e, uint8_t id, uint16_t label, uint16_t help) {
  e[0] = id;
  e[1] = 0;
  std::memcpy(e + 2, &label, 2);
  std::memcpy(e + 4, &help, 2);
}

// Rewrites the records once, before the first Config page is built. Returns false and
// changes nothing if they are not the retail layout. Record 0 has room for one more row only,
// so it moves to a larger copy on the process heap; every reader goes through the table.
bool PatchMainRecords() {
  auto rec = [](unsigned id) {
    uint64_t p;
    std::memcpy(&p, Guest(kMainTable + 8ull * id), 8);
    return p;
  };
  auto count = [](uint64_t r) {
    uint16_t n;
    std::memcpy(&n, Guest(r + 2), 2);
    return n;
  };
  const uint64_t row = rec(kInterpRow), fov = rec(kFovRow), sharp = rec(kSharpRow), bars = rec(kBarsRow),
                 pbr = rec(kPbrRow), subs[] = {rec(kSubSizeRow), rec(kSubBgRow), rec(kSubOutlineRow)},
                 lists[] = {rec(0), rec(1), rec(2)};
  if (!subs[0] || !subs[1] || !subs[2]) return false;
  if (!row || Guest(row)[0] != 0x0C || count(row) != 0) return false;
  if (!fov || Guest(fov)[0] != 0x08) return false;
  if (!sharp || Guest(sharp)[0] != 0x08) return false;
  if (!bars || !pbr) return false;
  int at[3];
  for (int i = 0; i < 3; i++) {
    const uint64_t r = lists[i];
    if (!r) return false;
    const uint16_t n = count(r);
    at[i] = -1;
    if (n > 30) return false;  // each list moves to a heap copy with room for 40
    for (int k = 0; k < n; k++) {
      const uint8_t id = Guest(r + 4 + 6 * k)[0];
      if (id == kInterpRow || id == kFovRow || id == kSharpRow || id == kBarsRow || id == kPbrRow || id == kFixRow ||
          id == kIconRow)
        return false;
      if (id == kInsertAfter) at[i] = k + 1;
    }
    if (at[i] < 0) return false;
  }
  uint64_t dst[3];
  for (int i = 0; i < 3; i++) {
    dst[i] = recomp::HeapAllocProcess(4 + 6 * 40, true);
    if (!dst[i]) return false;
  }
  for (int i = 0; i < 3; i++) {
    std::memcpy(Guest(dst[i]), Guest(lists[i]), 4 + 6u * count(lists[i]));
    std::memcpy(Guest(kMainTable + 8ull * i), &dst[i], 8);
  }
  Guest(row)[0] = 2;  // option row; byte +1 (cursor slot) is already its own id
  const uint16_t two = 2;
  std::memcpy(Guest(row + 2), &two, 2);
  PutEntry(Guest(row + 4), 0x3F, 1058, kInterpHelp);   // Off
  PutEntry(Guest(row + 10), 0x3F, 1057, kInterpHelp);  // On
  Guest(fov)[0] = 2;
  const uint16_t nf = kFovCount;
  std::memcpy(Guest(fov + 2), &nf, 2);
  for (int i = 0; i < kFovCount; i++) PutEntry(Guest(fov + 4 + 6 * i), 0x3F, kFovChoiceLabel[i], kFovHelp);
  // Four choices need more room than the type-8 record had, so the row gets its own
  // record on the process heap (header bytes copied: +1 is the cursor slot).
  const uint64_t sharp4 = recomp::HeapAllocProcess(4 + 6 * kSharpCount, true);
  if (!sharp4) return false;
  std::memcpy(Guest(sharp4), Guest(sharp), 2);
  Guest(sharp4)[0] = 2;
  const uint16_t ns = kSharpCount;
  std::memcpy(Guest(sharp4 + 2), &ns, 2);
  for (int i = 0; i < kSharpCount; i++)
    PutEntry(Guest(sharp4 + 4 + 6 * i), 0x3F, kSharpChoiceLabel[i], kSharpHelp);
  std::memcpy(Guest(kMainTable + 8ull * kSharpRow), &sharp4, 8);
  // Cinematic Black Bars: On (the game's bars) then Off.
  const uint64_t bars2 = recomp::HeapAllocProcess(4 + 6 * 2, true);
  if (!bars2) return false;
  std::memcpy(Guest(bars2), Guest(bars), 2);
  Guest(bars2)[0] = 2;
  const uint16_t nb = 2;
  std::memcpy(Guest(bars2 + 2), &nb, 2);
  PutEntry(Guest(bars2 + 4), 0x3F, 1057, kBarsHelp);   // On
  PutEntry(Guest(bars2 + 10), 0x3F, 1058, kBarsHelp);  // Off
  std::memcpy(Guest(kMainTable + 8ull * kBarsRow), &bars2, 8);
  // Character Shading: Off (the original shaders), On, Maximum (s 230, empty in retail).
  const uint64_t pbr2 = recomp::HeapAllocProcess(4 + 6 * 3, true);
  if (!pbr2) return false;
  std::memcpy(Guest(pbr2), Guest(pbr), 2);
  Guest(pbr2)[0] = 2;
  Guest(pbr2)[1] = kPbrRow;
  const uint16_t np = 3;
  std::memcpy(Guest(pbr2 + 2), &np, 2);
  PutEntry(Guest(pbr2 + 4), 0x3F, 1058, kPbrHelp);   // Off
  PutEntry(Guest(pbr2 + 10), 0x3F, 1057, kPbrHelp);  // On
  PutEntry(Guest(pbr2 + 16), 0x3F, 1230, kPbrHelp);  // Maximum
  std::memcpy(Guest(kMainTable + 8ull * kPbrRow), &pbr2, 8);
  // Bug Fixes: Off (the original game), On. The table slot must still be the zero padding
  // (and the `patch` lines must be lifted, or the menu code drops the row's choices).
  if (rec(kFixRow)) return false;
  const uint64_t fix2 = recomp::HeapAllocProcess(4 + 6 * 2, true);
  if (!fix2) return false;
  Guest(fix2)[0] = 2;
  Guest(fix2)[1] = kFixRow;
  const uint16_t nx = 2;
  std::memcpy(Guest(fix2 + 2), &nx, 2);
  PutEntry(Guest(fix2 + 4), 0x3F, 1058, kFixHelp);   // Off
  PutEntry(Guest(fix2 + 10), 0x3F, 1057, kFixHelp);  // On
  std::memcpy(Guest(kMainTable + 8ull * kFixRow), &fix2, 8);
  // Button Icons: Xbox, PlayStation, Nintendo.
  if (rec(kIconRow)) return false;
  const uint64_t icon3 = recomp::HeapAllocProcess(4 + 6 * 3, true);
  if (!icon3) return false;
  Guest(icon3)[0] = 2;
  Guest(icon3)[1] = kIconRow;
  const uint16_t ni = 3;
  std::memcpy(Guest(icon3 + 2), &ni, 2);
  for (int i = 0; i < 3; i++) PutEntry(Guest(icon3 + 4 + 6 * i), 0x3F, kIconChoice[i], kIconHelp);
  std::memcpy(Guest(kMainTable + 8ull * kIconRow), &icon3, 8);
  // Subtitle Size 100/130/150%, Subtitle Background Off/On, Subtitle Outline Original/Strong.
  const uint8_t sub_ids[] = {kSubSizeRow, kSubBgRow, kSubOutlineRow};
  const uint16_t sub_help[] = {kSubSizeHelp, kSubBgHelp, kSubOutlineHelp};
  const std::vector<uint16_t> sub_choices[] = {{1235, 1237, 1238}, {1058, 1057}, {1232, kStrongLabel}};
  for (int k = 0; k < 3; k++) {
    const uint16_t n = uint16_t(sub_choices[k].size());
    const uint64_t r = recomp::HeapAllocProcess(4 + 6u * n, true);
    if (!r) return false;
    Guest(r)[0] = 2;
    Guest(r)[1] = sub_ids[k];
    std::memcpy(Guest(r + 2), &n, 2);
    for (int i = 0; i < n; i++) PutEntry(Guest(r + 4 + 6 * i), 0x3F, sub_choices[k][i], sub_help[k]);
    std::memcpy(Guest(kMainTable + 8ull * sub_ids[k]), &r, 8);
  }
  for (int i = 0; i < 3; i++) {
    const uint64_t r = dst[i];
    const uint16_t n = count(r);
    uint8_t* base = Guest(r + 4);
    std::memmove(base + 6 * (at[i] + 10), base + 6 * at[i], 6u * (n - at[i]));
    PutEntry(base + 6 * at[i], kInterpRow, kInterpLabel, kInterpHelp);
    PutEntry(base + 6 * (at[i] + 1), kFovRow, kFovLabel, kFovHelp);
    PutEntry(base + 6 * (at[i] + 2), kSharpRow, kSharpLabel, kSharpHelp);
    PutEntry(base + 6 * (at[i] + 3), kBarsRow, kBarsLabel, kBarsHelp);
    PutEntry(base + 6 * (at[i] + 4), kPbrRow, kPbrLabel, kPbrHelp);
    PutEntry(base + 6 * (at[i] + 5), kSubSizeRow, kSubSizeLabel, kSubSizeHelp);
    PutEntry(base + 6 * (at[i] + 6), kSubBgRow, kSubBgLabel, kSubBgHelp);
    PutEntry(base + 6 * (at[i] + 7), kSubOutlineRow, kSubOutlineLabel, kSubOutlineHelp);
    PutEntry(base + 6 * (at[i] + 8), kFixRow, kFixLabel, kFixHelp);
    PutEntry(base + 6 * (at[i] + 9), kIconRow, kIconLabel, kIconHelp);
    const uint16_t n2 = uint16_t(n + 10);
    std::memcpy(Guest(r + 2), &n2, 2);
  }
  return true;
}

void MainGet(Ctx& c) {
  if (uint32_t(c.ecx) != kInterpRow) return g_main_get(c);
  const int32_t v = Interp();
  std::memcpy(Guest(c.rdx), &v, 4);
  c.rsp += 8;
}

// Saves the choice and switches interpolated frames at the end of the next present
// (SwARc dxgi.cpp InterpBoundary).
void SetInterp(int v) {
  if ((v != 0 && v != 1) || v == Interp()) return;
  g_interp = v;
  IniSet("Interpolation", v ? "1" : "0");
  ::recomp::hle::g_interp_live.store(InterpWanted());
  std::fprintf(stderr, "[config_rows] frame interpolation %s%s\n", v ? "on" : "off",
               v && !InterpWanted() ? " (saved; needs a frame rate of 60 or less)" : "");
}

void MainSet(Ctx& c) {
  if (uint32_t(c.ecx) != kInterpRow) return g_main_set(c);
  int32_t v;
  std::memcpy(&v, Guest(c.rdx), 4);
  SetInterp(v);
  c.rsp += 8;
}
}  // namespace

void ServeText(int table, const std::string& key, const std::string& txt) {
  if (key.size() < 3 || key.compare(0, 2, "s ") != 0) return;
  const uint32_t index = uint32_t(std::strtoul(key.c_str() + 2, nullptr, 10));
  uint64_t va = 0;
  if (!txt.empty()) {
    text::Bytes enc;
    std::string err;
    if (!text::Encode(txt, false, enc, err)) {
      std::fprintf(stderr, "[config_rows] text %s: %s\n", key.c_str(), err.c_str());
      return;
    }
    enc.push_back(0);
    va = recomp::HeapAllocProcess(enc.size(), true);
    if (!va) return;
    std::memcpy(Guest(va), enc.data(), enc.size());
  }
  std::lock_guard<std::mutex> lock(g_served_mu);
  auto it = std::find_if(g_served.begin(), g_served.end(),
                         [&](const Served& s) { return s.table == table && s.index == index; });
  if (!va) {
    if (it != g_served.end()) g_served.erase(it);
    return;
  }
  if (it != g_served.end()) it->va = va;  // the old copy stays: a menu may still hold it
  else g_served.push_back({table, index, va});
  g_served_any.store(true);
}

text::Replacements MenuStrings(const std::string& lang) {
  text::Replacements r = {{"s 286", "Render Scale"}, {"s 287", "FPS Overlay"}, {"s 292", "Renderer"},
                          {"s 240", "Frame Interpolation"}, {"s 241", "Field of View"},
                          {"s 235", "100%"}, {"s 236", "115%"}, {"s 237", "130%"}, {"s 238", "150%"},
                          {"s 242", "Shadow Sharpness"}, {"s 231", "Soft"}, {"s 232", "Original"}, {"s 233", "Sharp"},
                          {"s 234", "Hard"}, {"s 243", "Cinematic Black Bars"},
                          {"s 239", "Character Shading"}, {"s 230", "Maximum"},
                          {"s 225", "Subtitle Size"}, {"s 226", "Subtitle Background"},
                          {"s 227", "Subtitle Outline"}, {"s 228", "Strong"}, {"s 229", "Bug Fixes"},
                          {"s 219", "Button Icons"}, {"s 216", "Xbox"}, {"s 217", "PlayStation"},
                          {"s 218", "Nintendo"}};
  // Row labels stay within about 21 characters, the width of "Speed Mode Multiplier".
  // Only accented letters the game's font is known to have (analysis/formats/text.md).
  struct L {
    const char* lang;
    const char *scale, *overlay, *renderer, *interp, *fov, *sharp, *orig, *sharp1, *sharp2, *soft, *bars, *pbr, *ssize, *sbg, *sline, *strong, *fixes;
  };
  static const L kL[] = {
      {"fr", "Échelle de rendu", "Affichage des FPS", "Moteur de rendu", "Interpolation images", "Champ de vision",
       "Netteté des ombres", "Original", "Net", "Dur", "Doux", "Bandes noires", "Rendu des personnages",
       "Taille sous-titres", "Fond sous-titres", "Contour sous-titres", "Renforcé", "Correctifs du jeu"},
      {"de", "Renderskalierung", "FPS-Anzeige", "Renderer", "Bildinterpolation", "Sichtfeld",
       "Schattenschärfe", "Original", "Scharf", "Hart", "Weich", "Kinobalken", "Figurenschattierung",
       "Untertitel-Skalierung", "Untertitelhintergrund", "Untertitelkontur", "Stark", "Fehlerkorrekturen"},
      {"es", "Escala de renderizado", "Mostrar FPS", "Renderizador", "Interpolar fotogramas", "Campo de visión",
       "Nitidez de sombras", "Original", "Nítido", "Duro", "Suave", "Franjas negras", "Sombreado personajes",
       "Tamaño de subtítulos", "Fondo de subtítulos", "Contorno subtítulos", "Marcado", "Correcciones"},
      {"it", "Scala di rendering", "Mostra FPS", "Renderer", "Interpolazione frame", "Campo visivo",
       "Nitidezza ombre", "Originale", "Nitido", "Duro", "Morbido", "Bande nere", "Shading personaggi",
       "Grandezza sottotitoli", "Sfondo sottotitoli", "Bordo sottotitoli", "Marcato", "Correzioni bug"}};
  for (const L& l : kL)
    if (lang == l.lang) {
      r["s 286"] = l.scale;
      r["s 287"] = l.overlay;
      r["s 292"] = l.renderer;
      r["s 240"] = l.interp;
      r["s 241"] = l.fov;
      r["s 242"] = l.sharp;
      r["s 232"] = l.orig;
      r["s 233"] = l.sharp1;
      r["s 234"] = l.sharp2;
      r["s 231"] = l.soft;
      r["s 243"] = l.bars;
      r["s 239"] = l.pbr;
      r["s 225"] = l.ssize;
      r["s 226"] = l.sbg;
      r["s 227"] = l.sline;
      r["s 228"] = l.strong;
      r["s 229"] = l.fixes;
    }
  static const std::pair<const char*, const char*> kMax[] = {{"fr", "Maximum"}, {"de", "Maximal"}, {"es", "Máximo"}, {"it", "Massimo"}};
  for (const auto& m : kMax)
    if (lang == m.first) r["s 230"] = m.second;
  static const std::pair<const char*, const char*> kIcons[] = {
      {"fr", "Style des boutons"}, {"de", "Tastensymbole"}, {"es", "Iconos de botones"}, {"it", "Icone dei tasti"}};
  for (const auto& m : kIcons)
    if (lang == m.first) r["s 219"] = m.second;
  return r;
}

text::Replacements HelpStrings(const std::string& lang) {
  struct L { const char *lang, *renderer, *scale, *overlay, *interp, *fov, *sharp, *bars, *pbr, *ssize, *sbg, *sline, *fixes; };
  static const L kL[] = {
      {"us", "Choose the graphics API, and the GPU on PCs with more than one. "
             "Takes effect at the next start.",
       "Draw the game at a lower or higher resolution than the window. "
       "Above 100% takes effect at the next start.",
       "Show the frame rate in the top-left corner.",
       "Show a blended frame between each two frames, doubling the frame rate "
       "shown at a Frame Rate Limit of 60 or less. Fog, light shafts, reflections and the new sky are off with it.",
       "Widen the camera's view. 100% is the original game.",
       "Soften or sharpen shadow edges. Original is the game's own edge.",
       "Show or hide the black bars at the top and bottom of story scenes.",
       "Light the characters with sharper, more natural highlights. High adds depth from mod height maps. "
       "Off is the original game.",
       "Make story-scene subtitles larger. 100% is the original game.",
       "Draw a dark box behind story-scene subtitles.",
       "Give story-scene subtitles a strong dark outline. Original is the game's own look.",
       "Fix bugs of the original game: Evade shows the real chance, the HP bar empties only at 0 HP, "
       "and text typos. Off is the original game."},
      {"fr", "Choisissez l'API graphique, et le GPU sur les PC qui en ont plusieurs. "
             "Prend effet au prochain démarrage.",
       "Affiche le jeu à une résolution plus basse ou plus haute que la fenêtre. "
       "Au-delà de 100 %, prend effet au prochain démarrage.",
       "Affiche la fréquence d'images en haut à gauche.",
       "Affiche une image mélangée entre deux images, ce qui double la fréquence d'images "
       "avec une limite de 60 ou moins.",
       "Élargit le champ de la caméra. 100 % correspond au jeu d'origine.",
       "Adoucit ou affine les bords des ombres. Original correspond au bord du jeu.",
       "Affiche ou masque les bandes noires en haut et en bas des scènes.",
       "Éclaire les personnages avec des reflets plus nets et plus naturels. Non correspond au jeu d'origine.",
       "Agrandit les sous-titres des scènes. 100 % correspond au jeu d'origine.",
       "Affiche un fond sombre derrière les sous-titres des scènes.",
       "Entoure les sous-titres des scènes d'un contour sombre marqué.",
       "Corrige des bugs du jeu d'origine (Esquive, jauge de PV). Non correspond au jeu d'origine."},
      {"de", "Wählen Sie die Grafik-API und, bei mehreren, die GPU. Wirkt ab dem nächsten Start.",
       "Zeichnet das Spiel in niedrigerer oder höherer Auflösung als das Fenster. "
       "Werte über 100 % wirken ab dem nächsten Start.",
       "Zeigt die Bildrate oben links an.",
       "Zeigt zwischen je zwei Bildern ein gemischtes Bild und verdoppelt so die Bildrate "
       "bei einer Bildratenbegrenzung von 60 oder weniger.",
       "Erweitert das Sichtfeld der Kamera. 100 % entspricht dem Originalspiel.",
       "Macht Schattenkanten weicher oder schärfer. Original ist die Kante des Spiels.",
       "Zeigt oder entfernt die schwarzen Balken oben und unten in Szenen.",
       "Beleuchtet die Figuren mit schärferen, natürlicheren Glanzlichtern. Aus entspricht dem Originalspiel.",
       "Vergrößert die Untertitel in Szenen. 100 % entspricht dem Originalspiel.",
       "Zeigt einen dunklen Kasten hinter den Untertiteln in Szenen.",
       "Gibt den Untertiteln in Szenen eine kräftige dunkle Kontur.",
       "Behebt Fehler des Originalspiels (Ausweichen, HP-Leiste). Aus entspricht dem Originalspiel."},
      {"es", "Elige la API gráfica y, en PC con varias, la GPU. Se aplica al volver a iniciar.",
       "Dibuja el juego a una resolución menor o mayor que la ventana. "
       "Por encima del 100 %, se aplica al volver a iniciar.",
       "Muestra la tasa de fotogramas en la esquina superior izquierda.",
       "Muestra un fotograma mezclado entre cada dos, lo que duplica la tasa de fotogramas "
       "con un límite de 60 o menos.",
       "Amplía la vista de la cámara. 100 % es el juego original.",
       "Suaviza o afina los bordes de las sombras. Original es el borde del juego.",
       "Muestra u oculta las franjas negras de arriba y abajo en las escenas.",
       "Ilumina a los personajes con brillos más nítidos y naturales. No es el juego original.",
       "Agranda los subtítulos de las escenas. 100 % es el juego original.",
       "Muestra un fondo oscuro detrás de los subtítulos de las escenas.",
       "Da a los subtítulos de las escenas un contorno oscuro marcado.",
       "Corrige errores del juego original (Evasión, barra de PV). No es el juego original."},
      {"it", "Scegli l'API grafica e, sui PC con più GPU, la GPU. Ha effetto al prossimo avvio.",
       "Disegna il gioco a una risoluzione più bassa o più alta della finestra. "
       "Sopra il 100% ha effetto al prossimo avvio.",
       "Mostra la frequenza dei fotogrammi in alto a sinistra.",
       "Mostra un fotogramma fuso tra ogni coppia, raddoppiando la frequenza "
       "con un limite di 60 o meno.",
       "Allarga la visuale della telecamera. 100% è il gioco originale.",
       "Ammorbidisce o affina i bordi delle ombre. Originale è il bordo del gioco.",
       "Mostra o nasconde le bande nere in alto e in basso nelle scene.",
       "Illumina i personaggi con riflessi più nitidi e naturali. No è il gioco originale.",
       "Ingrandisce i sottotitoli delle scene. 100% è il gioco originale.",
       "Mostra uno sfondo scuro dietro i sottotitoli delle scene.",
       "Dà ai sottotitoli delle scene un bordo scuro marcato.",
       "Corregge bug del gioco originale (Evasione, barra PV). No è il gioco originale."}};
  const L* l = &kL[0];
  for (const L& x : kL)
    if (lang == x.lang) l = &x;
  static const std::pair<const char*, const char*> kIcons[] = {
      {"us", "Show the button pictures of an Xbox, PlayStation or Nintendo controller."},
      {"fr", "Affiche les boutons d'une manette Xbox, PlayStation ou Nintendo."},
      {"de", "Zeigt die Tasten eines Xbox-, PlayStation- oder Nintendo-Controllers."},
      {"es", "Muestra los botones de un mando de Xbox, PlayStation o Nintendo."},
      {"it", "Mostra i tasti di un controller Xbox, PlayStation o Nintendo."}};
  const char* icons = kIcons[0].second;
  for (const auto& m : kIcons)
    if (lang == m.first) icons = m.second;
  return {{"s 339", l->renderer}, {"s 304", l->scale}, {"s 305", l->overlay}, {"s 306", l->interp},
          {"s 319", l->fov}, {"s 322", l->sharp}, {"s 303", l->bars}, {"s 300", l->pbr},
          {"s 301", l->ssize}, {"s 302", l->sbg}, {"s 307", l->sline}, {"s 290", l->fixes},
          {"s 294", icons}};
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

// The one-file release carries DXVK (src/dxvk_embed.cpp): unpack it to <exe dir>/dxvk,
// the folder SwARc dxvk.cpp searches after FFXII_DXVK_DIR, whenever Vulkan is chosen.
// Identical files are left alone, so this writes only on the first run of a new exe.
bool DxvkReady() {
  if (!Env("FFXII_DXVK_DIR") && dxvk_embed::Embedded()) {
    std::string err;
    if (dxvk_embed::Extract(recomp::platform::ExeDir() + "/dxvk", err)) return true;
    std::fprintf(stderr, "[dxvk] %s\n", err.c_str());
  }
  return DxvkPresent();
}

void ApplyIni() {
  render_fx::ApplyIni();
  auto put = [](const char* name, const std::string& v) { _putenv_s(name, v.c_str()); };
  if (const char* e = Env("FFXII_RENDERER")) {
    // --renderer vulkan is explicit: unpack if we can, and let SwARc fail loudly if not.
    if (std::string(e) == "vulkan") DxvkReady();
  } else {
    const std::string r = IniGet("Renderer");
    // A menu choice of Vulkan must never stop the game from starting: without the
    // DXVK DLLs (same search as SwARc dxvk.cpp) stay on D3D11.
    if (r == "vulkan" && !DxvkReady()) {
      std::fprintf(stderr, "[config] Renderer = vulkan in ffxii_recomp.ini, but dxvk_d3d11.dll/dxvk_dxgi.dll are missing; using d3d11\n");
    } else if (r == "vulkan" || r == "d3d11") {
      put("FFXII_RENDERER", r);
    }
  }
  if (!Env("FFXII_FPS_OVERLAY") && IniGet("FpsOverlay") == "1") put("FFXII_FPS_OVERLAY", "1");
  if (!Env("FFXII_SHARPEN")) {
    const std::string s = IniGet("Sharpen");
    if (!s.empty() && s != "0") put("FFXII_SHARPEN", s);
  }
  if (Taa()) ::recomp::hle::motion::SetTaa(true);
  if (!Env("FFXII_D3D_SHADOW_SHARP")) {
    const std::string v = IniGet("ShadowSharpness");
    if (v == "1" || v == "2" || v == "3") put("FFXII_D3D_SHADOW_SHARP", v);
  }
  if (!Env("FFXII_D3D_SHADOW_SCALE")) {
    const std::string k = IniGet("ShadowScale");
    if (!k.empty() && k != "1") put("FFXII_D3D_SHADOW_SCALE", k);
  }
  // Launcher choices: mods turned off and skipping the intro.
  if (!Env("FFXII_PROFILE")) {
    const std::string p = IniGet("Profile");
    if (!p.empty()) put("FFXII_PROFILE", p);
  }
  if (!Env("FFXII_MODS_DISABLE")) {
    const char* prof = Env("FFXII_PROFILE");
    const std::string p = prof ? prof : "";
    const std::string off = IniGet(p.empty() || p == "modded" ? "ModsDisabled" : "ModsDisabled." + p);
    if (!off.empty()) put("FFXII_MODS_DISABLE", off);
  }
  if (!Env("FFXII_QUICK") && IniGet("QuickStart") == "1") put("FFXII_QUICK", "1");
  if (!Env("FFXII_D3D_NO_LETTERBOX") && IniGet("CinemaBars") == "0") put("FFXII_D3D_NO_LETTERBOX", "1");
  if (!Env("FFXII_D3D_HD_TEXT") && IniGet("HdText") == "1") put("FFXII_D3D_HD_TEXT", "1");
  // Frame interpolation blends 60 Hz game frames; it is not made for the native high rates.
  if (!Env("FFXII_D3D_INTERP") && IniGet("Interpolation") == "1") {
    const int rate = InterpRate();
    if (rate > 60) {
      std::fprintf(stderr, "[config] Interpolation = 1 in ffxii_recomp.ini, but the frame rate is %d; interpolation needs 60 or less\n", rate);
    } else {
      put("FFXII_D3D_RECORD", "1");
      put("FFXII_D3D_INTERP", "1");
    }
  }
}

void Install() {
  WriteDefaultKeymap();
  const bool ok = ::ffxii::hooks::Install(kBuildPage, BuildPage, &g_build, "config_rows") &&
                  ::ffxii::hooks::Install(kStep, Step, &g_step, "config_rows") &&
                  ::ffxii::hooks::Install(kGet, Get, &g_get, "config_rows") &&
                  ::ffxii::hooks::Install(kSet, Set, &g_set, "config_rows") &&
                  ::ffxii::hooks::Install(kText, Text, &g_text, "config_rows");
  if (!::ffxii::hooks::Install(kDofSetup, DofSetup, &g_dof_setup, "config_rows"))
    std::fprintf(stderr, "[config_rows] cannot hook the depth of field setup\n");
  const bool main = MoveMainTable() && PatchMainRecords() && ::ffxii::hooks::Install(kMainGet, MainGet, &g_main_get, "config_rows") &&
                    ::ffxii::hooks::Install(kMainSet, MainSet, &g_main_set, "config_rows") &&
                    ::ffxii::hooks::Install(kMainGetWrap, GetWrap, &g_get_wrap, "config_rows") &&
                    ::ffxii::hooks::Install(kMainSetWrap, SetWrap, &g_set_wrap, "config_rows") &&
                    ::ffxii::hooks::InstallXmmSafe(kEntryLookup, SubConfirm, &g_entry_lookup, "config_rows");
  // Interpolation switches at a present from here on; a run started with --interp-no-pace or
  // a bare FFXII_D3D_RECORD keeps the environment's fixed setup.
  if (!Env("FFXII_D3D_PACE") && !(Env("FFXII_D3D_RECORD") && !Env("FFXII_D3D_INTERP")))
    ::recomp::hle::g_interp_live.store(Env("FFXII_D3D_INTERP") ? Interp() : InterpWanted());
  ApplyCharPbr();
  ApplyWaterFx();
  ApplyFixes();
  ApplyIcons();
  SubSize(), SubBg(), SubOutline();
  if (SubSize() || SubBg() || SubOutline())
    std::fprintf(stderr, "[config_rows] subtitles: size %d, background %d, outline %d\n", SubSize(), SubBg(), SubOutline());
  const bool fov = ::ffxii::hooks::Install(kFovFrame, FovFrame, &g_fov_frame, "config_rows");
  if (fov) recomp::hle::g_pad_buttons_filter = &FovPadFilter, recomp::hle::g_text_panel = &CardText;
  if (FovScale() != 1.0f) std::fprintf(stderr, "[config_rows] field of view %g\n", FovScale());
  std::fprintf(stderr, "[config_rows] %s\n", ok ? "Renderer, Render Scale, FPS Overlay rows" : "not installed");
  std::fprintf(stderr, "[config_rows] main page: %s\n", main ? "Frame Interpolation, Field of View, Shadow Sharpness, Black Bars, Character Shading, Subtitle, Bug Fixes and Button Icons rows" : "records not as expected, rows not added");
  if (!fov) std::fprintf(stderr, "[config_rows] field of view hook not installed\n");
}

std::string SaveFolder(const std::string& data_dir) {
  return data_dir + "/drive_c/Documents and Settings/Player/My Documents/My Games/FINAL FANTASY XII THE ZODIAC AGE/0";
}

int KeyLayout(const std::string& data_dir) {
  KeySets now{};
  const std::string path = SaveFolder(data_dir) + "/keymap.ini";
  if (!ReadKeymap(now, path))
    return ffxii::Unreadable(std::filesystem::u8path(path)) ? -1 : IniGet("KeyLayout") == "original" ? 0 : 1;
  return now == kRecompKeys ? 1 : now == kRetailKeys ? 0 : -1;
}

bool SetKeyLayout(const std::string& data_dir, bool recommended) {
  IniSet("KeyLayout", recommended ? "recommended" : "original");
  return WriteKeys(SaveFolder(data_dir) + "/keymap.ini", recommended ? kRecompKeys : kRetailKeys);
}

std::string IniValue(const std::string& key) { return IniGet(key); }
void SetIniValue(const std::string& key, const std::string& value) { IniSet(key, value); }

// Live switch by ini key for the dev port (`opt`): the same setters the menu rows call,
// so each change applies at once and is saved. False when the key is not one of these.
bool SetLive(const std::string& key, const std::string& value, std::string& msg) {
  const int i = std::atoi(value.c_str());
  const float f = std::strtof(value.c_str(), nullptr);
  if (key == "FpsOverlay") {
    g_overlay = i ? 1 : 0;
    ::recomp::hle::g_fps_overlay_live = g_overlay;
    IniSet("FpsOverlay", g_overlay ? "1" : "0");
  } else if (key == "RenderScale") {
    render_scale::SetChoice(i);
  } else if (key == "DepthOfField") {
    SetDofMode(i);
  } else if (key == "Sharpen") {
    SetSharpen(f > 0);
  } else if (key == "TemporalAA") {
    SetTaa(i != 0);
  } else if (key == "FieldOfView") {
    FovStepTo(f);
  } else if (key == "ShadowSharpness") {
    SetShadowSharp(i);
  } else if (key == "CinemaBars") {
    SetBars(i);
  } else if (key == "CharacterPBR") {
    SetCharPbr(i);
  } else if (key == "EnhancedWater") {
    SetWaterFx(i != 0);
  } else if (key == "RetailFixes") {
    SetFixes(i);
  } else if (key == "ButtonIcons") {
    SetIcons(i);
  } else if (key == "SubtitleSize") {
    SetSub(kSubSizeRow, i);
  } else if (key == "SubtitleBackground") {
    SetSub(kSubBgRow, i);
  } else if (key == "SubtitleOutline") {
    SetSub(kSubOutlineRow, i);
  } else if (key == "ShadowScale") {
    if (f != 0.5f && f != 1.0f && f != 2.0f) return msg = "ShadowScale takes 0.5, 1 or 2\n", true;
    SetShadowScale(f);
  } else if (key == "Interpolation") {
    SetInterp(i ? 1 : 0);
    msg = std::string("Interpolation ") + (Interp() ? "1" : "0") + (Interp() && !InterpWanted() ? " (needs 60 fps or less)\n" : "\n");
    return true;
  } else {
    return false;
  }
  msg = key + " " + IniGet(key) + "\n";
  return true;
}

std::string LiveKeys() {
  return "FpsOverlay RenderScale(index) DepthOfField Sharpen TemporalAA FieldOfView(1.0-1.5) ShadowSharpness CinemaBars "
         "CharacterPBR EnhancedWater RetailFixes ButtonIcons SubtitleSize SubtitleBackground SubtitleOutline ShadowScale(0.5, 1, 2) Interpolation";
}

}  // namespace ffxii::config_rows
