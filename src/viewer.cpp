// In-engine model viewer (analysis/model-viewer.md).
//
// The field camera hands its camera block to 0x3829D0 every frame (rcx; the
// slot pointer is also stored at 0x20972F0 by 0x259820). The block holds the
// view matrix at +0x20 (row-vector, translation row at +0x50), the camera's
// world matrix at +0x60 (rows right, up, back, eye) and the look-at point at
// +0xA0, all with y up. Writing a look-at camera into the block at the entry
// of 0x3829D0 moves the rendered view, and the HP markers follow it.

#include "viewer.h"

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <string>

#include "hook_registry.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace recomp::hle {
extern int g_hide_ui;  // SwARc d3d11.cpp: -1 environment, 0 shown, 1 hidden
}
namespace recomp::ffxii {
uint64_t PlayerPosVa();  // probe.cpp
}

namespace ffxii::viewer {
namespace {

constexpr uint64_t kCameraApply = 0x3829D0;
constexpr float kPi = 3.14159265358979f;

struct State {
  bool on = false;
  float yaw = 180.0f, pitch = 8.0f, dist = 3.0f, height = 1.0f;
  uint64_t actor = 0;  // 0: the player
  bool point = false;
  float px = 0, py = 0, pz = 0;
} g;

recomp::GuestFn g_orig = nullptr;
bool g_installed = false;

uint8_t* Guest(uint64_t va) { return recomp::g_guest_base + va; }
float Rf(uint64_t va) {
  float f;
  std::memcpy(&f, Guest(va), 4);
  return f;
}
void W4(uint64_t va, float a, float b, float c, float d) {
  const float v[4] = {a, b, c, d};
  std::memcpy(Guest(va), v, 16);
}
bool Valid(uint64_t va) { return va >= 0x10000 && va < 0x100000000ull; }

bool Target(float& x, float& y, float& z) {
  if (g.point) {
    x = g.px, y = g.py, z = g.pz;
    return true;
  }
  const uint64_t p = g.actor ? g.actor + 0xB0 : recomp::ffxii::PlayerPosVa();
  if (!Valid(p)) return false;
  x = Rf(p), y = Rf(p + 4), z = Rf(p + 8);
  return std::isfinite(x) && std::isfinite(y) && std::isfinite(z);
}

void Norm(float& x, float& y, float& z) {
  const float l = std::sqrt(x * x + y * y + z * z);
  if (l > 1e-6f) x /= l, y /= l, z /= l;
}

void Apply(uint64_t s) {
  float tx, ty, tz;
  if (!Valid(s) || !Target(tx, ty, tz)) return;
  ty += g.height;
  const float yw = g.yaw * kPi / 180.0f, pt = g.pitch * kPi / 180.0f;
  const float ex = tx + g.dist * std::cos(pt) * std::sin(yw);
  const float ey = ty + g.dist * std::sin(pt);
  const float ez = tz - g.dist * std::cos(pt) * std::cos(yw);
  float bx = ex - tx, by = ey - ty, bz = ez - tz;  // back = eye - target
  Norm(bx, by, bz);
  float rx = bz, ry = 0, rz = -bx;  // right = up(0,1,0) x back
  Norm(rx, ry, rz);
  const float ux = by * rz - bz * ry, uy = bz * rx - bx * rz, uz = bx * ry - by * rx;
  W4(s + 0x60, rx, ry, rz, 0);
  W4(s + 0x70, ux, uy, uz, 0);
  W4(s + 0x80, bx, by, bz, 0);
  W4(s + 0x90, ex, ey, ez, 1);
  W4(s + 0x20, rx, ux, bx, 0);
  W4(s + 0x30, ry, uy, by, 0);
  W4(s + 0x40, rz, uz, bz, 0);
  W4(s + 0x50, -(ex * rx + ey * ry + ez * rz), -(ex * ux + ey * uy + ez * uz),
     -(ex * bx + ey * by + ez * bz), 1);
  W4(s + 0xA0, tx, ty, tz, 1);
}

void CameraApply(recomp::Ctx& c) {
  if (g.on) Apply(c.rcx);
  g_orig(c);
}

std::string StateLine() {
  char b[256];
  float x = 0, y = 0, z = 0;
  const bool t = Target(x, y, z);
  std::snprintf(b, sizeof b,
                "viewer %s yaw %.1f pitch %.1f dist %.2f height %.2f target %s (%.2f %.2f %.2f) hud %s\n",
                g.on ? "on" : "off", g.yaw, g.pitch, g.dist, g.height,
                g.point ? "point" : g.actor ? "actor" : "player", t ? x : 0.0f, t ? y : 0.0f,
                t ? z : 0.0f, recomp::hle::g_hide_ui == 1 ? "hidden" : "shown");
  return b;
}

bool ParseFloat(const std::string& s, float& out) {
  char* end = nullptr;
  const float v = std::strtof(s.c_str(), &end);
  if (end == s.c_str() || *end || !std::isfinite(v)) return false;
  out = v;
  return true;
}

}  // namespace

std::string Command(const std::string& args, bool& ok) {
  ok = true;
  std::istringstream in(args);
  std::string verb;
  in >> verb;
  if (verb == "on" || verb == "off") {
    if (verb == "on" && !g_installed) {
      g_installed = ::ffxii::hooks::Install(kCameraApply, CameraApply, &g_orig, "viewer");
      if (!g_installed) {
        ok = false;
        return "could not hook the camera (0x3829D0)\n";
      }
    }
    g.on = verb == "on";
    return StateLine();
  }
  if (verb == "set") {
    std::string kv;
    while (in >> kv) {
      const size_t eq = kv.find('=');
      float v;
      if (eq == std::string::npos || !ParseFloat(kv.substr(eq + 1), v)) {
        ok = false;
        return "set takes key=value pairs: yaw pitch dist height\n";
      }
      const std::string k = kv.substr(0, eq);
      if (k == "yaw") g.yaw = std::fmod(v, 360.0f);
      else if (k == "pitch") g.pitch = v < -89 ? -89 : v > 89 ? 89 : v;
      else if (k == "dist") g.dist = v < 0.3f ? 0.3f : v > 200 ? 200 : v;
      else if (k == "height") g.height = v;
      else {
        ok = false;
        return "unknown key " + k + " (yaw pitch dist height)\n";
      }
    }
    return StateLine();
  }
  if (verb == "target") {
    std::string t;
    in >> t;
    if (t.empty() || t == "player") {
      g.actor = 0, g.point = false;
    } else if (t.find(',') != std::string::npos) {
      float v[3];
      std::istringstream ts(t);
      std::string part;
      int n = 0;
      while (n < 3 && std::getline(ts, part, ',') && ParseFloat(part, v[n])) n++;
      if (n != 3) {
        ok = false;
        return "target x,y,z needs three numbers\n";
      }
      g.point = true, g.px = v[0], g.py = v[1], g.pz = v[2];
    } else {
      const uint64_t a = std::strtoull(t.c_str(), nullptr, 16);
      if (!Valid(a + 0xB0)) {
        ok = false;
        return "target takes player, an actor address (hex) or x,y,z\n";
      }
      g.actor = a, g.point = false;
    }
    return StateLine();
  }
  if (verb == "hud") {
    std::string v;
    in >> v;
    if (v != "on" && v != "off") {
      ok = false;
      return "hud on|off\n";
    }
    recomp::hle::g_hide_ui = v == "off" ? 1 : 0;
    return StateLine();
  }
  if (verb.empty() || verb == "state") return StateLine();
  ok = false;
  return "view on|off | set yaw= pitch= dist= height= | target player|<actor>|x,y,z | hud on|off | state\n";
}

}  // namespace ffxii::viewer
