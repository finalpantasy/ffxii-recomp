#pragma once
// Mod discovery and the archive-path index (host code, no guest state).
//
// Layout under the mods root:
//   <root>/<mod folder>/mod.ini          a mod (see ParseModIni)
//   <root>/<mod folder>/files/<path>     files that replace or add archive paths
//   <root>/<mod folder>/patch/<path>.txt patches (strings, data fields) for archive files
//                                        (text_merge.h)
//   <root>/<path>                        legacy loose files (implicit mod "loose")
// A top-level folder without mod.ini belongs to the legacy loose tree.
//
// Paths match case-insensitively with '/' separators. When several enabled
// mods carry the same path, the higher-ranked mod wins. Every such clash is
// recorded as a conflict.
//
// Ranking: higher priority first, then smaller id, then the declared order
// lines. "load_after = a" ranks this mod above a (it loads later and wins),
// "load_before = a" ranks it below, whatever the priorities say: the mod that
// declares the line moves next to the one it names. Names that are missing or
// off are ignored. Lines that form a cycle are reported in `errors` and the
// lines between the mods of that cycle are ignored.
//
// "patches = a, b" marks a compatibility patch: the mod is active only while
// every named mod is on, and ranks above all of them. Being inactive for that
// reason is not an error.
//
// Declared relations (mod.ini): "requires = a, b>=1.2" turns the mod off
// when a required mod is missing, off, or older than the given version; this
// repeats until nothing changes, so it cascades. "conflicts = c" turns off
// the lower-ranked mod of each enabled pair (lower priority, then larger id),
// whichever side declared it. The reason is kept in ModInfo::off_reason.

#include <cstdint>
#include <map>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

namespace ffxii::mods {

struct Requirement {
  std::string id;
  std::string min_version;  // empty: any version
};

// A user-facing option a mod declares in mod.ini:
//   setting = key | Label | toggle | on
//   setting = key | Label | choice Off, Fast, Faster | Fast
//   setting = key | Label | slider 1 10 | 3
// with an optional fifth field of help text. Launchers and the in-game Mods
// menu edit them; values live in <mod>/settings.ini, scripts read them with
// ffxii.mod.setting(key).
struct ModSetting {
  std::string key, label, help;
  enum Kind { Toggle, Choice, Slider } kind = Toggle;
  std::vector<std::string> choices;  // Choice
  double min = 0, max = 1;           // Slider
  std::string def;                   // default value, as text
};

struct ModInfo {
  std::string id;       // unique; defaults to the folder name
  std::string name;     // defaults to id
  std::string version;  // free text
  int priority = 0;     // higher wins
  bool enabled = true;
  std::vector<Requirement> required;
  std::vector<std::string> conflicts;  // ids
  std::vector<std::string> load_after;  // ids this mod ranks above
  std::vector<std::string> load_before; // ids this mod ranks below
  std::vector<std::string> patch_for;   // "patches =": ids this mod is a compatibility patch for
  size_t rank = 0;      // set by Build: 0 is the highest-ranked mod
  std::string off_reason;  // why Build turned it off (empty: by mod.ini or flag)
  std::vector<std::string> native;  // native module DLLs, relative to root
  std::vector<std::string> scripts; // Luau scripts, relative to root (src/luau_mods.h)
  std::vector<std::string> wasm;    // WebAssembly modules, relative to root (sandboxed)
  std::string language;             // mod.ini language: a label only (mod lab, launchers)
  std::string description, author, url;  // mod.ini labels for launchers and menus
  std::vector<ModSetting> settings;      // mod.ini "setting =" lines, in file order
  std::uint32_t save_version = 0;   // save-state schema version used for migration
  bool save_required = false;       // saves using this mod require it to be active
  std::string kind;                 // mod.ini kind: cosmetic, qol, gameplay or content (Build fills the default)
  std::vector<std::string> profiles; // mod.ini profiles: only on in these play profiles (empty: any)
  std::string root;     // host folder of the mod (holds mod.ini)
  std::string dir;      // host folder holding the files
  std::string text_dir; // host folder holding patches (empty for "loose")
  size_t files = 0;     // paths this mod supplies (winning or not)
  size_t won = 0;       // paths this mod actually serves
  size_t patches = 0;   // text patch files
};

struct Conflict {
  std::string path;
  std::string winner;
  std::vector<std::string> losers;
};

struct Entry {
  std::string host;  // host file path
  size_t mod;        // index into Index::mods
};

struct Index {
  std::vector<ModInfo> mods;
  std::string profile;  // play profile Build applied (Profile())
  std::unordered_map<std::string, Entry> files;  // normalized path -> winner
  // Paths whose text may need merging (text_merge.h), every provider ranked
  // best first: all whole copies of a path held by more than one mod, and
  // all text patches. A path in either map is merged when it is a text file.
  std::unordered_map<std::string, std::vector<Entry>> copies;
  std::unordered_map<std::string, std::vector<Entry>> patches;
  // Section files (`<path>.dir/section_NNN.*`, section_container.h): container
  // path -> section number -> providers ranked best first. They are never
  // served as files. Build also gives each such container a `copies` entry
  // (its ranked whole copies, the winner alone if only one mod has one, or an
  // empty list), so callers that open the archive for copies open it here too.
  std::unordered_map<std::string, std::map<int, std::vector<Entry>>> sections;
  std::vector<Conflict> conflicts;
  std::vector<std::string> errors;  // manifest problems, duplicate ids, order cycles
  std::vector<std::string> order_notes;  // order lines that overrode priority

