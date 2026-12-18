// Extra jobs beyond the game's twelve (analysis/extra-jobs.md).
//
// The game keeps one license board per job in a 12-entry table at 0x2EBF1A0
// and reads it inline in several license-board routines, indexed by the job
// byte, so an id of 12 or more cannot be read from the table itself. Instead
// every extra job a character holds borrows a table slot that no character
// holds as a real job: the slot gets the extra board, the job getters hand out
// the slot number instead of the extra id, and the setters turn the slot
// number back into the extra id, so the character record (and the save)
// always holds the extra id. Each character holds two jobs and every job has
// at most one holder, so there are always at least as many free slots as
// extra jobs in use. The text getter names a borrowed slot after its extra
// job. The job wheel shows twelve jobs a page: page p holds ids 12p..12p+11,
// and the wheel's own getter and setter calls (known return addresses) see
// signs of the shown page. With the job picker on "list" (default), D-pad up
// and down walk through every job (turning the wheel and its page) and the
// Mods menu overlay draws the list beside the wheel; on "wheel" they change
// the page.
#include "extra_jobs.h"

#include "config_rows.h"
#include "hook_registry.h"
#include "mods_live.h"
#include "text_formats.h"

#include <array>
#include <atomic>
#include <chrono>
#include <algorithm>
#include <bitset>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

#define RECOMP_LIFT_X64 1
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace recomp {
uint64_t HeapAllocProcess(uint64_t size, bool zero);
}

