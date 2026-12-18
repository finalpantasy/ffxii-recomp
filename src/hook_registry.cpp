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
  return g_records;
}

std::vector<Record> At(uint64_t va) {
  std::lock_guard<std::mutex> lock(g_mu);
  std::vector<Record> out;
  for (const Record& r : g_records)
    if (r.va == va) out.push_back(r);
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

std::atomic<bool> g_prof_on{std::getenv("FFXII_HOOKPROF") != nullptr && std::getenv("FFXII_HOOKPROF")[0] == '1'};
thread_local uint64_t tl_orig_ns = 0;

namespace {
std::mutex g_prof_mu;
std::map<std::pair<uint64_t, std::string>, std::unique_ptr<Prof>> g_prof;
}  // namespace

uint64_t ProfNowNs() {
  return uint64_t(std::chrono::duration_cast<std::chrono::nanoseconds>(
                      std::chrono::steady_clock::now().time_since_epoch())
                      .count());
}

Prof* ProfSlot(uint64_t va, const char* via) {
  std::lock_guard<std::mutex> lock(g_prof_mu);
  auto& p = g_prof[{va, via ? via : ""}];
  if (!p) p = std::make_unique<Prof>();
  return p.get();
}

void ProfReset() {
  std::lock_guard<std::mutex> lock(g_prof_mu);
  for (auto& [k, p] : g_prof) {
    p->calls = 0;
    p->total_ns = 0;
    p->orig_ns = 0;
  }
}

std::string ProfText() {
  std::lock_guard<std::mutex> lock(g_prof_mu);
  std::string out;
  char line[320];
  for (auto& [k, p] : g_prof) {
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
