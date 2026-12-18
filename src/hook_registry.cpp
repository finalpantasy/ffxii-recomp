#include "hook_registry.h"

#include <cstdio>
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

}  // namespace ffxii::hooks
