#include "hook_registry.h"

#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <map>
#include <memory>
#include <mutex>
#include <set>

namespace ffxii::hooks {
namespace {

std::mutex g_mu;
std::vector<Record> g_records;
std::set<std::string, std::less<>> g_strings;  // interned, never freed
uint32_t g_order = 0;

const char* Intern(const std::string& s) { return g_strings.insert(s).first->c_str(); }

}  // namespace

bool Install(uint64_t va, recomp::GuestFn fn, recomp::GuestFn* original, const char* owner) {
  if (!recomp::SetEntryHook(va, fn, original)) return false;
  Note(va, owner ? owner : "engine", "engine", "entry");
  return true;
}

bool InstallXmmSafe(uint64_t va, recomp::GuestFn fn, recomp::GuestFn* original, const char* owner) {
  if (!recomp::SetEntryHookXmmSafe(va, fn, original)) return false;
  Note(va, owner ? owner : "engine", "engine", "entry");
  return true;
}

void Note(uint64_t va, const std::string& owner, const std::string& via, const char* how) {
  std::lock_guard<std::mutex> lock(g_mu);
  Record r;
  r.va = va;
  r.owner = Intern(owner);
  r.via = Intern(via);
  r.how = Intern(how ? how : "");
  r.order = ++g_order;
  g_records.push_back(r);
}

std::vector<Record> List() {
  std::lock_guard<std::mutex> lock(g_mu);
  std::vector<Record> out;
  for (const Record& r : g_records)
    if (!IsRetired(r.va, r.owner, r.via)) out.push_back(r);
  return out;
}

std::vector<Record> At(uint64_t va) {
  std::lock_guard<std::mutex> lock(g_mu);
  std::vector<Record> out;
  for (const Record& r : g_records)
    if (r.va == va && !IsRetired(r.va, r.owner, r.via)) out.push_back(r);
  return out;
}

std::string Text() {
  std::string out;
  char line[256];
  for (const Record& r : List()) {
    std::snprintf(line, sizeof line, "%08llX %u %s %s %s\n", static_cast<unsigned long long>(r.va), r.order, r.via,
                  r.owner, r.how);
    out += line;
  }
  return out;
}

std::string ProfText() {
  ProfTable& t = ProfAll();
  std::lock_guard<std::mutex> lock(t.mu);
  std::string out;
  char line[320];
  for (auto& [k, p] : t.slots) {
    const uint64_t calls = p->calls.load(), tot = p->total_ns.load(), orig = p->orig_ns.load();
    if (!calls) continue;
    // Owner: the latest record for this VA through the same runtime (two mods of one runtime on one VA merge).
    std::string owner = "?";
    for (const Record& r : At(k.first))
      if (k.second == r.via) owner = r.owner;
    for (char& ch : owner)
      if (ch == ' ') ch = '_';
    std::snprintf(line, sizeof line, "%08llX %s %s %llu %llu %llu\n", static_cast<unsigned long long>(k.first),
                  owner.c_str(), k.second.c_str(), static_cast<unsigned long long>(calls),
                  static_cast<unsigned long long>(tot), static_cast<unsigned long long>(tot > orig ? tot - orig : 0));
    out += line;
  }
  return out.empty() ? "no hook calls counted\n" : out;
}

}  // namespace ffxii::hooks