  const Entry* Find(const std::string& archive_path) const;
  bool MayMerge(const std::string& normalized_path) const {
    return copies.count(normalized_path) || patches.count(normalized_path);
  }
  std::string Report() const;
};

// Lower case, '\\' to '/', leading "./" and '/' removed, repeated '/' merged.
std::string Normalize(const std::string& path);

// mod.ini: one "key = value" per line; '#' or ';' start a comment line.
// Keys: id, name, version, priority (integer), enabled (true/false/1/0),
// requires (comma list of id or id>=version), conflicts (comma list of ids),
// load_after, load_before, patches (comma lists of ids),
// native (comma list of native module DLLs inside the mod folder; see
// include/ffxii_mod.h), scripts (comma list of Luau scripts inside the mod
// folder; see src/luau_mods.h), wasm (comma list of WebAssembly modules inside
// the mod folder; sandboxed, loaded once a WASM runtime is built in),
// save_version (uint32) and save (required or optional, for save-state mods).
// Unknown keys are kept out of ModInfo and reported in `errors`.
bool ParseModIni(const std::string& text, ModInfo& out, std::vector<std::string>& errors);

// Mod settings: the user's value from <mod root>/settings.ini, else the
// declared default (empty for an unknown key). Set rewrites that file.
std::string SettingValue(const ModInfo& m, const std::string& key);
bool SetSettingValue(const ModInfo& m, const std::string& key, const std::string& value);

// Compares dotted versions numerically ("1.10" > "1.9"; missing parts are 0;
// a non-numeric part compares as text). Returns <0, 0 or >0.
int CompareVersions(const std::string& a, const std::string& b);

// Scans `root`. Mods whose id is in `disabled` are listed but not indexed.
Index Build(const std::string& root, const std::unordered_set<std::string>& disabled = {});

// Play profiles. "vanilla" allows only cosmetic mods, "classic" cosmetic mods
// plus mods that list classic in profiles; any other name (default "modded")
// allows every mod whose profiles list is empty or names it. SetProfile wins
// over $FFXII_PROFILE; Build turns excluded mods off with a reason.
void SetProfile(const std::string& name);
std::string Profile();
bool InProfile(const ModInfo& m, const std::string& profile);
// ffxii_recomp.ini key holding the profile's list of mods turned off.
std::string DisabledKey(const std::string& profile);

// The ranking used everywhere: true if a beats b. Valid for mods of one Index
// returned by Build (ModInfo::rank).
bool RanksAbove(const ModInfo& a, const ModInfo& b);

// Enabled mods that declare native modules or scripts, lowest-ranked first: each
// later module's hooks wrap the earlier ones', so the highest-ranked mod
// runs first on every call.
std::vector<size_t> NativeLoadOrder(const Index& ix);

// "a,b,,c" -> {a, b, c}: the FFXII_MODS_DISABLE / --mods-disable list.
std::unordered_set<std::string> ParseIdList(const std::string& list);

// The mods folder: `flag_dir` when set, else <exe dir>/mods when it exists,
// else <game dir>/mods.
std::string ResolveRoot(const std::string& flag_dir, const std::string& exe_dir,
                        const std::string& game_dir);

// A hash of every file under `root` (relative path, size, modification
// time), mods-report.txt excepted: it changes when a mod file is added,
// removed, renamed or rewritten. 0 when `root` is missing.
uint64_t TreeSignature(const std::string& root);

}  // namespace ffxii::mods
