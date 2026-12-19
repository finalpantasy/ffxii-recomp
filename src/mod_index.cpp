#include "mod_index.h"

#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <map>
#include <mutex>
#include <sstream>

#include "safe_write.h"
#include "section_container.h"

namespace fs = std::filesystem;

namespace ffxii::mods {

namespace {

std::string Trim(const std::string& s) {
  size_t a = 0, b = s.size();
  while (a < b && std::isspace(static_cast<unsigned char>(s[a]))) a++;
  while (b > a && std::isspace(static_cast<unsigned char>(s[b - 1]))) b--;
  return s.substr(a, b - a);
}

std::string Lower(std::string s) {
  for (char& ch : s) ch = char(std::tolower(static_cast<unsigned char>(ch)));
  return s;
}

std::string ReadText(const fs::path& p) {
  std::ifstream f(p, std::ios::binary);
  std::ostringstream ss;
  ss << f.rdbuf();
  return ss.str();
}

std::string Utf8(const fs::path& p) {
  const auto u = p.generic_u8string();
  return std::string(u.begin(), u.end());
}

// Adds every regular file under `dir` as a candidate for mod `m`.
void Collect(const fs::path& dir, const fs::path& base, size_t m,
             std::map<std::string, std::vector<std::pair<size_t, std::string>>>& cand,
             const fs::path* skip_top = nullptr) {
  std::error_code ec;
  for (fs::recursive_directory_iterator it(dir, fs::directory_options::skip_permission_denied, ec),
       end;
       it != end; it.increment(ec)) {
    if (ec) break;
    if (skip_top && it.depth() == 0 && it->is_directory(ec) &&
        fs::exists(it->path() / "mod.ini", ec)) {
      it.disable_recursion_pending();  // a mod of its own
      continue;
    }
    if (!it->is_regular_file(ec)) continue;
    const fs::path rel = it->path().lexically_relative(base);
    const std::string key = Normalize(Utf8(rel));
    if (skip_top && (key == "mods-report.txt" || key == "mod.ini" ||
                         key == "resource-ids.ini" || key == "resource-ids.ini.tmp" || key == "resource-ids.ini.bad")) continue;
    cand[key].push_back({m, Utf8(it->path())});
  }
}

std::vector<std::string> SplitList(const std::string& s) {
  std::vector<std::string> out;
  std::string cur;
  std::istringstream in(s);
  while (std::getline(in, cur, ',')) {
    cur = Trim(cur);
    if (!cur.empty()) out.push_back(cur);
  }
  return out;
}

bool ParseSetting(const std::string& v, ModSetting& s) {
  std::vector<std::string> f;
  std::string cur;
  std::istringstream in(v);
  while (std::getline(in, cur, '|')) f.push_back(Trim(cur));
  if (f.size() < 3 || f[0].empty()) return false;
  s.key = f[0];
  s.label = f[1].empty() ? f[0] : f[1];
  const std::string kind = Lower(f[2].substr(0, f[2].find(' ')));
  const std::string args = f[2].find(' ') == std::string::npos ? "" : Trim(f[2].substr(f[2].find(' ') + 1));
  if (kind == "toggle") {
    s.kind = ModSetting::Toggle;
    s.def = f.size() > 3 ? Lower(f[3]) : "off";
    if (s.def == "1" || s.def == "true" || s.def == "yes") s.def = "on";
    if (s.def != "on") s.def = "off";
  } else if (kind == "choice") {
    s.kind = ModSetting::Choice;
    s.choices = SplitList(args);
    if (s.choices.empty()) return false;
    s.def = f.size() > 3 && !f[3].empty() ? f[3] : s.choices[0];
  } else if (kind == "slider") {
    s.kind = ModSetting::Slider;
    std::istringstream a(args);
    if (!(a >> s.min >> s.max) || !(s.max > s.min)) return false;
    s.def = f.size() > 3 && !f[3].empty() ? f[3] : args.substr(0, args.find(' '));
  } else {
    return false;
  }
  if (f.size() > 4) s.help = f[4];
  return true;
}

// An order line between two enabled mods: `above` ranks above `below`.
struct Edge {
  size_t above, below;
  bool by_above;     // `above` declared the line, so it is the mod that moves
  std::string line;  // "a load_after b"
};

std::map<std::string, size_t> ById(const std::vector<ModInfo>& mods) {
  std::map<std::string, size_t> by_id;
  for (size_t i = 0; i < mods.size(); i++) by_id[Lower(mods[i].id)] = i;
  return by_id;
}

std::vector<Edge> OrderEdges(const std::vector<ModInfo>& mods, std::vector<std::string>* errors) {
  const std::map<std::string, size_t> by_id = ById(mods);
  std::vector<Edge> edges;
  for (size_t i = 0; i < mods.size(); i++) {
    if (!mods[i].enabled) continue;
    auto add = [&](const std::vector<std::string>& list, const char* key, bool above) {
      for (const auto& other : list) {
        auto it = by_id.find(Lower(other));
        if (it == by_id.end() || !mods[it->second].enabled) continue;
        const size_t j = it->second;
        if (j == i) {
          if (errors) errors->push_back(mods[i].id + ": " + key + " names itself; ignored");
          continue;
        }
        const std::string line = mods[i].id + " " + key + " " + mods[j].id;
        edges.push_back(above ? Edge{i, j, true, line} : Edge{j, i, false, line});
      }
    };
    add(mods[i].load_after, "load_after", true);
    add(mods[i].load_before, "load_before", false);
    add(mods[i].patch_for, "patches", true);
  }
  return edges;
}

// Drops the edges that lie on a cycle (both ends in one strongly connected
// component) and reports each cycle once.
void DropCycles(size_t n, std::vector<Edge>& edges, std::vector<std::string>* errors) {
  // reach[a][b]: a ranks above b through some chain of edges.
  std::vector<std::vector<size_t>> out(n);
  for (const Edge& e : edges) out[e.above].push_back(e.below);
  std::vector<std::vector<char>> reach(n, std::vector<char>(n, 0));
  for (size_t a = 0; a < n; a++) {
    std::vector<size_t> stack(out[a]);
    while (!stack.empty()) {
      const size_t v = stack.back();
      stack.pop_back();
      if (reach[a][v]) continue;
      reach[a][v] = 1;
      stack.insert(stack.end(), out[v].begin(), out[v].end());
    }
  }
  std::vector<char> reported(n, 0);
  for (size_t a = 0; a < n; a++) {
    if (reported[a] || !reach[a][a]) continue;
    std::string lines;
    for (const Edge& e : edges)
      if (reach[a][e.above] && reach[e.above][a] && reach[a][e.below] && reach[e.below][a]) {
        lines += (lines.empty() ? "" : ", ") + e.line;
        reported[e.above] = reported[e.below] = 1;
      }
    if (errors) errors->push_back("load order cycle: " + lines + "; these lines are ignored");
  }
  edges.erase(std::remove_if(edges.begin(), edges.end(),
                             [&](const Edge& e) { return reach[e.below][e.above] != 0; }),
              edges.end());
}

// Sets ModInfo::rank for every mod. `errors` and `notes` may be null.
void RankMods(std::vector<ModInfo>& mods, std::vector<std::string>* errors,
              std::vector<std::string>* notes) {
  const size_t n = mods.size();
  std::vector<Edge> edges = OrderEdges(mods, errors);
  DropCycles(n, edges, errors);

  // The declaring mod moves: its effective priority is raised to that of a mod
  // it must rank above, or lowered to that of a mod it must rank below.
  const std::map<std::string, size_t> by_id = ById(mods);
  std::vector<int> eff(n);
  for (size_t i = 0; i < n; i++) eff[i] = mods[i].priority;
  for (size_t pass = 0; pass < n; pass++) {
    bool changed = false;
    for (const Edge& e : edges) {
      if (eff[e.above] >= eff[e.below]) continue;
      if (e.by_above) eff[e.above] = eff[e.below];
      else eff[e.below] = eff[e.above];
      changed = true;
    }
    if (!changed) break;
  }

  // Fill the order from the bottom: of the mods whose every lower mod is
  // placed, take the least preferred (lower priority, then larger id).
  std::vector<size_t> waiting(n, 0);
  for (const Edge& e : edges) waiting[e.above]++;
  std::vector<char> placed(n, 0);
  for (size_t at = n; at-- > 0;) {
    size_t pick = n;
    for (size_t i = 0; i < n; i++) {
      if (placed[i] || waiting[i]) continue;
      if (pick == n || eff[i] < eff[pick] ||
          (eff[i] == eff[pick] && Lower(mods[i].id) > Lower(mods[pick].id)))
        pick = i;
    }
    // The edges are acyclic, so one is always free.
    placed[pick] = 1;
    mods[pick].rank = at;
    for (const Edge& e : edges)
      if (e.below == pick) waiting[e.above]--;
  }
  if (!notes) return;
  for (const Edge& e : edges)
    if (mods[e.above].priority < mods[e.below].priority)
      notes->push_back(mods[e.above].id + " above " + mods[e.below].id + " (" + e.line +
                       "), over priority " + std::to_string(mods[e.above].priority) + " < " +
                       std::to_string(mods[e.below].priority));
}

// The ranking used for path clashes, merging and declared conflicts.
bool Ranks(const ModInfo& a, const ModInfo& b) { return a.rank < b.rank; }

// Applies compatibility-patch targets, conflicts, then requirements until
// stable. Mods turned off here get an off_reason and, except for a patch
// whose targets are not all on, an entry in `errors`.
void ResolveRelations(std::vector<ModInfo>& mods, std::vector<std::string>& errors) {
  const std::map<std::string, size_t> by_id = ById(mods);
  auto off = [&](size_t i, const std::string& why, bool error = true) {
    mods[i].enabled = false;
    mods[i].off_reason = why;
    if (error) errors.push_back(mods[i].id + ": turned off, " + why);
  };
  // A compatibility patch needs every target; returns true if it was turned off.
  auto missing_target = [&](size_t i) {
    for (const auto& t : mods[i].patch_for) {
      auto it = by_id.find(Lower(t));
      if (it != by_id.end() && mods[it->second].enabled) continue;
      off(i, "patch inactive: " + t + (it == by_id.end() ? " is not installed" : " is off"), false);
      return true;
    }
    return false;
  };
  for (bool changed = true; changed;) {
    changed = false;
    for (size_t i = 0; i < mods.size(); i++)
      if (mods[i].enabled && missing_target(i)) changed = true;
  }
  RankMods(mods, nullptr, nullptr);
  for (size_t i = 0; i < mods.size(); i++) {
    for (const auto& other : mods[i].conflicts) {
      auto it = by_id.find(Lower(other));
      if (it == by_id.end() || it->second == i) continue;
      const size_t j = it->second;
      if (!mods[i].enabled || !mods[j].enabled) continue;
      const size_t lose = Ranks(mods[i], mods[j]) ? j : i, win = lose == i ? j : i;
      off(lose, "conflicts with " + mods[win].id);
    }
  }
  for (bool changed = true; changed;) {
    changed = false;
    for (size_t i = 0; i < mods.size(); i++) {
      if (!mods[i].enabled) continue;
      if (missing_target(i)) {
        changed = true;
        continue;
      }
      for (const auto& r : mods[i].required) {
        auto it = by_id.find(Lower(r.id));
        std::string why;
        if (it == by_id.end()) why = "requires " + r.id + ", which is not installed";
        else if (!mods[it->second].enabled) why = "requires " + r.id + ", which is off";
        else if (!r.min_version.empty() &&
                 CompareVersions(mods[it->second].version, r.min_version) < 0)
          why = "requires " + r.id + " >= " + r.min_version + ", found " +
                (mods[it->second].version.empty() ? "no version" : mods[it->second].version);
        if (!why.empty()) {
          off(i, why);
          changed = true;
          break;
        }
      }
    }
  }
}

}  // namespace

std::string SettingValue(const ModInfo& m, const std::string& key) {
  const ModSetting* s = nullptr;
  for (const auto& d : m.settings)
    if (d.key == key) s = &d;
  if (!s) return {};
  std::istringstream in(ReadText(fs::u8path(m.root) / "settings.ini"));
  std::string line;
  while (std::getline(in, line)) {
    const size_t eq = line.find('=');
    if (eq != std::string::npos && Trim(line.substr(0, eq)) == key) {
      const std::string v = Trim(line.substr(eq + 1));
      if (s->kind == ModSetting::Toggle) return v == "on" ? "on" : "off";
      if (s->kind == ModSetting::Choice) {
        for (const auto& c : s->choices)
          if (c == v) return v;
        return s->def;
      }
      char* end = nullptr;
      const double x = std::strtod(v.c_str(), &end);
      if (v.empty() || *end || !(x >= s->min && x <= s->max)) return s->def;
      return v;
    }
  }
  return s->def;
}

bool SetSettingValue(const ModInfo& m, const std::string& key, const std::string& raw) {
  static std::mutex mu;
  std::lock_guard<std::mutex> lock(mu);
  std::string value = raw;  // a line break would start another setting
  std::replace_if(value.begin(), value.end(), [](char c) { return c == '\n' || c == '\r'; }, ' ');
  const fs::path p = fs::u8path(m.root) / "settings.ini";
  std::istringstream in(ReadText(p));
  std::string line, out;
  bool done = false;
  while (std::getline(in, line)) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    const size_t eq = line.find('=');
    if (eq != std::string::npos && Trim(line.substr(0, eq)) == key) {
      if (done) continue;
      line = key + " = " + value;
      done = true;
    }
    out += line + "\n";
  }
  if (!done) out += key + " = " + value + "\n";
  return ffxii::WriteFileSafely(p, out);
}

