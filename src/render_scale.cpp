// Render scale 0.5-1.0 (analysis/re-2026-12-10/render-scale.md, design A).
//
// CPostEffect::SetRenderSceneViewportScale (0x70D090) shrinks the viewport
// of the scene surfaces; the tonemap stage resamples the sub-rect to the
// frame buffer, so everything drawn afterwards stays at full size. The call
// is refused between Begin/EndPostEffectScene, so it runs at the entry of
// BeginPostEffectScene (0x70B780) itself, before that function sets its
// in-scene byte. A refused call (nested Begin) changes nothing.

#include "render_scale.h"
#include "fps_menu.h"

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <string>
#include <type_traits>
#include <vector>

#include "runtime/platform.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace ffxii::render_scale {
namespace {

using recomp::Ctx;

constexpr uint64_t kBeginScene = 0x70B780;
constexpr uint64_t kSetScale = 0x70D090;
constexpr uint64_t kPostEffectPtr = 0x2EA0B70;

constexpr uint64_t kSettingSetter = 0x1DF340;  // (settings, index, value)
constexpr uint64_t kMenuReturn = 0x1D4923;     // the Display Buffer row's call
constexpr uint32_t kBackBufferIndex = 0x11;
constexpr float kChoices[] = {0.5f, 0.75f, 1.0f, 1.25f, 1.5f, 2.0f};
constexpr int kChoiceCount = int(sizeof(kChoices) / sizeof(kChoices[0]));

float g_scale = 1.0f;    // live viewport scale (0.5 to 1.0)
float g_applied = 1.0f;  // what the game was last given
int g_choice = 2;        // index in kChoices
recomp::GuestFn g_orig_set = nullptr;
recomp::GuestFn g_orig_begin = nullptr;
long g_calls = 0, g_fail = 0;

void SetXmmFloat(Ctx& c, int i, float v) {
  std::memset(c.xmm[i].b, 0, 16);
  std::memcpy(c.xmm[i].b, &v, 4);
}

void BeginScene(Ctx& c) {
  uint64_t pfx;
  std::memcpy(&pfx, recomp::g_guest_base + kPostEffectPtr, 8);
  if (pfx && g_scale != g_applied) {
    // CallGuest loads rcx..r9 and the callee clobbers volatile registers;
    // restore everything BeginPostEffectScene may take as an argument.
    const uint64_t rcx = c.rcx, rdx = c.rdx, r8 = c.r8, r9 = c.r9, r10 = c.r10, r11 = c.r11;
    std::remove_cvref_t<decltype(Ctx::xmm[0])> x[6];
    for (int i = 0; i < 6; i++) x[i] = c.xmm[i];
    SetXmmFloat(c, 1, g_scale);  // sx
    SetXmmFloat(c, 2, g_scale);  // sy
    SetXmmFloat(c, 3, 0.0f);     // offX
    const uint64_t hr = recomp::CallGuest(c, kSetScale, {pfx, 0, 0, 0, 0 /*offY*/, 0 /*bool*/});
    c.rcx = rcx; c.rdx = rdx; c.r8 = r8; c.r9 = r9; c.r10 = r10; c.r11 = r11;
    for (int i = 0; i < 6; i++) c.xmm[i] = x[i];
    g_calls++;
    if (uint32_t(hr) == 0) g_applied = g_scale;
    if (uint32_t(hr) != 0 && ++g_fail <= 3)
      std::fprintf(stderr, "[render_scale] SetRenderSceneViewportScale returned %08X\n", uint32_t(hr));
    if (g_calls == 1) std::fprintf(stderr, "[render_scale] first call %.2f -> %08X\n", g_scale, uint32_t(hr));
  }
  g_orig_begin(c);
}

int NearestChoice(float s) {
  int best = 0;
  for (int i = 1; i < kChoiceCount; i++)
    if (std::fabs(kChoices[i] - s) < std::fabs(kChoices[best] - s)) best = i;
  return best;
}

void SaveIni(float s) {
  const std::string path = recomp::platform::ExeDir() + "/ffxii_recomp.ini";
  std::vector<std::string> lines;
  {
    std::ifstream in(path);
    std::string line;
    while (std::getline(in, line)) {
      if (!line.empty() && line.back() == '\r') line.pop_back();
      const size_t eq = line.find('=');
      std::string k = eq == std::string::npos ? "" : line.substr(0, eq);
      while (!k.empty() && (k.back() == ' ' || k.back() == '\t')) k.pop_back();
      if (k != "RenderScale") lines.push_back(line);
    }
  }
  char buf[32];
  std::snprintf(buf, sizeof buf, "RenderScale = %g", s);
  lines.push_back(buf);
  std::ofstream out(path, std::ios::binary | std::ios::trunc);
  for (const std::string& l : lines) out << l << "\n";
  if (!out) std::fprintf(stderr, "[render_scale] cannot write %s\n", path.c_str());
}

// The options page's Display Buffer row is retired: its game field stays 0
// (double buffer) and the row steps the render scale instead. The row's case
// (0x1D4907) calls the setter 0x1DF340 with index 0x11 from 0x1D4923; the
// presets and the settings file call it too, so every other caller only has
// its value forced to 0.
void SetterHook(Ctx& c) {
  if (uint32_t(c.rdx) == kBackBufferIndex) {
    uint64_t ret = 0;
    std::memcpy(&ret, recomp::g_guest_base + c.rsp, 8);
    if (ret == kMenuReturn) MenuStep(uint8_t(c.rbx) != 0);
    c.r8 = 0;
  }
  g_orig_set(c);
}

std::string IniValue() {
  std::ifstream in(recomp::platform::ExeDir() + "/ffxii_recomp.ini");
  std::string line;
  while (std::getline(in, line)) {
    const size_t eq = line.find('=');
    if (eq == std::string::npos) continue;
    std::string k = line.substr(0, eq);
    while (!k.empty() && (k.back() == ' ' || k.back() == '\t')) k.pop_back();
    if (k == "RenderScale") return line.substr(eq + 1);
  }
  return {};
}

}  // namespace

