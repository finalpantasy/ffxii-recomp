// The launcher window (src/launcher.h): Dear ImGui on the Win32 and Direct3D 11 backends.
// Game options go to GameSetting.ini in the save folder (the game reads them at start),
// recomp options to ffxii_recomp.ini beside the exe; both are the files the in-game
// Config rows use, so the launcher and the menus always agree.
#include "launcher.h"

#ifdef _WIN32

#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <d3d11.h>
#include <dwmapi.h>
#include <shellapi.h>
#include <shobjidl.h>
#include <wincodec.h>

#include <algorithm>
#include <cctype>
#include <cfloat>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <map>
#include <sstream>
#include <unordered_set>
#include <vector>

#include "audio_options.h"
#include "button_icons.h"
#include "config_rows.h"
#include "extra_jobs.h"
#include "fps_menu.h"
#include "first_run/code_module.h"
#include "first_run/first_run.h"
#include "render_fx.h"
#include "imgui.h"
#include "imgui_internal.h"
#include "imgui_impl_dx11.h"
#include "imgui_impl_win32.h"
#include "mod_index.h"
#include "runtime/platform.h"
#include "safe_write.h"
#include "report.h"
#include "screen_rate.h"
#include "support.h"

extern IMGUI_IMPL_API LRESULT ImGui_ImplWin32_WndProcHandler(HWND, UINT, WPARAM, LPARAM);

namespace ffxii::launcher {
namespace {

namespace fs = std::filesystem;

std::wstring Wide(const std::string& s) {
  if (s.empty()) return {};
  const int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), int(s.size()), nullptr, 0);
  std::wstring w(n, L'\0');
  MultiByteToWideChar(CP_UTF8, 0, s.data(), int(s.size()), w.data(), n);
  return w;
}

std::string Utf8(const std::wstring& w) {
  if (w.empty()) return {};
  const int n = WideCharToMultiByte(CP_UTF8, 0, w.data(), int(w.size()), nullptr, 0, nullptr, nullptr);
  std::string s(n, '\0');
  WideCharToMultiByte(CP_UTF8, 0, w.data(), int(w.size()), s.data(), n, nullptr, nullptr);
  return s;
}

std::string U8(const fs::path& p) {
  const std::u8string s = p.u8string();
  return std::string(s.begin(), s.end());
}

std::string ReadText(const fs::path& p) {
  std::ifstream in(p, std::ios::binary);
  std::ostringstream ss;
  ss << in.rdbuf();
  return ss.str();
}

std::string RegString(HKEY root, const wchar_t* key, const wchar_t* value) {
  wchar_t buf[1024];
  DWORD size = sizeof buf;
  if (RegGetValueW(root, key, value, RRF_RT_REG_SZ, nullptr, buf, &size) != ERROR_SUCCESS) return {};
  return Utf8(buf);
}

// Steam libraries (registry, libraryfolders.vdf) holding app 595520.
std::vector<std::string> FindSteamGames() {
  std::vector<fs::path> libs;
  for (const std::string& s : {RegString(HKEY_CURRENT_USER, L"Software\\Valve\\Steam", L"SteamPath"),
                               RegString(HKEY_LOCAL_MACHINE, L"SOFTWARE\\WOW6432Node\\Valve\\Steam", L"InstallPath"),
                               RegString(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Valve\\Steam", L"InstallPath")})
    if (!s.empty()) libs.push_back(fs::u8path(s));
  libs.push_back(L"C:\\Program Files (x86)\\Steam");
  const std::vector<fs::path> roots = libs;
  for (const fs::path& steam : roots) {
    std::istringstream in(ReadText(steam / "steamapps" / "libraryfolders.vdf"));
    std::string line;
    while (std::getline(in, line)) {
      const size_t k = line.find("\"path\"");
      if (k == std::string::npos) continue;
      const size_t a = line.find('"', k + 6), b = line.rfind('"');
      if (a == std::string::npos || b <= a) continue;
      std::string v = line.substr(a + 1, b - a - 1), un;
      for (size_t i = 0; i < v.size(); i++) {
        if (v[i] == '\\' && i + 1 < v.size()) i++;
        un += v[i];
      }
      libs.push_back(fs::u8path(un));
    }
  }
  std::vector<std::string> found;
  for (const fs::path& lib : libs) {
    fs::path dir = lib / "steamapps" / "common" / "FINAL FANTASY XII THE ZODIAC AGE";
    std::istringstream acf(ReadText(lib / "steamapps" / "appmanifest_595520.acf"));
    std::string line;
    while (std::getline(acf, line)) {
      const size_t k = line.find("\"installdir\"");
      if (k == std::string::npos) continue;
      const size_t a = line.find('"', k + 12), b = line.rfind('"');
      if (a != std::string::npos && b > a) dir = lib / "steamapps" / "common" / fs::u8path(line.substr(a + 1, b - a - 1));
    }
    std::error_code ec;
    const std::string d = U8(fs::weakly_canonical(dir, ec));
    if (IsGameDir(d) && std::find(found.begin(), found.end(), d) == found.end()) found.push_back(d);
  }
  return found;
}

std::string DataDir() {
  if (const char* x = std::getenv("XDG_DATA_HOME"); x && *x) return std::string(x) + "/ffxii";
  return recomp::platform::ExeDir() + "/data/ffxii";
}

// GameSetting.ini: Key=Value lines, kept in order; unknown keys survive a save.
struct KvFile {
  fs::path path;
  std::vector<std::pair<std::string, std::string>> rows;
  bool unreadable = false;  // there, but it could not be opened: Save would lose the rest
  void Load(const fs::path& p) {
    path = p;
    std::string text, line;
    unreadable = !ffxii::ReadForRewrite(p, text);
    std::istringstream in(text);
    while (std::getline(in, line)) {
      if (!line.empty() && line.back() == '\r') line.pop_back();
      const size_t eq = line.find('=');
      if (eq == std::string::npos) continue;
      rows.push_back({line.substr(0, eq), line.substr(eq + 1)});
    }
  }
  std::string Get(const std::string& k, const std::string& def) const {
    for (auto& r : rows)
      if (r.first == k) return r.second;
    return def;
  }
  void Set(const std::string& k, const std::string& v) {
    for (auto& r : rows)
      if (r.first == k) return void(r.second = v);
    rows.push_back({k, v});
  }
  bool Save() const {
    if (unreadable) return false;
    std::error_code ec;
    fs::create_directories(path.parent_path(), ec);
    std::string text;
    for (auto& r : rows) text += r.first + '=' + r.second + "\r\n";
    return ffxii::WriteFileSafely(path, text);
  }
};

template <size_t N>
int IndexOf(const char* const (&items)[N], const std::string& v, int def) {
  for (size_t i = 0; i < N; i++)
    if (v == items[i]) return int(i);
  return def;
}

constexpr const char* kLangKeys[] = {"en", "jp", "fr", "de", "it", "es", "kr", "ch", "cn"};
constexpr const char* kLangNames[] = {"English", "Japanese", "French", "German", "Italian",
                                      "Spanish", "Korean", "Chinese (Traditional)", "Chinese (Simplified)"};
constexpr const char* kModeKeys[] = {"SM_BORDERLESS", "SM_FULLSCREEN", "SM_WINDOW"};
constexpr const char* kModeNames[] = {"Borderless window", "Fullscreen", "Window"};
constexpr int kRates[] = {fps_menu::kMatchScreen, 30, 60, 90, 120, 144, 165, 240};
constexpr const char* kRateNames[] = {"Auto", "30", "60", "90", "120", "144", "165", "240"};
constexpr const char* kVsyncKeys[] = {"Off", "On", "Adaptive"};
constexpr const char* kAnisoKeys[] = {"1", "2", "4", "8", "16"};
constexpr const char* kAnisoNames[] = {"Off", "2x", "4x", "8x", "16x"};
constexpr const char* kDofNames[] = {"Off", "Scenes", "Subtle", "On"};
constexpr const char* kShadowNames[] = {"Minimum", "Low", "Medium", "High", "Maximum"};
// ShadowSharpness values 0-3 in menu order Soft, Original, Sharp, Hard.
constexpr int kSharpOrder[] = {3, 0, 1, 2};
constexpr const char* kSharpNames[] = {"Soft", "Original", "Sharp", "Hard"};
constexpr const char* kMsaaKeys[] = {"Off", "MSAA2X", "MSAA4X", "MSAA8X"};
constexpr const char* kMsaaNames[] = {"Off", "2x", "4x", "8x"};
constexpr const char* kPostAaKeys[] = {"FXAA", "SMAA_1x"};
constexpr const char* kHdaoKeys[] = {"Off", "HalfResolution", "FullResolution"};
constexpr const char* kDecideKeys[] = {"Circle", "Cross"};
constexpr const char* kIconNames[] = {"Xbox", "PlayStation", "Nintendo"};
constexpr const char* kSpeakerLabels[] = {"Auto", "Stereo", "5.1", "7.1", "Headphones"};

struct Options {
  KvFile gs;
  std::vector<std::pair<int, int>> modes;
  int other_rate = 0;  // a saved rate the buttons do not offer, kept until one is picked
  int screen_hz = 0;
  int mode = 0, res = 0, rate = 1, vsync = 1, lang = 0, brightness = 50;
  int aniso = 2, shadow = 2, sharp = 1, msaa = 2, postaa = 1, hdao = 1, renderer = 0, decide = 0;
  int dof = 3;  // 0 off, 1 story scenes, 2 subtle, 3 on
  bool glare = true, soft_particles = true, self_shadow = true, water_high = true;
  bool camera_revise = true;
  float render_scale = 1.0f, sharpen = 0.0f, fov = 1.0f;
  int fx[render_fx::kCount] = {};
  bool cinema_bars = true;
  bool hd_text = false;
  int battery = 0;  // 0 auto, 1 on, 2 off
  bool interp = false, overlay = false, card = false, quick = false, show_launcher = true;
  int icons = 0;  // ffxii::button_icons::Set
  int speakers = 0;  // ffxii::audio_options::Speakers
  bool night_mode = false;
  int keys = 1;  // 1 recommended, 0 original, -1 own
  std::string game_dir;
  std::vector<mods::ModInfo> mod_list;
  std::unordered_set<std::string> mods_off;
  std::string mods_root;
  std::vector<mods::Conflict> conflicts;
  bool mods_off_read = false;
};

float IniFloat(const std::string& key, float def) {
  const std::string v = config_rows::IniValue(key);
  return v.empty() ? def : float(std::atof(v.c_str()));
}

std::string Num(double v) {
  char buf[32];
  std::snprintf(buf, sizeof buf, "%g", v);
  return buf;
}

void LoadMods(Options& o, bool rescan = true) {
  const char* dir = std::getenv("FFXII_MODS_DIR");
  o.mods_root = mods::ResolveRoot(dir ? dir : "", recomp::platform::ExeDir(), o.game_dir);
  (void)rescan;
  if (!o.mods_off_read) o.mods_off = mods::ParseIdList(config_rows::IniValue(mods::DisabledKey(mods::Profile()))), o.mods_off_read = true;
  const mods::Index index = mods::Build(o.mods_root, o.mods_off);
  o.mod_list = index.mods;
  o.conflicts = index.conflicts;
}

void Load(Options& o) {
  const std::string save = config_rows::SaveFolder(DataDir());
  o.gs.Load(fs::u8path(save + "/GameSetting.ini"));
  DEVMODEW dm{};
  dm.dmSize = sizeof dm;
  int desk_w = 1920, desk_h = 1080;
  if (EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &dm)) desk_w = dm.dmPelsWidth, desk_h = dm.dmPelsHeight;
  for (DWORD i = 0; EnumDisplaySettingsW(nullptr, i, &dm); i++)
    if (dm.dmPelsWidth >= 800 && dm.dmBitsPerPel == 32) {
      const std::pair<int, int> m{int(dm.dmPelsWidth), int(dm.dmPelsHeight)};
      if (std::find(o.modes.begin(), o.modes.end(), m) == o.modes.end()) o.modes.push_back(m);
    }
  if (o.modes.empty()) o.modes.push_back({desk_w, desk_h});
  std::sort(o.modes.begin(), o.modes.end(), [](auto& a, auto& b) { return a.first * a.second > b.first * b.second; });
  const std::string res = o.gs.Get("Resolution", std::to_string(desk_w) + "*" + std::to_string(desk_h));
  int rw = desk_w, rh = desk_h;
  std::sscanf(res.c_str(), "%d*%d", &rw, &rh);
  if (std::find(o.modes.begin(), o.modes.end(), std::pair{rw, rh}) == o.modes.end()) o.modes.push_back({rw, rh});
  o.res = int(std::find(o.modes.begin(), o.modes.end(), std::pair{rw, rh}) - o.modes.begin());

  o.mode = IndexOf(kModeKeys, o.gs.Get("ScreenMode", "SM_BORDERLESS"), 0);
  o.vsync = IndexOf(kVsyncKeys, o.gs.Get("VSync", "On"), 1);
  o.lang = IndexOf(kLangKeys, o.gs.Get("Language", "en"), 0);
  o.brightness = std::atoi(o.gs.Get("Brightness", "50").c_str());
  o.aniso = IndexOf(kAnisoKeys, o.gs.Get("Anisotropic", "4"), 2);
  o.msaa = IndexOf(kMsaaKeys, o.gs.Get("MSAA", "MSAA4X"), 2);
  o.postaa = config_rows::IniValue("TemporalAA") == "1" ? 2 : IndexOf(kPostAaKeys, o.gs.Get("PostAA", "SMAA_1x"), 1);
  o.hdao = IndexOf(kHdaoKeys, o.gs.Get("HDAO", "HalfResolution"), 1);
  o.decide = IndexOf(kDecideKeys, o.gs.Get("DecideButton", "Circle"), 0);
  {
    const std::string m = config_rows::IniValue("DepthOfField");
    o.dof = o.gs.Get("DepthofField", "On") != "On" ? 0 : m == "story" ? 1 : m == "subtle" ? 2 : 3;
  }
  o.glare = o.gs.Get("Glare", "On") == "On";
  o.soft_particles = o.gs.Get("SoftParticle", "On") == "On";
  o.self_shadow = o.gs.Get("CharacterSelfShadow", "On") == "On";
  o.water_high = o.gs.Get("WaterQuality", "High") == "High";
  o.camera_revise = o.gs.Get("CameraRevise", "On") == "On";
  const std::string sh = o.gs.Get("Shadow", "Medium");
  const float scale = IniFloat("ShadowScale", 1.0f);
  o.shadow = sh == "Low" ? (scale < 1.0f ? 0 : 1) : sh == "High" ? (scale > 1.0f ? 4 : 3) : 2;

  int rate = fps_menu::SavedChoice();
  if (!rate) rate = fps_menu::kMatchScreen;
  if (o.gs.Get("FrameLimit", "60") == "30") rate = 30;
  o.rate = -1;  // none lit for a saved rate without a button
  o.other_rate = rate;
  for (int i = 0; i < int(std::size(kRates)); i++)
    if (kRates[i] == rate) o.rate = i, o.other_rate = 0;
  o.screen_hz = screen_rate::RefreshHz();

  o.renderer = config_rows::IniValue("Renderer") == "vulkan" ? 1 : 0;
  o.render_scale = IniFloat("RenderScale", 1.0f);
  o.sharpen = IniFloat("Sharpen", 0.0f);
  o.fov = IniFloat("FieldOfView", 1.0f);
  for (int i = 0; i < render_fx::kCount; i++) o.fx[i] = render_fx::Value(i);
  o.hd_text = config_rows::IniValue("HdText") == "1";
  { const std::string b = config_rows::IniValue("BatterySaver"); o.battery = b == "on" ? 1 : b == "off" ? 2 : 0; }
  const int ss = std::atoi(config_rows::IniValue("ShadowSharpness").c_str());
  for (int i = 0; i < 4; i++)
    if (kSharpOrder[i] == ss) o.sharp = i;
  o.interp = config_rows::IniValue("Interpolation") == "1";
  o.overlay = config_rows::IniValue("FpsOverlay") == "1";
  o.cinema_bars = config_rows::IniValue("CinemaBars") != "0";
  o.card = config_rows::IniValue("ControlsCard") == "1";
  o.icons = std::max(0, ffxii::button_icons::FromName(config_rows::IniValue("ButtonIcons").c_str()));
  o.speakers = std::max(0, ffxii::audio_options::FromName(config_rows::IniValue("Speakers").c_str()));
  o.night_mode = config_rows::IniValue("NightMode") == "1";
  o.quick = config_rows::IniValue("QuickStart") == "1";
  o.show_launcher = config_rows::IniValue("Launcher") != "0";
  o.keys = config_rows::KeyLayout(DataDir());
  LoadMods(o);
}

void Save(Options& o) {
  KvFile& g = o.gs;
  const auto [w, h] = o.modes[o.res];
  const std::string res = std::to_string(w) + "*" + std::to_string(h);
  g.Set("Language", kLangKeys[o.lang]);
  g.Set("Resolution", res);
  g.Set("WindowSize", res);
  g.Set("ScreenMode", kModeKeys[o.mode]);
  g.Set("Brightness", std::to_string(o.brightness));
  g.Set("VSync", kVsyncKeys[o.vsync]);
  // The settings the game's Graphical Quality presets cover.
  static constexpr const char* kPreset[] = {"Anisotropic", "Shadow", "MSAA", "PostAA", "HDAO", "DepthofField",
                                            "Glare", "SoftParticle", "CharacterSelfShadow", "WaterQuality"};
  std::vector<std::string> before;
  for (const char* k : kPreset) before.push_back(g.Get(k, ""));
  g.Set("Anisotropic", kAnisoKeys[o.aniso]);
  g.Set("Shadow", o.shadow <= 1 ? "Low" : o.shadow == 2 ? "Medium" : "High");
  g.Set("MSAA", kMsaaKeys[o.msaa]);
  g.Set("PostAA", kPostAaKeys[std::min(o.postaa, 1)]);
  config_rows::SetIniValue("TemporalAA", o.postaa == 2 ? "1" : "0");  // the game stays on SMAA
  g.Set("HDAO", kHdaoKeys[o.hdao]);
  g.Set("DepthofField", o.dof ? "On" : "Off");
  config_rows::SetIniValue("DepthOfField", o.dof == 0 ? "off" : o.dof == 1 ? "story" : o.dof == 2 ? "subtle" : "on");
  g.Set("Glare", o.glare ? "On" : "Off");
  g.Set("SoftParticle", o.soft_particles ? "On" : "Off");
  g.Set("CharacterSelfShadow", o.self_shadow ? "On" : "Off");
  g.Set("WaterQuality", o.water_high ? "High" : "Low");
  g.Set("CameraRevise", o.camera_revise ? "On" : "Off");
  g.Set("DecideButton", kDecideKeys[o.decide]);
  const int rate = o.other_rate ? o.other_rate : kRates[o.rate];
  g.Set("FrameLimit", rate == 30 ? "30" : "60");
  // Single settings change the preset row to Custom in game; do the same here.
  for (size_t i = 0; i < std::size(kPreset); i++)
    if (g.Get(kPreset[i], "") != before[i]) g.Set("Quality", "VQ_CUSTOM");
  if (!g.Save()) std::fprintf(stderr, "[launcher] cannot write %s\n", U8(g.path).c_str());

  using config_rows::SetIniValue;
  SetIniValue("FrameRate", rate == fps_menu::kMatchScreen ? fps_menu::kMatchName : std::to_string(rate));
  SetIniValue("ShadowScale", o.shadow == 0 ? "0.5" : o.shadow == 4 ? "2" : "1");
  SetIniValue("ShadowSharpness", std::to_string(kSharpOrder[o.sharp]));
  SetIniValue("Renderer", o.renderer ? "vulkan" : "d3d11");
  SetIniValue("RenderScale", Num(o.render_scale));
  SetIniValue("Sharpen", Num(o.sharpen));
  SetIniValue("FieldOfView", Num(o.fov));
  for (int i = 0; i < render_fx::kCount; i++) SetIniValue(render_fx::At(i).key, std::to_string(o.fx[i]));
  SetIniValue("HdText", o.hd_text ? "1" : "0");
  SetIniValue("BatterySaver", o.battery == 1 ? "on" : o.battery == 2 ? "off" : "auto");
  SetIniValue("Interpolation", o.interp ? "1" : "0");
  SetIniValue("FpsOverlay", o.overlay ? "1" : "0");
  SetIniValue("CinemaBars", o.cinema_bars ? "1" : "0");
  SetIniValue("ControlsCard", o.card ? "1" : "0");
  SetIniValue("ButtonIcons", ffxii::button_icons::Name(o.icons));
  SetIniValue("Speakers", ffxii::audio_options::kSpeakerNames[o.speakers]);
  SetIniValue("NightMode", o.night_mode ? "1" : "0");
  SetIniValue("QuickStart", o.quick ? "1" : "0");
  SetIniValue("Launcher", o.show_launcher ? "1" : "0");
  if (IsGameDir(o.game_dir)) SetIniValue("GameDir", o.game_dir);
  std::string off;
  for (const std::string& id : o.mods_off) off += (off.empty() ? "" : ",") + id;
  SetIniValue(mods::DisabledKey(mods::Profile()), off);
  if (o.keys >= 0) config_rows::SetKeyLayout(DataDir(), o.keys == 1);
}

std::string PickFolder(HWND owner, const std::string& start) {
  std::string out;
  IFileOpenDialog* dlg = nullptr;
  if (FAILED(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_IFileOpenDialog,
                              reinterpret_cast<void**>(&dlg))))
    return out;
  DWORD opts = 0;
  dlg->GetOptions(&opts);
  dlg->SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
  dlg->SetTitle(L"Choose the FINAL FANTASY XII THE ZODIAC AGE folder");
  IShellItem* folder = nullptr;
  if (!start.empty() && SUCCEEDED(SHCreateItemFromParsingName(Wide(start).c_str(), nullptr, IID_IShellItem,
                                                               reinterpret_cast<void**>(&folder)))) {
    dlg->SetFolder(folder);
    folder->Release();
  }
  if (SUCCEEDED(dlg->Show(owner))) {
    IShellItem* item = nullptr;
    if (SUCCEEDED(dlg->GetResult(&item))) {
      PWSTR p = nullptr;
      if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &p))) {
        out = Utf8(p);
        CoTaskMemFree(p);
      }
      item->Release();
    }
  }
  dlg->Release();
  return out;
}

