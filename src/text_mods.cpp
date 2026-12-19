// Mod text merging over the index and the archive (text_mods.h).

#include "text_mods.h"
#include "safe_write.h"

#include <algorithm>
#include <cstdlib>
#include <atomic>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <map>
#include <set>
#include <sstream>
#include <thread>
#include <vector>

#include "section_container.h"
#include "text_merge.h"

namespace ffxii::text {
namespace {

bool ReadHost(const std::string& p, Bytes& out) {
  std::ifstream f(std::filesystem::u8path(p), std::ios::binary);
  if (!f) return false;
  out.assign(std::istreambuf_iterator<char>(f), {});
  return true;
}

}  // namespace

ModTextMerges MergeModText(const mods::Index& ix, vbf::Archive& archive, ResourceRegistry* registry) {
  ModTextMerges res;
  std::set<std::string> paths;
  for (const auto& kv : ix.copies) paths.insert(kv.first);
  for (const auto& kv : ix.patches) paths.insert(kv.first);
  // One merge job per path. Jobs share only the archive (its own lock) and,
  // with stable ids, the registry; without a registry they run in parallel,
  // which matters for mods that patch thousands of map scripts.
  struct One {
    std::ostringstream rep;
    int problems = 0;
    std::shared_ptr<const Bytes> file;
  };
  auto merge_one = [&](const std::string& path, One& o) {
    std::ostringstream& rep = o.rep;
    const auto pit = ix.patches.find(path);
    const bool patched = pit != ix.patches.end();
    auto problem = [&](const std::string& what) {
      rep << "  text " << path << ": " << what << "\n";
      ++o.problems;
    };
    if (!archive.IsOpen() || !archive.Has(path)) {
      // Nothing to merge against: copies stay whole-file, patches cannot apply.
      if (patched) problem(archive.IsOpen() ? "not in the archive; patch not applied" : "archive not open; patch not applied");
      if (ix.sections.count(path))
        problem(archive.IsOpen() ? "not in the archive; section files not applied"
                                 : "archive not open; section files not applied");
      return;
    }
    // One source per mod: its whole copy (if any) and its patch (if any).
    std::map<size_t, Source> by_mod;
    std::vector<mods::Entry> copies;
    if (const auto c = ix.copies.find(path); c != ix.copies.end()) copies = c->second;
    else if (const mods::Entry* w = ix.Find(path)) copies.push_back(*w);
    for (const auto& e : copies) {
      Source& s = by_mod[e.mod];
      s.mod = ix.mods[e.mod].id;
      s.has_file = ReadHost(e.host, s.file);
      if (!s.has_file) problem("cannot read " + e.host);
    }
    if (patched) {
      for (const auto& e : pit->second) {
        Source& s = by_mod[e.mod];
        s.mod = ix.mods[e.mod].id;
        Bytes raw;
        if (!ReadHost(e.host, raw)) {
          problem("cannot read " + e.host);
          continue;
        }
        std::vector<std::string> errs;
        s.patch = ParsePatch(std::string(raw.begin(), raw.end()), errs);
        for (const auto& er : errs) problem(s.mod + " patch " + er);
        // Section files sit beside the patch; a missing one is noted by the merge.
        for (auto& f : s.patch.section_files)
          f.loaded = ReadHost(Utf8(std::filesystem::u8path(e.host).parent_path() / std::filesystem::u8path(f.path)), f.bytes);
      }
    }
    Bytes base;
    std::string err;
    if (!archive.Read(path, base, err)) {
      problem(err);
      return;
    }
    // Section files (section_container.h): the highest-ranked whole copy (or
    // the original) with the winning sections written in, then text patches.
    if (const auto sit = ix.sections.find(path); sit != ix.sections.end()) {
      Bytes built = base;
      std::string from = "original";
      if (!copies.empty() && by_mod[copies[0].mod].has_file) {
        built = by_mod[copies[0].mod].file;
        from = "whole copy from " + ix.mods[copies[0].mod].id;
      }
      std::map<int, Bytes> secs;
      std::string who;
      bool ok = true;
      for (const auto& [n, list] : sit->second) {
        if (!ReadHost(list[0].host, secs[n])) {
          problem("cannot read " + list[0].host + "; section files not applied");
          ok = false;
          break;
        }
        who += " " + std::to_string(n) + "=" + ix.mods[list[0].mod].id;
      }
      const char* kind = SectionContainerKind(built);
      if (ok && !ApplySectionFiles(built, secs, built, err)) {
        problem("section files not applied (" + err + "); file served unchanged");
        ok = false;
      }
      if (ok) {
        rep << "  sections " << path << ":" << who << " on " << from << " (" << kind << ")\n";
        if (copies.size() > 1) {
          rep << "        needs-patch: whole copies from";
          for (size_t k = 1; k < copies.size(); k++) rep << " " << ix.mods[copies[k].mod].id;
          rep << " are not merged with section files; only the top copy is used\n";
          ++o.problems;
        }
        if (patched) {
          if (Detect(built) == Kind::kNone && !IsEbp(built)) {
            problem("not a text or data file this tool can patch; patch not applied over section files");
          } else {
            std::vector<Source> sources;
            for (const auto& e : pit->second) {
              Source s = by_mod[e.mod];  // pit is ranked best first
              s.has_file = false;
              s.file.clear();
              s.patch_for = ix.mods[e.mod].patch_for;
              s.registry_scope = path;
              sources.push_back(std::move(s));
            }
            MergeResult mr;
            if (!Merge(built, sources, mr, err, registry)) {
              problem("needs-patch: text patches do not apply over section files (" + err + ")");
            } else {
              rep << "  merge " << path << ": " << mr.changed << " units changed by";
              for (const auto& s : sources) rep << " " << s.mod;
              rep << " over section files\n";
              for (const auto& n : mr.notes) {
                rep << "        " << n << "\n";
                if (n.find("skipped") != std::string::npos || n.find("failed") != std::string::npos) ++o.problems;
              }
              built = std::move(mr.out);
            }
          }
        }
        o.file = std::make_shared<const Bytes>(std::move(built));
        return;
      }
    }
    if (Detect(base) == Kind::kNone && !IsEbp(base)) {
      if (patched) problem("not a text or data file this tool can patch; patch not applied");
      return;  // a clash between whole binary files: the winner serves
    }
    std::vector<size_t> order;
    for (const auto& kv : by_mod) order.push_back(kv.first);
    std::stable_sort(order.begin(), order.end(),
                     [&](size_t a, size_t b) { return mods::RanksAbove(ix.mods[a], ix.mods[b]); });
    std::vector<Source> sources;
    for (size_t m : order) {
      sources.push_back(std::move(by_mod[m]));
      sources.back().patch_for = ix.mods[m].patch_for;
      sources.back().registry_scope = path;
    }
    MergeResult mr;
    if (!Merge(base, sources, mr, err, registry)) {
      problem(err);
      return;
    }
    rep << "  merge " << path << ": " << mr.changed << " units changed by";
    for (const auto& s : sources) rep << " " << s.mod;
    rep << " (" << (IsEbp(base) ? "ebp" : KindName(Detect(base))) << ")\n";
    for (const auto& n : mr.notes) {
      rep << "        " << n << "\n";
      if (n.find("skipped") != std::string::npos || n.find("failed") != std::string::npos) ++o.problems;
    }
    o.file = std::make_shared<const Bytes>(std::move(mr.out));
  };
  std::ostringstream rep;
  const std::vector<std::string> list(paths.begin(), paths.end());
  std::vector<One> outs(list.size());
  // FFXII_MERGE_THREADS=N caps the workers (1: serial, for A/B checks).
  size_t workers = registry ? 1 : std::min<size_t>(8, std::max(1u, std::thread::hardware_concurrency()));
  if (const char* t = std::getenv("FFXII_MERGE_THREADS"); t && std::atoi(t) > 0) workers = std::min<size_t>(workers, size_t(std::atoi(t)));
  workers = std::min(workers, list.size() / 16 + 1);  // a few files: no threads
  if (workers <= 1) {
    for (size_t i = 0; i < list.size(); ++i) merge_one(list[i], outs[i]);
  } else {
    std::atomic<size_t> next{0};
    auto work = [&] {
      for (size_t i; (i = next.fetch_add(1)) < list.size();) merge_one(list[i], outs[i]);
    };
    std::vector<std::thread> pool;
    for (size_t t = 1; t < workers; ++t) pool.emplace_back(work);
    work();
    for (auto& t : pool) t.join();
  }
  // Same report order and content as a serial run.
  for (size_t i = 0; i < list.size(); ++i) {
    rep << outs[i].rep.str();
    res.problems += outs[i].problems;
    if (outs[i].file) res.files[list[i]] = std::move(outs[i].file);
  }
  res.report = rep.str();
  return res;
}

}  // namespace ffxii::text
