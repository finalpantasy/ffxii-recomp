// Game text containers (text_formats.h). A port of the layout code in
// tools/ff12text.py, working on raw bytes: the character table is needed
// only to encode replacement text.

#include "text_formats.h"

#include <algorithm>
#include <cstring>
#include <set>
#include <sstream>
#include <unordered_map>

namespace ffxii::text {
namespace {

uint32_t U32(const Bytes& d, size_t at) {
  uint32_t v = 0;
  std::memcpy(&v, d.data() + at, 4);
  return v;
}
uint16_t U16(const Bytes& d, size_t at) {
  uint16_t v = 0;
  std::memcpy(&v, d.data() + at, 2);
  return v;
}
void Put32(Bytes& d, size_t at, uint32_t v) { std::memcpy(d.data() + at, &v, 4); }
void Add32(Bytes& d, uint32_t v) {
  const size_t at = d.size();
  d.resize(at + 4);
  Put32(d, at, v);
}
void Pad(Bytes& d, size_t align) {
  while (d.size() % align) d.push_back(0);
}

// --- character table (ff12text.py _CHARS) -----------------------------------

const std::unordered_map<uint32_t, uint8_t>& CharTable() {
  static const std::unordered_map<uint32_t, uint8_t> table = [] {
    std::unordered_map<uint32_t, uint8_t> t;
    t[' '] = 0x04;
    t['\n'] = 0x02;
    for (int i = 0; i < 26; ++i) {
      t['A' + i] = uint8_t(0x20 + i);
      t['a' + i] = uint8_t(0x3A + i);
    }
    for (int i = 0; i < 10; ++i) t['0' + i] = uint8_t(0x85 + i);
    const char32_t accents[] = U"ùúûüß";
    for (int i = 0; i < 5; ++i) t[accents[i]] = uint8_t(0x80 + i);
    // Read off retail French, German, Spanish and Italian menu words (ff12text.py).
    const std::pair<char32_t, uint8_t> latin[] = {
        {U'Á', 0x55}, {U'É', 0x5B}, {U'à', 0x6C}, {U'á', 0x6D}, {U'ä', 0x6F}, {U'è', 0x72}, {U'é', 0x73},
        {U'ê', 0x74}, {U'ì', 0x76}, {U'í', 0x77}, {U'î', 0x78}, {U'ñ', 0x7A}, {U'ó', 0x7C}, {U'ö', 0x7E}};
    for (const auto& [c, b] : latin) t[c] = b;
    // 0x8F-0xB3; 0 marks a byte with no glyph.
    const char32_t run[] = U"–«»\0¡¿„\0~`!?@#$%^&*/_+-=,.;:\\'\"()[]<>";
    for (int i = 0; i < 0xB4 - 0x8F; ++i)
      if (run[i]) t[run[i]] = uint8_t(0x8F + i);
    const std::pair<char32_t, uint8_t> more[] = {
        {U'|', 0xB6}, {U'→', 0xBB}, {U'²', 0xBE}, {U'³', 0xBF}, {U'⁴', 0xC0},
        {U'⁵', 0xC1}, {U'≤', 0xC3}, {U'≥', 0xC4}, {U'…', 0xC5}, {U'“', 0xD1},
        {U'”', 0xD2}, {U'×', 0xD9}, {U'∞', 0xDA}, {U'•', 0xDB}};
    for (const auto& [c, b] : more) t[c] = b;
    return t;
  }();
  return table;
}

// Next UTF-8 code point of s at i (advances i); 0xFFFD on bad input.
uint32_t NextCodePoint(const std::string& s, size_t& i) {
  const auto b = static_cast<unsigned char>(s[i++]);
  if (b < 0x80) return b;
  int extra = b >= 0xF0 ? 3 : b >= 0xE0 ? 2 : b >= 0xC0 ? 1 : -1;
  if (extra < 0) return 0xFFFD;
  uint32_t cp = b & (0x3F >> extra);
  for (int k = 0; k < extra; ++k) {
    if (i >= s.size()) return 0xFFFD;
    cp = (cp << 6) | (static_cast<unsigned char>(s[i++]) & 0x3F);
  }
  return cp;
}

constexpr char kEx00Text[] = "{ex00}";

bool EncodeUtf16(const std::string& s, Bytes& out) {
  for (size_t i = 0; i < s.size();) {
    uint32_t cp = NextCodePoint(s, i);
    if (cp >= 0x10000) {
      cp -= 0x10000;
      const uint16_t hi = uint16_t(0xD800 + (cp >> 10)), lo = uint16_t(0xDC00 + (cp & 0x3FF));
      out.insert(out.end(), {uint8_t(hi), uint8_t(hi >> 8), uint8_t(lo), uint8_t(lo >> 8)});
    } else {
      out.insert(out.end(), {uint8_t(cp), uint8_t(cp >> 8)});
    }
  }
  return true;
}

// --- EBP2 -------------------------------------------------------------------

constexpr size_t kEbpTextSlot = 0x18;
constexpr size_t kEbpHeaderEnd = 0x80;

struct Unit {
  uint32_t offset;  // as stored (sharing key)
  Bytes raw;        // without terminator (EBP2) or with it (st2e, word entries)
};

bool CStr(const Bytes& d, size_t at, Bytes& out) {
  if (at >= d.size()) return false;
  const auto* p = static_cast<const uint8_t*>(std::memchr(d.data() + at, 0, d.size() - at));
  if (!p) return false;
  out.assign(d.data() + at, p);
  return true;
}

bool EbpRead(const Bytes& d, uint32_t& t, std::vector<Unit>& units, std::vector<uint16_t>& attrs) {
  if (d.size() < kEbpHeaderEnd || std::memcmp(d.data(), "EBP2", 4) != 0) return false;
  t = U32(d, kEbpTextSlot);
  if (t == 0) return true;
  if (t + 4 > d.size()) return false;
  const size_t n = U16(d, t) / 4;
  if (t + 4 * n > d.size()) return false;
  for (size_t i = 0; i < n; ++i) {
    Unit u;
    u.offset = U16(d, t + 4 * i);
    attrs.push_back(U16(d, t + 4 * i + 2));
    if (!CStr(d, t + u.offset, u.raw)) return false;
    units.push_back(std::move(u));
  }
  return true;
}

size_t EbpSectionEnd(const Bytes& d, uint32_t t) {
  size_t end = d.size();
  for (size_t slot = 8; slot < kEbpHeaderEnd; slot += 4) {
    const uint32_t v = U32(d, slot);
    if (v > t && v < end) end = v;
  }
  return end;
}

// Strings laid out in the order of their old offsets; equal (old offset,
// new bytes) pairs share one copy. `term` bytes follow each string.
void LayOut(const std::vector<Unit>& old, const std::vector<Bytes>& now, size_t table, const Bytes& term,
            Bytes& body, std::vector<uint32_t>& offs) {
  std::vector<size_t> order(old.size());
  for (size_t i = 0; i < order.size(); ++i) order[i] = i;
  std::stable_sort(order.begin(), order.end(),
                   [&](size_t a, size_t b) { return old[a].offset < old[b].offset; });
  std::map<std::pair<uint32_t, Bytes>, uint32_t> placed;
  offs.assign(old.size(), 0);
  for (size_t i : order) {
    auto key = std::make_pair(old[i].offset, now[i]);
    auto it = placed.find(key);
    if (it == placed.end()) {
      it = placed.emplace(std::move(key), uint32_t(table + body.size())).first;
      body.insert(body.end(), now[i].begin(), now[i].end());
      body.insert(body.end(), term.begin(), term.end());
    }
    offs[i] = it->second;
  }
}

// Compact layout for st2e tables an edit made longer: every distinct string
// is stored once, and a string that is the tail of a longer one points into
// it (strings are read up to their terminator). Some loaders size the buffer
// from the archive's original file (menu_command.bin is read into 0x16C0
// bytes, 2026-12-16), so a longer table would overflow the game's heap block.
// Strings in the 16-bit EX00 form are only shared whole. Replaced strings
// (`own`) keep storage of their own, since the recomp may rewrite them in
// guest memory (the frame-rate label, fps_menu.cpp).
void LayOutCompact(const std::vector<Bytes>& now, const std::vector<bool>& own, size_t table, Bytes& body,
                   std::vector<uint32_t>& offs) {
  static const Bytes ex00 = {0x65, 0x78, 0x30, 0x30};  // "ex00"
  auto wide = [&](const Bytes& b) { return b.size() >= 4 && std::equal(ex00.begin(), ex00.end(), b.begin()); };
  std::vector<size_t> order(now.size());
  for (size_t i = 0; i < order.size(); ++i) order[i] = i;
  std::stable_sort(order.begin(), order.end(), [&](size_t a, size_t b) { return now[a].size() > now[b].size(); });
  std::map<Bytes, uint32_t> placed;
  std::vector<std::pair<const Bytes*, uint32_t>> hosts;  // narrow strings stored so far
  offs.assign(now.size(), 0);
  for (size_t i : order) {
    const Bytes& b = now[i];
    if (own[i]) {
      offs[i] = uint32_t(table + body.size());
      body.insert(body.end(), b.begin(), b.end());
      continue;
    }
    if (auto it = placed.find(b); it != placed.end()) {
      offs[i] = it->second;
      continue;
    }
    uint32_t at = 0;
    bool found = false;
    if (!wide(b))
      for (const auto& [h, o] : hosts)
        if (h->size() >= b.size() && std::equal(b.begin(), b.end(), h->end() - std::ptrdiff_t(b.size()))) {
          at = o + uint32_t(h->size() - b.size());
          found = true;
          break;
        }
    if (!found) {
      at = uint32_t(table + body.size());
      body.insert(body.end(), b.begin(), b.end());
      if (!wide(b)) hosts.emplace_back(&b, at);
    }
    placed.emplace(b, at);
    offs[i] = at;
  }
}

// Replaces the section starting at t (running to the next section start)
// with `sec` and moves the later section offsets. `keep_size` keeps the old
// size when the new section fits (text rebuilds); otherwise the size is
// rounded up to `align`.
void EbpSplice(const Bytes& d, uint32_t t, Bytes sec, bool keep_size, size_t align, Bytes& out) {
  const size_t old_end = EbpSectionEnd(d, t), old_size = old_end - t;
  size_t size = sec.size();
  if (keep_size && size <= old_size) size = old_size;
  else if (align > 1) size = (size + align - 1) / align * align;
  sec.resize(size, 0);
  const int64_t delta = int64_t(size) - int64_t(old_size);
  out.assign(d.begin(), d.begin() + t);
  out.insert(out.end(), sec.begin(), sec.end());
  out.insert(out.end(), d.begin() + old_end, d.end());
  for (size_t slot = 8; slot < kEbpHeaderEnd; slot += 4) {
    const uint32_t v = U32(out, slot);
    if (v > t) Put32(out, slot, uint32_t(int64_t(v) + delta));
  }
}

bool EbpBuild(const Bytes& d, const std::map<size_t, Bytes>& rep, const std::set<size_t>& rm,
              const std::map<size_t, Bytes>& adds, Bytes& out, std::string& err) {
  uint32_t t = 0;
  std::vector<Unit> old;
  std::vector<uint16_t> attrs;
  if (!EbpRead(d, t, old, attrs) || t == 0) return err = "not an EBP2 file with text", false;
  std::vector<Bytes> now;
  for (const auto& u : old) now.push_back(u.raw);
  for (const auto& [i, b] : rep) {
    if (i >= now.size()) return err = "string " + std::to_string(i) + " out of range", false;
    now[i] = b;
  }
  for (auto it = rm.rbegin(); it != rm.rend(); ++it) {
    if (*it >= now.size()) return err = "string " + std::to_string(*it) + " out of range", false;
    old.erase(old.begin() + std::ptrdiff_t(*it));
    now.erase(now.begin() + std::ptrdiff_t(*it));
    attrs.erase(attrs.begin() + std::ptrdiff_t(*it));
  }
  // New strings take their final index (after the removals), lowest first;
  // each shares the attribute of the string before it.
  for (const auto& [j, b] : adds) {
    if (j > now.size()) return err = "added string " + std::to_string(j) + " is past the end", false;
    Unit u;
    u.offset = j ? old[j - 1].offset : 0;  // laid out beside its neighbor; the first entry must stay first
    u.raw = b;
    const uint16_t attr = j ? attrs[j - 1] : (attrs.empty() ? 0 : attrs[0]);
    old.insert(old.begin() + std::ptrdiff_t(j), u);
    now.insert(now.begin() + std::ptrdiff_t(j), b);
    attrs.insert(attrs.begin() + std::ptrdiff_t(j), attr);
  }
  Bytes body;
  std::vector<uint32_t> offs;
  const size_t table = 4 * old.size();
  LayOut(old, now, table, Bytes{0}, body, offs);
  if (table + body.size() > 0xFFFF) return err = "text section over 64 KiB", false;
  Bytes sec;
  for (size_t i = 0; i < old.size(); ++i) {
    sec.insert(sec.end(), {uint8_t(offs[i]), uint8_t(offs[i] >> 8), uint8_t(attrs[i]), uint8_t(attrs[i] >> 8)});
  }
  sec.insert(sec.end(), body.begin(), body.end());
  EbpSplice(d, t, std::move(sec), true, 0x40, out);
  return true;
}

// --- st2e -------------------------------------------------------------------

bool St2Raw(const Bytes& d, size_t at, Bytes& out) {
  if (at + 4 <= d.size() && std::memcmp(d.data() + at, "ex00", 4) == 0) {
    for (size_t i = at + 4; i + 1 < d.size(); i += 2)
      if (d[i] == 0 && d[i + 1] == 0) return out.assign(d.begin() + at, d.begin() + i + 2), true;
    return false;
  }
  if (!CStr(d, at, out)) return false;
  out.push_back(0);
  return true;
}

bool St2Header(const Bytes& d, size_t& sec, size_t& tab, size_t& n) {
  if (d.size() < 0x20 || std::memcmp(d.data(), "st2e", 4) != 0) return false;
  sec = U32(d, 0x14);
  if (sec == 0 || sec + 12 > d.size() || U32(d, sec) != 1) return false;
  tab = sec + U32(d, sec + 4);
  if (tab + 4 > d.size()) return false;
  n = U32(d, tab);
  return n == U32(d, 4) && tab + 4 + 4 * (n + 1) <= d.size();
}

// Fixed-size records from 0x20: count at 4, record size at 8, before any text
// section. Data tables (weapons, items, abilities) are st2e files with only
// records.
bool St2Records(const Bytes& d, size_t& count, size_t& size) {
  if (d.size() < 0x20 || std::memcmp(d.data(), "st2e", 4) != 0) return false;
  count = U32(d, 4);
  size = U32(d, 8);
  if (count == 0 || size == 0 || U32(d, 0xC) != 0x20) return false;
  const size_t sec = U32(d, 0x14);
  return 0x20 + count * size <= (sec ? sec : d.size());
}

void RecordUnits(const Bytes& d, const std::string& prefix, std::map<std::string, Bytes>& out) {
  size_t count, size;
  if (!St2Records(d, count, size)) return;
  for (size_t i = 0; i < count; ++i)
    out[prefix + "r " + std::to_string(i)] = Bytes(d.begin() + 0x20 + i * size, d.begin() + 0x20 + (i + 1) * size);
}

bool IsRecordKey(const std::string& key) { return key.size() > 2 && key[0] == 'r' && key[1] == ' '; }

// Writes "r <i>" units into d in place (records never change size).
bool PutRecords(Bytes& d, const std::map<std::string, Bytes>& rep, std::string& err);

bool St2Read(const Bytes& d, std::vector<Unit>& units) {
  size_t sec, tab, n;
  if (!St2Header(d, sec, tab, n)) return false;
  for (size_t i = 0; i < n; ++i) {
    Unit u;
    u.offset = U32(d, tab + 4 + 4 * i);
    if (!St2Raw(d, tab + u.offset, u.raw)) return false;
    units.push_back(std::move(u));
  }
  return true;
}

// d (an st2e file with `count` records of `size` bytes from 0x20) without the
// records in rm. Blocks behind the records move with their header offsets
// and keep a 4-byte alignment.
void DropRecords(const Bytes& d, size_t count, size_t size, const std::set<size_t>& rm, Bytes& out) {
  const size_t end = 0x20 + count * size;
  Bytes r(d.begin(), d.begin() + 0x20);
  for (size_t i = 0; i < count; ++i)
    if (!rm.count(i)) r.insert(r.end(), d.begin() + 0x20 + i * size, d.begin() + 0x20 + (i + 1) * size);
  while ((r.size() - end) % 4) r.push_back(0);
  const size_t delta = r.size() - end;  // modulo 2^64: the block moves down
  for (size_t slot : {0x10, 0x14, 0x18, 0x1C})
    if (const uint32_t v = U32(d, slot); v >= end) Put32(r, slot, uint32_t(v + delta));
  r.insert(r.end(), d.begin() + end, d.end());
  out = std::move(r);
}

bool St2Build(const Bytes& d, const std::map<size_t, Bytes>& rep, const std::set<size_t>& rm, Bytes& out,
              std::string& err) {
  size_t sec, tab, n;
  std::vector<Unit> old;
  if (!St2Header(d, sec, tab, n) || !St2Read(d, old)) return err = "not an st2e text table", false;
  std::vector<Bytes> now;
  for (const auto& u : old) now.push_back(u.raw);
  std::vector<bool> own(n, false);
  for (const auto& [i, b] : rep) {
    if (i >= n) return err = "string " + std::to_string(i) + " out of range", false;
    now[i] = b;
    own[i] = true;
  }
  for (auto it = rm.rbegin(); it != rm.rend(); ++it) {
    if (*it >= n) return err = "string " + std::to_string(*it) + " out of range", false;
    old.erase(old.begin() + std::ptrdiff_t(*it));
    now.erase(now.begin() + std::ptrdiff_t(*it));
    own.erase(own.begin() + std::ptrdiff_t(*it));
  }
  const size_t m = now.size();
  const size_t table = 4 + 4 * (m + 1);
  Bytes body;
  std::vector<uint32_t> offs;
  LayOut(old, now, table, Bytes{}, body, offs);
  if (tab + table + body.size() > d.size()) {
    body.clear();
    LayOutCompact(now, own, table, body, offs);
  }
  out.assign(d.begin(), d.begin() + tab);
  Add32(out, uint32_t(m));
  for (uint32_t o : offs) Add32(out, o);
  Add32(out, uint32_t(table + body.size()));
  out.insert(out.end(), body.begin(), body.end());
  Put32(out, sec + 8, uint32_t(out.size() - sec));
  Pad(out, 4);
  if (!rm.empty()) {
    // A table that pairs one record with each string loses the record too.
    size_t count = 0, size = 0;
    const bool paired = St2Records(d, count, size) && count == n;
    Put32(out, 4, uint32_t(m));
    if (paired) DropRecords(Bytes(out), count, size, rm, out);
  }
  return true;
}

// --- word tables --------------------------------------------------------------

bool IsStrTab(const Bytes& d, size_t at, size_t size) {
  if (size < 8 || at + size > d.size()) return false;
  const size_t m = U32(d, at);
  if (4 + 4 * (m + 1) > size) return false;
  uint32_t prev = 0;
  for (size_t i = 0; i <= m; ++i) {
    const uint32_t o = U32(d, at + 4 + 4 * i);
    if (o < prev) return false;
    prev = o;
  }
  return U32(d, at + 4) == 4 + 4 * (m + 1) && U32(d, at + 4 + 4 * m) == size;
}

bool IsWords(const Bytes& d) {
  if (d.size() < 8) return false;
  const size_t n = U32(d, 0);
  if (n == 0 || 4 + 4 * (n + 1) > d.size()) return false;
  if (U32(d, 4) != 4 + 4 * (n + 1) || U32(d, 4 + 4 * n) != d.size()) return false;
  for (size_t k = 0; k < n; ++k) {
    const uint32_t a = U32(d, 4 + 4 * k), b = U32(d, 8 + 4 * k);
    if (b < a || !IsStrTab(d, a, b - a)) return false;
  }
  return true;
}

using WordTables = std::vector<std::vector<Bytes>>;  // entries with padding

WordTables WordsRead(const Bytes& d) {
  WordTables t;
  const size_t n = U32(d, 0);
  for (size_t k = 0; k < n; ++k) {
    const size_t b = U32(d, 4 + 4 * k);
    const size_t m = U32(d, b);
    std::vector<Bytes> ents;
    for (size_t i = 0; i < m; ++i) {
      const size_t s = b + U32(d, b + 4 + 4 * i), e = b + U32(d, b + 8 + 4 * i);
      ents.emplace_back(d.begin() + s, d.begin() + e);
    }
    t.push_back(std::move(ents));
  }
  return t;
}

Bytes WordsBuild(const WordTables& tables) {
  std::vector<Bytes> subs;
  for (const auto& ents : tables) {
    Bytes sub;
    const size_t head = 4 + 4 * (ents.size() + 1);
    Add32(sub, uint32_t(ents.size()));
    size_t pos = head;
    for (const auto& e : ents) {
      Add32(sub, uint32_t(pos));
      pos += e.size();
    }
    Add32(sub, uint32_t(pos));
    for (const auto& e : ents) sub.insert(sub.end(), e.begin(), e.end());
    subs.push_back(std::move(sub));
  }
  Bytes out;
  const size_t head = 4 + 4 * (subs.size() + 1);
  Add32(out, uint32_t(subs.size()));
  size_t pos = head;
  for (const auto& s : subs) {
    Add32(out, uint32_t(pos));
    pos += s.size();
  }
  Add32(out, uint32_t(pos));
  for (const auto& s : subs) out.insert(out.end(), s.begin(), s.end());
  return out;
}

// --- packs --------------------------------------------------------------------

constexpr size_t kPackAlign = 8;

bool PackSections(const Bytes& d, std::vector<Bytes>& secs) {
  if (d.size() < 8) return false;
  const size_t n = U32(d, 0);
  if (n == 0 || 4 + 4 * (n + 1) > d.size()) return false;
  std::vector<uint32_t> o(n + 1);
  for (size_t k = 0; k <= n; ++k) o[k] = U32(d, 4 + 4 * k);
  if (!(d.size() - kPackAlign < o[n] && o[n] <= d.size())) return false;
  if (!std::is_sorted(o.begin(), o.end()) || o[0] < 4 + 4 * (n + 1)) return false;
  bool any = false;
  for (size_t k = 0; k < n; ++k) {
    secs.emplace_back(d.begin() + o[k], d.begin() + o[k + 1]);
    any |= secs.back().size() >= 4 && std::memcmp(secs.back().data(), "st2e", 4) == 0;
  }
  return any;
}

size_t WordsEnd(const Bytes& s) {
  if (s.size() < 8) return 0;
  const size_t n = U32(s, 0);
  if (n == 0 || 4 + 4 * (n + 1) > s.size()) return 0;
  const size_t end = U32(s, 4 + 4 * n);
  if (end > s.size()) return 0;
  return IsWords(Bytes(s.begin(), s.begin() + end)) ? end : 0;
}

Kind SectionKind(const Bytes& s) {
  if (s.size() >= 0x20 && std::memcmp(s.data(), "st2e", 4) == 0 && U32(s, 0x14) != 0) return Kind::kSt2e;
  if (WordsEnd(s)) return Kind::kWords;
  return Kind::kNone;
}

Bytes Trim(const Bytes& s) {
  if (SectionKind(s) == Kind::kSt2e) {
    const size_t sec = U32(s, 0x14);
    size_t end = sec + U32(s, sec + 8);
    end += (4 - end % 4) % 4;
    return Bytes(s.begin(), s.begin() + std::min(end, s.size()));
  }
  return Bytes(s.begin(), s.begin() + WordsEnd(s));
}

Bytes PackBuild(const std::vector<Bytes>& secs) {
  const size_t n = secs.size(), head = 4 + 4 * (n + 1);
  size_t pos = head + (kPackAlign - head % kPackAlign) % kPackAlign;
  Bytes body;
  std::vector<uint32_t> offs;
  for (size_t k = 0; k < n; ++k) {
    offs.push_back(uint32_t(pos + body.size()));
    body.insert(body.end(), secs[k].begin(), secs[k].end());
    if (k + 1 < n) Pad(body, kPackAlign);
  }
  Bytes out;
  Add32(out, uint32_t(n));
  for (uint32_t o : offs) Add32(out, o);
  Add32(out, uint32_t(pos + body.size()));
  out.resize(pos, 0);
  out.insert(out.end(), body.begin(), body.end());
  Pad(out, kPackAlign);
  return out;
}

// --- keys -----------------------------------------------------------------------

bool ParseKey(const std::string& key, std::vector<std::string>& parts) {
  std::istringstream in(key);
  std::string p;
  while (in >> p) parts.push_back(p);
  return !parts.empty();
}

bool ToIndex(const std::string& s, size_t& v) {
  if (s.empty() || s.size() > 9 || s.find_first_not_of("0123456789") != std::string::npos) return false;
  v = std::stoul(s);
  return true;
}

// Encodes the text form of one unit for its container.
bool EncodeUnit(Kind kind, const std::string& text, const Bytes& old, Bytes& out, std::string& err) {
  out.clear();
  if (kind == Kind::kSt2e && text.rfind(kEx00Text, 0) == 0) {
    out = {'e', 'x', '0', '0'};
    EncodeUtf16(text.substr(sizeof kEx00Text - 1), out);
    out.insert(out.end(), {0, 0});
    return true;
  }
  if (!Encode(text, kind == Kind::kWords, out, err)) return false;
  if (kind == Kind::kSt2e) out.push_back(0);
  if (kind == Kind::kWords) {
    // Dumped text never ends in a 00 byte (ff12text.py strips the padding),
    // so trailing "{00}"s written in the text set the padding themselves.
    if (out.empty() || out.back() != 0) {
      size_t pad = 0;
      while (pad < old.size() && old[old.size() - 1 - pad] == 0) ++pad;
      out.insert(out.end(), pad, 0);
    }
    Pad(out, 4);
  }
  return true;
}

using KeySet = std::set<std::string>;

bool RebuildKind(Kind kind, const Bytes& d, const RawUnits& rep, const KeySet& rm, Bytes& out, std::string& err);

bool RebuildWords(const Bytes& d, const RawUnits& rep, const KeySet& rm, Bytes& out, std::string& err) {
  WordTables t = WordsRead(d);
  auto parse = [&](const std::string& key, size_t& ti, size_t& ei) {
    std::vector<std::string> p;
    if (!ParseKey(key, p) || p.size() != 3 || p[0] != "w" || !ToIndex(p[1], ti) || !ToIndex(p[2], ei))
      return err = "bad word key '" + key + "'", false;
    if (ti >= t.size() || ei >= t[ti].size()) return err = "word " + key + " out of range", false;
    return true;
  };
  for (const auto& [key, raw] : rep) {
    size_t ti, ei;
    if (!parse(key, ti, ei)) return false;
    if (raw.size() % 4) return err = "word " + key + " is not padded to 4 bytes", false;
    t[ti][ei] = raw;
  }
  std::set<std::pair<size_t, size_t>> drop;
  for (const auto& key : rm) {
    size_t ti, ei;
    if (!parse(key, ti, ei)) return false;
    drop.insert({ti, ei});
  }
  for (auto it = drop.rbegin(); it != drop.rend(); ++it) t[it->first].erase(t[it->first].begin() + std::ptrdiff_t(it->second));
  out = WordsBuild(t);
  return true;
}

bool PutRecords(Bytes& d, const std::map<std::string, Bytes>& rep, std::string& err) {
  size_t count = 0, size = 0;
  const bool has = St2Records(d, count, size);
  for (const auto& [key, raw] : rep) {
    std::vector<std::string> p;
    size_t i;
    if (!ParseKey(key, p) || p.size() != 2 || p[0] != "r" || !ToIndex(p[1], i))
      return err = "bad record key '" + key + "'", false;
    if (!has || i >= count) return err = "record " + p[1] + " out of range", false;
    if (raw.size() != size) return err = "record " + p[1] + " must stay " + std::to_string(size) + " bytes", false;
    std::copy(raw.begin(), raw.end(), d.begin() + 0x20 + i * size);
  }
  return true;
}

bool RebuildStrings(Kind kind, const Bytes& d0, const RawUnits& rep0, const KeySet& rm, Bytes& out,
                    std::string& err) {
  // Records first, in place; then the strings, if any changed.
  RawUnits recs, rep;
  for (const auto& kv : rep0) (IsRecordKey(kv.first) ? recs : rep).insert(kv);
  Bytes d = d0;
  if (!recs.empty() && (kind != Kind::kSt2e || !PutRecords(d, recs, err)))
    return err.empty() ? (err = "this file has no records", false) : false;
  if (rep.empty() && rm.empty() && kind == Kind::kSt2e) return out = std::move(d), true;
  auto index = [&](const std::string& key, size_t& i) {
    std::vector<std::string> p;
    if (!ParseKey(key, p) || p.size() != 2 || p[0] != "s" || !ToIndex(p[1], i))
      return err = "bad string key '" + key + "'", false;
    return true;
  };
  std::map<size_t, Bytes> idx, adds;
  for (const auto& [key, raw] : rep) {
    size_t i;
    if (key.rfind("a ", 0) == 0) {
      std::vector<std::string> p;
      if (kind != Kind::kEbp) return err = "added strings apply to EBP2 scripts", false;
      if (!ParseKey(key, p) || p.size() != 2 || !ToIndex(p[1], i)) return err = "bad add key '" + key + "'", false;
      adds[i] = raw;
      continue;
    }
    if (!index(key, i)) return false;
    idx[i] = raw;
  }
  std::set<size_t> drop;
  for (const auto& key : rm) {
    size_t i;
    if (!index(key, i)) return false;
    drop.insert(i);
  }
  return kind == Kind::kEbp ? EbpBuild(d, idx, drop, adds, out, err) : St2Build(d, idx, drop, out, err);
}

bool RebuildPack(const Bytes& d, const RawUnits& rep, const KeySet& rm, Bytes& out, std::string& err) {
  std::vector<Bytes> secs;
  if (!PackSections(d, secs)) return err = "not a pack", false;
  std::map<size_t, RawUnits> per;
  std::map<size_t, KeySet> per_rm;
  auto split = [&](const std::string& key, size_t& k, std::string& sub) {
    std::vector<std::string> p;
    if (!ParseKey(key, p) || p.size() < 3 || p[0] != "p" || !ToIndex(p[1], k))
      return err = "bad pack key '" + key + "'", false;
    if (k >= secs.size()) return err = "section " + p[1] + " out of range", false;
    sub = p[2];
    for (size_t j = 3; j < p.size(); ++j) sub += " " + p[j];
    return true;
  };
  for (const auto& [key, raw] : rep) {
    size_t k;
    std::string sub;
    if (!split(key, k, sub)) return false;
    per[k][sub] = raw;
  }
  for (const auto& key : rm) {
    size_t k;
    std::string sub;
    if (!split(key, k, sub)) return false;
    per[k];
    per_rm[k].insert(sub);
  }
  for (auto& [k, r] : per) {
    const bool st2 = secs[k].size() >= 4 && std::memcmp(secs[k].data(), "st2e", 4) == 0;
    const Kind sk = st2 ? Kind::kSt2e : SectionKind(secs[k]);
    if (sk == Kind::kNone) return err = "section " + std::to_string(k) + " holds no text or records", false;
    const KeySet& krm = per_rm[k];
    // A records-only change keeps the section's bytes (and padding) as they are.
    const bool strings =
        !krm.empty() || std::any_of(r.begin(), r.end(), [](const auto& kv) { return !IsRecordKey(kv.first); });
    Bytes rebuilt;
    if (!RebuildKind(sk, strings ? Trim(secs[k]) : secs[k], r, krm, rebuilt, err))
      return err = "section " + std::to_string(k) + ": " + err, false;
    secs[k] = std::move(rebuilt);
  }
  out = PackBuild(secs);
  return true;
}

bool RebuildKind(Kind kind, const Bytes& d, const RawUnits& rep, const KeySet& rm, Bytes& out, std::string& err) {
  switch (kind) {
    case Kind::kEbp:
    case Kind::kSt2e: return RebuildStrings(kind, d, rep, rm, out, err);
    case Kind::kWords: return RebuildWords(d, rep, rm, out, err);
    case Kind::kPack: return RebuildPack(d, rep, rm, out, err);
    default: return err = "not a text file", false;
  }
}

void UnitsKind(Kind kind, const Bytes& d, const std::string& prefix, std::map<std::string, Bytes>& out) {
  if (kind == Kind::kSt2e) RecordUnits(d, prefix, out);
  if (kind == Kind::kEbp || kind == Kind::kSt2e) {
    std::vector<Unit> u;
    uint32_t t = 0;
    std::vector<uint16_t> attrs;
    if (kind == Kind::kEbp ? EbpRead(d, t, u, attrs) : St2Read(d, u))
      for (size_t i = 0; i < u.size(); ++i) out[prefix + "s " + std::to_string(i)] = u[i].raw;
  } else if (kind == Kind::kWords) {
    const WordTables t = WordsRead(d);
    for (size_t k = 0; k < t.size(); ++k)
      for (size_t i = 0; i < t[k].size(); ++i)
        out[prefix + "w " + std::to_string(k) + " " + std::to_string(i)] = t[k][i];
  } else if (kind == Kind::kPack) {
    std::vector<Bytes> secs;
    if (!PackSections(d, secs)) return;
    for (size_t k = 0; k < secs.size(); ++k) {
      const std::string pre = prefix + "p " + std::to_string(k) + " ";
      if (secs[k].size() >= 4 && std::memcmp(secs[k].data(), "st2e", 4) == 0)
        UnitsKind(Kind::kSt2e, secs[k], pre, out);
      else if (SectionKind(secs[k]) == Kind::kWords)
        UnitsKind(Kind::kWords, Trim(secs[k]), pre, out);
    }
  }
}

// --- record lists -------------------------------------------------------------

bool IsDataTable(const Bytes& d) {
  size_t count, size;
  return St2Records(d, count, size) && U32(d, 0x14) == 0;
}

bool SetSt2Records(const Bytes& d, const std::vector<Bytes>& records, Bytes& result, std::string& err) {
  size_t count = 0, size = 0;
  if (!IsDataTable(d) || !St2Records(d, count, size)) return err = "not a data table", false;
  if (records.empty()) return err = "a table needs at least one record", false;
  const size_t end = 0x20 + count * size;
  // Header offsets of blocks behind the records.
  size_t extra = 0;
  for (size_t slot : {0x10, 0x18, 0x1C}) {
    const size_t v = U32(d, slot);
    if (!v) continue;
    if (v < end || v > d.size()) return err = "unknown table layout (header offset inside the records)", false;
    if (!extra || v < extra) extra = v;
  }
  if (!extra)
    for (size_t i = end; i < d.size(); ++i)
      if (d[i]) return err = "unknown table layout (data behind the records)", false;
  Bytes out(d.begin(), d.begin() + 0x20);  // `result` may be `d` itself
  Put32(out, 4, uint32_t(records.size()));
  for (const Bytes& r : records) {
    if (r.size() != size) return err = "a record must be " + std::to_string(size) + " bytes", false;
    out.insert(out.end(), r.begin(), r.end());
  }
  if (extra) {
    out.resize(out.size() + (extra - end), 0);
    while ((out.size() - extra) % 4) out.push_back(0);  // keep the block's alignment
    const size_t delta = out.size() - extra;           // modulo 2^64 when shrinking
    for (size_t slot : {0x10, 0x18, 0x1C})
      if (const uint32_t v = U32(d, slot)) Put32(out, slot, uint32_t(v + delta));
    out.insert(out.end(), d.begin() + extra, d.end());
  } else {
    out.resize(out.size() + (d.size() - end), 0);
  }
  Pad(out, d.size() % 8 == 0 ? 8 : d.size() % 4 == 0 ? 4 : 1);  // keep the original end alignment
  result = std::move(out);
  return true;
}

}  // namespace

DataTables Tables(const Bytes& d) {
  DataTables out;
  auto add = [&](const std::string& prefix, const Bytes& s) {
    size_t count = 0, size = 0;
    if (!IsDataTable(s) || !St2Records(s, count, size)) return;
    DataTable& t = out[prefix];
    t.record_size = size;
    for (size_t i = 0; i < count; ++i)
      t.records.emplace_back(s.begin() + 0x20 + i * size, s.begin() + 0x20 + (i + 1) * size);
  };
  const Kind k = Detect(d);
  if (k == Kind::kSt2e) add("", d);
  std::vector<Bytes> secs;
  if (k == Kind::kPack && PackSections(d, secs))
    for (size_t i = 0; i < secs.size(); ++i) add("p " + std::to_string(i) + " ", secs[i]);
  return out;
}

bool SetRecords(const Bytes& d, const std::string& prefix, const std::vector<Bytes>& records, Bytes& out,
                std::string& err) {
  if (prefix.empty()) return SetSt2Records(d, records, out, err);
  std::vector<Bytes> secs;
  std::vector<std::string> p;
  size_t k = 0;
  if (!ParseKey(prefix, p) || p.size() != 2 || p[0] != "p" || !ToIndex(p[1], k) || !PackSections(d, secs) ||
      k >= secs.size())
    return err = "no table '" + prefix + "'", false;
  Bytes sec;
  if (!SetSt2Records(secs[k], records, sec, err)) return false;
  secs[k] = std::move(sec);
  out = PackBuild(secs);
  return true;
}

Kind Detect(const Bytes& d) {
  if (d.size() >= 4 && std::memcmp(d.data(), "EBP2", 4) == 0)
    return d.size() >= kEbpHeaderEnd && U32(d, kEbpTextSlot) ? Kind::kEbp : Kind::kNone;
  if (d.size() >= 4 && std::memcmp(d.data(), "st2e", 4) == 0) {
    size_t sec, tab, n, count, size;
    return St2Header(d, sec, tab, n) || St2Records(d, count, size) ? Kind::kSt2e : Kind::kNone;
  }
  if (IsWords(d)) return Kind::kWords;
  std::vector<Bytes> secs;
  if (PackSections(d, secs)) return Kind::kPack;
  return Kind::kNone;
}

const char* KindName(Kind k) {
  switch (k) {
    case Kind::kEbp: return "ebp";
    case Kind::kSt2e: return "st2e";
    case Kind::kWords: return "words";
    case Kind::kPack: return "pack";
    default: return "none";
  }
}

bool Encode(const std::string& text, bool allow_nul, Bytes& out, std::string& err) {
  const auto& table = CharTable();
  for (size_t i = 0; i < text.size();) {
    if (text[i] == '{') {
      const size_t j = text.find('}', i);
      if (j == std::string::npos) return err = "unclosed '{'", false;
      std::istringstream in(text.substr(i + 1, j - i - 1));
      std::string h;
      while (in >> h) {
        if (h.size() != 2 || h.find_first_not_of("0123456789abcdefABCDEF") != std::string::npos)
          return err = "bad byte '" + h + "' in {}", false;
        out.push_back(uint8_t(std::stoul(h, nullptr, 16)));
      }
      i = j + 1;
      continue;
    }
    const size_t at = i;
    const uint32_t cp = NextCodePoint(text, i);
    const auto it = table.find(cp);
    if (it == table.end()) return err = "no game byte for '" + text.substr(at, i - at) + "'", false;
    out.push_back(it->second);
  }
  if (!allow_nul && std::find(out.begin(), out.end(), 0) != out.end()) return err = "text holds a 00 byte", false;
  return true;
}

bool Units(const Bytes& d, std::map<std::string, Bytes>& out, std::string& err) {
  const Kind k = Detect(d);
  if (k == Kind::kNone) return err = "not a text file", false;
  UnitsKind(k, d, "", out);
  return true;
}

bool RebuildRaw(const Bytes& d, const RawUnits& rep, Bytes& out, std::string& err) {
  return RebuildKind(Detect(d), d, rep, KeySet{}, out, err);
}

bool RebuildRaw(const Bytes& d, const RawUnits& rep, const std::set<std::string>& removes, Bytes& out,
                std::string& err) {
  return RebuildKind(Detect(d), d, rep, removes, out, err);
}

bool IsEbp(const Bytes& d) { return d.size() >= kEbpHeaderEnd && std::memcmp(d.data(), "EBP2", 4) == 0; }

namespace {
bool EbpSlot(const Bytes& d, int k, uint32_t& t) {
  if (!IsEbp(d) || k < 0) return false;
  const size_t slot = 0x10 + 4 * size_t(k);
  if (slot + 4 > kEbpHeaderEnd) return false;
  t = U32(d, slot);
  return t >= kEbpHeaderEnd && t <= d.size();
}
}  // namespace

bool EbpSection(const Bytes& d, int k, Bytes& out) {
  uint32_t t = 0;
  if (!EbpSlot(d, k, t)) return false;
  out.assign(d.begin() + t, d.begin() + std::ptrdiff_t(EbpSectionEnd(d, t)));
  return true;
}

bool EbpReplaceSection(const Bytes& d, int k, const Bytes& sec, Bytes& out, std::string& err) {
  uint32_t t = 0;
  if (!EbpSlot(d, k, t)) return err = "no EBP2 section " + std::to_string(k), false;
  // The next section keeps the alignment it has now (at most 0x40).
  const size_t end = EbpSectionEnd(d, t);
  size_t align = 0x40;
  while (align > 1 && end % align) align >>= 1;
  Bytes padded = sec;
  while ((t + padded.size()) % align) padded.push_back(0);
  EbpSplice(d, t, std::move(padded), false, 1, out);
  return true;
}

bool IsPack(const Bytes& d) {
  std::vector<Bytes> secs;
  return PackSections(d, secs);
}

bool PackSection(const Bytes& d, int k, Bytes& out) {
  std::vector<Bytes> secs;
  if (k < 0 || !PackSections(d, secs) || size_t(k) >= secs.size()) return false;
  out = std::move(secs[size_t(k)]);
  return true;
}

bool PackReplaceSection(const Bytes& d, int k, const Bytes& sec, Bytes& out, std::string& err) {
  std::vector<Bytes> secs;
  if (k < 0 || !PackSections(d, secs) || size_t(k) >= secs.size())
    return err = "no pack section " + std::to_string(k), false;
  secs[size_t(k)] = sec;
  out = PackBuild(secs);
  return true;
}

bool EncodeUnits(const Bytes& d, const Replacements& rep, RawUnits& out, std::string& err) {
  const Kind k = Detect(d);
  RawUnits units;
  if (!Units(d, units, err)) return false;
  for (const auto& [key, text] : rep) {
    std::vector<std::string> p;
    ParseKey(key, p);
    size_t add_at;
    if (p.size() == 2 && p[0] == "a" && ToIndex(p[1], add_at)) {
      // A new string: "a <j>" takes index j once removals are done. EBP2 only.
      Bytes nb;
      if (k != Kind::kEbp) return err = "added strings apply to EBP2 scripts", false;
      if (!EncodeUnit(Kind::kEbp, text, Bytes{}, nb, err)) return err = "a " + p[1] + ": " + err, false;
      out["a " + p[1]] = std::move(nb);
      continue;
    }
    std::string norm;
    for (const auto& x : p) norm += (norm.empty() ? "" : " ") + x;
    if (IsRecordKey(p[0] == "p" && p.size() > 2 ? norm.substr(norm.find(' ', 2) + 1) : norm))
      return err = "'" + norm + "' is a data record; use a field operation", false;
    const auto it = units.find(norm);
    if (it == units.end()) return err = "no unit '" + key + "' in this " + KindName(k) + " file", false;
    // The unit's own container: a pack section is st2e or a word table.
    const Kind uk = p[0] == "p" ? (p[2] == "w" ? Kind::kWords : Kind::kSt2e) : k;
    Bytes b;
    if (!EncodeUnit(uk, text, it->second, b, err)) return err = norm + ": " + err, false;
    out[norm] = std::move(b);
  }
  return true;
}

bool Rebuild(const Bytes& d, const Replacements& rep, Bytes& out, std::string& err) {
  RawUnits raw;
  return EncodeUnits(d, rep, raw, err) && RebuildRaw(d, raw, out, err);
}

}  // namespace ffxii::text