// A picked x64 folder, exe or Steam library folder leads to the install folder.
std::string NormalizeGameDir(const std::string& picked) {
  fs::path p = fs::u8path(picked);
  std::error_code ec;
  if (fs::is_regular_file(p, ec)) p = p.parent_path();
  if (p.filename() == "x64") p = p.parent_path();
  if (!IsGameDir(U8(p)))
    for (const fs::path& c : {p / "steamapps" / "common" / "FINAL FANTASY XII THE ZODIAC AGE",
                              p / "common" / "FINAL FANTASY XII THE ZODIAC AGE", p / "FINAL FANTASY XII THE ZODIAC AGE"})
      if (IsGameDir(U8(c))) return U8(c);
  return U8(p);
}

// --- Direct3D 11 and the window ---

ID3D11Device* g_dev = nullptr;
ID3D11DeviceContext* g_ctx = nullptr;
IDXGISwapChain* g_swap = nullptr;
ID3D11RenderTargetView* g_rtv = nullptr;
UINT g_resize_w = 0, g_resize_h = 0;

void MakeRtv() {
  ID3D11Texture2D* back = nullptr;
  g_swap->GetBuffer(0, IID_PPV_ARGS(&back));
  if (back) {
    g_dev->CreateRenderTargetView(back, nullptr, &g_rtv);
    back->Release();
  }
}

bool InitD3d(HWND hwnd) {
  HMODULE d3d = LoadLibraryW(L"d3d11.dll");
  if (!d3d) return false;
  auto create = reinterpret_cast<PFN_D3D11_CREATE_DEVICE_AND_SWAP_CHAIN>(
      reinterpret_cast<void*>(GetProcAddress(d3d, "D3D11CreateDeviceAndSwapChain")));
  if (!create) return false;
  DXGI_SWAP_CHAIN_DESC sd{};
  sd.BufferCount = 2;
  sd.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
  sd.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
  sd.OutputWindow = hwnd;
  sd.SampleDesc.Count = 1;
  sd.Windowed = TRUE;
  sd.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
  const D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0};
  D3D_FEATURE_LEVEL got;
  HRESULT hr = create(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, levels, 2, D3D11_SDK_VERSION, &sd, &g_swap,
                      &g_dev, &got, &g_ctx);
  if (FAILED(hr))
    hr = create(nullptr, D3D_DRIVER_TYPE_WARP, nullptr, 0, levels, 2, D3D11_SDK_VERSION, &sd, &g_swap, &g_dev,
                &got, &g_ctx);
  if (FAILED(hr)) return false;
  MakeRtv();
  return true;
}

void ShutdownD3d() {
  if (g_rtv) g_rtv->Release(), g_rtv = nullptr;
  if (g_swap) g_swap->Release(), g_swap = nullptr;
  if (g_ctx) g_ctx->Release(), g_ctx = nullptr;
  if (g_dev) g_dev->Release(), g_dev = nullptr;
}

float g_scale = 1.0f;
bool g_close = false;
std::vector<std::wstring> g_drops;  // files and folders dropped on the window

// The window has no system frame: the top strip drags it, and the minimize and close
// buttons are drawn by the launcher.
float TitleHeight() { return 40.0f * g_scale; }
float TitleButtonsWidth() { return 96.0f * g_scale; }

LRESULT CALLBACK WndProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
  if (ImGui_ImplWin32_WndProcHandler(hwnd, msg, wp, lp)) return 1;
  switch (msg) {
    case WM_NCCALCSIZE:
      if (wp) return 0;  // the client area is the whole window
      break;
    case WM_NCHITTEST: {
      POINT p{short(LOWORD(lp)), short(HIWORD(lp))};
      ScreenToClient(hwnd, &p);
      RECT r;
      GetClientRect(hwnd, &r);
      if (p.y >= 0 && p.y < TitleHeight() && p.x < r.right - TitleButtonsWidth()) return HTCAPTION;
      return HTCLIENT;
    }
    case WM_DROPFILES: {
      HDROP drop = reinterpret_cast<HDROP>(wp);
      const UINT n = DragQueryFileW(drop, 0xFFFFFFFF, nullptr, 0);
      for (UINT i = 0; i < n; i++) {
        wchar_t path[MAX_PATH * 4];
        if (DragQueryFileW(drop, i, path, UINT(std::size(path)))) g_drops.push_back(path);
      }
      DragFinish(drop);
      return 0;
    }
    case WM_SIZE:
      if (wp != SIZE_MINIMIZED) g_resize_w = LOWORD(lp), g_resize_h = HIWORD(lp);
      return 0;
    case WM_DPICHANGED: {
      const RECT* r = reinterpret_cast<const RECT*>(lp);
      SetWindowPos(hwnd, nullptr, r->left, r->top, r->right - r->left, r->bottom - r->top, SWP_NOZORDER);
      return 0;
    }
    case WM_DESTROY:
      PostQuitMessage(0);
      return 0;
  }
  return DefWindowProcW(hwnd, msg, wp, lp);
}

// --- Images: the game's own key art and logo from the local Steam library cache ---

struct Image {
  ID3D11ShaderResourceView* srv = nullptr;
  float w = 0, h = 0;
};
Image g_hero, g_blur, g_logo;

struct Pixels {
  int w = 0, h = 0;
  std::vector<uint8_t> rgba;
};

Pixels DecodeImage(const fs::path& path) {
  Pixels px;
  std::error_code ec;
  if (!fs::is_regular_file(path, ec)) return px;
  IWICImagingFactory* f = nullptr;
  if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&f)))) return px;
  IWICBitmapDecoder* dec = nullptr;
  IWICBitmapFrameDecode* frame = nullptr;
  IWICFormatConverter* conv = nullptr;
  if (SUCCEEDED(f->CreateDecoderFromFilename(path.wstring().c_str(), nullptr, GENERIC_READ,
                                             WICDecodeMetadataCacheOnDemand, &dec)) &&
      SUCCEEDED(dec->GetFrame(0, &frame)) && SUCCEEDED(f->CreateFormatConverter(&conv)) &&
      SUCCEEDED(conv->Initialize(frame, GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, nullptr, 0,
                                 WICBitmapPaletteTypeCustom))) {
    UINT w = 0, h = 0;
    conv->GetSize(&w, &h);
    px.rgba.resize(size_t(w) * h * 4);
    if (w && h && SUCCEEDED(conv->CopyPixels(nullptr, w * 4, UINT(px.rgba.size()), px.rgba.data())))
      px.w = int(w), px.h = int(h);
    else
      px.rgba.clear();
  }
  if (conv) conv->Release();
  if (frame) frame->Release();
  if (dec) dec->Release();
  f->Release();
  return px;
}

Image Upload(const Pixels& px) {
  Image img;
  if (!px.w) return img;
  D3D11_TEXTURE2D_DESC d{};
  d.Width = UINT(px.w);
  d.Height = UINT(px.h);
  d.MipLevels = 1;
  d.ArraySize = 1;
  d.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
  d.SampleDesc.Count = 1;
  d.Usage = D3D11_USAGE_IMMUTABLE;
  d.BindFlags = D3D11_BIND_SHADER_RESOURCE;
  D3D11_SUBRESOURCE_DATA s{px.rgba.data(), UINT(px.w * 4), 0};
  ID3D11Texture2D* t = nullptr;
  if (SUCCEEDED(g_dev->CreateTexture2D(&d, &s, &t))) {
    if (SUCCEEDED(g_dev->CreateShaderResourceView(t, nullptr, &img.srv))) img.w = float(px.w), img.h = float(px.h);
    t->Release();
  }
  return img;
}

// The frosted-glass texture: the art shrunk to about 320 pixels wide and box-blurred three
// times (close to a Gaussian). Panels sample it at their own screen position.
Pixels Frost(const Pixels& src) {
  Pixels out;
  const int f = std::max(1, src.w / 320);
  out.w = src.w / f, out.h = src.h / f;
  std::vector<float> a(size_t(out.w) * out.h * 3), b(a.size());
  for (int y = 0; y < out.h; y++)
    for (int x = 0; x < out.w; x++)
      for (int c = 0; c < 3; c++) {
        float sum = 0;
        for (int j = 0; j < f; j++)
          for (int i = 0; i < f; i++) sum += src.rgba[(size_t(y * f + j) * src.w + (x * f + i)) * 4 + c];
        a[(size_t(y) * out.w + x) * 3 + c] = sum / float(f * f);
      }
  const int r = 5;
  for (int pass = 0; pass < 6; pass++) {
    const bool horiz = pass % 2 == 0;
    for (int y = 0; y < out.h; y++)
      for (int x = 0; x < out.w; x++)
        for (int c = 0; c < 3; c++) {
          float sum = 0;
          for (int k = -r; k <= r; k++) {
            const int xx = horiz ? std::clamp(x + k, 0, out.w - 1) : x;
            const int yy = horiz ? y : std::clamp(y + k, 0, out.h - 1);
            sum += a[(size_t(yy) * out.w + xx) * 3 + c];
          }
          b[(size_t(y) * out.w + x) * 3 + c] = sum / float(2 * r + 1);
        }
    std::swap(a, b);
  }
  out.rgba.resize(size_t(out.w) * out.h * 4);
  for (size_t i = 0; i < size_t(out.w) * out.h; i++) {
    for (int c = 0; c < 3; c++) out.rgba[i * 4 + c] = uint8_t(std::clamp(a[i * 3 + c], 0.0f, 255.0f));
    out.rgba[i * 4 + 3] = 255;
  }
  return out;
}

// Without Steam's art: a misty teal and gold sky drawn here.
Pixels Sky() {
  Pixels px;
  px.w = 480, px.h = 300;
  px.rgba.resize(size_t(px.w) * px.h * 4);
  for (int y = 0; y < px.h; y++)
    for (int x = 0; x < px.w; x++) {
      const float u = x / float(px.w), v = y / float(px.h);
      const float glow = std::exp(-((u - 0.68f) * (u - 0.68f) * 6 + (v - 0.35f) * (v - 0.35f) * 8));
      const float mist = 0.5f + 0.5f * std::sin(u * 9 + std::sin(v * 7) * 2) * std::sin(v * 6 + u * 3);
      const float r = 10 + 30 * v + 150 * glow + 18 * mist, g = 18 + 40 * v + 140 * glow + 22 * mist,
                  b = 26 + 36 * v + 100 * glow + 16 * mist;
      uint8_t* p = &px.rgba[(size_t(y) * px.w + x) * 4];
      p[0] = uint8_t(std::min(255.0f, r * (1 - 0.6f * (1 - u)))), p[1] = uint8_t(std::min(255.0f, g * (1 - 0.6f * (1 - u))));
      p[2] = uint8_t(std::min(255.0f, b * (1 - 0.5f * (1 - u)))), p[3] = 255;
    }
  return px;
}

// Cuts the clear border off, so the logo centers by what is visible.
Pixels Trim(const Pixels& src) {
  int x0 = src.w, y0 = src.h, x1 = -1, y1 = -1;
  for (int y = 0; y < src.h; y++)
    for (int x = 0; x < src.w; x++)
      if (src.rgba[(size_t(y) * src.w + x) * 4 + 3] > 16)
        x0 = std::min(x0, x), x1 = std::max(x1, x), y0 = std::min(y0, y), y1 = std::max(y1, y);
  if (x1 < x0) return src;
  Pixels out;
  out.w = x1 - x0 + 1, out.h = y1 - y0 + 1;
  for (int y = y0; y <= y1; y++) {
    const auto row = src.rgba.begin() + (size_t(y) * src.w + x0) * 4;
    out.rgba.insert(out.rgba.end(), row, row + size_t(out.w) * 4);
  }
  return out;
}

// <exe dir>/launcher/hero.jpg and logo.png replace the art; otherwise Steam's library
// images for app 595520, which Steam keeps on this PC. Nothing is shipped with the exe.
void LoadArt() {
  std::vector<fs::path> dirs = {fs::u8path(recomp::platform::ExeDir()) / "launcher"};
  const std::string steam = RegString(HKEY_CURRENT_USER, L"Software\\Valve\\Steam", L"SteamPath");
  if (!steam.empty()) dirs.push_back(fs::u8path(steam) / "appcache" / "librarycache" / "595520");
  auto find = [&](std::initializer_list<const char*> names, const char* flat) {
    for (const fs::path& d : dirs)
      for (const char* n : names) {
        Pixels p = DecodeImage(d / n);
        if (p.w) return p;
      }
    if (!steam.empty()) return DecodeImage(fs::u8path(steam) / "appcache" / "librarycache" / flat);
    return Pixels{};
  };
  Pixels hero = find({"hero.jpg", "hero.png", "library_hero.jpg"}, "595520_library_hero.jpg");
  if (!hero.w) hero = Sky();
  g_hero = Upload(hero);
  g_blur = Upload(Frost(hero));
  g_logo = Upload(Trim(find({"logo.png"}, "595520_logo.png")));
}

void FreeArt() {
  for (Image* i : {&g_hero, &g_blur, &g_logo})
    if (i->srv) i->srv->Release(), i->srv = nullptr;
}

ImTextureID Tex(const Image& i) { return ImTextureID(reinterpret_cast<intptr_t>(i.srv)); }

// --- Look ---

ImFont* g_body = nullptr;   // Segoe UI
ImFont* g_small = nullptr;  // Segoe UI, descriptions
ImFont* g_semi = nullptr;   // Segoe UI Semibold, row labels
ImFont* g_head = nullptr;   // Palatino bold, card titles
ImFont* g_h1 = nullptr;     // Palatino bold, page titles
ImFont* g_tab = nullptr;    // Palatino bold, navigation
ImFont* g_play = nullptr;   // Palatino bold, Play
ImFont* g_title = nullptr;  // Palatino bold, the title when there is no logo

ImU32 Col(int r, int g, int b, float a = 1.0f) {
  return IM_COL32(r, g, b, int(255 * std::clamp(a * ImGui::GetStyle().Alpha, 0.0f, 1.0f)));
}
ImU32 Mix(ImU32 a, ImU32 b, float t) {
  t = std::clamp(t, 0.0f, 1.0f);
  auto ch = [&](int s) {
    const float x = float((a >> s) & 0xFF), y = float((b >> s) & 0xFF);
    return ImU32(x + (y - x) * t) << s;
  };
  return ch(0) | ch(8) | ch(16) | ch(24);
}
ImU32 Gold(float a = 1.0f) { return Col(226, 190, 116, a); }
ImU32 GoldLight(float a = 1.0f) { return Col(248, 224, 164, a); }
ImU32 Ice(float a = 1.0f) { return Col(128, 206, 255, a); }
ImU32 TextCol(float a = 1.0f) { return Col(242, 240, 234, a); }
ImU32 Muted(float a = 1.0f) { return Col(170, 178, 192, a); }
ImU32 Jade(float a = 1.0f) { return Col(120, 214, 170, a); }
ImU32 Ember(float a = 1.0f) { return Col(240, 120, 100, a); }

// Eases a value stored under an id toward its target (hover and selection motion).
float Anim(ImGuiID id, float target, float speed = 14.0f) {
  float* v = ImGui::GetStateStorage()->GetFloatRef(id, target);
  *v += (target - *v) * std::min(1.0f, ImGui::GetIO().DeltaTime * speed);
  return *v;
}