int CompareVersions(const std::string& a, const std::string& b) {
  size_t i = 0, j = 0;
  while (i < a.size() || j < b.size()) {
    const size_t ei = std::min(a.find('.', i), a.size()), ej = std::min(b.find('.', j), b.size());
    const std::string pa = i < a.size() ? a.substr(i, ei - i) : "0";
    const std::string pb = j < b.size() ? b.substr(j, ej - j) : "0";
    const bool na = !pa.empty() && std::all_of(pa.begin(), pa.end(), [](unsigned char ch) { return std::isdigit(ch) != 0; });
    const bool nb = !pb.empty() && std::all_of(pb.begin(), pb.end(), [](unsigned char ch) { return std::isdigit(ch) != 0; });
    int c;
    if (na && nb) {
      const unsigned long long va = std::strtoull(pa.c_str(), nullptr, 10);
      const unsigned long long vb = std::strtoull(pb.c_str(), nullptr, 10);
      c = va < vb ? -1 : va > vb ? 1 : 0;
    } else {
      c = pa.compare(pb);
      c = c < 0 ? -1 : c > 0 ? 1 : 0;
    }
    if (c) return c;
    i = ei + 1;
    j = ej + 1;
  }
  return 0;
}

std::string Normalize(const std::string& path) {
  std::string out;
  out.reserve(path.size());
  for (char ch : path) {
    ch = ch == '\\' ? '/' : char(std::tolower(static_cast<unsigned char>(ch)));
    if (ch == '/' && (out.empty() || out.back() == '/')) continue;
    out.push_back(ch);
  }
  while (out.size() >= 2 && out[0] == '.' && out[1] == '/') out.erase(0, 2);
  return out;
}

