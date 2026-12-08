#include <cstdint>
#include <cstdio>
#include <span>
#include <string>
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
  const ffxii_api api = Api("save-test");
  std::string error;
  auto mod = ffxii::luau::LoadSource(&api, "save-test", R"(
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
  )", {false}, error);
  if (!mod) {
    std::fprintf(stderr, "%s\n", error.c_str());
    return 1;
  }
  stored = {0};
  std::string out;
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
  ffxii::luau::Unload(mod);
  ffxii::luau::SetSaveHandlers({}, {});
  std::puts("Luau save API tests passed");
  return 0;
}
