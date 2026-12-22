// In-game Mods menu: a panel drawn over the finished frame (SwARc dxgi
// g_present_overlay) with Dear ImGui. F5, or Back + Y on a pad, opens and
// closes it. While it is open the game sees a neutral pad and released keys
// (SwARc xinput g_input_capture).
//
// Up/Down pick a row, Left/Right change a value, Confirm toggles, Cancel
// closes. Turning a mod on or off rewrites ModsDisabled in ffxii_recomp.ini
// and rebuilds the file index at once: files the game opens from then on come
// from the new set; scripts, WebAssembly and native modules follow at the next
// start. Mod settings (mod.ini "setting =") save to <mod>/settings.ini and
// reach scripts at once through ffxii.mod.setting and ffxii.mod.on_change.
#include "mods_menu.h"

#include <d3d11.h>
#include <dxgi.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cfloat>
#include <cstring>
#include <map>
#include <mutex>
#include <string>
#include <vector>

#include "audio_options.h"
#include "config_rows.h"
#include "guest_globals.h"
#include "hud.h"
#include "extra_jobs.h"
#include "render_fx.h"
#include "imgui.h"
#include "imgui_impl_dx11.h"
#include "luau_mods.h"
#include "mod_index.h"
#include "mods_live.h"
#include "save_runtime.h"
#include "settings.h"
#include "viewer.h"

namespace recomp {
extern std::atomic<uint8_t> g_key_down[256];
}
namespace recomp::hle {
extern int g_hide_ui;
extern void (*g_present_overlay)(IDXGISwapChain*);
extern bool (*g_input_capture)();
extern void (*g_pad_observer)(const uint8_t* gamepad);
}  // namespace recomp::hle

