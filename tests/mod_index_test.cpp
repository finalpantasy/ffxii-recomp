// Host test for src/mod_index: discovery, priority, conflicts, legacy files.
#include "../src/mod_index.h"

#include <cstdio>
#include <filesystem>
#include <fstream>
#include <string>

namespace fs = std::filesystem;
using namespace ffxii::mods;

static int g_fail = 0;
#define CHECK(x)                                                    \
  do {                                                              \
    if (!(x)) {                                                     \
      std::fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, #x); \
      g_fail++;                                                     \
    }                                                               \
  } while (0)

static void Put(const fs::path& p, const std::string& s) {
  fs::create_directories(p.parent_path());
  std::ofstream(p, std::ios::binary) << s;
}

static std::string Slurp(const std::string& p) {
  std::ifstream f(fs::u8path(p), std::ios::binary);
  return std::string(std::istreambuf_iterator<char>(f), {});
}

int main() {
  CHECK(Normalize("GameData\\TitleImage//US/A.tga") == "gamedata/titleimage/us/a.tga");
  CHECK(Normalize("./a/b") == "a/b");
  CHECK(Normalize("/a") == "a");

  {
    ModInfo m;
    std::vector<std::string> errs;
    CHECK(ParseModIni("# c\nid = x\nname = X Mod\npriority = -3\nenabled = no\nfoo = 1\n", m, errs));
    CHECK(m.id == "x" && m.name == "X Mod" && m.priority == -3 && !m.enabled);
    CHECK(errs.size() == 1);  // unknown key
    ModInfo bad;
    errs.clear();
    CHECK(!ParseModIni("priority = high\nnoequals\n", bad, errs));
    CHECK(errs.size() == 2);
  }

  const fs::path root = fs::temp_directory_path() / "ffxii_mod_index_test";
  fs::remove_all(root);
  Put(root / "alpha/mod.ini", "id = alpha\npriority = 5\n");
  Put(root / "alpha/files/gamedata/a.bin", "alpha-a");
  Put(root / "alpha/files/gamedata/b.bin", "alpha-b");
  Put(root / "beta/mod.ini", "id = beta\npriority = 10\nversion = 2.1\n");
  Put(root / "beta/files/GameData/A.bin", "beta-a");
  Put(root / "gamma/mod.ini", "id = gamma\npriority = 5\n");
  Put(root / "gamma/files/gamedata/b.bin", "gamma-b");
  Put(root / "off/mod.ini", "id = off\npriority = 99\nenabled = false\n");
  Put(root / "off/files/gamedata/a.bin", "off-a");
  Put(root / "dup/mod.ini", "id = Alpha\n");
  Put(root / "legacy/c.bin", "loose-c");  // no mod.ini: legacy tree
  Put(root / "gamedata/b.bin", "loose-b");

  Index ix = Build(root.string());
  // a: beta (10) beats alpha (5); off is disabled.
  const Entry* a = ix.Find("gamedata/a.bin");
  CHECK(a && Slurp(a->host) == "beta-a");
  // b: alpha and gamma tie at 5, smaller id wins; loose (0) loses.
  const Entry* b = ix.Find("GAMEDATA\\b.bin");
  CHECK(b && Slurp(b->host) == "alpha-b");
  const Entry* c = ix.Find("legacy/c.bin");
  CHECK(c && Slurp(c->host) == "loose-c");
  CHECK(!ix.Find("gamedata/none.bin"));
  CHECK(!ix.Find("alpha/mod.ini"));
  CHECK(ix.files.size() == 3);
  CHECK(ix.conflicts.size() == 2);
  CHECK(ix.errors.size() == 1);  // duplicate id Alpha
  bool saw_b = false;
  for (const auto& cf : ix.conflicts)
    if (cf.path == "gamedata/b.bin") {
      saw_b = true;
      CHECK(cf.winner == "alpha" && cf.losers.size() == 2);
    }
  CHECK(saw_b);

  // Disabling beta by id hands a back to alpha.
  Index ix2 = Build(root.string(), {"beta"});
  const Entry* a2 = ix2.Find("gamedata/a.bin");
  CHECK(a2 && Slurp(a2->host) == "alpha-a");

  const std::string rep = ix.Report();
  CHECK(rep.find("[off] off") != std::string::npos);
  CHECK(rep.find("conflict gamedata/a.bin: beta over alpha") != std::string::npos);
  std::fputs(rep.c_str(), stdout);

  // Versions compare per dotted part, numerically.
  CHECK(CompareVersions("1.10", "1.9") > 0);
  CHECK(CompareVersions("2", "2.0.0") == 0);
  CHECK(CompareVersions("1.2", "1.2.1") < 0);
  CHECK(CompareVersions("1.0b", "1.0a") > 0);

  {
    ModInfo m;
    std::vector<std::string> errs;
    CHECK(ParseModIni("requires = base, lib >= 1.2\nconflicts = old, other\n", m, errs));
    CHECK(errs.empty() && m.required.size() == 2 && m.conflicts.size() == 2);
    CHECK(m.required[1].id == "lib" && m.required[1].min_version == "1.2");
    errs.clear();
    CHECK(!ParseModIni("requires = >=1\n", m, errs));
  }

  // Declared relations: requirements cascade, versions are checked, and the
  // lower-ranked side of a declared conflict is turned off.
  const fs::path rel = fs::temp_directory_path() / "ffxii_mod_index_rel";
  fs::remove_all(rel);
  Put(rel / "base/mod.ini", "id = base\nversion = 1.10\n");
  Put(rel / "base/files/x.bin", "base-x");
  Put(rel / "addon/mod.ini", "id = addon\nrequires = base >= 1.9\n");
  Put(rel / "addon/files/y.bin", "addon-y");
  Put(rel / "needsnew/mod.ini", "id = needsnew\nrequires = base >= 2\n");
  Put(rel / "needsnew/files/z.bin", "needsnew-z");
  Put(rel / "chain/mod.ini", "id = chain\nrequires = needsnew\n");
  Put(rel / "chain/files/w.bin", "chain-w");
  Put(rel / "ghost/mod.ini", "id = ghost\nrequires = absent\n");
  Put(rel / "hi/mod.ini", "id = hi\npriority = 3\n");
  Put(rel / "hi/files/x.bin", "hi-x");
  Put(rel / "lo/mod.ini", "id = lo\nconflicts = hi\n");
  Put(rel / "lo/files/v.bin", "lo-v");
  Index rx = Build(rel.string());
  auto mod = [&](const std::string& id) -> const ModInfo* {
    for (const auto& m : rx.mods)
      if (m.id == id) return &m;
    return nullptr;
  };
  CHECK(mod("addon") && mod("addon")->enabled);
  CHECK(rx.Find("y.bin"));
  CHECK(mod("needsnew") && !mod("needsnew")->enabled);
  CHECK(mod("needsnew")->off_reason.find(">= 2") != std::string::npos);
  CHECK(mod("chain") && !mod("chain")->enabled);  // cascades from needsnew
  CHECK(!rx.Find("z.bin") && !rx.Find("w.bin"));
  CHECK(mod("ghost") && !mod("ghost")->enabled);
  CHECK(mod("lo") && !mod("lo")->enabled && mod("hi")->enabled);
  CHECK(!rx.Find("v.bin"));
  const Entry* x = rx.Find("x.bin");
  CHECK(x && Slurp(x->host) == "hi-x");
  CHECK(rx.errors.size() == 4);
  // Turning hi off by flag lets lo run.
  Index rx2 = Build(rel.string(), {"hi"});
  CHECK(rx2.Find("v.bin"));
  const std::string rrep = rx.Report();
  CHECK(rrep.find("(conflicts with hi)") != std::string::npos);
  std::fputs(rrep.c_str(), stdout);
  fs::remove_all(rel);

  // No root folder: empty index.
  CHECK(Build((root / "missing").string()).files.empty());

  // TreeSignature: changes on add, rewrite and remove; ignores the report.
  {
    const fs::path w = root / "watch";
    fs::create_directories(w);
    const uint64_t s0 = TreeSignature(w.string());
    CHECK(s0 != 0);
    Put(w / "m" / "files" / "a.bin", "1");
    const uint64_t s1 = TreeSignature(w.string());
    CHECK(s1 != s0);
    CHECK(TreeSignature(w.string()) == s1);
    Put(w / "mods-report.txt", "report");
    CHECK(TreeSignature(w.string()) == s1);
    Put(w / "m" / "files" / "a.bin", "22");
    const uint64_t s2 = TreeSignature(w.string());
    CHECK(s2 != s1);
    fs::remove(w / "m" / "files" / "a.bin");
    CHECK(TreeSignature(w.string()) != s2);
    const uint64_t resources_only = TreeSignature(w.string());
    Put(w / "resource-ids.ini", "ids");
    Put(w / "resource-ids.ini.tmp", "temporary");
    CHECK(TreeSignature(w.string()) == resources_only);
    CHECK(Build(w.string()).files.empty());
    CHECK(TreeSignature((root / "missing").string()) == 0);
  }

  {
    ModInfo m;
    std::vector<std::string> errs;
    CHECK(ParseModIni("native = a.dll, bin/b.dll\n", m, errs));
    CHECK(m.native.size() == 2 && m.native[1] == "bin/b.dll" && errs.empty());
    ModInfo bad;
    CHECK(!ParseModIni("native = ../x.dll\n", bad, errs));
    CHECK(!ParseModIni("native = C:/x.dll\n", bad, errs));
    CHECK(bad.native.empty() && errs.size() == 2);
    ModInfo w;
    errs.clear();
    CHECK(ParseModIni("wasm = a.wasm, lib/b.wasm\nscripts = c.luau\n", w, errs));
    CHECK(w.wasm.size() == 2 && w.wasm[1] == "lib/b.wasm" && w.scripts.size() == 1 && errs.empty());
    CHECK(!ParseModIni("wasm = ../x.wasm\n", bad, errs));
    CHECK(bad.wasm.empty() && errs.size() == 1);
    ModInfo save;
    errs.clear();
    CHECK(ParseModIni("save_version = 7\nsave = required\n", save, errs));
    CHECK(save.save_version == 7 && save.save_required && errs.empty());
    CHECK(!ParseModIni("save_version = no\n", save, errs));
    CHECK(!ParseModIni("save = perhaps\n", save, errs));
  }

  {
    const auto ids = ParseIdList("a,,b,a");
    CHECK(ids.size() == 2 && ids.count("a") && ids.count("b"));
    CHECK(ParseIdList("").empty());
    const fs::path exe = root / "exe", game = root / "game";
    fs::create_directories(exe);
    CHECK(ResolveRoot("X:/m", exe.string(), game.string()) == "X:/m");
    CHECK(ResolveRoot("", exe.string(), game.string()) == game.string() + "/mods");
    fs::create_directories(exe / "mods");
    CHECK(ResolveRoot("", exe.string(), game.string()) == exe.string() + "/mods");
  }

  {
    // Declared native modules must exist in the mod folder.
    const fs::path nr = fs::temp_directory_path() / "ffxii_mod_index_native";
    fs::remove_all(nr);
    Put(nr / "nat" / "mod.ini", "id = nat\nnative = here.dll, bin/gone.dll\n");
    Put(nr / "nat" / "here.dll", "x");
    Index nx = Build(nr.string());
    CHECK(nx.errors.size() == 1 && nx.errors[0].find("bin/gone.dll") != std::string::npos);
    CHECK(nx.mods.size() >= 1 && nx.mods[0].enabled);
    fs::remove_all(nr);
  }

  {
    // Text patches (patch/<path>.txt) and every whole copy of a clashing path
    // are kept, ranked, for text merging.
    const fs::path tr = fs::temp_directory_path() / "ffxii_mod_index_text";
    fs::remove_all(tr);
    Put(tr / "lo" / "mod.ini", "id = lo\npriority = 1\n");
    Put(tr / "lo" / "patch" / "Dir" / "A.bin.txt", "s 0 = x\n");
    Put(tr / "lo" / "files" / "dir" / "b.bin", "1");
    Put(tr / "hi" / "mod.ini", "id = hi\npriority = 5\n");
    Put(tr / "hi" / "patch" / "dir" / "a.bin.txt", "s 0 = y\n");
    Put(tr / "hi" / "patch" / "dir" / "notes.md", "?");
    // A section file beside its patch (`e <k> file a.e39.bin`) is not an error.
    Put(tr / "hi" / "patch" / "dir" / "a.e39.bin", "3");
    Put(tr / "hi" / "files" / "dir" / "b.bin", "2");
    Put(tr / "off" / "mod.ini", "id = off\nenabled = false\n");
    Put(tr / "off" / "patch" / "dir" / "a.bin.txt", "s 0 = z\n");
    Index tx = Build(tr.string());
    CHECK(tx.patches.size() == 1 && tx.patches.count("dir/a.bin"));
    if (tx.patches.count("dir/a.bin")) {
      const auto& p = tx.patches.at("dir/a.bin");
      CHECK(p.size() == 2 && tx.mods[p[0].mod].id == "hi" && tx.mods[p[1].mod].id == "lo");
    }
    CHECK(tx.copies.size() == 1 && tx.copies.count("dir/b.bin") && tx.copies.at("dir/b.bin").size() == 2);
    CHECK(tx.MayMerge("dir/a.bin") && tx.MayMerge("dir/b.bin"));
    CHECK(tx.errors.size() == 1 && tx.errors[0].find("notes.md") != std::string::npos);
    CHECK(tx.Report().find("patch dir/a.bin: hi lo") != std::string::npos);
    fs::remove_all(tr);
  }

  {
    // load_after / load_before: they beat the id tie-break and priority, the
    // declaring mod moves, missing names are ignored, cycles are errors.
    const fs::path lr = fs::temp_directory_path() / "ffxii_mod_index_order";
    fs::remove_all(lr);
    auto mk = [&](const std::string& id, const std::string& ini) {
      Put(lr / id / "mod.ini", "id = " + id + "\n" + ini);
      Put(lr / id / "files" / "x.bin", id);
    };
    auto ranked = [](const Index& ix) {
      std::vector<std::string> out(ix.mods.size());
      for (const auto& m : ix.mods) out[m.rank] = m.id;
      std::string s;
      for (const auto& id : out) s += (s.empty() ? "" : " ") + id;
      return s;
    };
    // Tie: without the line "a" wins; c loads after a, so c wins and only c moves.
    mk("a", "");
    mk("b", "");
    mk("c", "load_after = a, nobody\n");
    Index o = Build(lr.string());
    CHECK(o.errors.empty());
    CHECK(ranked(o) == "c a b");
    CHECK(Slurp(o.Find("x.bin")->host) == "c");
    CHECK(o.order_notes.empty());
    // load_before on a tie.
    mk("c", "");
    mk("a", "load_before = b\n");
    o = Build(lr.string());
    CHECK(o.errors.empty() && ranked(o) == "b a c");
    // Over priority: the declaring mod moves, others keep their order.
    fs::remove_all(lr);
    mk("high", "priority = 10\n");
    mk("mid", "priority = 5\n");
    mk("low", "load_after = high\n");
    o = Build(lr.string());
    CHECK(o.errors.empty() && ranked(o) == "low high mid");
    CHECK(o.order_notes.size() == 1);
    CHECK(o.Report().find("order low above high (low load_after high), over priority 0 < 10") !=
          std::string::npos);
    CHECK(o.Report().find("load_after high") != std::string::npos);
    mk("low", "");
    mk("high", "priority = 10\nload_before = low\n");
    o = Build(lr.string());
    CHECK(o.errors.empty() && ranked(o) == "mid low high");
    // A chain: z after y after x.
    fs::remove_all(lr);
    mk("x", "");
    mk("y", "load_after = x\n");
    mk("z", "load_after = y\n");
    o = Build(lr.string());
    CHECK(o.errors.empty() && ranked(o) == "z y x");
    // Cycle: reported once, its lines are ignored, other lines still hold.
    mk("x", "load_after = z\n");
    mk("w", "load_before = x\n");
    o = Build(lr.string());
    CHECK(o.errors.size() == 1);
    CHECK(!o.errors.empty() && o.errors[0].find("load order cycle") == 0 &&
          o.errors[0].find("x load_after z") != std::string::npos &&
          o.errors[0].find("w load_before x") == std::string::npos);
    CHECK(ranked(o) == "x w y z");
    CHECK(o.Report().find("error load order cycle") != std::string::npos);
    // A line that names itself.
    fs::remove_all(lr);
    mk("s", "load_after = s\n");
    o = Build(lr.string());
    CHECK(o.errors.size() == 1 && o.mods[0].enabled);
    // Turning the named mod off drops the line.
    fs::remove_all(lr);
    mk("a", "");
    mk("b", "load_after = a\n");
    mk("a2", "load_after = b\n");
    o = Build(lr.string(), {"b"});
    CHECK(o.errors.empty() && ranked(o) == "a a2 b");

    // Compatibility patches: on only with every target, above all of them.
    fs::remove_all(lr);
    mk("one", "priority = 7\n");
    mk("two", "priority = 9\n");
    mk("fix", "patches = one, two\n");
    mk("zz", "priority = 20\n");
    o = Build(lr.string());
    CHECK(o.errors.empty() && ranked(o) == "zz fix two one");
    CHECK(o.Report().find("patches one, two") != std::string::npos);
    o = Build(lr.string(), {"one"});
    CHECK(o.errors.empty());  // inactive is not a problem
    for (const auto& m : o.mods)
      if (m.id == "fix") CHECK(!m.enabled && m.off_reason == "patch inactive: one is off");
    fs::remove_all(lr / "two");
    o = Build(lr.string());
    CHECK(o.errors.empty());
    CHECK(o.Report().find("patch inactive: two is not installed") != std::string::npos);
    // A patch of an inactive patch, and a mod requiring an inactive patch.
    mk("fix2", "patches = fix\n");
    mk("user", "requires = fix\n");
    o = Build(lr.string());
    CHECK(o.errors.size() == 1 && o.errors[0].find("user") == 0);
    for (const auto& m : o.mods)
      if (m.id == "fix2" || m.id == "user" || m.id == "fix") CHECK(!m.enabled);
    // An inactive patch's conflicts turn nothing off.
    mk("fix", "priority = 99\npatches = two\nconflicts = one\n");
    fs::remove_all(lr / "fix2");
    fs::remove_all(lr / "user");
    o = Build(lr.string());
    for (const auto& m : o.mods)
      if (m.id == "one") CHECK(m.enabled);
    // A declared conflict is settled by the final ranking, order lines included.
    fs::remove_all(lr);
    mk("hi", "priority = 5\n");
    mk("lo", "load_after = hi\nconflicts = hi\n");
    o = Build(lr.string());
    for (const auto& m : o.mods) CHECK(m.enabled == (m.id == "lo"));
    // Native modules load lowest-ranked first.
    fs::remove_all(lr);
    Put(lr / "a" / "mod.ini", "id = a\nscripts = s.luau\n");
    Put(lr / "a" / "s.luau", "");
    Put(lr / "b" / "mod.ini", "id = b\nscripts = s.luau\nload_after = a\n");
    Put(lr / "b" / "s.luau", "");
    o = Build(lr.string());
    const std::vector<size_t> load = NativeLoadOrder(o);
    CHECK(load.size() == 2 && o.mods[load[0]].id == "a" && o.mods[load[1]].id == "b");
    fs::remove_all(lr);
  }

  fs::remove_all(root);
  std::printf("%s\n", g_fail ? "FAILED" : "ok");
  {  // play profiles and mod kinds
    const fs::path pr = fs::temp_directory_path() / "ffxii_mod_profile_test";
    fs::remove_all(pr);
    Put(pr / "skin/mod.ini", "id = skin\n");
    Put(pr / "skin/textures/0123456789ABCDEF.dds", "x");
    Put(pr / "rules/mod.ini", "id = rules\nscripts = a.luau\n");
    Put(pr / "rules/a.luau", "");
    Put(pr / "ui/mod.ini", "id = ui\nkind = cosmetic\n");
    Put(pr / "ui/files/gamedata/ui.bin", "u");
    Put(pr / "ps2/mod.ini", "id = ps2\nkind = content\nprofiles = Classic\n");
    Put(pr / "bad/mod.ini", "id = bad\nkind = huge\n");
    auto on = [](const Index& ix, const char* id) {
      for (const auto& m : ix.mods) if (m.id == id) return m.enabled;
      return false;
    };
    auto kind = [](const Index& ix, const char* id) {
      for (const auto& m : ix.mods) if (m.id == id) return m.kind;
      return std::string();
    };
    SetProfile("modded");
    Index ix = Build(pr.string());
    CHECK(ix.profile == "modded");
    CHECK(kind(ix, "skin") == "cosmetic" && kind(ix, "rules") == "gameplay" && kind(ix, "ui") == "cosmetic");
    CHECK(on(ix, "skin") && on(ix, "rules") && on(ix, "ui") && !on(ix, "ps2"));
    CHECK(!ix.errors.empty());  // bad kind
    SetProfile("Vanilla");
    ix = Build(pr.string());
    CHECK(on(ix, "skin") && !on(ix, "rules") && on(ix, "ui") && !on(ix, "ps2"));
    SetProfile("classic");
    ix = Build(pr.string());
    CHECK(on(ix, "skin") && !on(ix, "rules") && on(ix, "ps2"));
    CHECK(ix.Report().find("profile: classic") != std::string::npos);
    CHECK(DisabledKey("modded") == "ModsDisabled" && DisabledKey("classic") == "ModsDisabled.classic");
    SetProfile("");
    fs::remove_all(pr);
  }

  return g_fail ? 1 : 0;
}