float Adv(ImFont* f, float size, char c) { return f->CalcTextSizeA(size, FLT_MAX, 0, &c, &c + 1).x; }

float SpacedWidth(ImFont* f, float size, const char* s, float sp) {
  float w = 0;
  for (const char* c = s; *c; c++) w += Adv(f, size, *c) + sp;
  return *s ? w - sp : 0;
}

void Spaced(ImDrawList* d, ImFont* f, float size, ImVec2 p, ImU32 col, const char* s, float sp) {
  for (const char* c = s; *c; c++) {
    d->AddText(f, size, p, col, c, c + 1);
    p.x += Adv(f, size, *c) + sp;
  }
}

ImVec2 TextSize(ImFont* f, const char* s, float wrap = 0) {
  return f->CalcTextSizeA(f->FontSize, FLT_MAX, wrap, s);
}

// The y that puts a line's capitals and digits in the middle of cy. Centering the font's line
// box instead leaves the letters too high (Palatino) or too low.
float CapTop(ImFont* f, float size, float cy) {
  const ImFontGlyph* g = f->FindGlyph('H');
  if (!g) return cy - size * 0.5f;
  return std::round(cy - (g->Y0 + g->Y1) * 0.5f * size / f->FontSize);
}

// A rounded fill that eases from one colour at the top to another at the bottom.
void Gradient(ImDrawList* d, ImVec2 a, ImVec2 b, ImU32 top, ImU32 bottom, float r) {
  const int v0 = d->VtxBuffer.Size;
  d->AddRectFilled(a, b, top, r);
  ImGui::ShadeVertsLinearColorGradientKeepAlpha(d, v0, d->VtxBuffer.Size, a, {a.x, b.y}, top, bottom);
}

// Where the key art sits this frame (cover, anchored right, drifting slowly).
ImVec4 g_bg;  // x, y, w, h
void PlaceBackground(const ImVec2& size, float t) {
  const float zoom = 1.05f + 0.025f * std::sin(t * 0.06f);
  const float k = std::max(size.x / g_hero.w, size.y / g_hero.h) * zoom;
  const float w = g_hero.w * k, h = g_hero.h * k;
  g_bg = {size.x - w + (w - size.x) * (0.08f + 0.05f * std::sin(t * 0.045f)), (size.y - h) * 0.4f, w, h};
}

// Frosted glass: the blurred art under the panel, a cool dark tint, a hairline border and
// a light top edge.
void Glass(ImDrawList* d, ImVec2 a, ImVec2 b, float r, float tint = 0.52f, float lift = 0.0f) {
  if (g_blur.srv) {
    const ImVec2 uv0{(a.x - g_bg.x) / g_bg.z, (a.y - g_bg.y) / g_bg.w};
    const ImVec2 uv1{(b.x - g_bg.x) / g_bg.z, (b.y - g_bg.y) / g_bg.w};
    d->AddImageRounded(Tex(g_blur), a, b, uv0, uv1, Col(255, 255, 255), r);
  }
  d->AddRectFilled(a, b, Col(int(14 + 20 * lift), int(20 + 22 * lift), int(32 + 26 * lift), tint), r);
  d->AddRect(a, b, Col(255, 255, 255, 0.11f + 0.08f * lift), r, 0, 1.0f);
  const float m = r + 2;
  d->AddRectFilledMultiColor({a.x + m, a.y}, {(a.x + b.x) * 0.5f, a.y + 1.2f}, Col(255, 255, 255, 0),
                             Col(255, 255, 255, 0.30f), Col(255, 255, 255, 0.30f), Col(255, 255, 255, 0));
  d->AddRectFilledMultiColor({(a.x + b.x) * 0.5f, a.y}, {b.x - m, a.y + 1.2f}, Col(255, 255, 255, 0.30f),
                             Col(255, 255, 255, 0), Col(255, 255, 255, 0), Col(255, 255, 255, 0.30f));
}

void Style(float scale) {
  ImGuiStyle& s = ImGui::GetStyle();
  s.WindowRounding = 0;
  s.FrameRounding = 10;
  s.ChildRounding = 14;
  s.PopupRounding = 12;
  s.GrabRounding = 8;
  s.ScrollbarRounding = 8;
  s.FramePadding = {12, 8};
  s.ItemSpacing = {12, 10};
  s.WindowPadding = {0, 0};
  s.ScrollbarSize = 8;
  s.WindowBorderSize = 0;
  s.ChildBorderSize = 0;
  s.PopupBorderSize = 1;
  s.FrameBorderSize = 0;
  s.DisabledAlpha = 0.38f;
  ImVec4* c = s.Colors;
  c[ImGuiCol_Text] = ImVec4(0.95f, 0.94f, 0.92f, 1);
  c[ImGuiCol_TextDisabled] = ImVec4(0.62f, 0.66f, 0.72f, 1);
  c[ImGuiCol_WindowBg] = ImVec4(0.04f, 0.05f, 0.08f, 1);
  c[ImGuiCol_ChildBg] = ImVec4(0, 0, 0, 0);
  c[ImGuiCol_PopupBg] = ImVec4(0.07f, 0.09f, 0.13f, 0.97f);
  c[ImGuiCol_Border] = ImVec4(1, 1, 1, 0.14f);
  c[ImGuiCol_FrameBg] = ImVec4(1, 1, 1, 0.07f);
  c[ImGuiCol_FrameBgHovered] = ImVec4(1, 1, 1, 0.11f);
  c[ImGuiCol_FrameBgActive] = ImVec4(1, 1, 1, 0.14f);
  c[ImGuiCol_Button] = ImVec4(1, 1, 1, 0.08f);
  c[ImGuiCol_ButtonHovered] = ImVec4(1, 1, 1, 0.14f);
  c[ImGuiCol_ButtonActive] = ImVec4(1, 1, 1, 0.20f);
  c[ImGuiCol_Header] = ImVec4(0.89f, 0.75f, 0.45f, 0.22f);
  c[ImGuiCol_HeaderHovered] = ImVec4(0.89f, 0.75f, 0.45f, 0.30f);
  c[ImGuiCol_HeaderActive] = ImVec4(0.89f, 0.75f, 0.45f, 0.40f);
  c[ImGuiCol_ScrollbarBg] = ImVec4(0, 0, 0, 0);
  c[ImGuiCol_ScrollbarGrab] = ImVec4(1, 1, 1, 0.14f);
  c[ImGuiCol_ScrollbarGrabHovered] = ImVec4(1, 1, 1, 0.22f);
  c[ImGuiCol_ScrollbarGrabActive] = ImVec4(0.89f, 0.75f, 0.45f, 0.6f);
  c[ImGuiCol_NavHighlight] = ImVec4(0.89f, 0.75f, 0.45f, 0.8f);
  c[ImGuiCol_TextSelectedBg] = ImVec4(0.89f, 0.75f, 0.45f, 0.35f);
  s.ScaleAllSizes(scale);
}

void Fonts(float scale) {
  ImGuiIO& io = ImGui::GetIO();
  wchar_t win[MAX_PATH];
  GetWindowsDirectoryW(win, MAX_PATH);
  const std::string fonts = Utf8(win) + "\\Fonts\\";
  auto add = [&](std::initializer_list<const char*> files, float px) -> ImFont* {
    for (const char* file : files) {
      const std::string p = fonts + file;
      if (GetFileAttributesW(Wide(p).c_str()) != INVALID_FILE_ATTRIBUTES)
        return io.Fonts->AddFontFromFileTTF(p.c_str(), px * scale);
    }
    return nullptr;
  };
  g_body = add({"segoeui.ttf"}, 17.0f);
  if (!g_body) g_body = io.Fonts->AddFontDefault();
  auto or_body = [&](ImFont* f) { return f ? f : g_body; };
  g_small = or_body(add({"segoeui.ttf"}, 14.5f));
  g_semi = or_body(add({"seguisb.ttf", "segoeuib.ttf"}, 17.0f));
  g_head = or_body(add({"palab.ttf", "georgiab.ttf", "constanb.ttf"}, 20.0f));
  g_h1 = or_body(add({"palab.ttf", "georgiab.ttf", "constanb.ttf"}, 34.0f));
  g_tab = or_body(add({"palab.ttf", "georgiab.ttf", "constanb.ttf"}, 16.0f));
  g_play = or_body(add({"palab.ttf", "georgiab.ttf", "constanb.ttf"}, 27.0f));
  g_title = or_body(add({"palab.ttf", "georgiab.ttf", "constanb.ttf"}, 30.0f));
}

// --- The crystal ---