namespace ffxii::mods_menu {
namespace {

std::atomic<bool> g_open{false};
std::atomic<uint16_t> g_pad{0};
// What scripts read (ffxii.input): the raw XInput state and their own capture.
std::atomic<int16_t> g_raw_pad[7];
std::atomic<bool> g_script_capture{false};
uint16_t g_pad_prev = 0;
bool g_f5_prev = false;
std::atomic<bool> g_refresh_pending{false};
std::string g_last_focus;
std::mutex g_notice_mu;
std::string g_notice;
std::chrono::steady_clock::time_point g_notice_until;

void Notice(const std::string& text) {
  std::lock_guard<std::mutex> lock(g_notice_mu);
  g_notice = text;
  g_notice_until = std::chrono::steady_clock::now() + std::chrono::milliseconds(4500);
}

// Values for ffxii.mod.setting: read from disk once, then kept here.
std::mutex g_values_mu;
std::map<std::string, mods::ModInfo> g_mods_by_id;
std::map<std::string, std::string> g_values;  // "id\nkey" -> value
bool g_values_ready = false;

void LoadMods() {
  const mods::Index ix = mods::LiveIndex();
  std::lock_guard<std::mutex> lock(g_values_mu);
  g_mods_by_id.clear();
  for (const auto& m : ix.mods) g_mods_by_id[m.id] = m;
  g_values.clear();
  g_values_ready = true;
}

bool ReadSetting(const std::string& id, const std::string& key, std::string& value) {
  {
    std::lock_guard<std::mutex> lock(g_values_mu);
    if (g_values_ready) {
      const auto v = g_values.find(id + "\n" + key);
      if (v != g_values.end()) {
        value = v->second;
        return true;
      }
    }
  }
  bool ready;
  {
    std::lock_guard<std::mutex> lock(g_values_mu);
    ready = g_values_ready;
  }
  if (!ready) LoadMods();
  std::lock_guard<std::mutex> lock(g_values_mu);
  const auto m = g_mods_by_id.find(id);
  if (m == g_mods_by_id.end()) return false;
  bool known = false;
  for (const auto& s : m->second.settings) known |= s.key == key;
  if (!known) return false;
  value = mods::SettingValue(m->second, key);
  g_values[id + "\n" + key] = value;
  return true;
}

bool WriteSettingQuiet(const std::string& id, const std::string& key, const std::string& value) {
  mods::ModInfo m;
  bool ready;
  {
    std::lock_guard<std::mutex> lock(g_values_mu);
    ready = g_values_ready;
  }
  if (!ready) LoadMods();
  {
    std::lock_guard<std::mutex> lock(g_values_mu);
    const auto it = g_mods_by_id.find(id);
    if (it == g_mods_by_id.end()) return false;
    m = it->second;
  }
  bool known = false;
  for (const auto& s : m.settings) known |= s.key == key;
  if (!known || !mods::SetSettingValue(m, key, value)) return false;
  std::lock_guard<std::mutex> lock(g_values_mu);
  g_values[id + "\n" + key] = value;
  return true;
}

void WriteSetting(const mods::ModInfo& m, const std::string& key, const std::string& value) {
  mods::SetSettingValue(m, key, value);
  {
    std::lock_guard<std::mutex> lock(g_values_mu);
    g_values[m.id + "\n" + key] = value;
  }
  luau::EmitModSettingChange(m.id, key);
}

// ---- drawing ----------------------------------------------------------------

ImU32 Col(int r, int g, int b, float a = 1.0f) { return IM_COL32(r, g, b, int(a * 255.0f + 0.5f)); }
ImU32 Gold(float a = 1.0f) { return Col(226, 190, 116, a); }
ImU32 GoldLight(float a = 1.0f) { return Col(248, 224, 164, a); }
ImU32 TextCol(float a = 1.0f) { return Col(242, 240, 234, a); }
ImU32 Muted(float a = 1.0f) { return Col(170, 178, 192, a); }
ImU32 Jade(float a = 1.0f) { return Col(120, 214, 170, a); }
ImU32 Ember(float a = 1.0f) { return Col(240, 120, 100, a); }

struct Gpu {
  ID3D11Device* dev = nullptr;
  ID3D11DeviceContext* ctx = nullptr;
  ImGuiContext* ui = nullptr;
  ImFont* body = nullptr;
  ImFont* title = nullptr;
  ImFont* small = nullptr;
  UINT font_h = 0;
  std::chrono::steady_clock::time_point last;
};
Gpu g_gpu;

struct View {
  mods::Index ix;
  std::string root;
  std::string off;  // ModsDisabled as saved
  std::string note;
  bool restart = false;
  std::map<std::string, std::string> jobs;  // mod id -> "Adds jobs: ..."
};
View g_view;

void Refresh() {
  g_view.ix = mods::LiveIndex(&g_view.root);
  g_view.off = config_rows::IniValue(mods::DisabledKey(mods::Profile()));
  g_view.jobs.clear();
  for (const auto& m : g_view.ix.mods) {
    const auto added = extra_jobs::JobsIn(m.root);
    if (added.empty()) continue;
    std::string line;
    for (size_t i = 0; i < added.size() && i < 6; ++i) line += (i ? ", " : "") + added[i].second;
    if (added.size() > 6) line += " and " + std::to_string(added.size() - 6) + " more";
    g_view.jobs[m.id] = "Adds " + std::to_string(added.size()) + (added.size() == 1 ? " job: " : " jobs: ") + line;
  }
  std::sort(g_view.ix.mods.begin(), g_view.ix.mods.end(),
            [](const mods::ModInfo& a, const mods::ModInfo& b) { return a.rank < b.rank; });
  LoadMods();
}

// Play profiles shown in the menu; a custom one from --profile or the ini
// joins the cycle while it is the current profile.
const char* const kProfiles[] = {"vanilla", "modded", "classic"};

std::string ProfileLabel(const std::string& p) {
  if (p == "vanilla") return "Vanilla";
  if (p == "modded") return "Modded";
  if (p == "classic") return "Classic (PS2 rules)";
  return p;
}

void SwitchProfile(int step) {
  std::vector<std::string> all(std::begin(kProfiles), std::end(kProfiles));
  const std::string cur = mods::Profile();
  if (std::find(all.begin(), all.end(), cur) == all.end()) all.push_back(cur);
  const int n = int(all.size());
  const int at = int(std::find(all.begin(), all.end(), cur) - all.begin());
  const std::string next = all[size_t(((at + step) % n + n) % n)];
  mods::SetProfile(next);
  config_rows::SetIniValue("Profile", next);
  mods::SetDisabled(config_rows::IniValue(mods::DisabledKey(next)));
  mods::SyncScriptMods();
  Refresh();
  g_view.note = "Profile: " + ProfileLabel(next);
  g_view.restart = true;
}

bool IsOff(const std::string& id) {
  for (const auto& s : mods::ParseIdList(g_view.off))
    if (s == id) return true;
  return false;
}

void SetOff(const mods::ModInfo& m, bool off) {
  auto ids = mods::ParseIdList(g_view.off);
  if (off) ids.insert(m.id);
  else ids.erase(m.id);
  std::vector<std::string> sorted(ids.begin(), ids.end());
  std::sort(sorted.begin(), sorted.end());
  std::string list;
  for (const auto& s : sorted) list += (list.empty() ? "" : ",") + s;
  config_rows::SetIniValue(mods::DisabledKey(mods::Profile()), list);
  mods::SetDisabled(list);
  mods::SyncScriptMods(m.id);  // Luau and WebAssembly mods load or unload at once
  if (!m.native.empty()) g_view.restart = true;
  g_view.note = m.name + (off ? " turned off" : " turned on");
  const std::string keep_note = g_view.note;
  const bool keep_restart = g_view.restart;
  Refresh();
  g_view.note = keep_note;
  g_view.restart = keep_restart;
}

void Fonts(UINT h) {
  ImGuiIO& io = ImGui::GetIO();
  io.Fonts->Clear();
  const float px = std::max(14.0f, float(h) / 1080.0f * 24.0f);
  ImFontConfig cfg;
  cfg.OversampleH = 2;
  auto load = [&](std::initializer_list<const char*> files, float size) -> ImFont* {
    for (const char* f : files) {
      const std::string p = std::string("C:\\Windows\\Fonts\\") + f;
      if (FILE* t = std::fopen(p.c_str(), "rb")) {
        std::fclose(t);
        if (ImFont* font = io.Fonts->AddFontFromFileTTF(p.c_str(), size, &cfg)) return font;
      }
    }
    return io.Fonts->AddFontDefault();
  };
  g_gpu.body = load({"segoeui.ttf", "arial.ttf"}, px);
  g_gpu.small = load({"segoeui.ttf", "arial.ttf"}, px * 0.82f);
  g_gpu.title = load({"palab.ttf", "georgiab.ttf", "constanb.ttf"}, px * 1.6f);
  ImGui_ImplDX11_InvalidateDeviceObjects();
  g_gpu.font_h = h;
}

bool Init(IDXGISwapChain* swap) {
  if (g_gpu.ui) return true;
  ID3D11Device* dev = nullptr;
  if (FAILED(swap->GetDevice(__uuidof(ID3D11Device), reinterpret_cast<void**>(&dev))) || !dev) return false;
  g_gpu.dev = dev;
  dev->GetImmediateContext(&g_gpu.ctx);
  ImGuiContext* prev = ImGui::GetCurrentContext();
  g_gpu.ui = ImGui::CreateContext();
  ImGui::SetCurrentContext(g_gpu.ui);
  ImGuiIO& io = ImGui::GetIO();
  io.IniFilename = nullptr;
  io.LogFilename = nullptr;
  io.ConfigFlags |= ImGuiConfigFlags_NavEnableKeyboard | ImGuiConfigFlags_NavEnableGamepad;
  io.BackendFlags |= ImGuiBackendFlags_HasGamepad;
  ImGuiStyle& st = ImGui::GetStyle();
  st.WindowRounding = 14;
  st.FrameRounding = 8;
  st.WindowBorderSize = 1;
  st.Colors[ImGuiCol_WindowBg] = ImVec4(0.05f, 0.07f, 0.11f, 0.86f);
  st.Colors[ImGuiCol_Border] = ImColor(Gold(0.45f));
  st.Colors[ImGuiCol_Header] = ImVec4(0.89f, 0.75f, 0.45f, 0.16f);
  st.Colors[ImGuiCol_HeaderHovered] = ImVec4(0.89f, 0.75f, 0.45f, 0.22f);
  st.Colors[ImGuiCol_HeaderActive] = ImVec4(0.89f, 0.75f, 0.45f, 0.30f);
  st.Colors[ImGuiCol_NavHighlight] = ImColor(Gold(0.9f));
  st.Colors[ImGuiCol_ScrollbarBg] = ImVec4(0, 0, 0, 0);
  st.Colors[ImGuiCol_ScrollbarGrab] = ImColor(Gold(0.35f));
  ImGui_ImplDX11_Init(g_gpu.dev, g_gpu.ctx);
  g_gpu.last = std::chrono::steady_clock::now();
  ImGui::SetCurrentContext(prev);
  return true;
}

// Confirm and cancel follow the game's DecideButton setting (Circle by
// default: pad B confirms, A cancels).
bool CircleConfirms() {
  const std::int32_t* v = nullptr;
  std::string err;
  if (settings::Read("DecideButton", v, err) && v) return *v != 1;  // 0 Circle, 1 Cross
  return true;
}

void FeedInput() {
  ImGuiIO& io = ImGui::GetIO();
  const uint16_t pad = g_pad.load();
  const bool circle = CircleConfirms();
  const uint16_t ok = circle ? 0x2000 : 0x1000, back = circle ? 0x1000 : 0x2000;
  auto key = [&](ImGuiKey k, bool down) { io.AddKeyEvent(k, down); };
  auto kd = [](int vk) { return recomp::g_key_down[vk].load() != 0; };
  key(ImGuiKey_GamepadDpadUp, (pad & 0x0001) != 0);
  key(ImGuiKey_GamepadDpadDown, (pad & 0x0002) != 0);
  key(ImGuiKey_GamepadDpadLeft, (pad & 0x0004) != 0);
  key(ImGuiKey_GamepadDpadRight, (pad & 0x0008) != 0);
  key(ImGuiKey_GamepadFaceDown, (pad & ok) != 0);
  key(ImGuiKey_GamepadFaceRight, (pad & back) != 0);
  key(ImGuiKey_UpArrow, kd(0x26) || kd('W'));
  key(ImGuiKey_DownArrow, kd(0x28) || kd('S'));
  key(ImGuiKey_LeftArrow, kd(0x25) || kd('A'));
  key(ImGuiKey_RightArrow, kd(0x27) || kd('D'));
  key(ImGuiKey_Enter, kd(0x0D) || kd(' '));
  key(ImGuiKey_Escape, kd(0x08) || kd(0x1B) || kd('C'));
}

bool Pressed(ImGuiKey a, ImGuiKey b) { return ImGui::IsKeyPressed(a) || ImGui::IsKeyPressed(b); }

// One row: label left, value right. Returns -1/+1 for Left/Right and 2 for
// Confirm while the row has focus.
int Row(const char* id, const std::string& label, const std::string& value, ImU32 value_col,
        const std::string& help, float indent) {
  ImDrawList* d = ImGui::GetWindowDrawList();
  const float h = ImGui::GetFontSize() * 1.9f;
  ImGui::PushID(id);
  const ImVec2 p = ImGui::GetCursorScreenPos();
  const float w = ImGui::GetContentRegionAvail().x;
  const bool clicked = ImGui::Selectable("##row", false, ImGuiSelectableFlags_None, ImVec2(w, h));
  const bool focus = ImGui::IsItemFocused();
  ImGui::PopID();
  const float y = p.y + (h - ImGui::GetFontSize()) * 0.5f;
  if (focus) d->AddRectFilled(ImVec2(p.x, p.y + 6), ImVec2(p.x + 3, p.y + h - 6), Gold());
  d->AddText(ImVec2(p.x + indent, y), focus ? TextCol() : Muted(), label.c_str());
  const ImVec2 vs = ImGui::CalcTextSize(value.c_str());
  float vx = p.x + w - vs.x - ImGui::GetFontSize();
  if (focus) {
    d->AddText(ImVec2(vx - ImGui::GetFontSize() * 1.2f, y), Gold(0.8f), "<");
    d->AddText(ImVec2(p.x + w - ImGui::GetFontSize() * 0.7f, y), Gold(0.8f), ">");
  }
  d->AddText(ImVec2(vx, y), value_col, value.c_str());
  if (focus && g_last_focus != id) {
    g_last_focus = id;
    g_view.note.clear();
  }
  int r = 0;
  if (focus) {
    if (Pressed(ImGuiKey_GamepadDpadLeft, ImGuiKey_LeftArrow)) r = -1;
    if (Pressed(ImGuiKey_GamepadDpadRight, ImGuiKey_RightArrow)) r = 1;
  }
  if (clicked) r = 2;
  if (focus && !help.empty()) ImGui::GetStateStorage()->SetVoidPtr(ImGui::GetID("help"), (void*)&help);
  return r;
}

std::string Num(double v) {
  char b[32];
  if (std::fabs(v - std::round(v)) < 1e-9) std::snprintf(b, sizeof b, "%.0f", v);
  else std::snprintf(b, sizeof b, "%.2f", v);
  return b;
}

void SettingRow(const mods::ModInfo& m, const mods::ModSetting& s, float indent) {
  std::string v;
  ReadSetting(m.id, s.key, v);
  std::string shown = v;
  ImU32 col = TextCol();
  if (s.kind == mods::ModSetting::Toggle) {
    shown = v == "on" ? "On" : "Off";
    col = v == "on" ? Jade() : Muted();
  }
  const int r = Row((m.id + "/" + s.key).c_str(), s.label, shown, col, s.help, indent);
  if (!r) return;
  std::string next = v;
  if (s.kind == mods::ModSetting::Toggle) {
    next = v == "on" ? "off" : "on";
  } else if (s.kind == mods::ModSetting::Choice) {
    size_t i = 0;
    for (; i < s.choices.size() && s.choices[i] != v; ++i) {
    }
    if (i == s.choices.size()) i = 0;
    const int n = int(s.choices.size());
    const int step = r == 2 ? 1 : r;
    next = s.choices[size_t(((int(i) + step) % n + n) % n)];
  } else {
    const double span = s.max - s.min;
    const double step = span <= 20 && std::fabs(s.min - std::round(s.min)) < 1e-9 &&
                                std::fabs(s.max - std::round(s.max)) < 1e-9
                            ? 1.0
                            : span / 20.0;
    double x = std::strtod(v.c_str(), nullptr) + (r == 2 ? step : r * step);
    if (r == 2 && x > s.max + 1e-9) x = s.min;
    x = std::clamp(x, s.min, s.max);
    next = Num(x);
  }
  if (next != v) WriteSetting(m, s.key, next);
}

void Panel(UINT w, UINT h) {
  ImGuiIO& io = ImGui::GetIO();
  const float W = std::min(float(w) * 0.62f, io.Fonts->Fonts[0]->FontSize * 44.0f);
  const float H = float(h) * 0.78f;
  ImDrawList* bg = ImGui::GetBackgroundDrawList();
  bg->AddRectFilled(ImVec2(0, 0), ImVec2(float(w), float(h)), Col(4, 8, 16, 0.55f));
  ImGui::SetNextWindowPos(ImVec2((float(w) - W) * 0.5f, (float(h) - H) * 0.5f));
  ImGui::SetNextWindowSize(ImVec2(W, H));
  // Focus only when the menu appears: focusing every frame pulls keyboard
  // navigation back to the first row.
  static int last_frame = -10;
  if (ImGui::GetFrameCount() - last_frame > 1) ImGui::SetNextWindowFocus();
  last_frame = ImGui::GetFrameCount();
  ImGui::PushStyleVar(ImGuiStyleVar_WindowPadding, ImVec2(io.Fonts->Fonts[0]->FontSize * 1.4f,
                                                          io.Fonts->Fonts[0]->FontSize * 1.1f));
  ImGui::Begin("##mods", nullptr,
               ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoMove | ImGuiWindowFlags_NoSavedSettings);
  ImDrawList* d = ImGui::GetWindowDrawList();
  const ImVec2 wp = ImGui::GetWindowPos();
  // Sheen and gold top line, as in the launcher.
  d->AddRectFilledMultiColor(wp, ImVec2(wp.x + W, wp.y + H * 0.3f), Col(255, 255, 255, 0.05f),
                             Col(255, 255, 255, 0.05f), Col(255, 255, 255, 0), Col(255, 255, 255, 0));
  d->AddLine(ImVec2(wp.x + 24, wp.y + 1), ImVec2(wp.x + W - 24, wp.y + 1), GoldLight(0.7f), 1.5f);

  ImGui::PushFont(g_gpu.title);
  ImGui::PushStyleColor(ImGuiCol_Text, ImVec4(ImColor(GoldLight())));
  ImGui::TextUnformatted("Mods");
  ImGui::PopStyleColor();
  ImGui::PopFont();
  ImGui::PushFont(g_gpu.small);
  ImGui::PushStyleColor(ImGuiCol_Text, ImVec4(ImColor(Muted())));
  size_t on = 0;
  for (const auto& m : g_view.ix.mods) on += m.enabled ? 1 : 0;
  if (g_view.ix.mods.empty())
    ImGui::TextWrapped("No mods installed. Put mod folders in %s, or add them from the launcher.",
                       g_view.root.empty() ? "the mods folder next to the game" : g_view.root.c_str());
  else
    ImGui::Text("%zu installed, %zu on.   Left/Right change, Confirm toggles, Cancel closes.",
                g_view.ix.mods.size(), on);
  ImGui::PopStyleColor();
  ImGui::PopFont();
  ImGui::Dummy(ImVec2(0, ImGui::GetFontSize() * 0.4f));

  const float foot = ImGui::GetFontSize() * 3.2f;
  ImGui::BeginChild("##list", ImVec2(0, -foot), ImGuiChildFlags_NavFlattened);
  ImGui::GetStateStorage()->SetVoidPtr(ImGui::GetID("help"), nullptr);
  const mods::ModInfo* focused = nullptr;
  {
    static const std::string kHelp =
        "Vanilla: the game as shipped, cosmetic mods only. Modded: every mod you turn on. "
                      "Classic: the PS2 rules pack plus cosmetic mods.";
    const int r = Row("##profile", "Play profile", ProfileLabel(mods::Profile()), GoldLight(), kHelp, 0);
    if (r) {
      SwitchProfile(r < 0 ? -1 : 1);
      ImGui::EndChild();
      ImGui::End();
      ImGui::PopStyleVar();
      return;
    }
    if (extra_jobs::HasExtraJobs()) {
      static const std::string kPickHelp =
          "How to reach the jobs mods add: a list beside the job wheel, where Up/Down walk through every job, "
          "or wheel pages of twelve, where Up/Down change the page.";
      const bool list = extra_jobs::PickerMode() == extra_jobs::kPickList;
      if (Row("##jobpicker", "Job picker", list ? "List beside the wheel" : "Wheel pages", GoldLight(), kPickHelp, 0)) {
        extra_jobs::SetPickerMode(list ? extra_jobs::kPickWheel : extra_jobs::kPickList);
        g_view.note = std::string("Job picker: ") + (list ? "wheel pages" : "list beside the wheel");
      }
    }
    ImGui::Dummy(ImVec2(0, 6));
  }
  for (int i = 0; i < render_fx::kCount; ++i) {
    const render_fx::Option& e = render_fx::At(i);
    const int v = render_fx::Value(i);
    static const std::vector<std::string> kFxHelp = [] {
      std::vector<std::string> h;
      for (int k = 0; k < render_fx::kCount; ++k) h.push_back(render_fx::At(k).help);
      return h;
    }();
    const int r = Row(e.key, e.label, e.names[v], v ? Jade() : Muted(), kFxHelp[size_t(i)], ImGui::GetFontSize() * 0.8f);
    if (!r) continue;
    const int n = render_fx::Choices(i);
    render_fx::Set(i, ((v + (r == 2 ? 1 : r)) % n + n) % n);
    if (!e.live) g_view.note = std::string(e.label) + " applies at the next start.";
  }
  {
    static const char* const kSpeakerLabels[] = {"Auto", "Stereo", "5.1", "7.1", "Headphones"};
    static const std::string kSpeakerHelp =
        "Sound layout, applied at once. Auto follows your sound device. Headphones places sounds around you.";
    static const std::string kNightHelp = "Quiets loud sounds and lifts quiet ones, applied at once.";
    const int cur = int(audio_options::CurrentSpeakers());
    const int r = Row("##speakers", "Speakers", kSpeakerLabels[cur], cur ? Jade() : Muted(), kSpeakerHelp,
                      ImGui::GetFontSize() * 0.8f);
    if (r) {
      const int next = (cur + (r < 0 ? -1 : 1) + 5) % 5;
      audio_options::SetSpeakers(audio_options::Speakers(next));
      config_rows::SetIniValue("Speakers", audio_options::kSpeakerNames[next]);
      g_view.note = std::string("Speakers: ") + kSpeakerLabels[next];
    }
    const bool night = audio_options::NightModeOn();
    if (Row("##night", "Night mode", night ? "On" : "Off", night ? Jade() : Muted(), kNightHelp,
            ImGui::GetFontSize() * 0.8f)) {
      audio_options::SetNightMode(!night);
      config_rows::SetIniValue("NightMode", night ? "0" : "1");
      g_view.note = std::string("Night mode: ") + (night ? "off" : "on");
    }
  }
  ImGui::Dummy(ImVec2(0, 6));
  for (size_t i = 0; i < g_view.ix.mods.size(); ++i) {
    const mods::ModInfo& m = g_view.ix.mods[i];
    if (m.id == "loose") continue;
    const bool user_off = IsOff(m.id);
    std::string state = user_off ? "Off" : m.enabled ? "On" : "Blocked";
    ImU32 col = user_off ? Muted() : m.enabled ? Jade() : Ember();
    std::string label = m.name + (m.version.empty() ? "" : "   " + m.version);
    const int r = Row(m.id.c_str(), label, state, col, m.description, ImGui::GetFontSize() * 0.8f);
    if (ImGui::IsItemFocused() || (r && !focused)) focused = &m;
    if (r) {
      SetOff(m, !user_off);
      break;  // the index was rebuilt; draw it next frame
    }
    if (!m.enabled && !m.off_reason.empty() && !user_off) {
      ImGui::PushFont(g_gpu.small);
      ImGui::SetCursorPosX(ImGui::GetCursorPosX() + ImGui::GetFontSize() * 2.0f);
      ImGui::PushStyleColor(ImGuiCol_Text, ImVec4(ImColor(Ember(0.85f))));
      ImGui::TextWrapped("%s", m.off_reason.c_str());
      ImGui::PopStyleColor();
      ImGui::PopFont();
    }
    if (const auto jl = g_view.jobs.find(m.id); jl != g_view.jobs.end() && m.enabled) {
      ImGui::PushFont(g_gpu.small);
      ImGui::SetCursorPosX(ImGui::GetCursorPosX() + ImGui::GetFontSize() * 2.0f);
      ImGui::PushStyleColor(ImGuiCol_Text, ImVec4(ImColor(Jade(0.85f))));
      ImGui::TextWrapped("%s", jl->second.c_str());
      ImGui::PopStyleColor();
      ImGui::PopFont();
    }
    if (m.enabled)
      for (const auto& s : m.settings) SettingRow(m, s, ImGui::GetFontSize() * 2.2f);
    d = ImGui::GetWindowDrawList();
    const ImVec2 c = ImGui::GetCursorScreenPos();
    d->AddLine(ImVec2(c.x, c.y + 2), ImVec2(c.x + ImGui::GetContentRegionAvail().x, c.y + 2),
               Col(255, 255, 255, 0.07f));
    ImGui::Dummy(ImVec2(0, 6));
  }
  const auto* help = static_cast<const std::string*>(ImGui::GetStateStorage()->GetVoidPtr(ImGui::GetID("help")));
  ImGui::EndChild();

  // Footer: the focused row's help, or what just changed.
  ImGui::PushFont(g_gpu.small);
  const ImVec2 fp = ImGui::GetCursorScreenPos();
  ImGui::GetWindowDrawList()->AddLine(fp, ImVec2(fp.x + ImGui::GetContentRegionAvail().x, fp.y), Gold(0.3f));
  ImGui::Dummy(ImVec2(0, 4));
  std::string line = !g_view.note.empty() ? g_view.note : help ? *help : "";
  if (g_view.restart) line += (line.empty() ? "" : ".   ") + std::string("Native code mods (DLLs) change at the next start.");
  ImGui::PushStyleColor(ImGuiCol_Text, ImVec4(ImColor(g_view.note.empty() ? Muted() : GoldLight())));
  ImGui::TextWrapped("%s", line.c_str());
  ImGui::PopStyleColor();
  ImGui::PopFont();
  (void)focused;
  if (ImGui::IsKeyPressed(ImGuiKey_GamepadFaceRight) || ImGui::IsKeyPressed(ImGuiKey_Escape)) g_open = false;
  ImGui::End();
  ImGui::PopStyleVar();
}

void Toast(const std::string& text, float a, UINT w, UINT h) {
  ImDrawList* d = ImGui::GetForegroundDrawList();
  const float fs = ImGui::GetFontSize();
  const ImVec2 ts = ImGui::CalcTextSize(text.c_str(), nullptr, false, float(w) * 0.5f);
  const ImVec2 p0((float(w) - ts.x) * 0.5f - fs * 1.2f, float(h) * 0.07f);
  const ImVec2 p1(p0.x + ts.x + fs * 2.4f, p0.y + ts.y + fs * 1.2f);
  d->AddRectFilled(p0, p1, Col(6, 10, 18, 0.86f * a), fs * 0.6f);
  d->AddRect(p0, p1, Gold(0.55f * a), fs * 0.6f, 0, 1.2f);
  d->AddText(nullptr, 0, ImVec2(p0.x + fs * 1.2f, p0.y + fs * 0.6f), TextCol(a), text.c_str(), nullptr, float(w) * 0.5f);
}

// The HUD items scripts asked for (hud.h), under the menu. Positions are on the
// game's picture, which is letterboxed to the camera's aspect.
void DrawHud(UINT w, UINT h) {
  const std::vector<hud::Item> items = hud::Snapshot();
  if (items.empty()) return;
  const uint64_t cam = guest::Global<uint64_t>{0x1F7F598}.Get();
  float m00 = 0, m11 = 0, aspect = 0;
  if (cam) {
    std::memcpy(&m00, recomp::g_guest_base + cam + 0x6C8, 4);
    std::memcpy(&m11, recomp::g_guest_base + cam + 0x6DC, 4);
    std::memcpy(&aspect, recomp::g_guest_base + cam + 0x758, 4);
  }
  float pw = float(w), ph = float(h);
  if (aspect > 0.5f && aspect < 5.0f) {
    if (pw / ph > aspect) pw = ph * aspect;
    else ph = pw / aspect;
  }
  const float px = (float(w) - pw) * 0.5f, py = (float(h) - ph) * 0.5f;
  const float k = ph / 720.0f;
  const guest::Mat4 view = guest::kRenderView.Get();
  ImDrawList* d = ImGui::GetBackgroundDrawList();
  ImFont* font = g_gpu.body;
  const auto now = std::chrono::steady_clock::now();
  // World labels also hide while the camera hides the game HUD (photo mode)
  // and in the main menu (0x100000) or events (0x10000): the OR of the
  // flag words game function 0x2E0FA0 returns.
  uint32_t flags = 0;
  for (uint32_t va = 0x215F1C0; va <= 0x215F200; va += 4) flags |= guest::Global<uint32_t>{va}.Get();
  const bool world_hidden = recomp::hle::g_hide_ui == 1 || (flags & 0x110000) != 0;
  for (const hud::Item& i : items) {
    if (i.world && world_hidden) continue;
    const float age = std::chrono::duration<float>(now - i.born).count();
    const float fade = i.ttl > 0 ? std::clamp((i.ttl - age) / 0.3f, 0.0f, 1.0f) : 1.0f;
    float x, y;
    if (i.world) {
      if (!cam) continue;
      float e[3];
      for (int c = 0; c < 3; ++c)
        e[c] = i.wx * view.m[0][c] + i.wy * view.m[1][c] + i.wz * view.m[2][c] + view.m[3][c];
      if (!(e[2] < -0.1f)) continue;  // behind the camera
      const float nx = e[0] * m00 / -e[2], ny = e[1] * m11 / -e[2];
      if (!(std::fabs(nx) < 1.2f && std::fabs(ny) < 1.2f)) continue;
      x = px + (nx * 0.5f + 0.5f) * pw;
      y = py + (0.5f - ny * 0.5f) * ph;
    } else {
      x = px + i.x * pw;
      y = py + i.y * ph;
    }
    x += i.dx * k;
    y += (i.dy - i.rise * age) * k;
    const uint32_t c = i.color;
    const float a = float(c & 0xFF) / 255.0f * fade;
    const ImU32 col = IM_COL32(c >> 24, (c >> 16) & 0xFF, (c >> 8) & 0xFF, int(a * 255));
    if (i.kind == hud::Kind::kRect) {
      d->AddRectFilled(ImVec2(x, y), ImVec2(x + i.w * pw, y + i.h * ph), col);
      continue;
    }
    const float size = std::clamp(22.0f * k * i.size, 8.0f, 200.0f);
    const ImVec2 ts = font->CalcTextSizeA(size, FLT_MAX, 0, i.text.c_str());
    if (i.align == hud::Align::kCenter) x -= ts.x * 0.5f;
    else if (i.align == hud::Align::kRight) x -= ts.x;
    if (i.box)
      d->AddRectFilled(ImVec2(x - size * 0.4f, y - size * 0.2f), ImVec2(x + ts.x + size * 0.4f, y + ts.y + size * 0.2f),
                       Col(6, 10, 18, 0.78f * a), size * 0.25f);
    const float o = std::max(1.0f, size / 14.0f);
    d->AddText(font, size, ImVec2(x + o, y + o), IM_COL32(0, 0, 0, int(a * 220)), i.text.c_str());
    d->AddText(font, size, ImVec2(x, y), col, i.text.c_str());
  }
}

// The job list beside the job wheel (extra_jobs.cpp): every job, the one under
// the wheel cursor highlighted. It takes no input: Up/Down reach the wheel,
// which walks the list, so the game's own confirm and preview keep working.
extra_jobs::ListView g_jobs_view;
float g_jobs_scroll = -1.0f;

// Text the way the game's menus draw it: white with a soft dark shadow.
void ShadowText(ImDrawList* d, ImFont* f, float size, ImVec2 p, ImU32 col, const char* s) {
  const float a = float((col >> IM_COL32_A_SHIFT) & 0xFF) / 255.0f;
  const float o = std::max(1.0f, size * 0.07f);
  d->AddText(f, size, ImVec2(p.x + o, p.y + o), Col(0, 0, 0, 0.75f * a), s);
  d->AddText(f, size, ImVec2(p.x + o * 0.5f, p.y + o * 1.5f), Col(0, 0, 0, 0.35f * a), s);
  d->AddText(f, size, p, col, s);
}

// The game's white glove cursor, pointing right with its index finger at tip.
void HandCursor(ImDrawList* d, ImVec2 tip, float s) {
  const ImU32 line = Col(70, 74, 82), fill = Col(250, 250, 250), shade = Col(196, 200, 208);
  const ImVec2 sh(s * 0.06f, s * 0.08f);
  auto box = [&](ImVec2 a, ImVec2 b, float r, ImU32 c) { d->AddRectFilled(a, b, c, r); };
  auto glove = [&](ImVec2 o, ImU32 c, ImU32 cs, bool outline) {
    const ImVec2 f0(tip.x - s * 0.62f + o.x, tip.y - s * 0.11f + o.y), f1(tip.x + o.x, tip.y + s * 0.11f + o.y);
    const ImVec2 p0(tip.x - s * 1.05f + o.x, tip.y - s * 0.16f + o.y), p1(tip.x - s * 0.52f + o.x, tip.y + s * 0.42f + o.y);
    if (outline) {
      const float w = std::max(1.0f, s * 0.07f);
      box(ImVec2(f0.x - w, f0.y - w), ImVec2(f1.x + w, f1.y + w), s * 0.13f, c);
      box(ImVec2(p0.x - w, p0.y - w), ImVec2(p1.x + w, p1.y + w), s * 0.16f, c);
      return;
    }
    box(f0, f1, s * 0.11f, c);
    box(p0, p1, s * 0.14f, c);
    // Folded fingers and the cuff.
    for (int k = 0; k < 3; ++k) {
      const float y = p0.y + s * (0.17f + 0.13f * k);
      d->AddLine(ImVec2(p1.x - s * 0.2f, y), ImVec2(p1.x - s * 0.02f, y), cs, std::max(1.0f, s * 0.04f));
    }
    box(ImVec2(p0.x - s * 0.16f, p0.y + s * 0.02f), ImVec2(p0.x + s * 0.02f, p1.y - s * 0.02f), s * 0.05f, cs);
  };
  glove(sh, Col(0, 0, 0, 0.45f), 0, true);
  glove(ImVec2(0, 0), line, 0, true);
  glove(ImVec2(0, 0), fill, shade, false);
}

void JobList(UINT w, UINT h, float dt) {
  const extra_jobs::ListView& v = g_jobs_view;
  ImDrawList* d = ImGui::GetForegroundDrawList();
  ImFont* body = g_gpu.body;
  ImFont* small = g_gpu.small;
  // A little larger than the overlay body text, near the game's own menu text.
  const float fs = body->FontSize * 1.12f, ss = small->FontSize;
  // The wheel screen's art fills the 16:9 middle; the list sits on its right edge
  // between the portrait row and the description band, like the game's own lists.
  const float W = float(w), H = float(h);
  const float x_band = W * 0.70f, top_y = H * 0.135f, bot_y = H * 0.705f;
  // A dark band fading in from the left, as behind the game's menu lists.
  d->AddRectFilledMultiColor(ImVec2(x_band, top_y), ImVec2(W, bot_y), Col(0, 0, 0, 0), Col(4, 8, 14, 0.62f),
                             Col(4, 8, 14, 0.62f), Col(0, 0, 0, 0));
  d->AddRectFilledMultiColor(ImVec2(x_band, top_y), ImVec2(W, top_y + 1.5f), Col(255, 255, 255, 0),
                             Col(255, 255, 255, 0.22f), Col(255, 255, 255, 0.22f), Col(255, 255, 255, 0));
  d->AddRectFilledMultiColor(ImVec2(x_band, bot_y - 1.5f), ImVec2(W, bot_y), Col(255, 255, 255, 0),
                             Col(255, 255, 255, 0.22f), Col(255, 255, 255, 0.22f), Col(255, 255, 255, 0));

  int at = 0;
  for (size_t i = 0; i < v.rows.size(); ++i)
    if (v.rows[i].id == v.current) at = int(i);
  const float x_text = W * 0.785f, x_right = W * 0.965f;
  // Small spaced capitals for headings, like LEVEL and HP/MAX in the party menu.
  char count[32];
  std::snprintf(count, sizeof count, "%d/%zu", at + 1, v.rows.size());
  ShadowText(d, small, ss, ImVec2(x_text, top_y + ss * 0.45f), Col(200, 204, 212, 0.9f), "J O B");
  const ImVec2 cs = small->CalcTextSizeA(ss, FLT_MAX, 0, count);
  ShadowText(d, small, ss, ImVec2(x_right - cs.x, top_y + ss * 0.45f), Col(200, 204, 212, 0.9f), count);

  const float top = top_y + ss * 2.0f, bottom = bot_y - ss * 0.6f;
  const float row = fs * 1.32f, head = fs * 1.4f;
  std::vector<float> ys(v.rows.size());
  float y = 0;
  for (size_t i = 0; i < v.rows.size(); ++i) {
    if (i == 12) y += head;
    ys[i] = y;
    y += row;
  }
  const float total = y, area = bottom - top;
  const float want = std::clamp(ys.empty() ? 0.0f : ys[size_t(at)] - (area - row) * 0.5f, 0.0f,
                                std::max(0.0f, total - area));
  if (g_jobs_scroll < 0) g_jobs_scroll = want;
  g_jobs_scroll += (want - g_jobs_scroll) * std::min(1.0f, dt * 14.0f);
  // Rows fade out near the clipped edges instead of a scroll bar.
  const float fade = row * 1.2f;
  auto edge = [&](float ry) {
    const float a = std::min((ry + row - top) / fade, (bottom - ry) / fade);
    return std::clamp(a, 0.0f, 1.0f);
  };
  d->PushClipRect(ImVec2(x_band, top), ImVec2(W, bottom), true);
  if (v.rows.size() > 12) {
    const float hy = top + ys[12] - head - g_jobs_scroll;
    const float a = edge(hy);
    if (a > 0) {
      ShadowText(d, small, ss, ImVec2(x_text, hy + head * 0.38f), Col(200, 204, 212, 0.9f * a), "A D D E D   J O B S");
      d->AddRectFilledMultiColor(ImVec2(x_text, hy + head * 0.92f), ImVec2(x_right, hy + head * 0.92f + 1.0f),
                                 Col(255, 255, 255, 0.3f * a), Col(255, 255, 255, 0), Col(255, 255, 255, 0),
                                 Col(255, 255, 255, 0.3f * a));
    }
  }
  for (size_t i = 0; i < v.rows.size(); ++i) {
    const float ry = top + ys[i] - g_jobs_scroll;
    const float a = edge(ry);
    if (a <= 0) continue;
    const auto& j = v.rows[i];
    const bool cur = int(i) == at;
    const float ty = ry + (row - fs) * 0.5f;
    // Taken jobs are grey, as the game greys out what cannot be chosen.
    const ImU32 tc = j.taken ? Col(128, 132, 140, 0.95f * a) : Col(255, 255, 255, a);
    ShadowText(d, body, fs, ImVec2(x_text, ty), tc, j.name.c_str());
  }
  d->PopClipRect();
  // The glove points at the current job, bobbing like the game's cursor.
  if (!v.rows.empty()) {
    const float ry = top + ys[size_t(at)] - g_jobs_scroll;
    if (ry + row > top && ry < bottom) {
      const float bob = std::sin(float(ImGui::GetTime()) * 7.0f) * fs * 0.08f;
      HandCursor(d, ImVec2(x_text - fs * 0.35f + bob, ry + row * 0.5f), fs * 1.05f);
    }
  }
  // More above or below: small white chevrons, as on the game's long lists.
  const float cx = (x_text + x_right) * 0.5f, cw = fs * 0.35f;
  if (g_jobs_scroll > 1.0f)
    d->AddTriangleFilled(ImVec2(cx - cw, top + cw * 0.2f), ImVec2(cx + cw, top + cw * 0.2f), ImVec2(cx, top - cw * 0.6f),
                         Col(255, 255, 255, 0.8f));
  if (g_jobs_scroll < total - area - 1.0f)
    d->AddTriangleFilled(ImVec2(cx - cw, bottom - cw * 0.2f), ImVec2(cx, bottom + cw * 0.6f),
                         ImVec2(cx + cw, bottom - cw * 0.2f), Col(255, 255, 255, 0.8f));
}

void Draw(IDXGISwapChain* swap) {
  // F5, or Back (0x20) held with Y (0x8000), opens and closes the menu.
  const bool f5 = recomp::g_key_down[0x74].load() != 0;
  const uint16_t pad = g_pad.load();
  const bool combo = (pad & 0x0020) && (pad & 0x8000) && !((g_pad_prev & 0x0020) && (g_pad_prev & 0x8000));
  g_pad_prev = pad;
  if ((f5 && !g_f5_prev) || combo) {
    const bool open = !g_open.load();
    if (open) {
      Refresh();
      g_view.note.clear();
    }
    g_open = open;
  }
  g_f5_prev = f5;
  if (g_refresh_pending.exchange(false)) Refresh();
  std::string notice;
  float notice_a = 0;
  {
    std::lock_guard<std::mutex> lock(g_notice_mu);
    const auto left = std::chrono::duration<float>(g_notice_until - std::chrono::steady_clock::now()).count();
    if (left > 0 && !g_notice.empty()) {
      notice = g_notice;
      notice_a = std::clamp(left / 0.4f, 0.0f, 1.0f);
    }
  }
  const bool open = g_open.load();
  const bool jobs = !open && extra_jobs::ListSnapshot(g_jobs_view);
  if (!jobs) g_jobs_scroll = -1.0f;
  if (!open && notice.empty() && !jobs && hud::Empty()) return;
  if (!Init(swap)) return;
  ID3D11Texture2D* back = nullptr;
  if (FAILED(swap->GetBuffer(0, __uuidof(ID3D11Texture2D), reinterpret_cast<void**>(&back))) || !back) return;
  D3D11_TEXTURE2D_DESC desc;
  back->GetDesc(&desc);
  ID3D11RenderTargetView* rtv = nullptr;
  g_gpu.dev->CreateRenderTargetView(back, nullptr, &rtv);
  back->Release();
  if (!rtv) return;

  ImGuiContext* prev = ImGui::GetCurrentContext();
  ImGui::SetCurrentContext(g_gpu.ui);
  if (g_gpu.font_h != desc.Height) Fonts(desc.Height);
  ImGuiIO& io = ImGui::GetIO();
  io.DisplaySize = ImVec2(float(desc.Width), float(desc.Height));
  const auto now = std::chrono::steady_clock::now();
  io.DeltaTime = std::clamp(std::chrono::duration<float>(now - g_gpu.last).count(), 1.0f / 1000, 0.25f);
  g_gpu.last = now;
  FeedInput();
  ImGui_ImplDX11_NewFrame();
  ImGui::NewFrame();
  DrawHud(desc.Width, desc.Height);
  if (open) Panel(desc.Width, desc.Height);
  if (jobs) JobList(desc.Width, desc.Height, io.DeltaTime);
  if (!notice.empty()) Toast(notice, notice_a, desc.Width, desc.Height);
  ImGui::Render();

  ID3D11RenderTargetView* old_rtv = nullptr;
  ID3D11DepthStencilView* old_dsv = nullptr;
  g_gpu.ctx->OMGetRenderTargets(1, &old_rtv, &old_dsv);
  g_gpu.ctx->OMSetRenderTargets(1, &rtv, nullptr);
  ImGui_ImplDX11_RenderDrawData(ImGui::GetDrawData());
  g_gpu.ctx->OMSetRenderTargets(1, &old_rtv, old_dsv);
  if (old_rtv) old_rtv->Release();
  if (old_dsv) old_dsv->Release();
  rtv->Release();
  ImGui::SetCurrentContext(prev);
}

bool Capture() { return g_open.load() || g_script_capture.load(); }
void ObservePad(const uint8_t* g) {
  uint16_t b;
  std::memcpy(&b, g, 2);
  // XINPUT_GAMEPAD: buttons u16, two trigger bytes, four stick words.
  g_raw_pad[0] = int16_t(b);
  for (int k = 0; k < 4; ++k) {
    int16_t v;
    std::memcpy(&v, g + 4 + k * 2, 2);
    g_raw_pad[1 + k] = v;
  }
  g_raw_pad[5] = g[2];
  g_raw_pad[6] = g[3];
  // The left stick also moves the cursor.
  int16_t ly;
  std::memcpy(&ly, g + 6, 2);
  if (ly > 16000) b |= 0x0001;
  if (ly < -16000) b |= 0x0002;
  int16_t lx;
  std::memcpy(&lx, g + 4, 2);
  if (lx < -16000) b |= 0x0004;
  if (lx > 16000) b |= 0x0008;
  g_pad = b;
}

}  // namespace

void Install() {
  recomp::hle::g_present_overlay = &Draw;
  recomp::hle::g_input_capture = &Capture;
  recomp::hle::g_pad_observer = &ObservePad;
  luau::SetModSettingReader(&ReadSetting);
  luau::SetModSettingWriter(&WriteSettingQuiet);
  luau::SetNoticeHandler(&Notice);
  luau::HostUi ui;
  ui.capture = [](bool on) { g_script_capture = on; };
  ui.menu_open = [] { return g_open.load(); };
  ui.pad = [](int16_t out[7]) {
    for (int k = 0; k < 7; ++k) out[k] = g_raw_pad[k].load();
  };
  ui.key = [](int vk) { return recomp::g_key_down[vk].load() != 0; };
  ui.camera = [](const std::string& cmd, bool& ok) { return viewer::Command(cmd, ok); };
  ui.backups = [](int keep) { save::SetBackupKeep(keep); };
  luau::SetHostUi(std::move(ui));
}

bool IsOpen() { return g_open.load(); }
void Open() {
  if (!g_open.load()) {
    // Refresh happens on the present thread at the next frame.
    g_open = true;
    g_view.note.clear();
    g_refresh_pending = true;
  }
}

}  // namespace ffxii::mods_menu
