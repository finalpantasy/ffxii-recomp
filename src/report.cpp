// See report.h. Windows only; the text helpers are in report_text.cpp.
#include "report.h"

#ifdef _WIN32

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iterator>
#include <vector>

#include "config_rows.h"
#include "runtime/platform.h"
#include "safe_write.h"
#include "support.h"

#include <windows.h>
#include <dxgi.h>
#include <shellapi.h>

namespace fs = std::filesystem;

namespace ffxii::report {
namespace {

std::string Utf8(const wchar_t* w) {
  const int n = WideCharToMultiByte(CP_UTF8, 0, w, -1, nullptr, 0, nullptr, nullptr);
  std::string s(n > 0 ? size_t(n) : 1, 0);
  if (n > 0) WideCharToMultiByte(CP_UTF8, 0, w, -1, s.data(), n, nullptr, nullptr);
  s.pop_back();
  return s;
}

std::string ReadAll(const fs::path& p) {
  std::ifstream in(p, std::ios::binary);
  return std::string(std::istreambuf_iterator<char>(in), {});
}

void Section(std::string& out, const std::string& title, const std::string& body) {
  out += "\n===== " + title + " =====\n" + (body.empty() ? "(none)\n" : body);
  if (out.back() != '\n') out += '\n';
}

std::string Pc() {
  std::string out;
  char line[512];
  IDXGIFactory1* factory = nullptr;
  if (SUCCEEDED(CreateDXGIFactory1(__uuidof(IDXGIFactory1), reinterpret_cast<void**>(&factory)))) {
    IDXGIAdapter1* a = nullptr;
    for (UINT i = 0; factory->EnumAdapters1(i, &a) == S_OK; i++) {
      DXGI_ADAPTER_DESC1 d{};
      a->GetDesc1(&d);
      LARGE_INTEGER v{};
      a->CheckInterfaceSupport(__uuidof(IDXGIDevice), &v);
      std::snprintf(line, sizeof line, "Graphics %u: %s, %llu MB, vendor %04X device %04X, driver %u.%u.%u.%u%s\n", i,
                    Utf8(d.Description).c_str(), static_cast<unsigned long long>(d.DedicatedVideoMemory >> 20),
                    d.VendorId, d.DeviceId, HIWORD(v.HighPart), LOWORD(v.HighPart), HIWORD(v.LowPart),
                    LOWORD(v.LowPart), d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE ? " (software)" : "");
      out += line;
      a->Release();
    }
    factory->Release();
  }
  DISPLAY_DEVICEW dd{};
  dd.cb = sizeof dd;
  for (DWORD i = 0; EnumDisplayDevicesW(nullptr, i, &dd, 0); i++) {
    DEVMODEW m{};
    m.dmSize = sizeof m;
    if (!(dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) || !EnumDisplaySettingsW(dd.DeviceName, ENUM_CURRENT_SETTINGS, &m))
      continue;
    std::snprintf(line, sizeof line, "Screen: %lux%lu at %lu Hz%s\n", m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency,
                  dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE ? " (main)" : "");
    out += line;
  }
  SYSTEM_POWER_STATUS power{};
  if (GetSystemPowerStatus(&power) && power.BatteryFlag != 128)
    out += power.ACLineStatus == 0 ? "Laptop, on battery\n" : "Laptop, plugged in\n";
  ULARGE_INTEGER room{};
  if (GetDiskFreeSpaceExW(fs::u8path(recomp::platform::ExeDir()).c_str(), &room, nullptr, nullptr))
    out += "Free disk space: " + std::to_string(room.QuadPart >> 30) + " GB\n";
  return out;
}

std::string WithoutNames(std::string text) {
  wchar_t w[MAX_PATH * 4];
  const auto env = [&](const wchar_t* key) {
    const DWORD n = GetEnvironmentVariableW(key, w, DWORD(std::size(w)));
    return n && n < std::size(w) ? Utf8(w) : std::string();
  };
  const std::string home = env(L"USERPROFILE"), user = env(L"USERNAME"), pc = env(L"COMPUTERNAME");
  text = Replace(std::move(text), home, "<home>");
  if (user.size() > 1) text = Replace(std::move(text), user, "<user>", true);
  // The profile folder can carry another name than the account.
  const std::string folder = home.substr(home.find_last_of("\\/") + 1);
  if (folder.size() > 1) text = Replace(std::move(text), folder, "<user>", true);
  if (pc.size() > 1) text = Replace(std::move(text), pc, "<pc>", true);
  return text;
}

}  // namespace

fs::path Save(const std::string& file) {
  const fs::path dir = fs::u8path(recomp::platform::ExeDir());
  const char* x = std::getenv("XDG_DATA_HOME");  // as recomp::DataDir, which needs the running game
  const std::string data = x && *x ? std::string(x) + "/ffxii" : recomp::platform::ExeDir() + "/data/ffxii";
  const fs::path saves = fs::u8path(config_rows::SaveFolder(data));

  std::string out = "FFXII Recomp report. Attach this file to an issue at github.com/finalpantasy/ffxii-recomp.\n"
                    "Your Windows user name, PC name and user folder were taken out. Read it before you share it.\n";
  Section(out, "PC", support::SystemLine() + "\n" + Pc());
  Section(out, "ffxii_recomp.ini", ReadAll(dir / "ffxii_recomp.ini"));
  Section(out, "GameSetting.ini", ReadAll(saves / "GameSetting.ini"));
  const char* mods = std::getenv("FFXII_MODS_DIR");
  const fs::path root = fs::u8path(mods && *mods ? std::string(mods) : recomp::platform::ExeDir() + "/mods");
  Section(out, "mods-report.txt", Trim(ReadAll(root / "mods-report.txt"), 32 << 10, 0));

  std::error_code ec;
  std::vector<std::pair<fs::file_time_type, fs::path>> crashes;
  for (const auto& f : fs::directory_iterator(fs::u8path(data) / "crashes", ec)) {
    std::error_code e;
    if (f.is_regular_file(e) && f.path().extension() == ".txt") crashes.emplace_back(f.last_write_time(e), f.path());
  }
  std::sort(crashes.rbegin(), crashes.rend());
  for (size_t i = 0; i < crashes.size() && i < 3; i++)
    Section(out, "crash report " + crashes[i].second.filename().string(),
            Trim(ReadAll(crashes[i].second), 48 << 10, 16 << 10));
  Section(out, "ffxii_recomp.log (this run)", Trim(ReadAll(dir / "ffxii_recomp.log"), 64 << 10, 192 << 10));
  Section(out, "ffxii_recomp.old.log (the run before)", Trim(ReadAll(dir / "ffxii_recomp.old.log"), 64 << 10, 192 << 10));
  out = WithoutNames(std::move(out));

  fs::path to = fs::u8path(file);
  if (file.empty()) {
    SYSTEMTIME t;
    GetLocalTime(&t);
    char name[64];
    std::snprintf(name, sizeof name, "ffxii_report-%04u%02u%02u-%02u%02u%02u.txt", t.wYear, t.wMonth, t.wDay, t.wHour,
                  t.wMinute, t.wSecond);
    to = dir / name;
  }
  if (!ffxii::WriteFileSafely(to, out)) return {};
  std::fprintf(stderr, "[report] saved %s\n", to.string().c_str());
  return to;
}

void Show(const fs::path& file) {
  const std::wstring args = L"/select,\"" + fs::path(file).make_preferred().wstring() + L"\"";
  ShellExecuteW(nullptr, L"open", L"explorer.exe", args.c_str(), nullptr, SW_SHOWNORMAL);
}

}  // namespace ffxii::report

#else

namespace ffxii::report {
std::filesystem::path Save(const std::string&) { return {}; }
void Show(const std::filesystem::path&) {}
}  // namespace ffxii::report

#endif
