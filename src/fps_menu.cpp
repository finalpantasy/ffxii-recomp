// Frame Rate Limit choices above 60 fps (fps_menu.h).

#include "fps_menu.h"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <mutex>
#include <sstream>
#include <vector>

#include "config_rows.h"
#include "runtime/platform.h"
#include "x86/lifted.h"

namespace ffxii::fps_menu {
namespace {

constexpr const char* kKey = "FrameRate";
constexpr const char* kUnit = "s 308";      // "60 FPS" in menu_command.bin
constexpr const char* kWidest = "240 FPS";  // the longest label

std::mutex g_mu;
int g_choice = 0;
// Where the game loaded string 308, once read; 0 before that.
uint64_t g_label_addr = 0;
size_t g_label_pos = 0, g_label_size = 0;  // in the patched file
std::vector<uint8_t> g_term;               // the unit's terminator bytes
// The bytes the label holds now (as read, then as last written). The game
// reloads menu_command.bin at other addresses, sometimes without a read this
// hook sees, so a remembered address can end up inside another string
// ("Graphical Qua" + garbage, 2026-12-16): write only while it still matches.
std::vector<uint8_t> g_now;

std::string IniPath() { return recomp::platform::ExeDir() + "/ffxii_recomp.ini"; }

std::string Label(int fps) { return std::to_string(fps) + " FPS"; }

// Writes the label for `fps` over string 308 in guest memory. g_mu held.
void WriteLabel(int fps) {
  if (!g_label_addr || fps < 60) return;
  text::Bytes enc;
  std::string err;
  if (!text::Encode(Label(fps), false, enc, err)) return;
  if (enc.size() + g_term.size() > g_label_size) return;
  uint8_t* p = recomp::g_guest_base + g_label_addr;
  if (g_now.size() != g_label_size || std::memcmp(p, g_now.data(), g_label_size) != 0) {
    g_label_addr = 0;  // moved or freed: wait for the next read
    return;
  }
  std::memset(p, 0, g_label_size);
  std::memcpy(p, enc.data(), enc.size());
  std::memcpy(p + enc.size(), g_term.data(), g_term.size());
  g_now.assign(p, p + g_label_size);
}

// The game reads these resident text tables into buffers sized from the
// archive's original file (menu_command.bin: 0x16C0 bytes for 5,800), so a
// longer table loses its tail: strings there point past the buffer and show
// garbage ("Graphical Qua" + a stray glyph, 2026-12-16). text::Rebuild packs
// a grown table tightly; if it still does not fit, replacements are dropped
// from the end of `order` (least needed first) until it does.
// Dropped replacements are still shown: config_rows::ServeText puts them on the
// process heap and points their offset entries there, so the file never grows.
bool RebuildFitting(const char* what, int table, const text::Bytes& original, text::Replacements rep,
                    const std::vector<std::string>& order, text::Bytes& out) {
  std::string err;
  const text::Replacements all = rep;
  auto serve = [&] {
    for (const std::string& k : order) {
      auto a = all.find(k);
      if (a == all.end()) continue;
      config_rows::ServeText(table, k, rep.count(k) ? std::string() : a->second);
    }
  };
  size_t next = order.size();
  for (;;) {
    if (!text::Rebuild(original, rep, out, err)) {
      std::fprintf(stderr, "[fps_menu] %s: %s\n", what, err.c_str());
      return false;
    }
    if (out.size() <= original.size()) {
      serve();
      return true;
    }
    if (next == 0) break;
    const std::string& k = order[--next];
    if (rep.erase(k))
      std::fprintf(stderr, "[fps_menu] %s: %zu bytes over %zu, serving %s from the heap\n", what, out.size(),
                   original.size(), k.c_str());
  }
  std::fprintf(stderr, "[fps_menu] %s: %zu bytes over %zu; using the game's own text\n", what, out.size(),
               original.size());
  return false;
}

}  // namespace

int SavedRate() {
  std::ifstream in(IniPath());
  std::string line;
  while (std::getline(in, line)) {
    const size_t eq = line.find('=');
    if (eq == std::string::npos) continue;
    std::string k = line.substr(0, eq);
    while (!k.empty() && (k.back() == ' ' || k.back() == '\t')) k.pop_back();
    if (k == kKey) return std::atoi(line.c_str() + eq + 1);
  }
  return 0;
}

void SaveRate(int fps) {
  std::vector<std::string> lines;
  {
    std::ifstream in(IniPath());
    std::string line;
    while (std::getline(in, line)) {
      if (!line.empty() && line.back() == '\r') line.pop_back();
      const size_t eq = line.find('=');
      std::string k = eq == std::string::npos ? "" : line.substr(0, eq);
      while (!k.empty() && (k.back() == ' ' || k.back() == '\t')) k.pop_back();
      if (k != kKey) lines.push_back(line);
    }
  }
  lines.push_back(std::string(kKey) + " = " + std::to_string(fps));
  std::ofstream out(IniPath(), std::ios::binary | std::ios::trunc);
  for (const std::string& l : lines) out << l << "\n";
  if (!out) std::fprintf(stderr, "[fps_menu] cannot write %s\n", IniPath().c_str());
}

int Choice(bool game_field_60, int running_fps) {
  std::lock_guard lock(g_mu);
  if (g_choice) return g_choice;
  if (!game_field_60) return 30;
  const int saved = SavedRate();
  if (IsMenuRate(saved)) return saved;
  return running_fps >= 60 ? running_fps : 60;
}

void SetChoice(int fps) {
  ShowChoice(fps);
  SaveRate(fps);
  std::fprintf(stderr, "[fps_menu] frame rate limit %d (applies now, saved)\n", fps);
}

void ShowChoice(int fps) {
  std::lock_guard lock(g_mu);
  g_choice = fps;
  WriteLabel(fps);
}

bool IsMenuCommand(const std::string& path) {
  static const std::string head = "ps2data/image/ff12/test_battle/";
  static const std::string tail = "/binaryfile/menu_command.bin";
  return path.size() > head.size() + tail.size() && path.compare(0, head.size(), head) == 0 &&
         path.compare(path.size() - tail.size(), tail.size(), tail) == 0 &&
         path.find('/', head.size()) == path.size() - tail.size();
}

std::string Language(const std::string& path) {
  static const std::string head = "ps2data/image/ff12/test_battle/";
  if (path.compare(0, head.size(), head) != 0) return "us";
  const size_t end = path.find('/', head.size());
  return end == std::string::npos ? "us" : path.substr(head.size(), end - head.size());
}

std::shared_ptr<const text::Bytes> Patch(const text::Bytes& original, const std::string& lang) {
  std::string err;
  text::RawUnits units;
  if (!text::Units(original, units, err)) return nullptr;
  const auto u = units.find(kUnit);
  text::Bytes sixty;
  if (u == units.end() || !text::Encode("60", false, sixty, err)) return nullptr;
  // Only the retail layout: string 308 holds "60" (other languages too).
  if (std::search(u->second.begin(), u->second.end(), sixty.begin(), sixty.end()) == u->second.end())
    return nullptr;
  auto out = std::make_shared<text::Bytes>();
  text::Replacements rep = config_rows::MenuStrings(lang);
  rep[kUnit] = kWidest;
  // Most needed first: the widened rate label and the row names, then the
  // choice labels of the main-page rows.
  const std::vector<std::string> order = {kUnit,   "s 286", "s 287", "s 292", "s 240", "s 241", "s 242",
                                          "s 235", "s 236", "s 237", "s 238", "s 231", "s 232", "s 233",
                                          "s 234", "s 243", "s 239"};
  if (!RebuildFitting("menu_command.bin", 1, original, rep, order, *out)) return nullptr;
  if (!text::Units(*out, units, err) || !units.count(kUnit)) return nullptr;
  text::RawUnits now;
  text::Bytes widest;
  if (!text::Units(*out, now, err) || !text::Encode(kWidest, false, widest, err)) return nullptr;
  const text::Bytes& unit = now[kUnit];
  const auto at = std::search(out->begin(), out->end(), unit.begin(), unit.end());
  if (at == out->end() || unit.size() < widest.size()) return nullptr;
  std::lock_guard lock(g_mu);
  g_label_pos = size_t(at - out->begin());
  g_label_size = unit.size();
  g_term.assign(unit.begin() + widest.size(), unit.end());
  g_label_addr = 0;
  return out;
}

void OnRead(uint64_t dst, uint64_t pos, uint64_t n) {
  std::lock_guard lock(g_mu);
  if (!g_label_size || g_label_pos < pos || g_label_pos + g_label_size > pos + n) return;
  g_label_addr = dst + (g_label_pos - pos);
  g_now.assign(recomp::g_guest_base + g_label_addr, recomp::g_guest_base + g_label_addr + g_label_size);
  // Show the current choice; before the menu sets one, the saved or running
  // rate (the game field is 1 whenever this label is shown).
  int fps = g_choice;
  if (!fps) {
    const int saved = SavedRate();
    fps = saved >= 60 ? saved : 60;
  }
  WriteLabel(fps);
}

// Help lines of the rows added in config_rows.cpp (help_menu.bin).
bool IsHelpMenu(const std::string& path) {
  static const std::string head = "ps2data/image/ff12/test_battle/";
  static const std::string tail = "/binaryfile/help_menu.bin";
  return path.size() > head.size() + tail.size() && path.compare(0, head.size(), head) == 0 &&
         path.compare(path.size() - tail.size(), tail.size(), tail) == 0 &&
         path.find('/', head.size()) == path.size() - tail.size();
}

std::shared_ptr<const text::Bytes> PatchHelp(const text::Bytes& original, const std::string& lang) {
  std::string err;
  text::RawUnits units;
  if (!text::Units(original, units, err) || !units.count("s 339")) return nullptr;
  auto out = std::make_shared<text::Bytes>();
  const std::vector<std::string> order = {"s 339", "s 304", "s 305", "s 306", "s 319", "s 322", "s 303",
                                         "s 300", "s 301", "s 302", "s 307", "s 290", "s 294"};
  if (!RebuildFitting("help_menu.bin", 3, original, config_rows::HelpStrings(lang), order, *out)) return nullptr;
  return out;
}

}  // namespace ffxii::fps_menu