struct V3 {
  float x, y, z;
};
V3 Sub(V3 a, V3 b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
V3 Cross(V3 a, V3 b) { return {a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x}; }
float Dot(V3 a, V3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
V3 Norm(V3 a) {
  const float l = std::sqrt(Dot(a, a));
  return l > 0 ? V3{a.x / l, a.y / l, a.z / l} : a;
}

// A save crystal: a long faceted bipyramid with two staggered crown rings, turning slowly.
// Back facets first, faint, then the front facets with their edges, so it reads as clear stone.
void CrystalShape(ImDrawList* d, ImVec2 c, float h, float spin, float alpha, float hue) {
  constexpr int N = 8;
  const float R = h * 0.30f;
  std::vector<V3> v;
  v.push_back({0, -h * 0.5f, 0});  // top tip (screen y grows down)
  auto ring = [&](float y, float r, float off) {
    for (int i = 0; i < N; i++) {
      const float a = (i + off) * 6.2831853f / N;
      v.push_back({r * std::cos(a), y, r * std::sin(a)});
    }
  };
  ring(-h * 0.16f, R * 0.80f, 0.5f);  // upper crown, 1..N
  ring(h * 0.02f, R, 0.0f);           // girdle, N+1..2N
  ring(h * 0.20f, R * 0.74f, 0.5f);   // lower crown, 2N+1..3N
  v.push_back({0, h * 0.62f, 0});     // bottom tip, 3N+1
  const float ca = std::cos(spin), sa = std::sin(spin), tilt = 0.22f, ct = std::cos(tilt), st = std::sin(tilt);
  for (V3& p : v) {
    const float x = p.x * ca + p.z * sa, z = -p.x * sa + p.z * ca;
    p = {x, p.y * ct - z * st, p.y * st + z * ct};
  }
  struct Tri {
    int a, b, c;
  };
  std::vector<Tri> tris;
  auto up = [](int i) { return 1 + (i + N) % N; };
  auto mid = [](int i) { return 1 + N + (i + N) % N; };
  auto lo = [](int i) { return 1 + 2 * N + (i + N) % N; };
  const int bot = 3 * N + 1;
  for (int i = 0; i < N; i++) {
    tris.push_back({0, up(i), up(i + 1)});
    tris.push_back({up(i), mid(i + 1), up(i + 1)});
    tris.push_back({up(i), mid(i), mid(i + 1)});
    tris.push_back({mid(i), lo(i), mid(i + 1)});
    tris.push_back({lo(i), lo(i + 1), mid(i + 1)});
    tris.push_back({lo(i), bot, lo(i + 1)});
  }
  const V3 light = Norm({-0.5f, -0.7f, -0.6f}), view{0, 0, -1};
  auto proj = [&](const V3& p) {
    const float k = 1.0f / (1.0f + p.z / (h * 4.0f));
    return ImVec2{c.x + p.x * k, c.y + p.y * k};
  };
  // Hue 0: sapphire to ice; a little shift per crystal.
  const ImU32 deep = Mix(Col(18, 52, 150, alpha), Col(40, 30, 140, alpha), hue);
  const ImU32 bright = Mix(Col(96, 200, 255, alpha), Col(150, 170, 255, alpha), hue);
  for (int pass = 0; pass < 2; pass++)
    for (const Tri& t : tris) {
      const V3 n = Norm(Cross(Sub(v[t.b], v[t.a]), Sub(v[t.c], v[t.a])));
      const bool front = Dot(n, view) > 0;
      if (front != (pass == 1)) continue;
      const float l = std::max(0.0f, Dot(n, Norm({-light.x, -light.y, -light.z})));
      const V3 hv = Norm({-light.x - view.x, -light.y - view.y, -light.z - view.z});
      const float spec = std::pow(std::max(0.0f, Dot(n, hv)), 18.0f);
      ImU32 col = Mix(deep, bright, 0.25f + 0.75f * l);
      col = Mix(col, Col(240, 252, 255, alpha), spec * 0.9f);
      const ImVec2 A = proj(v[t.a]), B = proj(v[t.b]), C = proj(v[t.c]);
      if (front) {
        d->AddTriangleFilled(A, B, C, (col & 0x00FFFFFF) | (ImU32(((col >> 24) & 0xFF) * 0.82f) << 24));
        d->AddTriangle(A, B, C, Col(200, 240, 255, 0.28f * alpha), 1.0f);
      } else {
        d->AddTriangleFilled(A, B, C, (col & 0x00FFFFFF) | (ImU32(((col >> 24) & 0xFF) * 0.35f) << 24));
      }
    }
}

// The logo: a save crystal in a slow turn with its rune ring and smaller crystals in orbit,
// each a copy of the large one.
void Crystal(ImDrawList* d, ImVec2 c, float h, float t) {
  const float s = g_scale;
  for (int i = 14; i > 0; i--)
    d->AddCircleFilled({c.x, c.y + h * 0.05f}, h * (0.10f + i * 0.045f), Col(90, 180, 255, 0.022f));
  d->AddCircleFilled({c.x, c.y + h * 0.05f}, h * 0.18f, Col(190, 235, 255, 0.10f));
  const float rx = h * 0.62f, ry = h * 0.13f, ring_y = c.y + h * 0.06f;
  auto ring = [&](bool front) {
    const int marks = 36;
    for (int i = 0; i < marks; i++) {
      const float a = t * 0.35f + i * 6.2831853f / marks;
      const float z = std::sin(a);
      if ((z > 0) != front) continue;
      const ImVec2 p{c.x + rx * std::cos(a), ring_y + ry * z};
      const float al = front ? 0.9f : 0.35f;
      if (i % 3 == 0) {
        const float k = 3.2f * s;
        d->AddQuadFilled({p.x, p.y - k}, {p.x + k * 0.6f, p.y}, {p.x, p.y + k}, {p.x - k * 0.6f, p.y}, Gold(al));
      } else {
        d->AddLine({p.x - 2.5f * s, p.y}, {p.x + 2.5f * s, p.y}, Gold(al * 0.7f), 1.2f * s);
      }
    }
  };
  auto satellite = [&](int i, bool front) {
    const float a = t * 0.5f + i * 2.0943951f;
    const float z = std::sin(a);
    if ((z > 0) != front) return;
    const ImVec2 p{c.x + h * 0.78f * std::cos(a), c.y + h * 0.02f + h * 0.18f * z - h * 0.08f};
    CrystalShape(d, p, h * (0.20f + 0.04f * z), -t * 0.9f + i, front ? 0.95f : 0.6f, 0.3f + 0.3f * i);
  };
  ring(false);
  for (int i = 0; i < 3; i++) satellite(i, false);
  CrystalShape(d, c, h, t * 0.45f, 1.0f, 0.0f);
  for (int i = 0; i < 3; i++) satellite(i, true);
  ring(true);
  // Glints.
  for (int i = 0; i < 4; i++) {
    const float ph = t * 0.9f + i * 1.7f, k = std::max(0.0f, std::sin(ph));
    const ImVec2 p{c.x + std::sin(i * 2.3f) * h * 0.22f, c.y + std::cos(i * 1.9f) * h * 0.34f};
    const float r = (4 + 6 * k) * s;
    d->AddLine({p.x - r, p.y}, {p.x + r, p.y}, Col(255, 255, 255, 0.8f * k), 1.2f * s);
    d->AddLine({p.x, p.y - r}, {p.x, p.y + r}, Col(255, 255, 255, 0.8f * k), 1.2f * s);
  }
}

// --- Controls ---

// A settings row: label and an optional description on the left, the control on the right.
struct Row {
  ImVec2 start;
  float w, height, ctrl_w;
};
std::vector<Row> g_rows;
constexpr float kCtrlH = 34;        // every control's height
constexpr float kRowGap = 8;        // space above and below the line between rows
constexpr float kSwitchCol = 0.16f; // control column of a row that only has a switch
constexpr float kStacked = 1.0f;    // the control goes under the text, across the whole card

float BeginRow(const char* label, const char* desc = nullptr, float ctrl_frac = 0.54f) {
  const float s = g_scale;
  const ImVec2 p = ImGui::GetCursorScreenPos();
  const float w = ImGui::GetContentRegionAvail().x;
  const bool stacked = ctrl_frac >= kStacked;
  const float ctrl_w = stacked ? w : std::floor(w * ctrl_frac);
  const float label_w = stacked ? w : w - ctrl_w - 16 * s;
  ImDrawList* d = ImGui::GetWindowDrawList();
  const float lh = g_semi->FontSize;
  float desc_h = desc ? g_small->CalcTextSizeA(g_small->FontSize, FLT_MAX, label_w, desc).y : 0;
  const float text_h = lh + (desc ? desc_h + 1 * s : 0);
  const float h = stacked ? text_h + (10 + kCtrlH) * s : std::max(text_h, kCtrlH * s);
  const float ty = stacked ? p.y : desc ? p.y + (h - text_h) * 0.5f : CapTop(g_semi, lh, p.y + h * 0.5f);
  d->AddText(g_semi, g_semi->FontSize, {p.x, ty}, TextCol(), label);
  if (desc) d->AddText(g_small, g_small->FontSize, {p.x, ty + lh + 1 * s}, Muted(), desc, nullptr, label_w);
  g_rows.push_back({p, w, h, ctrl_w});
  ImGui::SetCursorScreenPos({p.x + w - ctrl_w, stacked ? p.y + h - kCtrlH * s : p.y + (h - kCtrlH * s) * 0.5f});
  ImGui::SetNextItemWidth(ctrl_w);
  return ctrl_w;
}

void EndRow(bool line = true) {
  const Row r = g_rows.back();
  g_rows.pop_back();
  const float s = g_scale;
  ImGui::SetCursorScreenPos({r.start.x, r.start.y + r.height});
  if (!line) return ImGui::Dummy({r.w, 0});  // the last row: the card's own padding follows
  const float gap = kRowGap * s, y = std::floor(r.start.y + r.height + gap) + 0.5f;
  ImGui::GetWindowDrawList()->AddLine({r.start.x, y}, {r.start.x + r.w, y}, Col(255, 255, 255, 0.08f));
  ImGui::Dummy({r.w, 2 * gap - ImGui::GetStyle().ItemSpacing.y + 1});
}

// Pill switch, right-aligned in its row.
bool Toggle(const char* id, bool* v, bool right = true) {
  const float s = g_scale;
  const ImVec2 size{46 * s, 26 * s};
  const ImVec2 p0 = ImGui::GetCursorScreenPos();
  const float avail = right && !g_rows.empty() ? g_rows.back().ctrl_w : size.x;
  const ImVec2 p{p0.x + avail - size.x, p0.y + (right ? (34 * s - size.y) * 0.5f : 0)};
  ImGui::SetCursorScreenPos(p);
  const bool pressed = ImGui::InvisibleButton(id, size);
  if (pressed) *v = !*v;
  const bool hover = ImGui::IsItemHovered();
  const float t = Anim(ImGui::GetItemID(), *v ? 1.0f : 0.0f, 16.0f);
  ImDrawList* d = ImGui::GetWindowDrawList();
  const ImU32 off = Col(255, 255, 255, hover ? 0.18f : 0.12f), on = Gold(hover ? 1.0f : 0.92f);
  d->AddRectFilled(p, {p.x + size.x, p.y + size.y}, Mix(off, on, t), size.y * 0.5f);
  if (t > 0.01f) d->AddRect({p.x - 2 * s, p.y - 2 * s}, {p.x + size.x + 2 * s, p.y + size.y + 2 * s}, Gold(0.18f * t),
                            size.y * 0.5f + 2 * s, 0, 2 * s);
  const float r = size.y * 0.5f - 3 * s;
  const ImVec2 c{p.x + size.y * 0.5f + t * (size.x - size.y), p.y + size.y * 0.5f};
  d->AddCircleFilled({c.x, c.y + 1.5f * s}, r, Col(0, 0, 0, 0.25f));
  d->AddCircleFilled(c, r, Mix(Col(206, 210, 220), Col(255, 252, 244), t));
  return pressed;
}

// Segmented selector: one rounded track, the chosen segment slides in gold.
template <size_t N>
bool Segmented(const char* id, int* v, const char* const (&items)[N], float width = 0) {
  const float s = g_scale;
  ImGui::PushID(id);
  const float w = width > 0 ? width : (g_rows.empty() ? ImGui::GetContentRegionAvail().x : g_rows.back().ctrl_w);
  const ImVec2 p = ImGui::GetCursorScreenPos();
  const float h = kCtrlH * s, fs = g_small->FontSize * 1.04f;
  // Equal parts, unless a label would crowd its part: then every label gets the same padding.
  float text_w[N], left[N + 1] = {}, sum = 0, widest = 0;
  for (size_t i = 0; i < N; i++) {
    text_w[i] = g_semi->CalcTextSizeA(fs, FLT_MAX, 0, items[i]).x;
    sum += text_w[i], widest = std::max(widest, text_w[i]);
  }
  const bool equal = widest + 22 * s <= w / float(N);
  for (size_t i = 0; i < N; i++) left[i + 1] = left[i] + (equal ? w / float(N) : text_w[i] + (w - sum) / float(N));
  ImDrawList* d = ImGui::GetWindowDrawList();
  d->AddRectFilled(p, {p.x + w, p.y + h}, Col(0, 0, 0, 0.22f), 10 * s);
  d->AddRect(p, {p.x + w, p.y + h}, Col(255, 255, 255, 0.07f), 10 * s);
  const float at = Anim(ImGui::GetID("sel"), float(*v), 18.0f);
  if (at >= 0) {  // -1: nothing chosen
    const size_t i0 = std::min(size_t(at), N - 1), i1 = std::min(i0 + 1, N - 1);
    const float f = at - float(i0);
    const float l = left[i0] + (left[i1] - left[i0]) * f, e = left[i0 + 1] + (left[i1 + 1] - left[i0 + 1]) * f;
    Gradient(d, {p.x + l + 3 * s, p.y + 3 * s}, {p.x + e - 3 * s, p.y + h - 3 * s}, GoldLight(), Gold(), 8 * s);
  }
  bool changed = false;
  for (size_t i = 0; i < N; i++) {
    const float seg = left[i + 1] - left[i];
    ImGui::SetCursorScreenPos({p.x + left[i], p.y});
    ImGui::PushID(int(i));
    if (ImGui::InvisibleButton("s", {seg, h}) && *v != int(i)) *v = int(i), changed = true;
    const bool hover = ImGui::IsItemHovered();
    ImGui::PopID();
    const float sel = std::clamp(1.0f - std::fabs(at - float(i)), 0.0f, 1.0f);
    const ImU32 col = Mix(hover ? TextCol() : Muted(), Col(36, 26, 10), sel);
    d->AddText(g_semi, fs, {p.x + left[i] + (seg - text_w[i]) * 0.5f, CapTop(g_semi, fs, p.y + h * 0.5f)}, col, items[i]);
  }
  ImGui::SetCursorScreenPos({p.x, p.y + h});
  ImGui::PopID();
  return changed;
}

// Slider with a thin gold track and the value written at the right.
bool Slider(const char* id, float* v, float lo, float hi, const char* text) {
  const float s = g_scale;
  const float w = g_rows.empty() ? ImGui::GetContentRegionAvail().x : g_rows.back().ctrl_w;
  const ImVec2 p = ImGui::GetCursorScreenPos();
  const float value_w = 58 * s, h = kCtrlH * s;
  const float tw = w - value_w;
  ImGui::InvisibleButton(id, {tw, h});
  const bool active = ImGui::IsItemActive(), hover = ImGui::IsItemHovered();
  const float x0 = p.x + 8 * s, x1 = p.x + tw - 8 * s;
  bool changed = false;
  if (active) {
    const float t = std::clamp((ImGui::GetIO().MousePos.x - x0) / (x1 - x0), 0.0f, 1.0f);
    const float nv = lo + t * (hi - lo);
    if (nv != *v) *v = nv, changed = true;
  }
  const float t = std::clamp((*v - lo) / (hi - lo), 0.0f, 1.0f);
  const float k = Anim(ImGui::GetItemID(), active || hover ? 1.0f : 0.0f);
  ImDrawList* d = ImGui::GetWindowDrawList();
  const float cy = p.y + h * 0.5f, x = x0 + t * (x1 - x0);
  d->AddRectFilled({x0, cy - 2 * s}, {x1, cy + 2 * s}, Col(255, 255, 255, 0.12f), 2 * s);
  d->AddRectFilled({x0, cy - 2 * s}, {x, cy + 2 * s}, Gold(), 2 * s);
  d->AddCircleFilled({x, cy}, (11 + 3 * k) * s, Gold(0.20f * k));
  d->AddCircleFilled({x, cy}, 8 * s, GoldLight());
  const ImVec2 ts = TextSize(g_semi, text);
  d->AddText(g_semi, g_semi->FontSize, {p.x + w - ts.x, CapTop(g_semi, g_semi->FontSize, cy)}, TextCol(), text);
  ImGui::SetCursorScreenPos({p.x, p.y + h});
  return changed;
}

bool GlassButton(const char* label, ImVec2 size = {0, 0}, bool accent = false) {
  const float s = g_scale;
  const ImVec2 ts = TextSize(g_semi, label);
  if (size.x <= 0) size.x = ts.x + 30 * s;
  if (size.y <= 0) size.y = kCtrlH * s;
  const ImVec2 a = ImGui::GetCursorScreenPos(), b{a.x + size.x, a.y + size.y};
  const bool click = ImGui::InvisibleButton(label, size);
  const float k = Anim(ImGui::GetItemID(), ImGui::IsItemHovered() ? 1.0f : 0.0f);
  ImDrawList* d = ImGui::GetWindowDrawList();
  if (accent) {
    Gradient(d, a, b, GoldLight(), Mix(Gold(), GoldLight(), k), 10 * s);
  } else {
    d->AddRectFilled(a, b, Col(255, 255, 255, 0.08f + 0.07f * k), 10 * s);
    d->AddRect(a, b, Col(255, 255, 255, 0.12f + 0.10f * k), 10 * s);
  }
  d->AddText(g_semi, g_semi->FontSize, {a.x + (size.x - ts.x) * 0.5f, CapTop(g_semi, g_semi->FontSize, (a.y + b.y) * 0.5f)},
             accent ? Col(36, 26, 10) : TextCol(), label);
  return click;
}

// Card: a glass panel with a serif title. Content is drawn first in channel 1, then the
// panel behind it in channel 0, so it fits whatever the rows needed.
struct Card {
  ImVec2 p;
  float w;
};
std::vector<Card> g_cards;
// Own splitters (not the draw list's), so cards nest inside tables, which split too.
ImDrawListSplitter g_splitters[8];
int g_card_seq = 0, g_card_frame = -1;

void BeginCard(const char* title, const char* subtitle = nullptr) {
  const float s = g_scale;
  ImDrawList* d = ImGui::GetWindowDrawList();
  ImDrawListSplitter& sp = g_splitters[g_cards.size() % 8];
  sp.Split(d, 2);
  sp.SetCurrentChannel(d, 1);
  if (g_card_frame != ImGui::GetFrameCount()) g_card_frame = ImGui::GetFrameCount(), g_card_seq = 0;
  const int seq = g_card_seq++;
  const ImVec2 p = ImGui::GetCursorScreenPos();
  const float w = ImGui::GetContentRegionAvail().x;
  g_cards.push_back({p, w});
  const float pad = 22 * s;
  float y = p.y + 18 * s;
  if (title) {
    d->AddText(g_head, g_head->FontSize, {p.x + pad, y}, GoldLight(), title);
    y += g_head->FontSize;
    if (subtitle) {
      d->AddText(g_small, g_small->FontSize, {p.x + pad, y + 2 * s}, Muted(), subtitle, nullptr, w - 2 * pad);
      y += 4 * s + g_small->CalcTextSizeA(g_small->FontSize, FLT_MAX, w - 2 * pad, subtitle).y;
    }
    y += 14 * s;
  }
  ImGui::SetCursorScreenPos({p.x + pad, y});
  ImGui::BeginGroup();
  ImGui::BeginChild(ImGui::GetID(seq), {w - 2 * pad, 0}, ImGuiChildFlags_AutoResizeY,
                    ImGuiWindowFlags_NoScrollbar | ImGuiWindowFlags_NoBackground);
}

// Evens out the two columns: the last card in the shorter one grows to meet the longer one,
// using the heights measured on the frame before.
struct ColumnFit {
  float y0 = 0, tallest = 0, target = 0;
};
std::map<std::string, ColumnFit> g_fits;
ColumnFit* g_fit = nullptr;

// last: the card closes its column.
void EndCard(bool last = false) {
  const float s = g_scale;
  ImGui::EndChild();
  ImGui::EndGroup();
  const Card c = g_cards.back();
  g_cards.pop_back();
  float bottom = ImGui::GetItemRectMax().y + 20 * s;
  if (last && g_fit) {
    g_fit->tallest = std::max(g_fit->tallest, bottom - g_fit->y0);
    bottom = std::max(bottom, g_fit->y0 + g_fit->target);
  }
  ImDrawList* d = ImGui::GetWindowDrawList();
  ImDrawListSplitter& sp = g_splitters[g_cards.size() % 8];
  sp.SetCurrentChannel(d, 0);
  d->AddRectFilled({c.p.x + 2 * s, c.p.y + 8 * s}, {c.p.x + c.w - 2 * s, bottom + 8 * s}, Col(0, 0, 0, 0.22f), 18 * s);
  Glass(d, c.p, {c.p.x + c.w, bottom}, 16 * s);
  sp.Merge(d);
  ImGui::SetCursorScreenPos({c.p.x, bottom});
  ImGui::Dummy({c.w, 16 * s - ImGui::GetStyle().ItemSpacing.y});
}

// A drop-down as tall as the other controls, with a light chevron.
bool BeginGlassCombo(const char* id, const char* preview) {
  const float s = g_scale, w = ImGui::CalcItemWidth(), h = kCtrlH * s;
  const ImVec2 p = ImGui::GetCursorScreenPos();
  const ImVec2 c{p.x + w - 18 * s, p.y + h * 0.5f};
  const ImVec2 v[] = {{c.x - 5 * s, c.y - 2.5f * s}, {c.x, c.y + 2.5f * s}, {c.x + 5 * s, c.y - 2.5f * s}};
  ImGui::GetWindowDrawList()->AddPolyline(v, 3, Muted(), 0, 1.6f * s);
  ImGui::PushStyleVar(ImGuiStyleVar_FramePadding, ImVec2{14 * s, (h - ImGui::GetFontSize()) * 0.5f});
  const bool open = ImGui::BeginCombo(id, preview, ImGuiComboFlags_NoArrowButton);
  ImGui::PopStyleVar();
  return open;
}

template <size_t N>
bool Combo(const char* id, int* v, const char* const (&items)[N]) {
  if (!BeginGlassCombo(id, items[*v])) return false;
  bool changed = false;
  for (int i = 0; i < int(N); i++)
    if (ImGui::Selectable(items[i], i == *v)) *v = i, changed = true;
  ImGui::EndCombo();
  return changed;
}

// Two-column layout of cards.
void Columns(const char* id) {
  ImGui::BeginTable(id, 2, ImGuiTableFlags_SizingStretchSame | ImGuiTableFlags_NoPadOuterX);
  ImGui::TableSetupColumn("a");
  ImGui::TableSetupColumn("b");
  ImGui::TableNextRow();
  ImGui::TableNextColumn();
  g_fit = &g_fits[id];
  g_fit->y0 = ImGui::GetCursorScreenPos().y;
  g_fit->tallest = 0;
}

void EndColumns() {
  ImGui::EndTable();
  g_fit->target = g_fit->tallest;
  g_fit = nullptr;
}

std::string g_toast;
double g_toast_time = -100;
void Toast(const std::string& text) {
  g_toast = text;
  g_toast_time = ImGui::GetTime();
}

// Paints the background back over a strip, from clear at y0 to full at y1, so a page that scrolls
// fades out instead of ending in a cut. The three dark layers of Background share one colour, so
// one dark layer (p) and the picture (q) reproduce them exactly.
void FadeEdge(ImDrawList* d, const ImVec2& size, float x0, float x1, float y0, float y1, float strength) {
  constexpr int kX = 24, kY = 6;
  auto alpha = [&](float x, float y, bool art) {
    const float f = strength * std::clamp((y - y0) / (y1 - y0), 0.0f, 1.0f);
    const float left = 235 / 255.0f * std::clamp(1 - x / (size.x * 0.62f), 0.0f, 1.0f);
    const float low = 200 / 255.0f * std::clamp((y / size.y - 0.45f) / 0.55f, 0.0f, 1.0f);
    const float dark = g_hero.srv ? 1 - (1 - left) * (1 - low) * (1 - 70 / 255.0f) : 1.0f;
    const float q = f * (1 - dark);
    return art ? q : q < 1 ? f * dark / (1 - q) : 0.0f;
  };
  for (const bool art : {false, true}) {
    if (art && !g_hero.srv) break;
    if (art) d->PushTextureID(Tex(g_hero));
    const ImVec2 white = ImGui::GetFontTexUvWhitePixel();
    d->PrimReserve(kX * kY * 6, (kX + 1) * (kY + 1));
    const unsigned base = d->_VtxCurrentIdx;
    for (int j = 0; j < kY; j++)
      for (int i = 0; i < kX; i++) {
        const unsigned v = base + unsigned(j * (kX + 1) + i);
        for (unsigned k : {v, v + 1, v + kX + 2, v, v + kX + 2, v + kX + 1}) d->PrimWriteIdx(ImDrawIdx(k));
      }
    for (int j = 0; j <= kY; j++)
      for (int i = 0; i <= kX; i++) {
        const ImVec2 p{x0 + (x1 - x0) * float(i) / kX, y0 + (y1 - y0) * float(j) / kY};
        const ImVec2 uv = art ? ImVec2{(p.x - g_bg.x) / g_bg.z, (p.y - g_bg.y) / g_bg.w} : white;
        const int a = int(std::lround(255 * alpha(p.x, p.y, art)));
        d->PrimWriteVtx(p, uv, art ? IM_COL32(255, 255, 255, a) : IM_COL32(6, 9, 16, a));
      }
    if (art) d->PopTextureID();
  }
}

// Fades the cut edges of the child that just ended. x0-x1, y0-y1: its area on screen. Drawn in a
// child of its own, so it covers the page but stays under open drop-downs.
void FadeScroll(const char* id, float x0, float x1, float y0, float y1, float above, float below) {
  if (above <= 0 && below <= 0) return;
  const float h = 36 * g_scale;
  const ImVec2 size = ImGui::GetIO().DisplaySize;
  ImGui::SetCursorScreenPos({x0, y0});
  ImGui::BeginChild(id, {x1 - x0, y1 - y0}, 0, ImGuiWindowFlags_NoInputs | ImGuiWindowFlags_NoBackground);
  ImDrawList* d = ImGui::GetWindowDrawList();
  if (below > 0) FadeEdge(d, size, x0, x1, y1 - h, y1, std::min(1.0f, below / h));
  if (above > 0) FadeEdge(d, size, x0, x1, y0 + h, y0, std::min(1.0f, above / h));
  ImGui::EndChild();
}

// --- Pages ---

constexpr const char* kModeShort[] = {"Borderless", "Fullscreen", "Windowed"};
constexpr const char* kVsyncNames[] = {"Off", "On", "Adaptive"};
constexpr const char* kRendererShort[] = {"Direct3D 11", "Vulkan"};
const char* const kBatteryNames[] = {"Auto", "On", "Off"};
constexpr const char* kHdaoShort[] = {"Off", "Half", "Full"};
constexpr const char* kDecideShort[] = {"Circle (Japan)", "Cross (West)"};
constexpr const char* kPostAaShort[] = {"FXAA", "SMAA", "TAA"};

void PageDisplay(Options& o) {
  Columns("display");
  BeginCard("Screen", "How the game fills your monitor and how smoothly it runs.");
  BeginRow("Display mode");
  Segmented("mode", &o.mode, kModeShort);
  EndRow();
  BeginRow("Resolution");
  std::vector<std::string> names;
  for (auto [w, h] : o.modes) names.push_back(std::to_string(w) + " x " + std::to_string(h));
  if (BeginGlassCombo("##res", names[o.res].c_str())) {
    for (int i = 0; i < int(names.size()); i++)
      if (ImGui::Selectable(names[i].c_str(), i == o.res)) o.res = i;
    ImGui::EndCombo();
  }
  EndRow();
  char rate_desc[96];
  std::snprintf(rate_desc, sizeof rate_desc, "Auto follows your monitor (now %d fps) and drops if the PC can't keep up.",
                screen_rate::RateFor(o.screen_hz));
  BeginRow("Frame rate", rate_desc, kStacked);
  if (Segmented("rate", &o.rate, kRateNames)) o.other_rate = 0;
  EndRow();
  BeginRow("V-Sync");
  Segmented("vsync", &o.vsync, kVsyncNames);
  EndRow();
  const int picked = o.other_rate ? o.other_rate : kRates[std::max(o.rate, 0)];
  ImGui::BeginDisabled((picked == fps_menu::kMatchScreen ? screen_rate::RateFor(o.screen_hz) : picked) > 60);
  BeginRow("Frame interpolation", "Adds a blended frame between each two at 30 and 60 fps. Turns fog, shafts, reflections and sky off.",
           kSwitchCol);
  Toggle("##interp", &o.interp);
  EndRow();
  ImGui::EndDisabled();
  BeginRow("Frame rate counter", nullptr, kSwitchCol);
  Toggle("##overlay", &o.overlay);
  EndRow(false);
  EndCard();

  BeginCard("Sound");
  BeginRow("Speakers", "Auto follows your sound device.");
  Combo("##speakers", &o.speakers, kSpeakerLabels);
  EndRow();
  BeginRow("Night mode", "Quiet sounds louder, loud sounds softer.", kSwitchCol);
  Toggle("##night", &o.night_mode);
  EndRow(false);
  EndCard(true);

  ImGui::TableNextColumn();
  BeginCard("Picture");
  BeginRow("Brightness");
  float b = float(o.brightness);
  if (Slider("##bright", &b, 0, 100, std::to_string(int(std::lround(b))).c_str())) o.brightness = int(std::lround(b));
  EndRow();
  BeginRow("Field of view", "100% is the original camera.");
  char fov[16];
  std::snprintf(fov, sizeof fov, "%d%%", int(std::lround(o.fov * 100)));
  if (Slider("##fov", &o.fov, 1.0f, 1.5f, fov)) o.fov = std::round(o.fov * 100) / 100;
  EndRow();
  BeginRow("Camera recentering", "The camera swings behind the leader while running.", kSwitchCol);
  Toggle("##recenter", &o.camera_revise);
  EndRow();
  BeginRow("Story scene black bars", "The bars over the top and bottom of cutscenes.", kSwitchCol);
  Toggle("##bars", &o.cinema_bars);
  EndRow();
  BeginRow("Sharp text", "Crisper letters above 1080p.", kSwitchCol);
  Toggle("##hdtext", &o.hd_text);
  EndRow();
  BeginRow("Battery saver", "30 fps and low effects.");
  Segmented("battery", &o.battery, kBatteryNames);
  EndRow(false);
  EndCard();

  BeginCard("Game");
  BeginRow("Language", "Text and voices.");
  Combo("##lang", &o.lang, kLangNames);
  EndRow();
  BeginRow("Show this launcher at start", "When off, hold Shift while starting to see it.", kSwitchCol);
  Toggle("##launcher", &o.show_launcher);
  EndRow();
  static std::string report_note;
  BeginRow("Something wrong?", report_note.empty() ? "Saves your log, settings and PC specs in one file to send with a bug report."
                                                  : report_note.c_str(), 0.32f);
  if (GlassButton("Save a report", {g_rows.back().ctrl_w, kCtrlH * g_scale})) {
    const fs::path file = report::Save();
    report_note = file.empty() ? "Could not write to the game's folder." : "Saved " + file.filename().string() + ". Nothing was sent.";
    if (!file.empty() && !std::getenv("FFXII_BACKGROUND")) report::Show(file);
  }
  EndRow(false);
  EndCard(true);
  EndColumns();
}

struct Preset {
  const char* name;
  const char* desc;
  int shadow, msaa, postaa, hdao, aniso;
  bool soft, water, self;
};
constexpr Preset kPresets[] = {
    {"Performance", "Older PCs and laptops", 1, 0, 0, 0, 2, false, false, false},
    {"Balanced", "Most PCs", 2, 1, 1, 1, 3, true, true, true},
    {"High", "Fast graphics cards", 3, 2, 1, 1, 4, true, true, true},
    {"Maximum", "Twice the shadow detail", 4, 3, 1, 2, 4, true, true, true},
};

bool IsPreset(const Options& o, const Preset& p) {
  return o.shadow == p.shadow && o.msaa == p.msaa && o.postaa == p.postaa && o.hdao == p.hdao &&
         o.aniso == p.aniso && o.soft_particles == p.soft && o.water_high == p.water && o.self_shadow == p.self;
}

void Presets(Options& o) {
  const float s = g_scale;
  const ImVec2 p = ImGui::GetCursorScreenPos();
  const float w = ImGui::GetContentRegionAvail().x, gap = 16 * s;
  const float cw = (w - gap * 3) / 4, ch = 84 * s;
  ImDrawList* d = ImGui::GetWindowDrawList();
  for (int i = 0; i < 4; i++) {
    const Preset& pr = kPresets[i];
    const ImVec2 a{p.x + i * (cw + gap), p.y};
    ImGui::SetCursorScreenPos(a);
    ImGui::PushID(i);
    if (ImGui::InvisibleButton("preset", {cw, ch})) {
      o.shadow = pr.shadow, o.msaa = pr.msaa, o.postaa = pr.postaa, o.hdao = pr.hdao, o.aniso = pr.aniso;
      o.soft_particles = pr.soft, o.water_high = pr.water, o.self_shadow = pr.self;
    }
    const bool hover = ImGui::IsItemHovered();
    ImGui::PopID();
    const bool on = IsPreset(o, pr);
    const float k = Anim(ImGui::GetItemID(), on ? 1.0f : hover ? 0.4f : 0.0f);
    const ImVec2 b{a.x + cw, a.y + ch};
    Glass(d, a, b, 16 * s, 0.5f - 0.12f * k, k);
    if (k > 0.01f) {
      d->AddRect(a, b, Gold(0.9f * k), 16 * s, 0, 1.5f * s);
      for (int g = 1; g <= 3; g++)
        d->AddRect({a.x - g * 2 * s, a.y - g * 2 * s}, {b.x + g * 2 * s, b.y + g * 2 * s}, Gold(0.07f * k * (4 - g)),
                   (16 + 2 * g) * s, 0, 2 * s);
    }
    for (int q = 0; q < 4; q++) {
      const ImVec2 c{a.x + 26.5f * s + q * 13 * s, a.y + 20 * s};
      const float r = 4.5f * s;
      d->AddQuadFilled({c.x, c.y - r}, {c.x + r, c.y}, {c.x, c.y + r}, {c.x - r, c.y},
                       q <= i ? Mix(Ice(0.8f), GoldLight(), k) : Col(255, 255, 255, 0.14f));
    }
    d->AddText(g_head, g_head->FontSize, {a.x + 22 * s, a.y + 30 * s}, on ? GoldLight() : TextCol(), pr.name);
    d->AddText(g_small, g_small->FontSize, {a.x + 22 * s, a.y + 32 * s + g_head->FontSize}, Muted(), pr.desc);
  }
  ImGui::SetCursorScreenPos({p.x, p.y + ch});
  ImGui::Dummy({w, 16 * s - ImGui::GetStyle().ItemSpacing.y});
}

void PageGraphics(Options& o) {
  Presets(o);
  Columns("graphics");
  BeginCard("Renderer");
  BeginRow("Graphics API", "Vulkan runs through DXVK.");
  Segmented("api", &o.renderer, kRendererShort);
  EndRow();
  char rs[48];
  const auto [mw, mh] = o.modes[o.res];
  std::snprintf(rs, sizeof rs, "%.2fx", o.render_scale);
  char rdesc[64];
  std::snprintf(rdesc, sizeof rdesc, "Draws %d x %d.%s", int(mw * o.render_scale), int(mh * o.render_scale),
                o.render_scale > 1.01f ? " Sharper, much slower." : "");
  BeginRow("Render scale", rdesc);
  if (Slider("##rscale", &o.render_scale, 0.5f, 2.0f, rs)) o.render_scale = std::round(o.render_scale * 20) / 20;
  EndRow();
  char sh[16];
  if (o.sharpen < 0.005f) std::snprintf(sh, sizeof sh, "Off");
  else std::snprintf(sh, sizeof sh, "%.2f", o.sharpen);
  BeginRow("Sharpening", "Crisper edges after anti-aliasing.");
  if (Slider("##sharpen", &o.sharpen, 0.0f, 1.0f, sh)) o.sharpen = std::round(o.sharpen * 20) / 20;
  EndRow(false);
  EndCard();

  BeginCard("Shadows and light");
  BeginRow("Shadow detail", nullptr, 0.66f);
  Segmented("shadow", &o.shadow, kShadowNames);
  EndRow();
  BeginRow("Shadow edges", nullptr, 0.66f);
  Segmented("sharp", &o.sharp, kSharpNames);
  EndRow();
  BeginRow("Ambient occlusion");
  Segmented("hdao", &o.hdao, kHdaoShort);
  EndRow();
  BeginRow("Character self-shadows", nullptr, kSwitchCol);
  Toggle("##selfsh", &o.self_shadow);
  EndRow();
  BeginRow("Glare", "Bloom around bright light.", kSwitchCol);
  Toggle("##glare", &o.glare);
  EndRow(false);
  EndCard();

  BeginCard("Effects");
  BeginRow("Soft particles", "Smoke and magic blend into the scene.", kSwitchCol);
  Toggle("##softp", &o.soft_particles);
  EndRow();
  BeginRow("High quality water", nullptr, kSwitchCol);
  Toggle("##water", &o.water_high);
  EndRow(false);
  EndCard(true);

  ImGui::TableNextColumn();
  BeginCard("Image");
  BeginRow("Anti-aliasing (MSAA)");
  Segmented("msaa", &o.msaa, kMsaaNames);
  EndRow();
  BeginRow("Edge smoothing", "TAA is the smoothest. Not used with interpolation.");
  Segmented("postaa", &o.postaa, kPostAaShort);
  EndRow();
  BeginRow("Texture filtering", nullptr, 0.62f);
  Segmented("aniso", &o.aniso, kAnisoNames);
  EndRow();
  BeginRow("Depth of field", "Blurs the distance. Scenes keeps it for story scenes only; Subtle blurs less.", 0.62f);
  Segmented("dof", &o.dof, kDofNames);
  EndRow(false);
  EndCard();

  BeginCard("New effects", "Extras the original game does not have.");
  for (int i = 0; i < render_fx::kCount; i++) {
    const render_fx::Option& e = render_fx::At(i);
    BeginRow(e.label, e.help, render_fx::Choices(i) > 2 ? 0.56f : kSwitchCol);
    if (render_fx::Choices(i) > 2) {
      Segmented(e.key, &o.fx[i], e.names);
    } else {
      bool on = o.fx[i] != 0;
      if (Toggle((std::string("##") + e.key).c_str(), &on)) o.fx[i] = on;
    }
    EndRow(i + 1 < render_fx::kCount);
  }
  EndCard(true);

  EndColumns();
}

float KeycapWidth(const char* key) {
  return std::max(30 * g_scale, g_semi->CalcTextSizeA(g_small->FontSize, FLT_MAX, 0, key).x + 18 * g_scale);
}

void Keycap(ImDrawList* d, ImVec2& p, const char* key) {
  const float s = g_scale;
  const ImVec2 ts = g_semi->CalcTextSizeA(g_small->FontSize, FLT_MAX, 0, key);
  const float w = KeycapWidth(key), h = 30 * s;
  d->AddRectFilled({p.x, p.y + 3 * s}, {p.x + w, p.y + h + 3 * s}, Col(0, 0, 0, 0.40f), 7 * s);
  d->AddRectFilled(p, {p.x + w, p.y + h}, Col(255, 255, 255, 0.12f), 7 * s);
  d->AddRect(p, {p.x + w, p.y + h}, Col(255, 255, 255, 0.20f), 7 * s);
  d->AddText(g_semi, g_small->FontSize, {p.x + (w - ts.x) * 0.5f, CapTop(g_semi, g_small->FontSize, p.y + h * 0.5f)}, TextCol(), key);
  p.x += w + 6 * s;
}

void PageControls(Options& o) {
  const float s = g_scale;
  Columns("controls");
  BeginCard("Keyboard", "Controllers work without setup.");
  ImDrawList* d = ImGui::GetWindowDrawList();
  struct Choice {
    const char* name;
    const char* desc;
    int value;
  };
  const Choice choices[] = {{"Recommended", "WASD to move, arrows for menus, Enter and Backspace", 1},
                            {"Original", "The game's own key layout", 0}};
  const float w = ImGui::GetContentRegionAvail().x;
  for (const Choice& c : choices) {
    const ImVec2 a = ImGui::GetCursorScreenPos();
    const float ch = 62 * s, ty = a.y + (ch - g_semi->FontSize - g_small->FontSize - 1 * s) * 0.5f;
    const ImVec2 b{a.x + w, a.y + ch};
    if (ImGui::InvisibleButton(c.name, {w, ch})) o.keys = c.value;
    const bool hover = ImGui::IsItemHovered();
    const float k = Anim(ImGui::GetItemID(), o.keys == c.value ? 1.0f : 0.0f);
    d->AddRectFilled(a, b, Mix(Col(255, 255, 255, hover ? 0.08f : 0.05f), Col(226, 190, 116, 0.16f), k), 12 * s);
    d->AddRect(a, b, Mix(Col(255, 255, 255, 0.10f), Gold(0.85f), k), 12 * s, 0, 1.2f * s);
    const ImVec2 c0{a.x + 26 * s, a.y + 31 * s};
    d->AddCircle(c0, 9 * s, Mix(Muted(), Gold(), k), 0, 1.6f * s);
    if (k > 0.05f) d->AddCircleFilled(c0, 5 * s * k, Gold());
    d->AddText(g_semi, g_semi->FontSize, {a.x + 48 * s, ty}, TextCol(), c.name);
    d->AddText(g_small, g_small->FontSize, {a.x + 48 * s, ty + g_semi->FontSize + 1 * s}, Muted(), c.desc);
  }
  if (o.keys < 0) {
    ImGui::PushStyleColor(ImGuiCol_Text, ImGui::ColorConvertU32ToFloat4(Muted()));
    ImGui::TextWrapped("Your keymap.ini has your own keys. Pick a layout above to replace them.");
    ImGui::PopStyleColor();
  }
  ImGui::Dummy({0, 0});
  BeginRow("Confirm button");
  Segmented("decide", &o.decide, kDecideShort);
  EndRow();
  BeginRow("Button icons", "Controller prompts in menus. Also in Config while playing.");
  Segmented("icons", &o.icons, kIconNames);
  EndRow();
  BeginRow("Controls card at next start", "F4 shows it in the field at any time.", kSwitchCol);
  Toggle("##card", &o.card);
  EndRow(false);
  EndCard();

  auto key_row = [&](const char* label, const std::vector<const char*>& caps, bool line) {
    BeginRow(label, nullptr, 0.58f);
    ImVec2 p = ImGui::GetCursorScreenPos();
    float kw = -6 * s;
    for (const char* k : caps) kw += KeycapWidth(k) + 6 * s;
    p.x += g_rows.back().ctrl_w - kw, p.y += (kCtrlH - 30) * 0.5f * s;
    for (const char* k : caps) Keycap(ImGui::GetWindowDrawList(), p, k);
    EndRow(line);
  };
  BeginCard("While playing");
  key_row("Mods menu", {"F5"}, true);
  key_row("Field of view", {"F9", "F10"}, false);
  EndCard(true);

  ImGui::TableNextColumn();
  BeginCard("Recommended keys");
  const std::vector<std::pair<const char*, std::vector<const char*>>> keys = {
      {"Move", {"W", "A", "S", "D"}},
      {"Camera", {"Q", "E", "R", "F"}},
      {"Confirm / cancel", {"Enter", "Backspace"}},
      {"Main menu", {"Tab"}},
      {"Pause", {"Esc"}},
      {"Map", {"M"}},
      {"Battle shortcuts", {"1", "2", "3", "4"}},
      {"Walk", {"Shift"}},
      {"Game speed", {"F1", "F2", "F3"}},
      {"Controls card", {"F4"}},
  };
  ImGui::BeginDisabled(o.keys != 1);
  for (size_t i = 0; i < keys.size(); i++) key_row(keys[i].first, keys[i].second, i + 1 < keys.size());
  ImGui::EndDisabled();
  EndCard(true);
  EndColumns();
}

// --- Mod manager ---

std::wstring PickModPath(HWND owner, bool folder) {
  std::wstring out;
  IFileOpenDialog* dlg = nullptr;
  if (FAILED(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_IFileOpenDialog,
                              reinterpret_cast<void**>(&dlg))))
    return out;
  DWORD opts = 0;
  dlg->GetOptions(&opts);
  dlg->SetOptions(opts | FOS_FORCEFILESYSTEM | (folder ? FOS_PICKFOLDERS : 0));
  dlg->SetTitle(folder ? L"Choose a mod folder (it holds mod.ini)" : L"Choose a mod archive");
  if (!folder) {
    const COMDLG_FILTERSPEC types[] = {{L"Mod archives (*.zip)", L"*.zip"}};
    dlg->SetFileTypes(1, types);
  }
  if (SUCCEEDED(dlg->Show(owner))) {
    IShellItem* item = nullptr;
    if (SUCCEEDED(dlg->GetResult(&item))) {
      PWSTR p = nullptr;
      if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &p))) {
        out = p;
        CoTaskMemFree(p);
      }
      item->Release();
    }
  }
  dlg->Release();
  return out;
}