bool ParseModIni(const std::string& text, ModInfo& out, std::vector<std::string>& errors) {
  std::istringstream in(text);
  std::string line;
  int n = 0;
  bool ok = true;
  while (std::getline(in, line)) {
    n++;
    line = Trim(line);
    if (line.empty() || line[0] == '#' || line[0] == ';') continue;
    const size_t eq = line.find('=');
    if (eq == std::string::npos) {
      errors.push_back("line " + std::to_string(n) + ": expected key = value");
      ok = false;
      continue;
    }
    const std::string key = Lower(Trim(line.substr(0, eq)));
    const std::string val = Trim(line.substr(eq + 1));
    if (key == "id") {
      out.id = val;
    } else if (key == "name") {
      out.name = val;
    } else if (key == "version") {
      out.version = val;
    } else if (key == "priority") {
      char* end = nullptr;
      const long v = std::strtol(val.c_str(), &end, 10);
      if (val.empty() || *end) {
        errors.push_back("line " + std::to_string(n) + ": priority is not an integer");
        ok = false;
      } else {
        out.priority = int(v);
      }
    } else if (key == "enabled") {
      const std::string v = Lower(val);
      if (v == "true" || v == "1" || v == "yes") out.enabled = true;
      else if (v == "false" || v == "0" || v == "no") out.enabled = false;
      else {
        errors.push_back("line " + std::to_string(n) + ": enabled must be true or false");
        ok = false;
      }
    } else if (key == "requires") {
      for (const auto& item : SplitList(val)) {
        Requirement r;
        const size_t ge = item.find(">=");
        r.id = Trim(item.substr(0, ge));
        if (ge != std::string::npos) r.min_version = Trim(item.substr(ge + 2));
        if (r.id.empty() || (ge != std::string::npos && r.min_version.empty())) {
          errors.push_back("line " + std::to_string(n) + ": bad requirement '" + item + "'");
          ok = false;
          continue;
        }
        out.required.push_back(r);
      }
    } else if (key == "save_version") {
      char* end = nullptr;
      const unsigned long v = std::strtoul(val.c_str(), &end, 10);
      if (val.empty() || *end || v > UINT32_MAX) {
        errors.push_back("line " + std::to_string(n) + ": save_version is not a uint32");
        ok = false;
      } else {
        out.save_version = uint32_t(v);
      }
    } else if (key == "save") {
      const std::string v = Lower(val);
      if (v == "required") out.save_required = true;
      else if (v == "optional") out.save_required = false;
      else {
        errors.push_back("line " + std::to_string(n) + ": save must be required or optional");
        ok = false;
      }
    } else if (key == "language") {
      out.language = val;  // a label for launchers and the mod lab
    } else if (key == "description") {
      out.description = val;
    } else if (key == "author") {
      out.author = val;
    } else if (key == "url") {
      out.url = val;
    } else if (key == "setting") {
      ModSetting s;
      if (!ParseSetting(val, s)) {
        errors.push_back("line " + std::to_string(n) + ": bad setting (key | Label | toggle|choice a, b|slider min max | default)");
        ok = false;
      } else {
        out.settings.push_back(std::move(s));
      }
    } else if (key == "kind") {
      const std::string v = Lower(val);
      if (v == "cosmetic" || v == "qol" || v == "gameplay" || v == "content") out.kind = v;
      else {
        errors.push_back("line " + std::to_string(n) + ": kind must be cosmetic, qol, gameplay or content");
        ok = false;
      }
    } else if (key == "profiles") {
      for (const auto& item : SplitList(val)) out.profiles.push_back(Lower(item));
    } else if (key == "conflicts") {
      for (const auto& item : SplitList(val)) out.conflicts.push_back(item);
    } else if (key == "load_after") {
      for (const auto& item : SplitList(val)) out.load_after.push_back(item);
    } else if (key == "load_before") {
      for (const auto& item : SplitList(val)) out.load_before.push_back(item);
    } else if (key == "patches") {
      for (const auto& item : SplitList(val)) out.patch_for.push_back(item);
    } else if (key == "native" || key == "scripts" || key == "wasm") {
      for (const auto& item : SplitList(val)) {
        // Same rule on every host: no drive, no root, no parent step.
        if (item.find(':') != std::string::npos || item[0] == '/' || item[0] == '\\' ||
            item.find("..") != std::string::npos) {
          errors.push_back("line " + std::to_string(n) + ": " + key + " path '" + item +
                           "' must stay inside the mod folder");
          ok = false;
          continue;
        }
        (key == "native" ? out.native : key == "scripts" ? out.scripts : out.wasm).push_back(item);
      }
    } else {
      errors.push_back("line " + std::to_string(n) + ": unknown key '" + key + "'");
    }
  }
  return ok;
}

