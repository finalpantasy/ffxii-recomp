#include "screen_rate.h"

#include <cmath>
#include <cstdlib>
#include <cwchar>
#include <vector>

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#endif

namespace ffxii::screen_rate {
#if defined(_WIN32)
namespace {

struct Largest {
  HWND window = nullptr;
  long long area = 0;
};

BOOL CALLBACK Visit(HWND w, LPARAM p) {
  DWORD pid = 0;
  GetWindowThreadProcessId(w, &pid);
  RECT r;
  if (pid != GetCurrentProcessId() || !IsWindowVisible(w) || !GetWindowRect(w, &r)) return TRUE;
  Largest& best = *reinterpret_cast<Largest*>(p);
  const long long area = static_cast<long long>(r.right - r.left) * (r.bottom - r.top);
  if (area > best.area) best = {w, area};
  return TRUE;
}

// The exact rate (143.98 Hz as 143981 / 1000), which EnumDisplaySettings cuts to 143.
double ExactHz(const wchar_t* device) {
  UINT32 np = 0, nm = 0;
  if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &np, &nm) != ERROR_SUCCESS) return 0;
  std::vector<DISPLAYCONFIG_PATH_INFO> paths(np);
  std::vector<DISPLAYCONFIG_MODE_INFO> modes(nm);
  if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &np, paths.data(), &nm, modes.data(), nullptr) != ERROR_SUCCESS)
    return 0;
  for (UINT32 i = 0; i < np; i++) {
    DISPLAYCONFIG_SOURCE_DEVICE_NAME name{};
    name.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    name.header.size = sizeof name;
    name.header.adapterId = paths[i].sourceInfo.adapterId;
    name.header.id = paths[i].sourceInfo.id;
    if (DisplayConfigGetDeviceInfo(&name.header) != ERROR_SUCCESS) continue;
    const DISPLAYCONFIG_RATIONAL& r = paths[i].targetInfo.refreshRate;
    if (std::wcscmp(name.viewGdiDeviceName, device) == 0 && r.Denominator) return double(r.Numerator) / r.Denominator;
  }
  return 0;
}

}  // namespace

int RefreshHz() {
  if (const char* e = std::getenv("FFXII_SCREEN_RATE"); e && std::atoi(e) > 0) return std::atoi(e);
  Largest best;
  EnumWindows(Visit, reinterpret_cast<LPARAM>(&best));
  const HMONITOR m = best.window ? MonitorFromWindow(best.window, MONITOR_DEFAULTTOPRIMARY)
                                 : MonitorFromPoint(POINT{0, 0}, MONITOR_DEFAULTTOPRIMARY);
  MONITORINFOEXW info{};
  info.cbSize = sizeof info;
  if (!GetMonitorInfoW(m, &info)) return 0;
  if (const double hz = ExactHz(info.szDevice); hz > 1) return int(std::lround(hz));
  DEVMODEW mode{};
  mode.dmSize = sizeof mode;
  // 0 and 1 stand for the hardware's default rate.
  if (!EnumDisplaySettingsW(info.szDevice, ENUM_CURRENT_SETTINGS, &mode) || mode.dmDisplayFrequency <= 1) return 0;
  return int(mode.dmDisplayFrequency);
}
#else
int RefreshHz() {
  const char* e = std::getenv("FFXII_SCREEN_RATE");
  return e ? std::atoi(e) : 0;
}
#endif

}  // namespace ffxii::screen_rate