namespace ffxii::extra_jobs {
namespace {

using recomp::Ctx;
using recomp::GuestFn;

inline uint8_t* G(uint64_t va) { return recomp::g_guest_base + va; }
template <class T>
inline T Rd(uint64_t va) {
  T v;
  std::memcpy(&v, G(va), sizeof v);
  return v;
}
template <class T>
inline void Wr(uint64_t va, T v) {
  std::memcpy(G(va), &v, sizeof v);
}
inline void Ret(Ctx& c) { c.rsp += 8; }
inline void SetAl(Ctx& c, uint8_t v) { c.rax = (c.rax & ~0xFFull) | v; }

// ---- game addresses ----
constexpr uint64_t kParty = 0x2EBF190;    // u64: character records base - 8
constexpr uint64_t kBoards = 0x2EBF1A0;   // u64[12]: license board per job
constexpr uint64_t kMembers = 0x209AC30;  // u64: party object (members at +0xAC8)
constexpr uint32_t kRecord = 0x1C8, kJob1 = 0x1C3, kJob2 = 0x1C4, kLast = 0x1C5;
constexpr int kReal = 12, kMaxId = 119;
constexpr uint64_t kGetJob2 = 0x323630, kGetJob1 = 0x323670, kGetLast = 0x3236B0;
constexpr uint64_t kSetJob2 = 0x3236F0, kSetJob1 = 0x323740;
constexpr uint64_t kHasLicense = 0x3FC900, kResetBoard = 0x328990;
constexpr uint64_t kBoardLoaded0 = 0x238390;  // + 0x30 * slot: board load callbacks
constexpr uint64_t kWheel = 0x557DB0, kWheelInput = 0x557B90, kWheelIcons = 0x5587E0;
constexpr uint64_t kInPartyCheck = 0x282FA0, kSendMessage = 0x247510;
constexpr uint64_t kPreview = 0x561300, kText = 0x2F9860, kAfterLoad = 0x233C10;
constexpr uint32_t kNameText = 0x3ED, kAboutText = 0x838;

// Return addresses of the job wheel's own getter, setter and text calls.
constexpr uint64_t kRaOccupy1 = 0x5580A0, kRaOccupy2 = 0x5580BD, kRaSelect = 0x5580FD;
constexpr uint64_t kRaIcon1 = 0x55882F, kRaIcon2 = 0x55886D;
constexpr uint64_t kRaCheck1 = 0x55844B, kRaCheck2 = 0x558457, kRaSame = 0x557D4E, kRaAny = 0x5588F5;
constexpr uint64_t kRaSet1 = 0x558650, kRaSet2 = 0x558657, kRaPreview = 0x5590E8;
constexpr uint64_t kRaLabel1 = 0x556B0D, kRaLabel2 = 0x556B24, kRaTitle = 0x556FFB, kRaAbout = 0x55701B;
// D-pad bits of the wheel input handler's pressed mask (left 0x80 and right 0x20 turn it).
constexpr uint32_t kPadUp = 0x10, kPadDown = 0x40;

struct Job {
  int id = 0;
  std::string name, mod;
  std::vector<std::string> about;  // up to two lines
  std::vector<uint8_t> board;      // whole "licd" file
  uint64_t board_va = 0, name_va = 0;
};

std::vector<Job> g_jobs;
std::array<int16_t, 256> g_index;  // id -> g_jobs index, -1 none
int g_pages = 1;
bool g_log = false;

std::mutex g_mu;
std::array<int, kReal> g_owner;     // slot -> extra id borrowing it, -1 none
std::array<uint64_t, kReal> g_stash;  // slot -> the game's own board pointer while borrowed
std::array<int, 256> g_slot;        // extra id -> borrowed slot, -1 none
int g_page = 0;                     // job wheel page
int g_pin = -1;                     // extra id the wheel previews (borrows a slot while unheld)
uint32_t g_avoid = 0;               // slots the wheel previews as real jobs: keep them unborrowed

// Job list beside the wheel.
std::atomic<int> g_picker{kPickList};
std::atomic<int64_t> g_seen_ms{0};  // last job wheel input call
std::atomic<int> g_cur{-1};         // id under the wheel cursor
std::atomic<bool> g_taken_stale{true};  // recount held jobs at the next wheel input
std::bitset<256> g_taken;           // held by a party member (under g_mu)
const char* const kRealNames[kReal] = {"White Mage", "Uhlan",  "Machinist",     "Red Battlemage",
                                       "Knight",     "Monk",   "Time Battlemage", "Foebreaker",
                                       "Archer",     "Black Mage", "Bushi",       "Shikari"};
constexpr uint32_t kSign = 0x358;  // job wheel: the sign under the cursor (u8)

int64_t NowMs() {
  return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch())
      .count();
}
bool ListMode() { return g_picker.load() == kPickList; }

GuestFn g_get_job2, g_get_job1, g_get_last, g_set_job2, g_set_job1, g_has, g_reset, g_wheel, g_input,
    g_preview, g_text, g_after_load;
std::array<GuestFn, kReal> g_loaded;

bool Known(int id) { return id >= kReal && id <= 255 && g_index[id] >= 0; }
const Job& J(int id) { return g_jobs[size_t(g_index[id])]; }

uint64_t Record(uint8_t i) {
  if (i > 0x27) return 0;
  const uint64_t base = Rd<uint64_t>(kParty);
  if (!base) return 0;
  const uint64_t r = base + 8 + uint64_t(i) * kRecord;
  if (Rd<uint8_t>(r + 5) != 0 || Rd<uint8_t>(r + 4) > 6) return 0;
  return r;
}

uint64_t BoardVa(Job& j) {
  if (!j.board_va) {
    j.board_va = recomp::HeapAllocProcess(j.board.size(), true);
    if (j.board_va) std::memcpy(G(j.board_va), j.board.data(), j.board.size());
  }
  return j.board_va;
}

uint64_t Serve(const std::vector<uint8_t>& enc) {
  const uint64_t va = recomp::HeapAllocProcess(enc.size() + 1, true);
  if (va) std::memcpy(G(va), enc.data(), enc.size());
  return va;
}

std::vector<uint8_t> Encode(const std::string& s) {
  text::Bytes out;
  std::string err;
  if (!text::Encode(s, false, out, err)) {
    std::fprintf(stderr, "[extra_jobs] text \"%s\": %s\n", s.c_str(), err.c_str());
    out.clear();
  }
  return std::vector<uint8_t>(out.begin(), out.end());
}

void Release(int k) {
  const int e = g_owner[size_t(k)];
  if (e < 0) return;
  Job& j = g_jobs[size_t(g_index[e])];
  if (Rd<uint64_t>(kBoards + 8ull * k) == j.board_va) Wr<uint64_t>(kBoards + 8ull * k, g_stash[size_t(k)]);
  g_owner[size_t(k)] = -1;
  g_slot[size_t(e)] = -1;
  if (g_log) std::fprintf(stderr, "[extra_jobs] job %d gives back slot %d\n", e, k);
}

void Borrow(int k, int e) {
  Job& j = g_jobs[size_t(g_index[e])];
  const uint64_t b = BoardVa(j);
  if (!b) return;
  g_stash[size_t(k)] = Rd<uint64_t>(kBoards + 8ull * k);
  Wr<uint64_t>(kBoards + 8ull * k, b);
  g_owner[size_t(k)] = e;
  g_slot[size_t(e)] = k;
  if (g_log) std::fprintf(stderr, "[extra_jobs] job %d borrows slot %d\n", e, k);
}

// Brings the borrowed slots in line with the jobs characters hold now.
void SyncLocked() {
  uint32_t real = 0;
  std::bitset<256> held;
  for (uint8_t i = 0; i <= 0x27; ++i) {
    const uint64_t r = Record(i);
    if (!r) continue;
    for (uint32_t off : {kJob1, kJob2}) {
      const uint8_t v = Rd<uint8_t>(r + off);
      if (v < kReal) real |= 1u << v;
      else if (Known(v)) held.set(v);
    }
  }
  if (g_pin >= 0 && Known(g_pin)) held.set(size_t(g_pin));
  const uint32_t blocked = real | g_avoid;
  for (int k = 0; k < kReal; ++k) {
    const int e = g_owner[size_t(k)];
    if (e < 0) continue;
    if (!held[size_t(e)] || (blocked >> k & 1)) {
      Release(k);
      continue;
    }
    // The game rewrote the slot (a board load, or the table was cleared): keep its value.
    const uint64_t now = Rd<uint64_t>(kBoards + 8ull * k);
    if (now != J(e).board_va) {
      g_stash[size_t(k)] = now;
      Wr<uint64_t>(kBoards + 8ull * k, J(e).board_va);
    }
  }
  for (int e = kReal; e < 256; ++e) {
    if (!held[size_t(e)] || g_slot[size_t(e)] >= 0) continue;
    for (int k = kReal - 1; k >= 0; --k) {
      if ((blocked >> k & 1) || g_owner[size_t(k)] >= 0) continue;
      Borrow(k, e);
      break;
    }
    if (g_slot[size_t(e)] < 0) {
      static bool warned = false;
      if (!warned) std::fprintf(stderr, "[extra_jobs] no free board slot for job %d\n", e);
      warned = true;
    }
  }
}

void Sync() {
  std::lock_guard<std::mutex> lock(g_mu);
  SyncLocked();
}

// A job byte as the rest of the game should see it: a borrowed slot for an extra job.
uint8_t GameView(uint8_t v) {
  if (v == 0xFF || v < kReal) return v;
  if (!Known(v)) return 0xFF;
  std::lock_guard<std::mutex> lock(g_mu);
  SyncLocked();
  const int k = g_slot[v];
  return k >= 0 ? uint8_t(k) : 0xFF;
}

int PageOf(uint8_t v) { return v < kReal ? 0 : v / kReal; }

// Signs of the shown page with no job behind them.
uint32_t EmptySigns() {
  if (g_page == 0) return 0;
  uint32_t m = 0;
  for (int s = 0; s < kReal; ++s)
    if (!Known(g_page * kReal + s)) m |= 1u << s;
  return m;
}

// A job byte as the job wheel should see it: a sign of the shown page.
uint8_t WheelView(uint8_t v, uint64_t ra) {
  if (v == 0xFF) return v;
  if (v >= kReal && !Known(v)) return 0xFF;
  if (PageOf(v) == g_page) return uint8_t(v % kReal);
  switch (ra) {
    case kRaOccupy1: case kRaOccupy2: case kRaIcon1: case kRaIcon2: return 0xFF;
    case kRaSelect: return 0;
    default: return 0x7F;  // held, but on another page
  }
}

bool WheelRa(uint64_t ra) {
  switch (ra) {
    case kRaOccupy1: case kRaOccupy2: case kRaSelect: case kRaIcon1: case kRaIcon2:
    case kRaCheck1: case kRaCheck2: case kRaSame: case kRaAny:
      return true;
    default:
      return false;
  }
}

template <GuestFn* Orig>
void Getter(Ctx& c) {
  const uint64_t ra = Rd<uint64_t>(c.rsp);
  const uint64_t wheel = c.rbp;  // the wheel's own calls keep it in rbp
  (*Orig)(c);
  const uint8_t v = uint8_t(c.rax);
  if (WheelRa(ra)) {
    SetAl(c, WheelView(v, ra));
    if (ra == kRaOccupy2 && wheel) Wr<uint32_t>(wheel + 0x364, Rd<uint32_t>(wheel + 0x364) | EmptySigns());
  } else {
    SetAl(c, GameView(v));
  }
}

template <GuestFn* Orig, uint32_t Off>
void Setter(Ctx& c) {
  const uint64_t ra = Rd<uint64_t>(c.rsp);
  uint8_t d = uint8_t(c.rdx);
  if (ra == kRaSet1 || ra == kRaSet2) {
    if (g_page > 0 && d < kReal) d = uint8_t(g_page * kReal + d);
  } else if (d < kReal) {
    std::lock_guard<std::mutex> lock(g_mu);
    if (g_owner[d] >= 0) d = uint8_t(g_owner[d]);
  }
  if (d >= kReal && d != 0xFF) {
    if (Known(d)) {
      if (const uint64_t r = Record(uint8_t(c.rcx))) {
        Wr<uint8_t>(r + Off, d);
        Wr<uint8_t>(r + kLast, d);
        if (g_log) std::fprintf(stderr, "[extra_jobs] character %u takes job %u\n", unsigned(uint8_t(c.rcx)), d);
      }
    }
    Ret(c);
    Sync();
    g_taken_stale = true;
    return;
  }
  c.rdx = (c.rdx & ~0xFFull) | d;
  (*Orig)(c);
  Sync();
  g_taken_stale = true;  // the list greys a job as soon as someone takes it
}

// Routines that take a job id and index the board table: map an extra id to its slot.
template <GuestFn* Orig, int Reg>
void BoardUser(Ctx& c) {
  uint64_t& r = Reg == 0 ? c.rcx : c.r8;
  const uint8_t v = uint8_t(r);
  if (v >= kReal && v != 0xFF) {
    const uint8_t k = GameView(v);
    if (k == 0xFF) {
      c.rax = 0;
      Ret(c);
      return;
    }
    r = (r & ~0xFFull) | k;
  }
  (*Orig)(c);
}

// A board load replaces the slot's pointer and frees the old one: let it free its own.
template <int K>
void BoardLoaded(Ctx& c) {
  {
    std::lock_guard<std::mutex> lock(g_mu);
    const int e = g_owner[K];
    if (e >= 0 && Rd<uint64_t>(kBoards + 8ull * K) == J(e).board_va) Wr<uint64_t>(kBoards + 8ull * K, g_stash[K]);
  }
  g_loaded[K](c);
  std::lock_guard<std::mutex> lock(g_mu);
  const int e = g_owner[K];
  if (e >= 0) {
    g_stash[K] = Rd<uint64_t>(kBoards + 8ull * K);
    Wr<uint64_t>(kBoards + 8ull * K, J(e).board_va);
  }
}

template <size_t... I>
void InstallLoaded(std::index_sequence<I...>) {
  (::ffxii::hooks::Install(kBoardLoaded0 + 0x30 * I, &BoardLoaded<int(I)>, &g_loaded[I], "extra_jobs"), ...);
}

uint64_t Member(uint32_t i) {
  const uint64_t party = Rd<uint64_t>(kMembers);
  return party ? Rd<uint64_t>(party + 8ull * i + 0xAC8) : 0;
}

uint64_t Call(Ctx& c, uint64_t va, std::initializer_list<uint64_t> args) {
  // Keep the hooked function's own argument registers for its original.
  const uint64_t rcx = c.rcx, rdx = c.rdx, r8 = c.r8, r9 = c.r9, r10 = c.r10, r11 = c.r11, rax = c.rax;
  const uint64_t v = recomp::CallGuest(c, va, args);
  c.rcx = rcx, c.rdx = rdx, c.r8 = r8, c.r9 = r9, c.r10 = r10, c.r11 = r11, c.rax = rax;
  return v;
}

void Wheel(Ctx& c) {
  if (Rd<uint32_t>(c.rdx) == 1) {  // open (or back from a board preview)
    const uint64_t parent = Rd<uint64_t>(Rd<uint64_t>(c.rdx + 8));
    std::lock_guard<std::mutex> lock(g_mu);
    g_pin = -1;
    g_avoid = 0;
    g_taken_stale = true;
    if (parent && !(Rd<uint32_t>(parent + 0xE0) & 2)) {
      g_page = 0;
      if (const uint64_t m = Member(Rd<uint32_t>(parent + 0xD8)))
        if (const uint64_t r = Record(Rd<uint8_t>(m + 0x60))) {
          const uint8_t last = Rd<uint8_t>(r + kLast);
          if (Known(last)) g_page = PageOf(last);
        }
    }
    SyncLocked();
  }
  g_wheel(c);
}

// Jobs held by party members: fills g_taken and returns the shown page's signs.
uint32_t Taken(Ctx& c) {
  uint32_t mask = 0;
  std::bitset<256> taken;
  for (uint32_t i = 0; i < 9; ++i) {
    const uint64_t m = Member(i);
    if (!m || !Call(c, kInPartyCheck, {m})) continue;
    const uint64_t r = Record(Rd<uint8_t>(m + 0x60));
    if (!r) continue;
    for (uint32_t off : {kJob1, kJob2}) {
      const uint8_t v = Rd<uint8_t>(r + off);
      if (v == 0xFF || (v >= kReal && !Known(v))) continue;
      taken.set(v);
      if (PageOf(v) == g_page) mask |= 1u << (v % kReal);
    }
  }
  {
    std::lock_guard<std::mutex> lock(g_mu);
    g_taken = taken;
  }
  g_taken_stale = false;
  return mask;
}

void Refresh(Ctx& c, uint64_t wheel) {
  Wr<uint32_t>(wheel + 0x364, Taken(c) | EmptySigns());
  Call(c, kWheelIcons, {wheel});
  if (const uint64_t panel = Rd<uint64_t>(wheel + 0xD0)) {  // the description box re-reads on a change
    const uint8_t s = Rd<uint8_t>(wheel + kSign);
    Wr<uint8_t>(panel + 0x3D1, s);
    Wr<uint8_t>(panel + 0x3D2, uint8_t(s - 1));
  }
  Call(c, kSendMessage, {wheel, 0x8000, 1});  // the turn sound
}

// The job after (step 1) or before (step -1) id in list order: the twelve, then added jobs by id.
int NextJob(int id, int step) {
  std::vector<int> all;
  for (int i = 0; i < kReal; ++i) all.push_back(i);
  for (int i = kReal; i <= kMaxId; ++i)
    if (Known(i)) all.push_back(i);
  const auto it = std::find(all.begin(), all.end(), id);
  const int at = it == all.end() ? 0 : int(it - all.begin());
  const int n = int(all.size());
  return all[size_t(((at + step) % n + n) % n)];
}

void WheelInput(Ctx& c) {
  const uint64_t wheel = c.rcx;
  const uint32_t pressed = uint32_t(c.r8), held = uint32_t(c.r9);
  if (g_log && (pressed & 0xFF)) std::fprintf(stderr, "[extra_jobs] wheel input pressed %x held %x\n", pressed, held);
  g_seen_ms = NowMs();
  if (g_taken_stale.load()) Taken(c);
  int step = 0;
  if (pressed & kPadUp) step = -1;
  else if (pressed & kPadDown) step = 1;
  if (step && g_pages > 1) {
    if (ListMode()) {
      // Up/Down walk through every job: turn to its sign, on its page.
      const int next = NextJob(g_page * kReal + Rd<uint8_t>(wheel + kSign), step);
      g_page = PageOf(uint8_t(next));
      Wr<uint8_t>(wheel + kSign, uint8_t(next % kReal));
      c.r8 &= ~uint64_t(kPadUp | kPadDown);
      if (g_log) std::fprintf(stderr, "[extra_jobs] job list: job %d (page %d)\n", next, g_page + 1);
    } else {
      g_page = (g_page + step + g_pages) % g_pages;
      if (g_log) std::fprintf(stderr, "[extra_jobs] wheel page %d of %d\n", g_page + 1, g_pages);
    }
    Refresh(c, wheel);
  }
  g_input(c);
  g_cur = g_page * kReal + Rd<uint8_t>(wheel + kSign);
}

void Preview(Ctx& c) {
  if (Rd<uint64_t>(c.rsp) == kRaPreview) {
    const uint8_t s = uint8_t(c.r8);
    std::lock_guard<std::mutex> lock(g_mu);
    if (s < kReal) {
      if (g_page > 0 && Known(g_page * kReal + s)) {
        g_pin = g_page * kReal + s;
        SyncLocked();
        if (g_slot[size_t(g_pin)] >= 0) c.r8 = (c.r8 & ~0xFFull) | uint8_t(g_slot[size_t(g_pin)]);
      } else if (g_page == 0 && g_owner[s] >= 0) {
        g_avoid = 1u << s;  // show the real job's board: move the borrowed one elsewhere
        SyncLocked();
      }
    }
  }
  g_preview(c);
}

// ---- text ----
std::vector<uint8_t> g_newline;
struct About {
  std::vector<uint8_t> hint;
  std::string suffix;
  uint64_t va = 0;
};
std::vector<About> g_about_cache;  // per (page * 12 + sign)

uint64_t NameVa(int id) {
  if (!Known(id)) {
    static uint64_t blank = Serve(Encode("-----"));
    return blank;
  }
  Job& j = g_jobs[size_t(g_index[id])];
  if (!j.name_va) j.name_va = Serve(Encode(j.name));
  return j.name_va;
}

uint64_t AboutVa(int id, uint64_t original) {
  // The game's description ends in a localized "Preview License Board" line: keep it.
  std::vector<uint8_t> hint;
  if (original) {
    const uint8_t* p = G(original);
    size_t n = 0;
    while (n < 4096 && p[n]) ++n;
    size_t start = 0;
    if (!g_newline.empty())
      for (size_t i = 0; i + g_newline.size() <= n; ++i)
        if (std::memcmp(p + i, g_newline.data(), g_newline.size()) == 0) start = i + g_newline.size();
    hint.assign(p + start, p + n);
  }
  const size_t slot = size_t(id);
  if (g_about_cache.size() <= slot) g_about_cache.resize(slot + 1);
  About& a = g_about_cache[slot];
  const std::string suffix =
      ListMode() ? "" : "   Up/Down: page " + std::to_string(g_page + 1) + "/" + std::to_string(g_pages);
  if (a.va && a.hint == hint && a.suffix == suffix) return a.va;
  std::string lines;
  if (Known(id)) {
    for (const std::string& l : J(id).about) lines += (lines.empty() ? "" : "\n") + l;
    if (lines.empty()) lines = "A custom job.";
  }
  std::vector<uint8_t> out = Encode(lines);
  out.insert(out.end(), g_newline.begin(), g_newline.end());
  out.insert(out.end(), hint.begin(), hint.end());
  const std::vector<uint8_t> page = suffix.empty() ? std::vector<uint8_t>{} : Encode(suffix);
  out.insert(out.end(), page.begin(), page.end());
  a.hint = hint;
  a.suffix = suffix;
  a.va = Serve(out);
  return a.va;
}

void Text(Ctx& c) {
  const uint64_t ra = Rd<uint64_t>(c.rsp);
  const uint32_t id = uint32_t(c.rcx);
  if (ra == kRaLabel1 || ra == kRaLabel2 || ra == kRaTitle) {
    if (g_page > 0 && id >= kNameText && id < kNameText + kReal) {
      c.rax = NameVa(g_page * kReal + int(id - kNameText));
      Ret(c);
      return;
    }
  } else if (ra == kRaAbout) {
    if (id >= kAboutText && id < kAboutText + kReal) {
      g_text(c);
      const uint64_t va = AboutVa(g_page * kReal + int(id - kAboutText), c.rax);
      if (g_page > 0 && va) c.rax = va;
      else if (g_page == 0 && g_pages > 1 && !ListMode()) {
        // Page 1 keeps the game's description and gets the page line.
        static std::vector<std::pair<uint64_t, uint64_t>> seen;  // original -> served
        for (auto& [o, s] : seen)
          if (o == c.rax) {
            c.rax = s;
            return;
          }
        const uint8_t* p = G(c.rax);
        size_t n = 0;
        while (n < 4096 && p[n]) ++n;
        std::vector<uint8_t> out(p, p + n);
        const std::vector<uint8_t> page = Encode("   Up/Down: page 1/" + std::to_string(g_pages));
        out.insert(out.end(), page.begin(), page.end());
        const uint64_t s = Serve(out);
        if (s) {
          seen.emplace_back(c.rax, s);
          c.rax = s;
        }
      }
      return;
    }
  } else if (id >= kNameText && id < kNameText + kReal) {
    int e;
    {
      std::lock_guard<std::mutex> lock(g_mu);
      e = g_owner[id - kNameText];
    }
    if (e >= 0) {
      c.rax = NameVa(e);
      Ret(c);
      return;
    }
  }
  g_text(c);
}

// After a load: a job id no enabled mod provides becomes "no job".
void AfterLoad(Ctx& c) {
  g_after_load(c);
  int fixed = 0;
  for (uint8_t i = 0; i <= 0x27; ++i) {
    const uint64_t r = Record(i);
    if (!r) continue;
    uint8_t j1 = Rd<uint8_t>(r + kJob1), j2 = Rd<uint8_t>(r + kJob2), last = Rd<uint8_t>(r + kLast);
    auto bad = [](uint8_t v) { return v != 0xFF && v >= kReal && !Known(v); };
    if (!bad(j1) && !bad(j2) && !bad(last)) continue;
    if (bad(j1)) j1 = 0xFF;
    if (bad(j2)) j2 = 0xFF;
    if (j1 == 0xFF) std::swap(j1, j2);
    if (bad(last) || (last != j1 && last != j2)) last = j1;
    Wr<uint8_t>(r + kJob1, j1);
    Wr<uint8_t>(r + kJob2, j2);
    Wr<uint8_t>(r + kLast, last);
    ++fixed;
  }
  if (fixed) std::fprintf(stderr, "[extra_jobs] %d character(s) held a job no enabled mod provides: set to none\n", fixed);
  if (!g_jobs.empty()) Sync();
}

bool ReadFile(const std::filesystem::path& p, std::vector<uint8_t>& out) {
  std::ifstream f(p, std::ios::binary);
  if (!f) return false;
  out.assign(std::istreambuf_iterator<char>(f), {});
  return true;
}

void Load() {
  g_index.fill(-1);
  std::string root;
  const mods::Index ix = mods::LiveIndex(&root);
  std::vector<const mods::ModInfo*> order;
  for (const mods::ModInfo& m : ix.mods)
    if (m.enabled && !m.root.empty()) order.push_back(&m);
  std::sort(order.begin(), order.end(), [](auto* a, auto* b) { return a->rank < b->rank; });
  std::error_code ec;
  for (const mods::ModInfo* m : order) {
    const std::filesystem::path dir = std::filesystem::u8path(m->root) / "jobs" / "extra";
    if (!std::filesystem::is_directory(dir, ec)) continue;
    for (const auto& e : std::filesystem::directory_iterator(dir, ec)) {
      if (e.path().extension() != ".txt") continue;
      const std::string stem = e.path().stem().string();
      char* end = nullptr;
      const long id = std::strtol(stem.c_str(), &end, 10);
      if (stem.empty() || *end || id < kReal || id > kMaxId) {
        std::fprintf(stderr, "[extra_jobs] %s: %s: the name must be a job id from 12 to %d\n", m->id.c_str(),
                     e.path().filename().string().c_str(), kMaxId);
        continue;
      }
      if (g_index[size_t(id)] >= 0) {
        std::fprintf(stderr, "[extra_jobs] %s: job %ld is already added by %s\n", m->id.c_str(), id,
                     J(int(id)).mod.c_str());
        continue;
      }
      Job j;
      j.id = int(id);
      j.mod = m->id;
      std::vector<uint8_t> txt;
      ReadFile(e.path(), txt);
      std::string s(txt.begin(), txt.end());
      size_t at = 0;
      for (int line = 0; at <= s.size() && line < 3; ++line) {
        size_t nl = s.find('\n', at);
        std::string l = s.substr(at, nl == std::string::npos ? std::string::npos : nl - at);
        if (!l.empty() && l.back() == '\r') l.pop_back();
        if (line == 0) j.name = l;
        else if (!l.empty()) j.about.push_back(l);
        if (nl == std::string::npos) break;
        at = nl + 1;
      }
      std::filesystem::path bin = e.path();
      bin.replace_extension(".bin");
      if (!ReadFile(bin, j.board) || j.board.size() < 8 + 2 * 24 * 24 || std::memcmp(j.board.data(), "licd", 4) != 0) {
        std::fprintf(stderr, "[extra_jobs] %s: job %ld has no valid board %s\n", m->id.c_str(), id,
                     bin.filename().string().c_str());
        continue;
      }
      if (j.name.empty()) j.name = "Job " + std::to_string(id);
      g_index[size_t(id)] = int16_t(g_jobs.size());
      g_jobs.push_back(std::move(j));
    }
  }
  int top = kReal - 1;
  for (const Job& j : g_jobs) top = std::max(top, j.id);
  g_pages = top / kReal + 1;
}

}  // namespace