const Entry* Index::Find(const std::string& archive_path) const {
  if (files.empty()) return nullptr;
  auto it = files.find(Normalize(archive_path));
  return it == files.end() ? nullptr : &it->second;
}

namespace {
std::string g_profile;
bool g_profile_set = false;
}  // namespace

void SetProfile(const std::string& name) {
  g_profile = Lower(name);
  g_profile_set = true;
}

std::string Profile() {
  if (g_profile_set && !g_profile.empty()) return g_profile;
  const char* e = std::getenv("FFXII_PROFILE");
  return e && *e ? Lower(e) : "modded";
}

bool InProfile(const ModInfo& m, const std::string& profile) {
  const bool listed = std::find(m.profiles.begin(), m.profiles.end(), profile) != m.profiles.end();
  if (profile == "vanilla") return m.kind == "cosmetic" && (m.profiles.empty() || listed);
  if (profile == "classic") return listed || (m.kind == "cosmetic" && m.profiles.empty());
  return m.profiles.empty() || listed;
}

std::string DisabledKey(const std::string& profile) {
  return profile.empty() || profile == "modded" ? "ModsDisabled" : "ModsDisabled." + profile;
}

Index Build(const std::string& root_s, const std::unordered_set<std::string>& disabled) {
  Index ix;
  const std::string profile = Profile();
  ix.profile = profile;
  std::error_code ec;
  const fs::path root = fs::u8path(root_s);
  if (!fs::is_directory(root, ec)) return ix;

  // Mods with a manifest, in folder-name order so ids default predictably.
  std::vector<fs::path> dirs;
  for (const auto& e : fs::directory_iterator(root, ec))
    if (e.is_directory(ec) && fs::exists(e.path() / "mod.ini", ec)) dirs.push_back(e.path());
  std::sort(dirs.begin(), dirs.end());

  std::unordered_set<std::string> ids;
  for (const fs::path& d : dirs) {
    ModInfo m;
    std::vector<std::string> errs;
    ParseModIni(ReadText(d / "mod.ini"), m, errs);
    const std::string folder = Utf8(d.filename());
    for (const auto& e : errs) ix.errors.push_back(folder + "/mod.ini " + e);
    if (m.id.empty()) m.id = folder;
    if (m.name.empty()) m.name = m.id;
    if (!ids.insert(Lower(m.id)).second) {
      ix.errors.push_back(folder + ": duplicate id '" + m.id + "'; mod skipped");
      continue;
    }
    if (disabled.count(m.id)) m.enabled = false;
    m.dir = Utf8(d / "files");
    m.text_dir = Utf8(d / "patch");
    m.root = Utf8(d);
    // A declared native module that is not there fails to load later; say
    // so in the report, where launchers see it (--mods-list exits 1).
    for (const auto& n : m.native)
      if (!fs::is_regular_file(d / fs::u8path(n), ec))
        ix.errors.push_back(folder + ": native module '" + n + "' not found");
    for (const auto& n : m.scripts)
      if (!fs::is_regular_file(d / fs::u8path(n), ec))
        ix.errors.push_back(folder + ": script '" + n + "' not found");
    for (const auto& n : m.wasm)
      if (!fs::is_regular_file(d / fs::u8path(n), ec))
        ix.errors.push_back(folder + ": wasm module '" + n + "' not found");
    // Unlabeled: code, patches or replaced game files may change the rules;
    // a mod with only textures (or nothing) is cosmetic.
    if (m.kind.empty())
      m.kind = (!m.native.empty() || !m.scripts.empty() || !m.wasm.empty() ||
                fs::is_directory(d / "patch", ec) || fs::is_directory(d / "files", ec))
                   ? "gameplay" : "cosmetic";
    if (m.enabled && !InProfile(m, profile)) {
      m.enabled = false;
      m.off_reason = "not in the " + profile + " profile";
    }
    ix.mods.push_back(m);
  }
  ResolveRelations(ix.mods, ix.errors);

  std::map<std::string, std::vector<std::pair<size_t, std::string>>> cand;
  for (size_t i = 0; i < ix.mods.size(); i++) {
    const fs::path files = fs::u8path(ix.mods[i].dir);
    if (ix.mods[i].enabled && fs::is_directory(files, ec)) Collect(files, files, i, cand);
  }

  // Patches: patch/<archive path>.txt (strings and data fields).
  std::map<std::string, std::vector<std::pair<size_t, std::string>>> pcand;
  for (size_t i = 0; i < ix.mods.size(); i++) {
    const fs::path text = fs::u8path(ix.mods[i].text_dir);
    if (!ix.mods[i].enabled || !fs::is_directory(text, ec)) continue;
    std::map<std::string, std::vector<std::pair<size_t, std::string>>> mine;
    Collect(text, text, i, mine);
    for (auto& [key, list] : mine) {
      // `e <k> file <name>.bin` section files sit beside their patch; the
      // merge reads them through that line, so they are not patches.
      if (key.size() >= 4 && key.compare(key.size() - 4, 4, ".bin") == 0) continue;
      if (key.size() < 5 || key.compare(key.size() - 4, 4, ".txt") != 0) {
        ix.errors.push_back(ix.mods[i].id + ": patch/" + key + " is not a .txt patch");
        continue;
      }
      ix.mods[i].patches++;
      pcand[key.substr(0, key.size() - 4)].push_back(list[0]);
    }
  }
  // Legacy loose files directly under the root.
  ModInfo loose;
  loose.id = loose.name = "loose";
  loose.dir = Utf8(root);
  if (!disabled.count(loose.id) && !ids.count("loose")) {
    const size_t li = ix.mods.size();
    ix.mods.push_back(loose);
    Collect(root, root, li, cand, &root);
    if (std::none_of(cand.begin(), cand.end(),
                     [&](const auto& kv) {
                       return std::any_of(kv.second.begin(), kv.second.end(),
                                          [&](const auto& c) { return c.first == li; });
                     }))
      ix.mods.pop_back();  // no loose files: leave it out of the report
  }

  RankMods(ix.mods, &ix.errors, &ix.order_notes);
  for (auto& [path, list] : pcand) {
    std::stable_sort(list.begin(), list.end(),
                     [&](const auto& a, const auto& b) { return Ranks(ix.mods[a.first], ix.mods[b.first]); });
    auto& out = ix.patches[path];
    for (const auto& c : list) out.push_back({c.second, c.first});
  }

  std::map<std::string, std::map<int, std::vector<std::pair<size_t, std::string>>>> sect;
  for (auto& [path, list] : cand) {
    auto better = [&](const auto& a, const auto& b) {
      return Ranks(ix.mods[a.first], ix.mods[b.first]);
    };
    std::stable_sort(list.begin(), list.end(), better);
    // One mod may hold two spellings of a path ("A.tga", "a.tga"): first wins.
    std::unordered_set<size_t> seen;
    list.erase(std::remove_if(list.begin(), list.end(),
                              [&](const auto& c) { return !seen.insert(c.first).second; }),
               list.end());
    for (const auto& c : list) ix.mods[c.first].files++;
    // Section files patch a container instead of being served (section_container.h).
    std::string container;
    int sn = 0;
    if (text::ParseSectionPath(path, container, sn)) {
      if (container.find(".dir/") != std::string::npos) {
        ix.errors.push_back(path + ": section file inside a section (nested .dir) is not supported; ignored");
        continue;
      }
      auto& out = sect[container][sn];
      for (const auto& c : list) out.push_back(c);
      continue;
    }
    ix.files[path] = {list[0].second, list[0].first};
    ix.mods[list[0].first].won++;
    if (list.size() > 1) {
      auto& all = ix.copies[path];
      for (const auto& c : list) all.push_back({c.second, c.first});
      Conflict cf{path, ix.mods[list[0].first].id, {}};
      for (size_t k = 1; k < list.size(); k++) cf.losers.push_back(ix.mods[list[k].first].id);
      ix.conflicts.push_back(std::move(cf));
    }
  }
  // Sections: highest rank wins each one ("section_4" and "section_004" are
  // the same section; a mod's first spelling counts). Two mods on one section
  // is a priority overlap.
  for (auto& [container, secs] : sect) {
    for (auto& [n, list] : secs) {
      std::stable_sort(list.begin(), list.end(),
                       [&](const auto& a, const auto& b) { return Ranks(ix.mods[a.first], ix.mods[b.first]); });
      std::unordered_set<size_t> seen;
      list.erase(std::remove_if(list.begin(), list.end(),
                                [&](const auto& c) { return !seen.insert(c.first).second; }),
                 list.end());
      auto& out = ix.sections[container][n];
      for (const auto& c : list) out.push_back({c.second, c.first});
      ix.mods[list[0].first].won++;
      if (list.size() > 1) {
        char name[32];
        std::snprintf(name, sizeof name, ".dir/section_%03d", n);
        Conflict cf{container + name, ix.mods[list[0].first].id, {}};
        for (size_t k = 1; k < list.size(); k++) cf.losers.push_back(ix.mods[list[k].first].id);
        ix.conflicts.push_back(std::move(cf));
      }
    }
    if (!ix.copies.count(container)) {
      auto& c = ix.copies[container];
      if (const auto w = ix.files.find(container); w != ix.files.end()) c.push_back(w->second);
    }
  }
  return ix;
}