// Unpacks a zip with the tar.exe Windows ships (10 1803 and later).
bool Unzip(const fs::path& zip, const fs::path& to) {
  wchar_t sys[MAX_PATH];
  GetSystemDirectoryW(sys, MAX_PATH);
  std::wstring cmd = L"\"" + std::wstring(sys) + L"\\tar.exe\" -xf \"" + zip.wstring() + L"\" -C \"" + to.wstring() + L"\"";
  STARTUPINFOW si{sizeof si};
  PROCESS_INFORMATION pi{};
  if (!CreateProcessW(nullptr, cmd.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi))
    return false;
  WaitForSingleObject(pi.hProcess, 120000);
  DWORD code = 1;
  GetExitCodeProcess(pi.hProcess, &code);
  CloseHandle(pi.hThread);
  CloseHandle(pi.hProcess);
  return code == 0;
}

// Installs a dropped or picked mod (a folder or a .zip holding one or more mod folders) into
// the mods folder. A mod already there under the same folder name is updated in place.
std::string InstallMod(const fs::path& src, const std::string& root) {
  std::error_code ec;
  fs::path from = src;
  fs::path temp;
  std::string ext = U8(src.extension());
  std::transform(ext.begin(), ext.end(), ext.begin(), ::tolower);
  if (fs::is_regular_file(src, ec)) {
    if (ext != ".zip") return "Not a mod: " + U8(src.filename()) + " (drop a folder or a .zip)";
    temp = fs::temp_directory_path(ec) / ("ffxii-mod-" + std::to_string(GetTickCount64()));
    fs::create_directories(temp, ec);
    if (!Unzip(src, temp)) {
      fs::remove_all(temp, ec);
      return "Could not unpack " + U8(src.filename());
    }
    from = temp;
  }
  std::vector<fs::path> found;
  if (fs::is_regular_file(from / "mod.ini", ec)) found.push_back(from);
  else
    for (int depth = 0; depth < 2 && found.empty(); depth++)
      for (auto it = fs::recursive_directory_iterator(from, ec); it != fs::recursive_directory_iterator(); it.increment(ec)) {
        if (it.depth() > depth) continue;
        if (it->is_directory(ec) && fs::is_regular_file(it->path() / "mod.ini", ec)) found.push_back(it->path());
      }
  std::string names;
  for (const fs::path& m : found) {
    const fs::path name = m == temp ? src.stem() : m.filename();
    const fs::path dst = fs::u8path(root) / name;
    fs::create_directories(dst, ec);
    fs::copy(m, dst, fs::copy_options::recursive | fs::copy_options::overwrite_existing, ec);
    names += (names.empty() ? "" : ", ") + U8(name);
  }
  if (!temp.empty()) fs::remove_all(temp, ec);
  if (found.empty()) return "No mod.ini in " + U8(src.filename()) + ": not a mod";
  return (found.size() == 1 ? "Installed " : "Installed mods: ") + names;
}

