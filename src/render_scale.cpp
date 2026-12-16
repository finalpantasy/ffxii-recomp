// Render scale 0.5-1.0 (analysis/re-2026-12-10/render-scale.md, design A).
//
// CPostEffect::SetRenderSceneViewportScale (0x70D090) shrinks the viewport
// of the scene surfaces; the tonemap stage resamples the sub-rect to the
// frame buffer, so everything drawn afterwards stays at full size. The call
// is refused between Begin/EndPostEffectScene, so it runs at the entry of
// BeginPostEffectScene (0x70B780) itself, before that function sets its
// in-scene byte. A refused call (nested Begin) changes nothing.

#include "render_scale.h"

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <string>
#include <type_traits>

#include "runtime/platform.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace ffxii::render_scale {
namespace {

using recomp::Ctx;

constexpr uint64_t kBeginScene = 0x70B780;
constexpr uint64_t kSetScale = 0x70D090;
constexpr uint64_t kPostEffectPtr = 0x2EA0B70;

float g_scale = 1.0f;
recomp::GuestFn g_orig_begin = nullptr;
long g_calls = 0, g_fail = 0;

void SetXmmFloat(Ctx& c, int i, float v) {
  std::memset(c.xmm[i].b, 0, 16);
  std::memcpy(c.xmm[i].b, &v, 4);
}

void BeginScene(Ctx& c) {
  uint64_t pfx;
  std::memcpy(&pfx, recomp::g_guest_base + kPostEffectPtr, 8);
  if (pfx) {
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
    if (uint32_t(hr) != 0 && ++g_fail <= 3)
      std::fprintf(stderr, "[render_scale] SetRenderSceneViewportScale returned %08X\n", uint32_t(hr));
    if (g_calls == 1) std::fprintf(stderr, "[render_scale] first call %.2f -> %08X\n", g_scale, uint32_t(hr));
  }
  g_orig_begin(c);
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
  if (v.empty()) return;
  const float s = float(std::atof(v.c_str()));
  if (s > 1.0f && s <= 2.0f) {
    std::fprintf(stderr, "[render_scale] supersampling x%.2f (host window stays at base size)\n", s);
    return;
  }
  if (!(s >= 0.5f && s <= 1.0f)) {
    std::fprintf(stderr, "[render_scale] ignoring %s (accepted 0.5 to 2.0)\n", v.c_str());
    return;
  }
  if (s == 1.0f) return;
  g_scale = s;
  if (recomp::SetEntryHook(kBeginScene, BeginScene, &g_orig_begin))
    std::fprintf(stderr, "[render_scale] scene at %.2f of screen size\n", s);
  else
    std::fprintf(stderr, "[render_scale] cannot hook BeginPostEffectScene\n");
}

}  // namespace ffxii::render_scale