std::string Index::Report() const {
  std::ostringstream o;
  if (!profile.empty()) o << "profile: " << profile << "\n";
  o << "mods: " << mods.size() << ", files served: " << files.size()
    << ", conflicts: " << conflicts.size() << "\n";
  std::vector<size_t> order(mods.size());
  for (size_t i = 0; i < order.size(); i++) order[i] = i;
  std::sort(order.begin(), order.end(), [&](size_t a, size_t b) { return Ranks(mods[a], mods[b]); });
  for (size_t i : order) {
    const ModInfo& m = mods[i];
    o << (m.enabled ? "  [on]  " : "  [off] ") << m.id;
    if (m.name != m.id) o << " (" << m.name << ")";
    if (!m.version.empty()) o << " " << m.version;
    if (!m.kind.empty()) o << "  [" << m.kind << "]";
    o << "  priority " << m.priority << ", " << m.won << " of " << m.files << " files";
    if (m.patches) o << ", " << m.patches << " patches";
    if (!m.off_reason.empty()) o << "  (" << m.off_reason << ")";
    o << "\n";
    auto list = [&](const char* key, const std::vector<std::string>& ids) {
      if (ids.empty()) return;
      o << "        " << key;
      for (size_t k = 0; k < ids.size(); k++) o << (k ? ", " : " ") << ids[k];
      o << "\n";
    };
    list("patches", m.patch_for);
    list("load_after", m.load_after);
    list("load_before", m.load_before);
    for (const auto& n : m.native) o << "        native " << n << "\n";
    for (const auto& n : m.scripts) o << "        script " << n << "\n";
    for (const auto& n : m.wasm) o << "        wasm " << n << "\n";
    if (m.save_required || m.save_version)
      o << "        save " << (m.save_required ? "required" : "optional")
        << ", save_version " << m.save_version << "\n";
  }
  for (const auto& n : order_notes) o << "  order " << n << "\n";
  for (const auto& c : conflicts) {
    o << "  conflict " << c.path << ": " << c.winner << " over";
    for (const auto& l : c.losers) o << " " << l;
    o << "\n";
  }
  std::vector<std::string> patched;
  for (const auto& kv : patches) patched.push_back(kv.first);
  std::sort(patched.begin(), patched.end());
  for (const auto& p : patched) {
    o << "  patch " << p << ":";
    for (const auto& e : patches.at(p)) o << " " << mods[e.mod].id;
    o << "\n";
  }
  std::vector<std::string> split;
  for (const auto& kv : sections) split.push_back(kv.first);
  std::sort(split.begin(), split.end());
  for (const auto& p : split) {
    o << "  sections " << p << ":";
    for (const auto& [n, list] : sections.at(p)) o << " " << n << "=" << mods[list[0].mod].id;
    o << "\n";
  }
  for (const auto& e : errors) o << "  error " << e << "\n";
  return o.str();
}