std::string MenuLabel() {
  char buf[16];
  std::snprintf(buf, sizeof buf, "%d%%", int(kChoices[g_choice] * 100.0f + 0.5f));
  return buf;
}

void MenuStep(bool down) {
  g_choice = (g_choice + (down ? kChoiceCount - 1 : 1)) % kChoiceCount;
  const float s = kChoices[g_choice];
  g_scale = s < 1.0f ? s : 1.0f;  // above 100% needs the next start
  SaveIni(s);
  ffxii::fps_menu::RelabelRenderScale();
  std::fprintf(stderr, "[render_scale] menu: %s%s\n", MenuLabel().c_str(),
               s > 1.0f ? " (applies at the next start)" : "");
}

void ResolveSupersample() {
  std::string v;
  if (const char* e = std::getenv("FFXII_RENDER_SCALE"); e && *e) v = e;
  else v = IniValue();
  const float s = float(std::atof(v.c_str()));
  if (s > 1.0f && s <= 2.0f) _putenv_s("RECOMP_SUPERSAMPLE", std::to_string(s).c_str());
}

void Install() {
  std::string v;
  if (const char* e = std::getenv("FFXII_RENDER_SCALE"); e && *e) v = e;
  else v = IniValue();
  float s = 1.0f;
  if (!v.empty()) {
    s = float(std::atof(v.c_str()));
    if (!(s >= 0.5f && s <= 2.0f)) {
      std::fprintf(stderr, "[render_scale] ignoring %s (accepted 0.5 to 2.0)\n", v.c_str());
      s = 1.0f;
    } else if (s > 1.0f) {
      std::fprintf(stderr, "[render_scale] supersampling x%.2f (host window stays at base size)\n", s);
    }
  }
  g_choice = NearestChoice(s);
  g_scale = s < 1.0f ? s : 1.0f;
  // Always hooked: the Config row can change the scale at any time.
  if (!recomp::SetEntryHook(kBeginScene, BeginScene, &g_orig_begin))
    std::fprintf(stderr, "[render_scale] cannot hook BeginPostEffectScene\n");
  else if (g_scale < 1.0f)
    std::fprintf(stderr, "[render_scale] scene at %.2f of screen size\n", g_scale);
  if (!recomp::SetEntryHook(kSettingSetter, SetterHook, &g_orig_set))
    std::fprintf(stderr, "[render_scale] cannot hook the settings setter\n");
}

}  // namespace ffxii::render_scale