bool RecycleFolder(const std::string& dir) {
  std::wstring from = Wide(dir);
  from.push_back(L'\0');
  SHFILEOPSTRUCTW op{};
  op.wFunc = FO_DELETE;
  op.pFrom = from.c_str();
  op.fFlags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI;
  return SHFileOperationW(&op) == 0 && !op.fAnyOperationsAborted;
}

// Writes priority = N into a mod's mod.ini, replacing the line or adding one.
void SetModPriority(const mods::ModInfo& m, int value) {
  const fs::path ini = fs::u8path(m.root) / "mod.ini";
  std::string text, out, line;
  if (!ffxii::ReadForRewrite(ini, text) || text.empty()) {
    std::fprintf(stderr, "[launcher] cannot read %s, so its priority stays\n", U8(ini).c_str());
    return;
  }
  bool done = false;
  std::istringstream lines(text);
  while (std::getline(lines, line)) {
    std::string key = line.substr(0, line.find('='));
    key.erase(std::remove_if(key.begin(), key.end(), ::isspace), key.end());
    if (!done && line.find('=') != std::string::npos && key == "priority") {
      out += "priority = " + std::to_string(value) + (line.size() && line.back() == '\r' ? "\r\n" : "\n");
      done = true;
    } else {
      out += line + "\n";
    }
  }
  if (!done) out += "priority = " + std::to_string(value) + "\n";
  if (!ffxii::WriteFileSafely(ini, out)) std::fprintf(stderr, "[launcher] cannot write %s\n", U8(ini).c_str());
}

void Badge(ImDrawList* d, ImVec2& p, const char* text, ImU32 col) {
  const float s = g_scale;
  const ImVec2 ts = g_small->CalcTextSizeA(g_small->FontSize * 0.86f, FLT_MAX, 0, text);
  const ImVec2 b{p.x + ts.x + 14 * s, p.y + ts.y + 4 * s};
  d->AddRectFilled(p, b, (col & 0x00FFFFFF) | 0x26000000, 6 * s);
  d->AddRect(p, b, (col & 0x00FFFFFF) | 0x70000000, 6 * s);
  d->AddText(g_small, g_small->FontSize * 0.86f, {p.x + 7 * s, p.y + 2 * s}, col, text);
  p.x = b.x + 6 * s;
}

void PageMods(Options& o, HWND hwnd) {
  const float s = g_scale;
  static char search[128] = "";
  static int selected = [] { const char* e = std::getenv("FFXII_LAUNCHER_MOD"); return e ? std::atoi(e) : 0; }();  // test shots
  static std::string remove_armed;
  ImDrawList* d = ImGui::GetWindowDrawList();
  const float bar = ImGui::GetStyle().ScrollbarSize;
  const float w = ImGui::GetContentRegionAvail().x - bar;  // the details scroll in the margin

  // Toolbar.
  const ImVec2 tp = ImGui::GetCursorScreenPos();
  ImGui::SetNextItemWidth(w * 0.34f);
  ImGui::PushStyleVar(ImGuiStyleVar_FramePadding, ImVec2{14 * s, (kCtrlH * s - ImGui::GetFontSize()) * 0.5f});
  ImGui::PushStyleColor(ImGuiCol_FrameBg, ImVec4(0, 0, 0, 0.25f));
  ImGui::InputTextWithHint("##search", "Search mods", search, sizeof search);
  ImGui::PopStyleColor();
  ImGui::PopStyleVar();
  float x = tp.x + w;
  auto right_button = [&](const char* label, bool accent = false) {
    const float bw = TextSize(g_semi, label).x + 30 * s;
    x -= bw;
    ImGui::SetCursorScreenPos({x, tp.y});
    x -= 10 * s;
    return GlassButton(label, {bw, kCtrlH * s}, accent);
  };
  if (right_button("Add mod (.zip)", true)) {
    const std::wstring p = PickModPath(hwnd, false);
    if (!p.empty()) Toast(InstallMod(fs::path(p), o.mods_root)), LoadMods(o);
  }
  if (right_button("Add folder")) {
    const std::wstring p = PickModPath(hwnd, true);
    if (!p.empty()) Toast(InstallMod(fs::path(p), o.mods_root)), LoadMods(o);
  }
  if (right_button("Open mods folder")) {
    std::error_code ec;
    fs::create_directories(fs::u8path(o.mods_root), ec);
    ShellExecuteW(nullptr, L"open", Wide(o.mods_root).c_str(), nullptr, nullptr, SW_SHOWNORMAL);
  }
  if (right_button("Refresh")) LoadMods(o);
  ImGui::SetCursorScreenPos({tp.x, tp.y + kCtrlH * s + 12 * s});

  // Summary.
  int active = 0;
  for (const mods::ModInfo& m : o.mod_list)
    if (!o.mods_off.count(m.id) && m.off_reason.empty()) active++;
  char summary[160];
  std::snprintf(summary, sizeof summary, "%zu installed   \xC2\xB7   %d active   \xC2\xB7   %zu file conflicts settled by load order",
                o.mod_list.size(), active, o.conflicts.size());
  ImGui::PushStyleColor(ImGuiCol_Text, ImGui::ColorConvertU32ToFloat4(Muted()));
  ImGui::TextUnformatted(summary);
  ImGui::PopStyleColor();
  ImGui::Dummy({0, 2 * s});

  const ImVec2 lp = ImGui::GetCursorScreenPos();
  const float avail_h = ImGui::GetContentRegionAvail().y;
  if (o.mod_list.empty()) {
    // Nothing installed: one drop area across the page.
    const ImVec2 b{lp.x + w, lp.y + avail_h - 2 * s}, c{(lp.x + b.x) * 0.5f, (lp.y + b.y) * 0.5f};
    Glass(d, lp, b, 16 * s);
    const ImVec2 ia{lp.x + 18 * s, lp.y + 18 * s}, ib{b.x - 18 * s, b.y - 18 * s};
    const ImU32 line = Col(255, 255, 255, 0.20f);
    auto dashes = [&](float length, auto at) {
      const int n = std::max(1, int(length / (18 * s)));
      const float step = length / (float(n) - 0.45f);
      for (int i = 0; i < n; i++) d->AddLine(at(step * i), at(step * (i + 0.55f)), line, 1.2f * s);
    };
    for (float y : {ia.y, ib.y}) dashes(ib.x - ia.x, [&](float v) { return ImVec2{ia.x + v, y}; });
    for (float px : {ia.x, ib.x}) dashes(ib.y - ia.y, [&](float v) { return ImVec2{px, ia.y + v}; });
    const char* t1 = "Drop a mod here";
    const char* t2 = "A .zip or a folder with a mod.ini. Mods can also be switched in game.";
    const ImVec2 s1 = TextSize(g_head, t1), s2 = TextSize(g_small, t2);
    const float ty = c.y - (s1.y + 6 * s + s2.y) * 0.5f;
    d->AddText(g_head, g_head->FontSize, {c.x - s1.x * 0.5f, ty}, TextCol(), t1);
    d->AddText(g_small, g_small->FontSize, {c.x - s2.x * 0.5f, ty + s1.y + 6 * s}, Muted(), t2);
    return;
  }
  const float list_w = std::floor(w * 0.56f), gap = 20 * s, detail_w = w - list_w - gap;

  // List, highest-ranked first.
  std::vector<size_t> order;
  std::string needle = search;
  std::transform(needle.begin(), needle.end(), needle.begin(), ::tolower);
  for (size_t i = 0; i < o.mod_list.size(); i++) {
    std::string hay = o.mod_list[i].name + " " + o.mod_list[i].id + " " + o.mod_list[i].author;
    std::transform(hay.begin(), hay.end(), hay.begin(), ::tolower);
    if (needle.empty() || hay.find(needle) != std::string::npos) order.push_back(i);
  }
  std::sort(order.begin(), order.end(), [&](size_t a, size_t b) { return o.mod_list[a].rank < o.mod_list[b].rank; });
  ImGui::BeginChild("modlist", {list_w + 12 * s, avail_h}, ImGuiChildFlags_None, ImGuiWindowFlags_NoBackground);
  ImDrawList* ld = ImGui::GetWindowDrawList();
  for (size_t n = 0; n < order.size(); n++) {
    const size_t i = order[n];
    mods::ModInfo& m = o.mod_list[i];
    ImGui::PushID(m.id.c_str());
    const ImVec2 a = ImGui::GetCursorScreenPos();
    const float row_w = list_w, row_h = 72 * s;
    const ImVec2 b{a.x + row_w, a.y + row_h};
    bool on = !o.mods_off.count(m.id);
    const bool sel = int(i) == selected;
    ImGui::SetCursorScreenPos(a);
    if (ImGui::InvisibleButton("row", {row_w - 150 * s, row_h})) selected = int(i);
    const bool hover = ImGui::IsItemHovered();
    const float k = Anim(ImGui::GetID("hl"), sel ? 1.0f : hover ? 0.5f : 0.0f);
    Glass(ld, a, b, 14 * s, 0.5f - 0.1f * k, k);
    if (sel) {
      ld->AddRect(a, b, Gold(0.75f), 14 * s, 0, 1.4f * s);
      ld->AddRectFilled({a.x + 1 * s, a.y + 16 * s}, {a.x + 4 * s, b.y - 16 * s}, Gold(), 2 * s);
    }
    // Status gem.
    const ImU32 gem = !on ? Muted(0.6f) : m.off_reason.empty() ? Jade() : Ember();
    const ImVec2 gc{a.x + 24 * s, a.y + row_h * 0.5f};
    const float gr = 6 * s;
    ld->AddQuadFilled({gc.x, gc.y - gr}, {gc.x + gr * 0.7f, gc.y}, {gc.x, gc.y + gr}, {gc.x - gr * 0.7f, gc.y}, gem);
    const std::string title = m.name.empty() ? m.id : m.name;
    ld->AddText(g_semi, g_semi->FontSize, {a.x + 44 * s, a.y + 15 * s}, on ? TextCol() : Muted(), title.c_str());
    std::string sub = m.version.empty() ? "" : "v" + m.version;
    if (!m.author.empty()) sub += (sub.empty() ? "by " : "   by ") + m.author;
    if (on && !m.off_reason.empty()) sub = m.off_reason;
    if (sub.empty()) sub = m.id == "loose" ? "Loose files in the mods folder" : m.id;
    ImVec2 bp{a.x + 44 * s, a.y + 20 * s + g_semi->FontSize};
    if (!m.scripts.empty()) Badge(ld, bp, "Luau", Ice());
    if (!m.wasm.empty()) Badge(ld, bp, "WASM", Col(176, 150, 255));
    if (!m.native.empty()) Badge(ld, bp, "Native", Ember());
    if (m.files) Badge(ld, bp, (std::to_string(m.files) + " files").c_str(), Muted());
    ld->PushClipRect(bp, {b.x - 150 * s, b.y}, true);
    ld->AddText(g_small, g_small->FontSize, {bp.x, bp.y + 1 * s},
                on && !m.off_reason.empty() ? Ember() : Muted(), sub.c_str());
    ld->PopClipRect();
    // Load order arrows and the switch.
    const bool movable = m.id != "loose";
    auto arrow = [&](const char* id, bool up, float ax) {
      ImGui::SetCursorScreenPos({ax, a.y + (row_h - 30 * s) * 0.5f});
      const bool enabled = movable && (up ? n > 0 : n + 1 < order.size());
      ImGui::BeginDisabled(!enabled);
      const bool click = ImGui::InvisibleButton(id, {28 * s, 30 * s});
      const bool h = ImGui::IsItemHovered();
      ImGui::EndDisabled();
      const ImVec2 c{ax + 14 * s, a.y + row_h * 0.5f};
      const float r = 5 * s;
      const ImU32 col = !enabled ? Col(255, 255, 255, 0.12f) : h ? GoldLight() : Muted();
      if (up) ld->AddTriangleFilled({c.x - r, c.y + r * 0.5f}, {c.x + r, c.y + r * 0.5f}, {c.x, c.y - r * 0.7f}, col);
      else ld->AddTriangleFilled({c.x - r, c.y - r * 0.5f}, {c.x + r, c.y - r * 0.5f}, {c.x, c.y + r * 0.7f}, col);
      return click && enabled;
    };
    const float ax = b.x - 140 * s;
    if (arrow("up", true, ax)) {
      SetModPriority(m, o.mod_list[order[n - 1]].priority + 1);
      LoadMods(o);
      ImGui::PopID();
      break;
    }
    if (arrow("down", false, ax + 30 * s)) {
      SetModPriority(m, o.mod_list[order[n + 1]].priority - 1);
      LoadMods(o);
      ImGui::PopID();
      break;
    }
    ImGui::SetCursorScreenPos({b.x - 66 * s, a.y + (row_h - 26 * s) * 0.5f});
    if (Toggle("##on", &on, false)) {
      if (on) o.mods_off.erase(m.id);
      else o.mods_off.insert(m.id);
      LoadMods(o, false);
      ImGui::PopID();
      break;
    }
    ImGui::SetCursorScreenPos({a.x, b.y + 10 * s});
    ImGui::PopID();
  }
  const float list_at = ImGui::GetScrollY(), list_max = ImGui::GetScrollMaxY();
  ImGui::EndChild();
  FadeScroll("listfade", lp.x - 1 * s, lp.x + list_w + 1 * s, lp.y, lp.y + avail_h, list_at, list_max - list_at);

  // Details of the selected mod.
  ImGui::SetCursorScreenPos({lp.x + list_w + gap, lp.y});
  static bool detail_scrolls = false;
  ImGui::BeginChild("moddetail", {detail_w + (detail_scrolls ? bar : 0), avail_h}, ImGuiChildFlags_None, ImGuiWindowFlags_NoBackground);
  if (selected >= int(o.mod_list.size())) selected = 0;
  if (!o.mod_list.empty()) {
    const mods::ModInfo& m = o.mod_list[selected];
    BeginCard(nullptr);
    ImDrawList* dd = ImGui::GetWindowDrawList();
    const std::string title = m.name.empty() ? m.id : m.name;
    ImGui::PushFont(g_head);
    ImGui::PushStyleColor(ImGuiCol_Text, ImGui::ColorConvertU32ToFloat4(GoldLight()));
    ImGui::TextWrapped("%s", title.c_str());
    ImGui::PopStyleColor();
    ImGui::PopFont();
    std::string line = m.version.empty() ? "" : "Version " + m.version;
    if (!m.author.empty()) line += (line.empty() ? "By " : "   \xC2\xB7   By ") + m.author;
    if (!line.empty()) {
      ImGui::PushStyleColor(ImGuiCol_Text, ImGui::ColorConvertU32ToFloat4(Muted()));
      ImGui::TextUnformatted(line.c_str());
      ImGui::PopStyleColor();
    }
    ImGui::Dummy({0, 4 * s});
    ImGui::TextWrapped("%s", m.description.empty() ? "No description in mod.ini." : m.description.c_str());
    if (!m.off_reason.empty() && !o.mods_off.count(m.id)) {
      ImGui::Dummy({0, 2 * s});
      ImGui::PushStyleColor(ImGuiCol_Text, ImGui::ColorConvertU32ToFloat4(Ember()));
      ImGui::TextWrapped("Turned off: %s", m.off_reason.c_str());
      ImGui::PopStyleColor();
    }
    ImGui::Dummy({0, 8 * s});
    auto fact = [&](const char* k, const std::string& v) {
      if (v.empty()) return;
      const ImVec2 p = ImGui::GetCursorScreenPos();
      dd->AddText(g_small, g_small->FontSize, p, Muted(), k);
      ImGui::SetCursorScreenPos({p.x + 110 * s, p.y});
      ImGui::PushTextWrapPos(ImGui::GetCursorPosX() + ImGui::GetContentRegionAvail().x);
      ImGui::PushFont(g_small);
      ImGui::TextWrapped("%s", v.c_str());
      ImGui::PopFont();
      ImGui::PopTextWrapPos();
    };
    auto join = [](const std::vector<std::string>& v) {
      std::string r;
      for (const std::string& x : v) r += (r.empty() ? "" : ", ") + x;
      return r;
    };
    std::string req;
    for (const mods::Requirement& r : m.required) req += (req.empty() ? "" : ", ") + r.id + (r.min_version.empty() ? "" : " " + r.min_version + "+");
    int lost = 0;
    for (const mods::Conflict& c : o.conflicts)
      if (std::find(c.losers.begin(), c.losers.end(), m.id) != c.losers.end()) lost++;
    fact("Id", m.id);
    fact("Load order", "#" + std::to_string(m.rank + 1) + "  (priority " + std::to_string(m.priority) + ")");
    fact("Files", std::to_string(m.files) + " supplied, " + std::to_string(m.won) + " in use" +
                      (lost ? ", " + std::to_string(lost) + " taken by higher mods" : ""));
    if (m.patches) fact("Text patches", std::to_string(m.patches));
    fact("Needs", req);
    fact("Conflicts with", join(m.conflicts));
    fact("Scripts", join(m.scripts));
    fact("WebAssembly", join(m.wasm));
    fact("Native code", m.native.empty() ? "" : join(m.native) + "  (runs with full access: trusted mods only)");
    const auto added = extra_jobs::JobsIn(m.root);
    if (!added.empty()) {
      std::string names;
      for (const auto& [id, name] : added) names += (names.empty() ? "" : ", ") + name;
      fact("Adds jobs", names);
      ImGui::Dummy({0, 6 * s});
      ImGui::PushStyleColor(ImGuiCol_Text, ImGui::ColorConvertU32ToFloat4(Muted()));
      ImGui::TextUnformatted("Job picker (for every mod's added jobs)");
      ImGui::PopStyleColor();
      static const char* const kPick[] = {"List beside the wheel", "Wheel pages"};
      static int pick = config_rows::IniValue("JobPicker") == "wheel" ? 1 : 0;
      if (Segmented("##jobpicker", &pick, kPick)) config_rows::SetIniValue("JobPicker", pick ? "wheel" : "list");
    }
    ImGui::Dummy({0, 10 * s});
    if (GlassButton("Open folder")) ShellExecuteW(nullptr, L"open", Wide(m.root.empty() ? o.mods_root : m.root).c_str(),
                                                  nullptr, nullptr, SW_SHOWNORMAL);
    if (m.url.rfind("https://", 0) == 0) {
      ImGui::SameLine();
      if (GlassButton("Web page")) ShellExecuteW(nullptr, L"open", Wide(m.url).c_str(), nullptr, nullptr, SW_SHOWNORMAL);
    }
    if (m.id != "loose" && !m.root.empty()) {
      ImGui::SameLine();
      const bool armed = remove_armed == m.id;
      if (GlassButton(armed ? "Click again to remove" : "Remove")) {
        if (!armed) remove_armed = m.id;
        else {
          remove_armed.clear();
          Toast(RecycleFolder(m.root) ? "Moved " + title + " to the Recycle Bin" : "Could not remove " + title);
          LoadMods(o);
        }
      }
    }
    EndCard();
    if (!m.settings.empty()) {
      BeginCard("Settings", "Saved with the mod. Also in the game's Mods menu (F5).");
      for (size_t k = 0; k < m.settings.size(); ++k) {
        const mods::ModSetting& st = m.settings[k];
        const std::string v = mods::SettingValue(m, st.key);
        ImGui::PushID(int(k));
        BeginRow(st.label.c_str(), st.help.empty() ? nullptr : st.help.c_str(),
                 st.kind == mods::ModSetting::Slider ? 0.5f : st.kind == mods::ModSetting::Toggle ? 0.2f : 0.4f);
        if (st.kind == mods::ModSetting::Toggle) {
          bool on = v == "on";
          if (Toggle("##t", &on)) mods::SetSettingValue(m, st.key, on ? "on" : "off");
        } else if (st.kind == mods::ModSetting::Choice) {
          size_t i = 0;
          while (i < st.choices.size() && st.choices[i] != v) ++i;
          if (i == st.choices.size()) i = 0;
          if (GlassButton((st.choices[i] + "   >").c_str(), {g_rows.back().ctrl_w, 34 * s}))
            mods::SetSettingValue(m, st.key, st.choices[(i + 1) % st.choices.size()]);
        } else {
          float x = float(std::strtod(v.c_str(), nullptr));
          const bool whole = std::floor(st.min) == st.min && std::floor(st.max) == st.max && st.max - st.min <= 100;
          char text[32];
          std::snprintf(text, sizeof text, whole ? "%.0f" : "%.2f", x);
          if (Slider("##s", &x, float(st.min), float(st.max), text)) {
            if (whole) x = std::round(x);
            std::snprintf(text, sizeof text, whole ? "%.0f" : "%.2f", x);
            mods::SetSettingValue(m, st.key, text);
          }
        }
        EndRow(k + 1 < m.settings.size());
        ImGui::PopID();
      }
      EndCard();
    }
  }
  const float at = ImGui::GetScrollY(), end = ImGui::GetScrollMaxY();
  detail_scrolls = end > 0;
  ImGui::EndChild();
  const float dx = lp.x + list_w + gap;
  FadeScroll("detailfade", dx - 1 * s, dx + detail_w + 1 * s, lp.y, lp.y + avail_h, at, end - at);
}