int PickerMode() { return g_picker.load(); }

void SetPickerMode(int mode) {
  g_picker = mode == kPickWheel ? kPickWheel : kPickList;
  config_rows::SetIniValue("JobPicker", mode == kPickWheel ? "wheel" : "list");
}

bool HasExtraJobs() { return !g_jobs.empty(); }

bool ListSnapshot(ListView& out) {
  if (g_jobs.empty() || !ListMode() || NowMs() - g_seen_ms.load() > 300) return false;
  out.rows.clear();
  std::bitset<256> taken;
  {
    std::lock_guard<std::mutex> lock(g_mu);
    taken = g_taken;
  }
  for (int i = 0; i < kReal; ++i) out.rows.push_back({i, kRealNames[i], taken[size_t(i)]});
  for (int i = kReal; i <= kMaxId; ++i)
    if (Known(i)) out.rows.push_back({i, J(i).name, taken[size_t(i)]});
  out.current = g_cur.load();
  return true;
}

void Install() {
  static bool installed = false;
  if (installed) return;
  installed = true;
  g_log = recomp::Env("EXTRA_JOBS_LOG") != nullptr;
  {
    const char* e = recomp::Env("JOB_PICKER");
    const std::string v = e ? e : config_rows::IniValue("JobPicker");
    g_picker = v == "wheel" ? kPickWheel : kPickList;
  }
  g_owner.fill(-1);
  g_slot.fill(-1);
  g_stash.fill(0);
  Load();
  g_newline = Encode("\n");
  if (!::ffxii::hooks::Install(kAfterLoad, &AfterLoad, &g_after_load, "extra_jobs"))
    std::fprintf(stderr, "[extra_jobs] post-load hook %llX not installed\n", (unsigned long long)kAfterLoad);
  if (g_jobs.empty()) return;
  std::string list;
  for (const Job& j : g_jobs) list += " " + std::to_string(j.id) + " " + j.name + " (" + j.mod + ");";
  std::fprintf(stderr, "[extra_jobs] %zu extra job(s), %d wheel page(s):%s\n", g_jobs.size(), g_pages, list.c_str());
  using ::ffxii::hooks::Install;
  bool ok = Install(kGetJob2, &Getter<&g_get_job2>, &g_get_job2, "extra_jobs") &&
            Install(kGetJob1, &Getter<&g_get_job1>, &g_get_job1, "extra_jobs") &&
            Install(kGetLast, &Getter<&g_get_last>, &g_get_last, "extra_jobs") &&
            Install(kSetJob2, &Setter<&g_set_job2, kJob2>, &g_set_job2, "extra_jobs") &&
            Install(kSetJob1, &Setter<&g_set_job1, kJob1>, &g_set_job1, "extra_jobs") &&
            Install(kHasLicense, &BoardUser<&g_has, 0>, &g_has, "extra_jobs") &&
            Install(kResetBoard, &BoardUser<&g_reset, 1>, &g_reset, "extra_jobs") &&
            Install(kWheel, &Wheel, &g_wheel, "extra_jobs") &&
            Install(kWheelInput, &WheelInput, &g_input, "extra_jobs") &&
            Install(kPreview, &Preview, &g_preview, "extra_jobs") &&
            Install(kText, &Text, &g_text, "extra_jobs");
  InstallLoaded(std::make_index_sequence<kReal>{});
  if (!ok) std::fprintf(stderr, "[extra_jobs] some hooks were not installed; extra jobs may misbehave\n");
}

}  // namespace ffxii::extra_jobs
