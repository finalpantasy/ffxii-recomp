// Mod text merging over the index and the archive (text_mods.h).

#include "text_mods.h"

#include <algorithm>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <map>
#include <set>
#include <sstream>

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
  std::ostringstream rep;
  for (const std::string& path : paths) {
    const auto pit = ix.patches.find(path);
    const bool patched = pit != ix.patches.end();
    auto problem = [&](const std::string& what) {
      rep << "  text " << path << ": " << what << "\n";
      ++res.problems;
    };
    if (!archive.IsOpen() || !archive.Has(path)) {
      // Nothing to merge against: copies stay whole-file, patches cannot apply.
      if (patched) problem(archive.IsOpen() ? "not in the archive; patch not applied" : "archive not open; patch not applied");
      if (ix.sections.count(path))
        problem(archive.IsOpen() ? "not in the archive; section files not applied"
                                 : "archive not open; section files not applied");
      continue;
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
          f.loaded = ReadHost((std::filesystem::path(e.host).parent_path() / f.path).string(), f.bytes);
      }
    }
    Bytes base;
    std::string err;
    if (!archive.Read(path, base, err)) {
      problem(err);
      continue;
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
          ++res.problems;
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
                if (n.find("skipped") != std::string::npos || n.find("failed") != std::string::npos) ++res.problems;
              }
              built = std::move(mr.out);
            }
          }
        }
        res.files[path] = std::make_shared<const Bytes>(std::move(built));
        continue;
      }
    }
    if (Detect(base) == Kind::kNone && !IsEbp(base)) {
      if (patched) problem("not a text or data file this tool can patch; patch not applied");
      continue;  // a clash between whole binary files: the winner serves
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
      continue;
    }
    rep << "  merge " << path << ": " << mr.changed << " units changed by";
    for (const auto& s : sources) rep << " " << s.mod;
    rep << " (" << (IsEbp(base) ? "ebp" : KindName(Detect(base))) << ")\n";
    for (const auto& n : mr.notes) {
      rep << "        " << n << "\n";
      if (n.find("skipped") != std::string::npos || n.find("failed") != std::string::npos) ++res.problems;
    }
    res.files[path] = std::make_shared<const Bytes>(std::move(mr.out));
  }
  res.report = rep.str();
  return res;
}

}  // namespace ffxii::text