// --- The window's frame ---

void Background(const ImVec2& size, float t) {
  const float s = g_scale;
  ImDrawList* d = ImGui::GetBackgroundDrawList();
  d->AddRectFilled({0, 0}, size, IM_COL32(8, 10, 15, 255));
  if (g_hero.srv) d->AddImage(Tex(g_hero), {g_bg.x, g_bg.y}, {g_bg.x + g_bg.z, g_bg.y + g_bg.w});
  // Darken toward the left (navigation) and the bottom, keep the characters on the right clear.
  d->AddRectFilledMultiColor({0, 0}, {size.x * 0.62f, size.y}, IM_COL32(6, 9, 16, 235), IM_COL32(6, 9, 16, 0),
                             IM_COL32(6, 9, 16, 0), IM_COL32(6, 9, 16, 235));
  d->AddRectFilledMultiColor({0, size.y * 0.45f}, size, IM_COL32(6, 9, 16, 0), IM_COL32(6, 9, 16, 0),
                             IM_COL32(6, 9, 16, 200), IM_COL32(6, 9, 16, 200));
  d->AddRectFilled({0, 0}, size, IM_COL32(6, 9, 16, 70));
  // Motes of mist drifting up.
  for (int i = 0; i < 54; i++) {
    const float seed = float(i) * 12.9898f;
    const float fx = std::fmod(std::fabs(std::sin(seed) * 43758.5453f), 1.0f);
    const float sp = 0.006f + 0.016f * std::fmod(std::fabs(std::sin(seed * 1.7f) * 9631.1f), 1.0f);
    const float fy = 1.0f - std::fmod(t * sp + fx * 3.1f, 1.0f);
    const float tw = 0.5f + 0.5f * std::sin(t * (0.8f + fx) + seed);
    const float r = (0.7f + 1.6f * std::fmod(fx * 7.3f, 1.0f)) * s;
    const ImVec2 c{size.x * std::fmod(fx * 5.13f, 1.0f) + 14 * s * std::sin(t * 0.3f + seed), size.y * fy};
    const bool blue = i % 3 == 0;
    d->AddCircleFilled(c, r * 3.0f, blue ? IM_COL32(140, 210, 255, int(12 * tw)) : IM_COL32(255, 214, 140, int(12 * tw)));
    d->AddCircleFilled(c, r, blue ? IM_COL32(190, 235, 255, int(30 + 110 * tw)) : IM_COL32(255, 226, 170, int(30 + 110 * tw)));
  }
}

void TitleBar(const ImVec2& size, HWND hwnd) {
  const float s = g_scale;
  ImDrawList* d = ImGui::GetForegroundDrawList();
  const float bw = TitleButtonsWidth() * 0.5f, h = TitleHeight();
  for (int i = 0; i < 2; i++) {
    const ImVec2 a{size.x - bw * (2 - i), 0}, b{a.x + bw, h};
    ImGui::SetCursorScreenPos(a);
    ImGui::PushID(i);
    const bool click = ImGui::InvisibleButton("tb", {bw, h});
    ImGui::PopID();
    const bool hover = ImGui::IsItemHovered();
    if (hover) d->AddRectFilled(a, b, i ? IM_COL32(196, 43, 28, 230) : IM_COL32(255, 255, 255, 30));
    const ImVec2 c{(a.x + b.x) * 0.5f, h * 0.5f};
    const ImU32 col = IM_COL32(255, 255, 255, hover ? 255 : 190);
    const float k = 5.0f * s;
    if (i == 0) d->AddLine({c.x - k, c.y}, {c.x + k, c.y}, col, 1.2f * s);
    else {
      d->AddLine({c.x - k, c.y - k}, {c.x + k, c.y + k}, col, 1.2f * s);
      d->AddLine({c.x - k, c.y + k}, {c.x + k, c.y - k}, col, 1.2f * s);
    }
    if (click) {
      if (i == 0) ShowWindow(hwnd, SW_MINIMIZE);
      else g_close = true;
    }
  }
}

// Small line icons for the navigation.
void NavIcon(ImDrawList* d, int which, ImVec2 c, ImU32 col) {
  const float s = g_scale, k = 8 * s, th = 1.5f * s;
  switch (which) {
    case 0:  // display
      d->AddRect({c.x - k, c.y - k * 0.75f}, {c.x + k, c.y + k * 0.45f}, col, 2 * s, 0, th);
      d->AddLine({c.x - k * 0.45f, c.y + k * 0.85f}, {c.x + k * 0.45f, c.y + k * 0.85f}, col, th);
      break;
    case 1:  // graphics: a gem
      d->AddQuad({c.x, c.y - k}, {c.x + k * 0.75f, c.y}, {c.x, c.y + k}, {c.x - k * 0.75f, c.y}, col, th);
      d->AddLine({c.x - k * 0.75f, c.y}, {c.x + k * 0.75f, c.y}, col, th);
      break;
    case 2:  // controls: a pad
      d->AddRect({c.x - k, c.y - k * 0.55f}, {c.x + k, c.y + k * 0.55f}, col, 5 * s, 0, th);
      d->AddLine({c.x - k * 0.6f, c.y}, {c.x - k * 0.2f, c.y}, col, th);
      d->AddLine({c.x - k * 0.4f, c.y - k * 0.2f}, {c.x - k * 0.4f, c.y + k * 0.2f}, col, th);
      d->AddCircleFilled({c.x + k * 0.45f, c.y}, 1.6f * s, col);
      break;
    default:  // mods: stacked layers
      for (int i = 0; i < 3; i++) {
        const float y = c.y - k * 0.6f + i * k * 0.55f;
        d->AddQuad({c.x, y - k * 0.35f}, {c.x + k, y}, {c.x, y + k * 0.35f}, {c.x - k, y}, col, th);
      }
  }
}

// Sidebar: the crystal, the title and the page list.
int Sidebar(const ImVec2& size, float side_w, float t, int current) {
  const float s = g_scale;
  ImDrawList* d = ImGui::GetWindowDrawList();
  const ImVec2 a{16 * s, TitleHeight() + 4 * s}, b{side_w, size.y - 16 * s};
  Glass(d, a, b, 20 * s, 0.46f);
  const float cx = (a.x + b.x) * 0.5f;
  Crystal(d, {cx, a.y + 132 * s}, 150 * s, t);
  float y = a.y + 250 * s;
  if (g_logo.srv) {
    const float lw = (b.x - a.x) - 44 * s, lh = lw * g_logo.h / g_logo.w;
    d->AddImage(Tex(g_logo), {cx - lw * 0.5f, y}, {cx + lw * 0.5f, y + lh});
    y += lh + 12 * s;
  } else {
    const float tw = SpacedWidth(g_title, g_title->FontSize, "FINAL FANTASY XII", 1 * s);
    Spaced(d, g_title, g_title->FontSize, {cx - tw * 0.5f, y}, GoldLight(), "FINAL FANTASY XII", 1 * s);
    y += g_title->FontSize + 2 * s;
    const float w2 = SpacedWidth(g_tab, g_tab->FontSize, "THE ZODIAC AGE", 5 * s);
    Spaced(d, g_tab, g_tab->FontSize, {cx - w2 * 0.5f, y}, TextCol(0.9f), "THE ZODIAC AGE", 5 * s);
    y += g_tab->FontSize + 8 * s;
  }
  const char* sub = "NATIVE PC RECOMPILATION";
  const float fs = g_tab->FontSize * 0.72f, sw = SpacedWidth(g_tab, fs, sub, 3 * s);
  Spaced(d, g_tab, fs, {cx - sw * 0.5f, y}, Gold(0.9f), sub, 3 * s);
  y += fs + 26 * s;
  d->AddRectFilledMultiColor({a.x + 24 * s, y}, {cx, y + 1}, Col(255, 255, 255, 0), Col(255, 255, 255, 0.16f),
                             Col(255, 255, 255, 0.16f), Col(255, 255, 255, 0));
  d->AddRectFilledMultiColor({cx, y}, {b.x - 24 * s, y + 1}, Col(255, 255, 255, 0.16f), Col(255, 255, 255, 0),
                             Col(255, 255, 255, 0), Col(255, 255, 255, 0.16f));
  y += 18 * s;
  const char* names[] = {"Display", "Graphics", "Controls", "Mods"};
  int pick = current;
  const float ih = 48 * s;
  for (int i = 0; i < 4; i++) {
    const ImVec2 ia{a.x + 14 * s, y + i * (ih + 6 * s)}, ib{b.x - 14 * s, ia.y + ih};
    ImGui::SetCursorScreenPos(ia);
    ImGui::PushID(i);
    if (ImGui::InvisibleButton("nav", {ib.x - ia.x, ih})) pick = i;
    const bool hover = ImGui::IsItemHovered();
    ImGui::PopID();
    const float k = Anim(ImGui::GetItemID(), i == current ? 1.0f : hover ? 0.45f : 0.0f);
    if (k > 0.01f) {
      d->AddRectFilled(ia, ib, Col(255, 255, 255, 0.09f * k), 12 * s);
      d->AddRect(ia, ib, Col(255, 255, 255, 0.10f * k), 12 * s);
    }
    if (i == current) d->AddRectFilled({ia.x, ia.y + 12 * s}, {ia.x + 3 * s, ib.y - 12 * s}, Gold(), 2 * s);
    const ImU32 col = Mix(Muted(), GoldLight(), k);
    NavIcon(d, i, {ia.x + 28 * s, (ia.y + ib.y) * 0.5f}, col);
    Spaced(d, g_tab, g_tab->FontSize, {ia.x + 52 * s, CapTop(g_tab, g_tab->FontSize, (ia.y + ib.y) * 0.5f)}, Mix(TextCol(0.8f), GoldLight(), k),
           names[i], 1.5f * s);
  }
  const std::string version = std::string("Version ") + support::kVersion;
  const ImVec2 vs = TextSize(g_small, version.c_str());
  d->AddText(g_small, g_small->FontSize, {cx - vs.x * 0.5f, b.y - 20 * s - vs.y}, Muted(0.75f), version.c_str());
  return pick;
}

// Footer: game folder status on the left, the start choice and Play on the right.
bool Footer(Options& o, HWND hwnd, ImVec2 a, ImVec2 b, float t) {
  const float s = g_scale;
  ImDrawList* d = ImGui::GetWindowDrawList();
  Glass(d, a, b, 20 * s, 0.5f);
  const bool found = IsGameDir(o.game_dir);
  // Until the game code is built from the player's copy (first_run.h), the button builds it.
  static bool ready = first_run::Ready();
  const first_run::Status st = first_run::Get();
  if (!ready && st.phase == first_run::Phase::Done) {
    ready = first_run::Ready();
    Toast("The game is built and ready to play");
    FLASHWINFO fi{sizeof fi, hwnd, FLASHW_TRAY | FLASHW_TIMERNOFG, 3, 0};
    FlashWindowEx(&fi);
  }
  const bool busy = !ready && st.Busy();
  const bool ok = found;
  const float cy = (a.y + b.y) * 0.5f, x0 = a.x + 22 * s;
  // Two lines of text, centered as one block.
  const float line1 = std::round(cy - (g_semi->FontSize + 2 * s + g_small->FontSize) * 0.5f);
  const float line2 = line1 + g_semi->FontSize + 2 * s;

  // Status.
  const ImVec2 gc{x0 + 12 * s, cy};
  const float gr = 7 * s;
  d->AddCircleFilled(gc, 12 * s, ok ? Jade(0.15f) : Ember(0.15f));
  d->AddQuadFilled({gc.x, gc.y - gr}, {gc.x + gr * 0.7f, gc.y}, {gc.x, gc.y + gr}, {gc.x - gr * 0.7f, gc.y},
                   ok ? Jade() : Ember());
  d->AddText(g_semi, g_semi->FontSize, {x0 + 38 * s, line1}, TextCol(),
             !ok ? "Choose your game folder" : ready ? "Ready to play" : busy ? "Building the game" : "Game folder found");
  std::string path = o.game_dir.empty() ? std::string("Not found") : o.game_dir;
  const float max_w = (b.x - a.x) * 0.34f;
  for (size_t cut = 0; TextSize(g_small, path.c_str()).x > max_w;) {  // drop whole folders from the front
    cut = o.game_dir.find_first_of("\\/", cut + 1);
    if (cut == std::string::npos) break;
    path = "..." + o.game_dir.substr(cut);
  }
  d->AddText(g_small, g_small->FontSize, {x0 + 38 * s, line2}, Muted(), path.c_str());
  float lx = x0 + 38 * s + TextSize(g_small, path.c_str()).x + 14 * s;
  auto link = [&](const char* text) {
    ImGui::SetCursorScreenPos({lx, line2});
    const ImVec2 ts = TextSize(g_small, text);
    const bool click = ImGui::InvisibleButton(text, ts);
    d->AddText(g_small, g_small->FontSize, {lx, line2}, ImGui::IsItemHovered() ? GoldLight() : Gold(0.85f), text);
    lx += ts.x + 14 * s;
    return click;
  };
  if (!busy && link("Change")) {
    const std::string p = PickFolder(hwnd, o.game_dir);
    if (!p.empty()) o.game_dir = NormalizeGameDir(p), LoadMods(o);
  }
  if (!ok && link("Find in Steam")) {
    const auto found = FindSteamGames();
    if (!found.empty()) o.game_dir = found[0], LoadMods(o);
  }

  // Play.
  const ImVec2 bs{210 * s, 54 * s};
  const ImVec2 pa{b.x - 16 * s - bs.x, cy - bs.y * 0.5f}, pb{pa.x + bs.x, pa.y + bs.y};
  ImGui::SetCursorScreenPos(pa);
  ImGui::BeginDisabled(!ok);
  const bool clicked = ImGui::InvisibleButton("play", bs);
  const bool hover = ImGui::IsItemHovered(), held = ImGui::IsItemActive();
  ImGui::EndDisabled();
  const float k = Anim(ImGui::GetID("play_hover"), ok && hover ? 1.0f : 0.0f, 10.0f);
  const float pulse = ok ? 0.5f + 0.5f * std::sin(t * 2.0f) : 0.0f;
  const float r = 14 * s;
  for (int g = 1; g <= 6; g++)
    d->AddRect({pa.x - g * 2 * s, pa.y - g * 2 * s}, {pb.x + g * 2 * s, pb.y + g * 2 * s},
               Gold((0.05f + 0.05f * pulse + 0.07f * k) * (7 - g) / 6.0f), r + g * 2 * s, 0, 2 * s);
  if (ok) {
    Gradient(d, pa, pb, GoldLight(), held ? GoldLight() : Mix(Gold(), GoldLight(), k * 0.6f), r);
    const float sx = pa.x + std::fmod(t * 0.3f, 1.5f) / 1.5f * (bs.x + 160 * s) - 80 * s;
    d->PushClipRect(pa, pb, true);
    d->AddQuadFilled({sx, pa.y}, {sx + 26 * s, pa.y}, {sx + 6 * s, pb.y}, {sx - 20 * s, pb.y}, Col(255, 255, 255, 0.30f));
    d->PopClipRect();
  } else {
    d->AddRectFilled(pa, pb, Col(255, 255, 255, 0.08f), r);
  }
  d->AddRect(pa, pb, ok ? Col(255, 244, 214, 0.9f) : Col(255, 255, 255, 0.12f), r, 0, 1.2f * s);
  const char* caption = ready ? "PLAY" : busy ? "STOP" : "BUILD";
  const float sp = 7 * s, tw = SpacedWidth(g_play, g_play->FontSize, caption, sp);
  Spaced(d, g_play, g_play->FontSize, {(pa.x + pb.x - tw) * 0.5f, CapTop(g_play, g_play->FontSize, cy)},
         ok ? Col(44, 30, 10) : Col(160, 160, 168), caption, sp);
  if (!ready) {
    if (clicked && ok) {
      if (busy) first_run::Stop();
      else first_run::Start(fs::u8path(o.game_dir) / "x64" / "FFXII_TZA.exe");
    }
    return false;
  }

  // Start choice, left of Play.
  const char* label = "Continue my latest save";
  const char* sub = "Skips the intro and title screen";
  const float lw = std::max(TextSize(g_semi, label).x, TextSize(g_small, sub).x);
  const float tx = pa.x - 30 * s - lw;
  d->AddText(g_semi, g_semi->FontSize, {tx, line1}, TextCol(), label);
  d->AddText(g_small, g_small->FontSize, {tx, line2}, Muted(), sub);
  ImGui::SetCursorScreenPos({tx - 60 * s, cy - 13 * s});
  Toggle("##quick", &o.quick, false);
  return clicked && ok;
}

