#include <chrono>
#include <cstdint>
#include <cstdio>
#include <span>
#include <string>
#include <thread>
#include <vector>

#include "luau_mods.h"

namespace {

ffxii_api Api(const char* id) {
  ffxii_api api{};
  api.mod_id = id;
  api.log = [](const ffxii_api*, const char*) {};
  return api;
}

}  // namespace

int main() {
  std::vector<std::uint8_t> stored;
  ffxii::luau::SetSaveHandlers(
      [&](const std::string& id, std::vector<std::uint8_t>& out, std::string&) {
        if (id != "save-test") return false;
        out = stored;
        return true;
      },
      [&](const std::string& id, std::span<const std::uint8_t> data, std::string&) {
        if (id != "save-test") return false;
        stored.assign(data.begin(), data.end());
        return true;
      });
  int32_t anisotropic = 0;
  ffxii::luau::SetSettingsHandlers(
      [&](const std::string& name, const int32_t*& out, std::string& error) {
        if (name != "Anisotropic") {
          error = "unknown setting";
          return false;
        }
        out = &anisotropic;
        return true;
      },
      [&](const std::string& name, const std::string& value, std::string& error) {
        if (name != "Anisotropic" || (value != "16" && value != "4")) {
          error = "invalid setting value";
          return false;
        }
        anisotropic = 4;
        return true;
      });
  const ffxii_api api = Api("save-test");
  std::string error;
  auto mod = ffxii::luau::LoadSource(&api, "save-test", R"(
    assert(ffxii.settings.get('Anisotropic') == 0)
    ffxii.settings.set('Anisotropic', '16')
    assert(ffxii.settings.get('Anisotropic') == 4)
    ffxii.settings.set('Anisotropic', 4)
    assert(not pcall(ffxii.settings.set, 'Anisotropic', 1.5))
    assert(not pcall(ffxii.settings.set, 'Missing', 'On'))
    assert(not pcall(ffxii.settings.get, 'Missing'))
    ffxii.save.set('number', -12.5)
    ffxii.save.set('bool', true)
    ffxii.save.set('text', 'a\0b')
    ffxii.save.set('nested', {answer = 42, false, {ok = true}})
    ffxii.save.set('deleted', 1)
    ffxii.save.set('deleted', nil)
    assert(ffxii.save.get('number') == -12.5)
    assert(ffxii.save.get('bool') == true)
    assert(ffxii.save.get('text') == 'a\0b')
    assert(ffxii.save.get('nested').answer == 42)
    assert(ffxii.save.get('nested')[1] == false)
    assert(ffxii.save.get('nested')[2].ok == true)
    assert(ffxii.save.get('deleted') == nil)
    assert(ffxii.save.get('missing') == nil)
    ffxii.save.on_new_game(function()
      ffxii.save.set('new_seen', true)
    end)
    ffxii.save.on_load(function(version)
      ffxii.save.set('load_seen', version)
    end)
    ffxii.save.on_save(function()
      ffxii.save.set('save_seen', (ffxii.save.get('save_seen') or 0) + 1)
    end)
  )", {true}, error);
  if (!mod) {
    std::fprintf(stderr, "%s\n", error.c_str());
    return 1;
  }
  ffxii::luau::EmitSaveEvent("load", "save-test", 7);
  ffxii::luau::EmitSaveEvent("save", nullptr, 0);
  ffxii::luau::EmitSaveEvent("new_game", nullptr, 0);
  std::string out;
  if (!ffxii::luau::Eval(mod, "events", R"(
    assert(ffxii.save.get('new_seen') == true)
    assert(ffxii.save.get('load_seen') == 7)
    assert(ffxii.save.get('save_seen') == 1)
  )", out, error)) {
    std::fprintf(stderr, "%s\n", error.c_str());
    return 1;
  }
  if (ffxii::luau::Eval(mod, "late-registration", "ffxii.save.on_save(function() end)", out, error) ||
      error.find("while the script loads") == std::string::npos) {
    std::fprintf(stderr, "late callback registration was not rejected: %s\n", error.c_str());
    return 1;
  }
  stored = {0};
  if (ffxii::luau::Eval(mod, "corrupt", "return ffxii.save.get('number')", out, error) ||
      error.find("truncated") == std::string::npos) {
    std::fprintf(stderr, "corrupt state was not rejected: %s\n", error.c_str());
    return 1;
  }
  stored.clear();
  if (ffxii::luau::Eval(mod, "bad-value", "ffxii.save.set('bad', 0/0)", out, error) ||
      error.find("finite") == std::string::npos) {
    std::fprintf(stderr, "non-finite number was not rejected: %s\n", error.c_str());
    return 1;
  }
  // 60 levels need more stack than a call starts with, both to write and to read back.
  if (!ffxii::luau::Eval(mod, "deep", R"(
    local deep = {leaf = 7}
    for i = 1, 60 do deep = {inner = deep} end
    ffxii.save.set('deep', deep)
    local at = ffxii.save.get('deep')
    for i = 1, 60 do at = at.inner end
    assert(at.leaf == 7)
    ffxii.save.set('deep', nil)
  )", out, error)) {
    std::fprintf(stderr, "deep table: %s\n", error.c_str());
    return 1;
  }
  if (ffxii::luau::Eval(mod, "cycle", "local t = {} t.self = t ffxii.save.set('cycle', t)", out, error) ||
      error.find("nested too deeply") == std::string::npos) {
    std::fprintf(stderr, "a table holding itself was not rejected: %s\n", error.c_str());
    return 1;
  }
  // One mod's screen at a time holds the input, and unloading lets go of it.
  bool held = false, menu = false;
  ffxii::luau::HostUi ui;
  ui.capture = [&](bool on) { held = on; };
  ui.menu_open = [&] { return menu; };
  ffxii::luau::SetHostUi(ui);
  auto other_api = Api("other");
  static bool undone = false;
  other_api.log = [](const ffxii_api*, const char* s) { undone = undone || std::string(s) == "undone"; };
  auto other = ffxii::luau::LoadSource(&other_api, "other", R"(
    ffxii.mod.on_unload(function() ffxii.log('undone') end)
  )", {true}, error);
  const auto check = [&](std::shared_ptr<ffxii::luau::Mod>& m, const char* code) {
    if (ffxii::luau::Eval(m, "input", code, out, error)) return true;
    std::fprintf(stderr, "input hold: %s\n", error.c_str());
    return false;
  };
  if (!other || !check(other, "assert(not ffxii.input.busy() and ffxii.input.capture(true))") ||
      !check(mod, "assert(ffxii.input.busy() and not ffxii.input.capture(true))") ||
      !check(mod, "ffxii.input.capture(false)") || !held)
    return 1;
  ffxii::luau::Unload(other);
  // Still busy for a moment, so one press cannot close a screen and open the next.
  if (held || !undone || !check(mod, "assert(ffxii.input.busy())")) return 1;
  std::this_thread::sleep_for(std::chrono::milliseconds(350));
  if (!check(mod, "assert(not ffxii.input.busy() and ffxii.input.capture(true))") || !held) return 1;
  menu = true;
  if (!check(mod, "assert(ffxii.input.busy()) ffxii.input.capture(false)") || held) return 1;
  ffxii::luau::Unload(mod);
  ffxii::luau::SetSaveHandlers({}, {});
  ffxii::luau::SetSettingsHandlers({}, {});
  std::puts("Luau save API tests passed");
  return 0;
}