bool RanksAbove(const ModInfo& a, const ModInfo& b) { return Ranks(a, b); }

std::vector<size_t> NativeLoadOrder(const Index& ix) {
  std::vector<size_t> out;
  for (size_t i = 0; i < ix.mods.size(); i++)
    if (ix.mods[i].enabled && (!ix.mods[i].native.empty() || !ix.mods[i].scripts.empty() ||
         !ix.mods[i].wasm.empty()))
      out.push_back(i);
  std::stable_sort(out.begin(), out.end(),
                   [&](size_t a, size_t b) { return Ranks(ix.mods[b], ix.mods[a]); });
  return out;
}

std::unordered_set<std::string> ParseIdList(const std::string& list) {
  std::unordered_set<std::string> out;
  for (size_t a = 0; a <= list.size();) {
    size_t b = list.find(',', a);
    if (b == std::string::npos) b = list.size();
    if (b > a) out.insert(list.substr(a, b - a));
    a = b + 1;
  }
  return out;
}

std::string ResolveRoot(const std::string& flag_dir, const std::string& exe_dir,
                        const std::string& game_dir) {
  std::error_code ec;
  if (!flag_dir.empty()) {
    // Absolute, so a mod's DLL loads whatever the current folder is.
    const fs::path full = fs::absolute(fs::u8path(flag_dir), ec);
    return ec ? flag_dir : ffxii::Utf8(full);
  }
  if (fs::is_directory(fs::u8path(exe_dir + "/mods"), ec)) return exe_dir + "/mods";
  return game_dir + "/mods";
}