// First start: what the build does and how far it is. Returns the height used.
float BuildCard(ImVec2 a, float width, float t) {
  const float s = g_scale;
  const first_run::Status st = first_run::Get();
  ImDrawList* d = ImGui::GetWindowDrawList();
  // Room for the bar while building, or for a long error.
  const float pad = 22 * s, h = (st.Busy() || st.phase == first_run::Phase::Failed ? 132 : 108) * s;
  const ImVec2 b{a.x + width, a.y + h};
  Glass(d, a, b, 20 * s, 0.6f, 0.3f);
  std::string title, line;
  using P = first_run::Phase;
  char text[160];
  switch (st.phase) {
    case P::Checking:
    case P::Translating:
      title = "Reading your copy of the game";
      line = "This takes a minute or two.";
      break;
    case P::Compiling: {
      std::snprintf(text, sizeof text, "Building the game: %d of %d parts", st.done, st.total);
      title = text;
      const int m = int(st.seconds_left / 60) + 1;
      if (st.seconds_left < 0) line = "Working out how long this takes...";
      else if (m < 2) line = "Less than a minute left.";
      else line = "About " + std::to_string(m) + " minutes left.";
      line += " You can change settings meanwhile.";
      break;
    }
    case P::Linking:
      title = "Finishing";
      line = "Putting the parts together.";
      break;
    case P::Failed:
      title = "The build stopped";
      line = st.error;
      break;
    default:
      title = first_run::CanResume() ? "The build is not finished" : "One step before you play";
      line = first_run::CanResume()
                 ? "Press Build to go on from where it stopped."
                 : "This program contains no game code. Press Build and it makes the game from your own copy, on this PC. "
                   "It needs to do this once, usually 10 to 40 minutes, and 1.5 GB of free space while it works.";
  }
  float y = a.y + 16 * s;
  d->AddText(g_head, g_head->FontSize, {a.x + pad, y}, TextCol(), title.c_str());
  if (st.Busy()) {
    std::snprintf(text, sizeof text, "%d%%", int(st.fraction * 100));
    d->AddText(g_head, g_head->FontSize, {b.x - pad - TextSize(g_head, text).x, y}, GoldLight(), text);
  }
  y += g_head->FontSize + 8 * s;
  d->PushClipRect(a, {b.x, b.y - 6 * s}, true);
  d->AddText(g_body, g_body->FontSize, {a.x + pad, y}, st.phase == P::Failed ? Ember() : Muted(), line.c_str(), nullptr,
             width - 2 * pad);
  d->PopClipRect();
  if (st.Busy()) {
    const ImVec2 p{a.x + pad, b.y - 34 * s}, q{b.x - pad, p.y + 12 * s};
    d->AddRectFilled(p, q, Col(255, 255, 255, 0.10f), 6 * s);
    const float x = p.x + std::max(12 * s, (q.x - p.x) * float(st.fraction));
    Gradient(d, p, {x, q.y}, GoldLight(), Gold(), 6 * s);
    const float sx = p.x + std::fmod(t * 0.35f, 1.0f) * (x - p.x);
    d->PushClipRect(p, {x, q.y}, true);
    d->AddRectFilled({sx - 14 * s, p.y}, {sx + 14 * s, q.y}, Col(255, 255, 255, 0.28f), 6 * s);
    d->PopClipRect();
  }
  return h;
}

// Returns true when Play was pressed.
bool Frame(Options& o, HWND hwnd) {
  const float s = g_scale;
  const ImVec2 size = ImGui::GetIO().DisplaySize;
  const float t = float(ImGui::GetTime());
  PlaceBackground(size, t);
  Background(size, t);

  ImGui::SetNextWindowPos({0, 0});
  ImGui::SetNextWindowSize(size);
  ImGui::Begin("launcher", nullptr,
               ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoMove | ImGuiWindowFlags_NoSavedSettings |
                   ImGuiWindowFlags_NoBringToFrontOnFocus | ImGuiWindowFlags_NoBackground);
  ImGui::PushFont(g_body);
  static int tab = [] {
    const char* e = std::getenv("FFXII_LAUNCHER_TAB");
    return e ? std::clamp(std::atoi(e), 0, 3) : 0;
  }();

  // Mods dropped on the window install at once.
  if (!g_drops.empty()) {
    std::string msg;
    for (const std::wstring& p : g_drops) msg = InstallMod(fs::path(p), o.mods_root);
    if (g_drops.size() > 1) msg = "Installed " + std::to_string(g_drops.size()) + " drops; last: " + msg;
    g_drops.clear();
    Toast(msg);
    LoadMods(o);
    tab = 3;
  }

  const float side_w = 300 * s;
  tab = Sidebar(size, side_w, t, tab);

  const float x0 = side_w + 28 * s, x1 = size.x - 24 * s;
  const float foot_h = 84 * s, foot_y = size.y - 16 * s - foot_h;
  // Page heading.
  const char* titles[] = {"Display", "Graphics", "Controls", "Mods"};
  const char* subs[] = {"Screen, picture and smoothness", "Presets and every detail of the image",
                        "Keyboard layout and buttons", "Install, order and switch mods"};
  ImDrawList* d = ImGui::GetWindowDrawList();
  const float hy = TitleHeight() + 6 * s;
  d->AddText(g_h1, g_h1->FontSize, {x0, hy}, TextCol(), titles[tab]);
  d->AddText(g_small, g_small->FontSize, {x0 + 1 * s, hy + g_h1->FontSize + 2 * s}, Muted(), subs[tab]);
  float top = hy + g_h1->FontSize + g_small->FontSize + 22 * s;
  if (!code::Loaded()) top += BuildCard({x0, top}, x1 - x0, t) + 14 * s;

  ImGui::SetCursorScreenPos({x0 - 6 * s, top});
  ImGui::PushStyleVar(ImGuiStyleVar_WindowPadding, ImVec2{6 * s, 2 * s});
  // The scrollbar sits in the margin, so the cards always end where the footer ends.
  static bool scrolls[4] = {};
  static const char* shot_scroll = std::getenv("FFXII_LAUNCHER_SCROLL");  // test shots: 1 = the page's end
  ImGui::BeginChild("content", {x1 - x0 + 12 * s + (scrolls[tab] || tab == 3 ? ImGui::GetStyle().ScrollbarSize : 0), foot_y - top - 14 * s}, ImGuiChildFlags_AlwaysUseWindowPadding,
                    ImGuiWindowFlags_NoBackground);
  ImGui::PopStyleVar();
  ImGui::PushStyleVar(ImGuiStyleVar_CellPadding, ImVec2{8 * s, 0});
  switch (tab) {
    case 0: PageDisplay(o); break;
    case 1: PageGraphics(o); break;
    case 2: PageControls(o); break;
    default: PageMods(o, hwnd); break;
  }
  ImGui::PopStyleVar();
  scrolls[tab] = ImGui::GetScrollMaxY() > 0;
  if (shot_scroll) ImGui::SetScrollY(ImGui::GetScrollMaxY());
  const float above = ImGui::GetScrollY(), below = ImGui::GetScrollMaxY() - above;
  ImGui::EndChild();
  FadeScroll("fade", x0 - 6 * s, x1 + 1 * s, top, foot_y - 14 * s, above, below);

  const bool play = Footer(o, hwnd, {x0, foot_y}, {x1, foot_y + foot_h}, t) ||
                    (code::Loaded() && IsGameDir(o.game_dir) && ImGui::IsKeyPressed(ImGuiKey_Enter) && !ImGui::GetIO().WantTextInput);

  // Toast above the footer.
  const float age = float(ImGui::GetTime() - g_toast_time);
  if (age < 5.0f && !g_toast.empty()) {
    const float al = std::min(1.0f, std::min(age * 4, (5.0f - age) * 2));
    ImDrawList* f = ImGui::GetForegroundDrawList();
    const ImVec2 ts = TextSize(g_semi, g_toast.c_str());
    const ImVec2 ta{(x0 + x1 - ts.x) * 0.5f - 22 * s, foot_y - 62 * s + (1 - al) * 10 * s};
    const ImVec2 tb{ta.x + ts.x + 44 * s, ta.y + 44 * s};
    ImGui::GetStyle().Alpha = al;
    Glass(f, ta, tb, 22 * s, 0.75f, 0.4f);
    f->AddText(g_semi, g_semi->FontSize, {ta.x + 22 * s, ta.y + (44 * s - ts.y) * 0.5f}, TextCol(), g_toast.c_str());
    ImGui::GetStyle().Alpha = 1.0f;
  }
  TitleBar(size, hwnd);
  ImGui::PopFont();
  ImGui::End();
  return play;
}

}  // namespace

bool IsGameDir(const std::string& dir) {
  if (dir.empty()) return false;
  std::error_code ec;
  const fs::path p = fs::u8path(dir);
  return fs::is_regular_file(p / "x64" / "FFXII_TZA.exe", ec) && fs::is_regular_file(p / "FFXII_TZA.vbf", ec);
}

bool ShowAtStart() {
  if (GetAsyncKeyState(VK_SHIFT) & 0x8000) return true;
  return config_rows::IniValue("Launcher") != "0";
}

std::string SavedGameDir() {
  const std::string saved = config_rows::IniValue("GameDir");
  if (IsGameDir(saved)) return saved;
  const auto found = FindSteamGames();
  return found.empty() ? std::string() : found[0];
}

Choice Run(const std::string& game_dir) {
  Choice choice;
  // A double-clicked console exe owns a console window of its own; hide it.
  DWORD procs[2];
  if (GetConsoleProcessList(procs, 2) == 1) FreeConsole();
  using SetCtx = BOOL(WINAPI*)(HANDLE);
  if (auto f = reinterpret_cast<SetCtx>(reinterpret_cast<void*>(
          GetProcAddress(GetModuleHandleW(L"user32.dll"), "SetProcessDpiAwarenessContext"))))
    f(reinterpret_cast<HANDLE>(static_cast<intptr_t>(-4)));
  CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

  Options o;
  o.game_dir = IsGameDir(game_dir) ? game_dir : SavedGameDir();
  if (o.game_dir.empty()) o.game_dir = game_dir;
  Load(o);

  WNDCLASSEXW wc{sizeof wc};
  wc.style = CS_CLASSDC;
  wc.lpfnWndProc = WndProc;
  wc.hInstance = GetModuleHandleW(nullptr);
  wc.hIcon = LoadIconW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1));
  wc.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512));
  wc.lpszClassName = L"FFXIIRecompLauncher";
  RegisterClassExW(&wc);
  POINT origin{0, 0};
  HMONITOR mon = MonitorFromPoint(origin, MONITOR_DEFAULTTOPRIMARY);
  const float scale = ImGui_ImplWin32_GetDpiScaleForMonitor(mon);
  MONITORINFO mi{sizeof mi};
  GetMonitorInfoW(mon, &mi);
  g_scale = scale;
  const int w = std::min(int(1280 * scale), int((mi.rcWork.right - mi.rcWork.left) * 0.94f));
  const int h = std::min(int(820 * scale), int((mi.rcWork.bottom - mi.rcWork.top) * 0.94f));
  const int x = mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - w) / 2;
  const int y = mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - h) / 2;
  HWND hwnd = CreateWindowExW(0, wc.lpszClassName, L"FINAL FANTASY XII THE ZODIAC AGE - Launcher",
                              WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU, x, y, w, h, nullptr, nullptr, wc.hInstance, nullptr);
  const BOOL dark = TRUE;
  DwmSetWindowAttribute(hwnd, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark, sizeof dark);
  const int round = 2;  // DWMWCP_ROUND
  DwmSetWindowAttribute(hwnd, 33 /* DWMWA_WINDOW_CORNER_PREFERENCE */, &round, sizeof round);
  const MARGINS shadow{0, 0, 0, 1};  // keeps the system shadow on a frameless window
  DwmExtendFrameIntoClientArea(hwnd, &shadow);
  SetWindowPos(hwnd, nullptr, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
  if (!InitD3d(hwnd)) {
    std::fprintf(stderr, "[launcher] no Direct3D 11 device; starting the game without the launcher\n");
    DestroyWindow(hwnd);
    UnregisterClassW(wc.lpszClassName, wc.hInstance);
    choice.play = IsGameDir(o.game_dir);
    choice.game_dir = o.game_dir;
    return choice;
  }
  ShowWindow(hwnd, SW_SHOWDEFAULT);
  UpdateWindow(hwnd);

  IMGUI_CHECKVERSION();
  ImGui::CreateContext();
  ImGui::GetIO().IniFilename = nullptr;
  Style(scale);
  Fonts(scale);
  ImGui_ImplWin32_Init(hwnd);
  ImGui_ImplDX11_Init(g_dev, g_ctx);
  LoadArt();
  DragAcceptFiles(hwnd, TRUE);

  // FFXII_LAUNCHER_SHOT=<file.bmp>: save the tenth frame (the layout has settled) and close (tests).
  // With FFXII_LAUNCHER_BUILD=<n>: build the game first and wait for n finished parts.
  const char* shot = std::getenv("FFXII_LAUNCHER_SHOT");
  const char* shot_build = shot ? std::getenv("FFXII_LAUNCHER_BUILD") : nullptr;
  if (shot_build && !first_run::Ready() && IsGameDir(o.game_dir))
    first_run::Start(fs::u8path(o.game_dir) / "x64" / "FFXII_TZA.exe");
  int frames = 0;
  bool done = false;
  while (!done) {
    MSG msg;
    while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
      TranslateMessage(&msg);
      DispatchMessageW(&msg);
      if (msg.message == WM_QUIT) done = true;
    }
    if (done) break;
    if (g_resize_w) {
      if (g_rtv) g_rtv->Release(), g_rtv = nullptr;
      g_swap->ResizeBuffers(0, g_resize_w, g_resize_h, DXGI_FORMAT_UNKNOWN, 0);
      g_resize_w = g_resize_h = 0;
      MakeRtv();
    }
    ImGui_ImplDX11_NewFrame();
    ImGui_ImplWin32_NewFrame();
    ImGui::NewFrame();
    const bool play = Frame(o, hwnd);
    ImGui::Render();
    const float clear[4] = {0.03f, 0.04f, 0.07f, 1.0f};
    g_ctx->OMSetRenderTargets(1, &g_rtv, nullptr);
    g_ctx->ClearRenderTargetView(g_rtv, clear);
    ImGui_ImplDX11_RenderDrawData(ImGui::GetDrawData());
    if (shot_build && first_run::Get().Busy() && first_run::Get().done < std::atoi(shot_build)) frames = 0;
    if (shot && ++frames == 10) {
      // Copy the back buffer out as a 32-bit BMP.
      ID3D11Texture2D* back = nullptr;
      g_swap->GetBuffer(0, IID_PPV_ARGS(&back));
      D3D11_TEXTURE2D_DESC d;
      back->GetDesc(&d);
      d.Usage = D3D11_USAGE_STAGING;
      d.BindFlags = 0;
      d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
      d.MiscFlags = 0;
      ID3D11Texture2D* st = nullptr;
      g_dev->CreateTexture2D(&d, nullptr, &st);
      g_ctx->CopyResource(st, back);
      D3D11_MAPPED_SUBRESOURCE m;
      if (SUCCEEDED(g_ctx->Map(st, 0, D3D11_MAP_READ, 0, &m))) {
        std::ofstream out(shot, std::ios::binary);
        BITMAPFILEHEADER fh{0x4D42, DWORD(54 + d.Width * d.Height * 4), 0, 0, 54};
        BITMAPINFOHEADER ih{sizeof ih, LONG(d.Width), -LONG(d.Height), 1, 32, BI_RGB};
        out.write(reinterpret_cast<char*>(&fh), sizeof fh);
        out.write(reinterpret_cast<char*>(&ih), sizeof ih);
        for (UINT row = 0; row < d.Height; row++) {
          std::vector<uint8_t> line(static_cast<uint8_t*>(m.pData) + row * m.RowPitch,
                                    static_cast<uint8_t*>(m.pData) + row * m.RowPitch + d.Width * 4);
          for (size_t i = 0; i < line.size(); i += 4) std::swap(line[i], line[i + 2]);
          out.write(reinterpret_cast<char*>(line.data()), line.size());
        }
        g_ctx->Unmap(st, 0);
      }
      st->Release();
      back->Release();
      done = true;
    }
    g_swap->Present(1, 0);
    if (g_close) done = true;
    if (play) {
      choice.play = true;
      done = true;
    }
  }

  first_run::Stop();  // closed half way: finished parts are kept
  Save(o);
  choice.game_dir = o.game_dir;
  choice.quick = o.quick;
  FreeArt();
  ImGui_ImplDX11_Shutdown();
  ImGui_ImplWin32_Shutdown();
  ImGui::DestroyContext();
  ShutdownD3d();
  DestroyWindow(hwnd);
  UnregisterClassW(wc.lpszClassName, wc.hInstance);
  MSG msg;
  while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {}
  CoUninitialize();
  return choice;
}

}  // namespace ffxii::launcher

#else  // !_WIN32

namespace ffxii::launcher {
bool ShowAtStart() { return false; }
std::string SavedGameDir() { return {}; }
bool IsGameDir(const std::string&) { return false; }
Choice Run(const std::string& game_dir) { return {false, game_dir, false}; }
}  // namespace ffxii::launcher

#endif