uint64_t TreeSignature(const std::string& root_s) {
  std::error_code ec;
  const fs::path root = fs::u8path(root_s);
  if (!fs::is_directory(root, ec)) return 0;
  // Sorted, so the order the directory lists files in does not matter.
  std::vector<std::string> rows;
  for (fs::recursive_directory_iterator it(root, fs::directory_options::skip_permission_denied, ec), end;
       !ec && it != end; it.increment(ec)) {
    if (!it->is_regular_file(ec)) continue;
    const std::string rel = it->path().lexically_relative(root).generic_string();
    if (rel == "mods-report.txt" || rel == "resource-ids.ini" || rel == "resource-ids.ini.tmp" || rel == "resource-ids.ini.bad") continue;
    const uintmax_t size = it->file_size(ec);
    const auto mtime = it->last_write_time(ec).time_since_epoch().count();
    rows.push_back(rel + '\n' + std::to_string(size) + '\n' + std::to_string(mtime));
  }
  std::sort(rows.begin(), rows.end());
  uint64_t h = 1469598103934665603ull;  // FNV-1a
  for (const auto& r : rows) {
    for (unsigned char ch : r) h = (h ^ ch) * 1099511628211ull;
    h = (h ^ 0xFF) * 1099511628211ull;
  }
  return h | 1;  // never 0
}

}  // namespace ffxii::mods
