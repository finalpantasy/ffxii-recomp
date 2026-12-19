// Mod text and data merging (text_merge.h).

#include "text_merge.h"

#include "resource_registry.h"

#include <algorithm>
#include <cctype>
#include <cerrno>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <map>
#include <set>
#include <sstream>

namespace ffxii::text {
namespace {

std::string Trim(const std::string& s) {
  const size_t a = s.find_first_not_of(" \t");
  if (a == std::string::npos) return "";
  const size_t b = s.find_last_not_of(" \t");
  return s.substr(a, b - a + 1);
}

std::vector<std::string> Tokens(const std::string& s) {
  std::istringstream in(s);
  std::vector<std::string> out;
  std::string p;
  while (in >> p) out.push_back(p);
  return out;
}

std::string Join(const std::vector<std::string>& t, size_t from, size_t to) {
  std::string out;
  for (size_t i = from; i < to; ++i) out += (out.empty() ? "" : " ") + t[i];
  return out;
}

std::set<std::string> Keys(const RawUnits& u) {
  std::set<std::string> k;
  for (const auto& kv : u) k.insert(kv.first);
  return k;
}

bool IsRecord(const std::string& k) { return k.rfind("r ", 0) == 0 || k.find(" r ") != std::string::npos; }

bool IsNumber(const std::string& s) { return !s.empty() && s.find_first_not_of("0123456789") == std::string::npos; }

// "p 13 r mysword" -> table "p 13 ", id "mysword". False for other keys.
bool SplitRecordKey(const std::string& key, std::string& table, std::string& id) {
  const std::vector<std::string> t = Tokens(key);
  if (t.size() == 2 && t[0] == "r") table.clear();
  else if (t.size() == 4 && t[0] == "p" && IsNumber(t[1]) && t[2] == "r") table = "p " + t[1] + " ";
  else return false;
  id = t.back();
  return true;
}

bool IsName(const std::string& s) {
  if (s.empty() || !(std::isalpha((unsigned char)s[0]) || s[0] == '_')) return false;
  for (char c : s)
    if (!(std::isalnum((unsigned char)c) || c == '_' || c == '.' || c == '-' || c == ':')) return false;
  return true;
}

// "add <record> = r <i>" or "add <record> = <hex bytes>".
bool ParseAddLine(const std::string& line, RecordAdd& add, std::string& err) {
  const size_t eq = line.find('=');
  if (eq == std::string::npos) return err = "an add line is 'add <record> = r <i>' or '= <hex bytes>'", false;
  std::vector<std::string> left = Tokens(line.substr(0, eq));
  const std::vector<std::string> right = Tokens(line.substr(eq + 1));
  std::string table, id;
  add.key = Join(left, 1, left.size());
  if (!SplitRecordKey(add.key, table, id) || !IsName(id))
    return err = "add needs a record name, like 'p 13 r mysword' (names start with a letter)", false;
  if (right.size() == 2 && right[0] == "r" && IsNumber(right[1])) {
    add.from = table + "r " + right[1];
  } else {
    for (const auto& h : right) {
      if (h.size() != 2 || h.find_first_not_of("0123456789abcdefABCDEF") != std::string::npos)
        return err = "bad byte '" + h + "' (two hex digits, or 'r <i>')", false;
      add.bytes.push_back(uint8_t(std::stoul(h, nullptr, 16)));
    }
    if (add.bytes.empty()) return err = "add needs 'r <i>' or the record's bytes", false;
  }
  add.text = Trim(line);
  return true;
}

bool ParseInt(const std::string& s, long long& v);

// "s i", "w t e", "p k s i" or "p k w t e".
bool IsStringKey(const std::vector<std::string>& w, size_t from) {
  size_t i = from;
  if (w.size() > i + 1 && w[i] == "p" && IsNumber(w[i + 1])) i += 2;
  if (w.size() == i + 2 && w[i] == "s") return IsNumber(w[i + 1]);
  if (w.size() == i + 3 && w[i] == "w") return IsNumber(w[i + 1]) && IsNumber(w[i + 2]);
  return false;
}

bool ParseHexBytes(const std::vector<std::string>& w, size_t from, Bytes& out) {
  for (size_t i = from; i < w.size(); ++i) {
    const std::string& h = w[i];
    if (h.empty() || h.size() % 2 || h.find_first_not_of("0123456789abcdefABCDEF") != std::string::npos)
      return false;
    for (size_t j = 0; j < h.size(); j += 2) out.push_back(uint8_t(std::stoul(h.substr(j, 2), nullptr, 16)));
  }
  return !out.empty();
}

// "e <k> <offset> = <hex bytes>" or "e <k> file <path>".
bool ParseSectionLine(const std::string& t, Patch& out, std::string& err) {
  const std::vector<std::string> w = Tokens(t);
  long long k = -1;
  if (w.size() < 3 || !ParseInt(w[1], k) || k < 0 || k > 255)
    return err = "a section line is 'e <section> <offset> = <hex bytes>' or 'e <section> file <path>'", false;
  if (k == 2) return err = "section 2 is the text; patch its strings with 's <i>' lines", false;
  if (w[2] == "file") {
    SectionFile f;
    f.section = int(k);
    const size_t at = t.find("file") + 4;
    f.path = Trim(t.substr(at));
    if (f.path.empty()) return err = "'e <section> file' needs a path", false;
    // Same rule as mod.ini paths: no drive, no root, no parent step.
    if (f.path.find(':') != std::string::npos || f.path[0] == '/' || f.path[0] == '\\' ||
        f.path.find("..") != std::string::npos)
      return err = "the file of an 'e <section> file' line must stay inside the mod folder", false;
    f.text = t;
    out.section_files.push_back(std::move(f));
    return true;
  }
  long long off = -1;
  if (w.size() < 5 || w[3] != "=" || !ParseInt(w[2], off) || off < 0)
    return err = "a section line is 'e <section> <offset> = <hex bytes>' or 'e <section> file <path>'", false;
  SectionEdit e;
  e.section = int(k);
  e.offset = size_t(off);
  if (!ParseHexBytes(w, 4, e.bytes)) return err = "bad hex bytes (pairs of hex digits)", false;
  e.text = t;
  out.section_edits.push_back(std::move(e));
  return true;
}

size_t Width(FieldType t) {
  switch (t) {
    case FieldType::kU8:
    case FieldType::kI8: return 1;
    case FieldType::kU16:
    case FieldType::kI16: return 2;
    default: return 4;
  }
}

bool ParseType(const std::string& s, FieldType& t) {
  static const std::map<std::string, FieldType> m = {
      {"u8", FieldType::kU8},   {"u16", FieldType::kU16}, {"u32", FieldType::kU32}, {"i8", FieldType::kI8},
      {"i16", FieldType::kI16}, {"i32", FieldType::kI32}, {"f32", FieldType::kF32}};
  const auto it = m.find(s);
  if (it == m.end()) return false;
  t = it->second;
  return true;
}

bool ParseInt(const std::string& s, long long& v) {
  if (s.empty()) return false;
  char* end = nullptr;
  errno = 0;
  v = std::strtoll(s.c_str(), &end, 0);
  return errno == 0 && end && *end == '\0';
}

bool ParseDouble(const std::string& s, double& v) {
  if (s.empty()) return false;
  char* end = nullptr;
  v = std::strtod(s.c_str(), &end);
  return end && *end == '\0' && std::isfinite(v);
}

// Integer range of a field type.
void Range(FieldType t, long long& lo, long long& hi) {
  switch (t) {
    case FieldType::kU8: lo = 0, hi = 0xFF; break;
    case FieldType::kU16: lo = 0, hi = 0xFFFF; break;
    case FieldType::kU32: lo = 0, hi = 0xFFFFFFFFll; break;
    case FieldType::kI8: lo = -128, hi = 127; break;
    case FieldType::kI16: lo = -32768, hi = 32767; break;
    default: lo = std::numeric_limits<int32_t>::min(), hi = std::numeric_limits<int32_t>::max(); break;
  }
}

// Reads and writes a field as a number (integers as long long in `i`).
void Get(const Bytes& rec, const FieldOp& op, long long& i, double& f) {
  uint32_t raw = 0;
  std::memcpy(&raw, rec.data() + op.offset, Width(op.type));
  switch (op.type) {
    case FieldType::kU8:
    case FieldType::kU16:
    case FieldType::kU32: i = raw; break;
    case FieldType::kI8: i = int8_t(raw); break;
    case FieldType::kI16: i = int16_t(raw); break;
    case FieldType::kI32: i = int32_t(raw); break;
    case FieldType::kF32: {
      float x;
      std::memcpy(&x, &raw, 4);
      f = x;
      break;
    }
  }
}

void PutInt(Bytes& rec, const FieldOp& op, long long v) {
  long long lo, hi;
  Range(op.type, lo, hi);
  v = v < lo ? lo : v > hi ? hi : v;
  const uint32_t raw = uint32_t(v);
  std::memcpy(rec.data() + op.offset, &raw, Width(op.type));
}

void PutFloat(Bytes& rec, const FieldOp& op, double v) {
  const float x = float(v);
  std::memcpy(rec.data() + op.offset, &x, 4);
}

// Applies one operation to a record.
void Apply(Bytes& rec, const FieldOp& op) {
  long long i = 0;
  double f = 0;
  Get(rec, op, i, f);
  if (op.type == FieldType::kF32) {
    switch (op.op) {
      case FieldOpKind::kAdd: f += op.value; break;
      case FieldOpKind::kSub: f -= op.value; break;
      case FieldOpKind::kMul: f *= op.value; break;
      default: f = op.value; break;
    }
    return PutFloat(rec, op, f);
  }
  switch (op.op) {
    case FieldOpKind::kAdd: i += op.ivalue; break;
    case FieldOpKind::kSub: i -= op.ivalue; break;
    case FieldOpKind::kMul: i = (long long)std::llround(double(i) * op.value); break;
    case FieldOpKind::kOr: i |= op.ivalue; break;
    case FieldOpKind::kClear: i &= ~op.ivalue; break;
    default: i = op.ivalue; break;
  }
  PutInt(rec, op, i);
}

bool IsRelative(FieldOpKind k) { return k != FieldOpKind::kSet && k != FieldOpKind::kSetIfOriginal; }

std::string FieldName(const FieldOp& op) {
  char off[16];
  std::snprintf(off, sizeof off, "0x%zX", op.offset);
  return op.record + " " + off;
}

bool FieldEqual(const Bytes& a, const Bytes& b, const FieldOp& op) {
  return std::memcmp(a.data() + op.offset, b.data() + op.offset, Width(op.type)) == 0;
}

// A data line: "<record key> <offset> <type> <op> <value>".
bool ParseFieldLine(const std::string& line, FieldOp& op, std::string& err) {
  const size_t eq = line.find('=');
  std::vector<std::string> left = Tokens(line.substr(0, eq));
  std::string rest = Trim(line.substr(eq + 1));
  std::string opname = "=";
  if (!left.empty() && (left.back() == "+" || left.back() == "-" || left.back() == "*" || left.back() == "|" ||
                        left.back() == "&~")) {
    opname = left.back() + "=";
    left.pop_back();
  }
  if (opname == "=" && !rest.empty() && rest[0] == '?') {
    opname = "=?";
    rest = Trim(rest.substr(1));
  }
  // left: [p k] r i offset type
  if (left.size() < 4) return err = "a data line is '<record> <offset> <type> <op> <value>'", false;
  const std::string type = left.back(), offset = left[left.size() - 2];
  op.record = Join(left, 0, left.size() - 2);
  if (!ParseType(type, op.type)) return err = "unknown type '" + type + "' (u8 u16 u32 i8 i16 i32 f32)", false;
  long long o;
  if (!ParseInt(offset, o) || o < 0) return err = "bad offset '" + offset + "'", false;
  op.offset = size_t(o);
  static const std::map<std::string, FieldOpKind> ops = {
      {"=", FieldOpKind::kSet},  {"=?", FieldOpKind::kSetIfOriginal}, {"+=", FieldOpKind::kAdd},
      {"-=", FieldOpKind::kSub}, {"*=", FieldOpKind::kMul},           {"|=", FieldOpKind::kOr},
      {"&~=", FieldOpKind::kClear}};
  op.op = ops.at(opname);
  const bool is_float = op.type == FieldType::kF32;
  if ((op.op == FieldOpKind::kOr || op.op == FieldOpKind::kClear) && is_float)
    return err = "bit operations need an integer type", false;
  if (is_float || op.op == FieldOpKind::kMul) {
    if (!ParseDouble(rest, op.value)) return err = "bad number '" + rest + "'", false;
  } else if (!ParseInt(rest, op.ivalue)) {
    return err = "bad integer '" + rest + "'", false;
  }
  if (!is_float && op.op != FieldOpKind::kMul && (op.op == FieldOpKind::kSet || op.op == FieldOpKind::kSetIfOriginal)) {
    long long lo, hi;
    Range(op.type, lo, hi);
    if (op.ivalue < lo || op.ivalue > hi) return err = rest + " does not fit " + type, false;
  }
  op.text = Trim(line);
  return true;
}

// Lines a copy's record list up with the original's. match[i] is the copy's
// record for original record i, or -1 when the copy dropped it; `added` lists
// the copy's records with no original. False when the lists are too large to
// compare.
bool Align(const std::vector<Bytes>& base, const std::vector<Bytes>& copy, std::vector<long>& match,
           std::vector<size_t>& added) {
  const size_t n = base.size(), m = copy.size();
  match.assign(n, -1);
  added.clear();
  size_t head = 0, tail = 0;
  while (head < n && head < m && base[head] == copy[head]) match[head] = long(head), ++head;
  while (tail < n - head && tail < m - head && base[n - 1 - tail] == copy[m - 1 - tail])
    match[n - 1 - tail] = long(m - 1 - tail), ++tail;
  const size_t a = n - head - tail, b = m - head - tail;
  if ((a + 1) * (b + 1) > (size_t(1) << 24)) return false;
  // Pairs score by how many bytes they share; below half they do not pair.
  auto score = [&](size_t i, size_t j) {
    const Bytes &x = base[head + i], &y = copy[head + j];
    long same = 0;
    for (size_t k = 0; k < x.size(); ++k) same += x[k] == y[k];
    return 2 * same - long(x.size());
  };
  std::vector<long> best((a + 1) * (b + 1), 0);
  auto at = [&](size_t i, size_t j) -> long& { return best[i * (b + 1) + j]; };
  for (size_t i = a; i-- > 0;)
    for (size_t j = b; j-- > 0;) {
      at(i, j) = std::max(at(i + 1, j), at(i, j + 1));
      const long s = score(i, j);
      if (s > 0) at(i, j) = std::max(at(i, j), at(i + 1, j + 1) + s);
    }
  for (size_t i = 0, j = 0; i < a && j < b;) {
    const long s = score(i, j);
    if (s > 0 && at(i, j) == at(i + 1, j + 1) + s) match[head + i] = long(head + j), ++i, ++j;
    else if (at(i, j) == at(i + 1, j)) ++i;
    else ++j;
  }
  // Between two matches, leftovers on both sides are heavy edits: pair them in
  // order. What remains is a removal or an addition.
  std::vector<char> used(m, 0);
  for (size_t i = 0; i < n; ++i)
    if (match[i] >= 0) used[match[i]] = 1;
  size_t next = 0;  // first copy record after the last match
  for (size_t i = 0; i < n; ++i) {
    if (match[i] >= 0) {
      next = size_t(match[i]) + 1;
      continue;
    }
    if (next < m && !used[next]) match[i] = long(next), used[next] = 1, ++next;
  }
  for (size_t j = 0; j < m; ++j)
    if (!used[j]) added.push_back(j);
  return true;
}

// One mod's version of a record, for the byte-wise merge.
struct RecordVersion {
  const std::string* mod;
  const Bytes* bytes;
  const std::vector<char>* claimed;  // bytes that count even when unchanged
};

// Merges versions of a record (best-ranked first) byte by byte onto `orig`
// and notes the overlap.
Bytes MergeRecord(const std::string& key, const Bytes& orig, const std::vector<RecordVersion>& versions,
                  std::vector<std::string>& notes) {
  Bytes merged = orig;
  std::vector<const RecordVersion*> owner(orig.size(), nullptr);
  std::set<std::pair<std::string, std::string>> clashes;
  std::vector<const std::string*> changers;
  std::vector<std::vector<std::pair<size_t, uint8_t>>> changes;
  for (const auto& v : versions) {
    const Bytes& x = *v.bytes;
    std::vector<std::pair<size_t, uint8_t>> mine;
    for (size_t i = 0; i < orig.size(); ++i) {
      if (x[i] == orig[i] && !(v.claimed && (*v.claimed)[i])) continue;
      mine.push_back({i, x[i]});
      if (!owner[i]) owner[i] = &v, merged[i] = x[i];
      else if (x[i] != merged[i]) clashes.insert({*owner[i]->mod, *v.mod});
    }
    if (!mine.empty()) changers.push_back(v.mod), changes.push_back(std::move(mine));
  }
  for (const auto& [w, l] : clashes) notes.push_back(key + ": " + w + " over " + l + " (priority)");
  if (changers.size() > 1 && clashes.empty()) {
    const bool same = std::all_of(changes.begin(), changes.end(), [&](const auto& c) { return c == changes[0]; });
    std::string n = key + ": ";
    for (size_t i = 0; i < changers.size(); ++i) n += (i ? ", " : "") + *changers[i];
    notes.push_back(n + (same ? " (identical)" : " (merged)"));
  }
  return merged;
}

std::string Lower(std::string s) {
  for (char& c : s) c = char(std::tolower((unsigned char)c));
  return s;
}

bool Patches(const Source& p, const std::string& mod) {
  const std::string want = Lower(mod);
  return std::any_of(p.patch_for.begin(), p.patch_for.end(), [&](const auto& t) { return Lower(t) == want; });
}

std::string List(const std::vector<std::string>& v) {
  std::string out;
  for (const auto& x : v) out += (out.empty() ? "" : ", ") + x;
  return out;
}

// An EBP2 script with no text section: only its code sections can change.
bool CodeOnly(const Bytes& d) { return IsEbp(d) && Detect(d) == Kind::kNone; }

bool UnitsOrCode(const Bytes& d, RawUnits& u, std::string& err) {
  if (CodeOnly(d)) return u.clear(), true;
  return Units(d, u, err);
}

// EBP2 code sections (`e` lines, section files, and the differing sections
// of whole copies) applied onto `out`, whose sections match `base`'s.
// Sources run best-ranked first.
void ApplySections(const Bytes& base, const std::vector<const Source*>& srcs, bool use_copies, Bytes& out,
                   std::vector<std::string>& notes, size_t& changed) {
  const bool ebp = IsEbp(base), pack = !ebp && IsPack(base);
  // Sections of an EBP2 script or of a pack container.
  auto get = [&](const Bytes& d, int k, Bytes& o) { return ebp ? EbpSection(d, k, o) : PackSection(d, k, o); };
  std::set<int> ks;
  for (const Source* s : srcs) {
    const bool lines = !s->patch.section_edits.empty() || !s->patch.section_files.empty();
    if (!ebp && !pack) {
      if (lines) notes.push_back(s->mod + ": 'e' lines apply only to EBP2 scripts and pack containers; skipped");
      continue;
    }
    for (const auto& e : s->patch.section_edits) ks.insert(e.section);
    for (const auto& f : s->patch.section_files) ks.insert(f.section);
    if (ebp && use_copies && s->has_file && IsEbp(s->file))
      for (int k = 0; 0x10 + 4 * k < 0x80; ++k) {
        Bytes x, y;
        if (k != 2 && EbpSection(base, k, x) && EbpSection(s->file, k, y) && x != y) ks.insert(k);
      }
  }
  for (const int k : ks) {
    const std::string key = "e " + std::to_string(k);
    Bytes orig;
    if (!get(base, k, orig)) {
      for (const Source* s : srcs)
        for (const auto& e : s->patch.section_edits)
          if (e.section == k) notes.push_back(s->mod + ": no section " + std::to_string(k) + "; '" + e.text + "' skipped");
      continue;
    }
    struct File {
      const Source* s;
      Bytes bytes;
    };
    std::vector<File> files;
    std::map<const Source*, std::vector<const SectionEdit*>> edits;
    for (const Source* s : srcs) {
      for (const auto& e : s->patch.section_edits)
        if (e.section == k) edits[s].push_back(&e);
      const auto f = std::find_if(s->patch.section_files.begin(), s->patch.section_files.end(),
                                  [&](const SectionFile& x) { return x.section == k; });
      Bytes y;
      if (f != s->patch.section_files.end()) {
        if (f->loaded) files.push_back({s, f->bytes});
        else notes.push_back(s->mod + ": " + key + ": file '" + f->path + "' not found; skipped");
      } else if (use_copies && s->has_file && IsEbp(s->file) && EbpSection(s->file, k, y) && y != orig) {
        files.push_back({s, std::move(y)});
      }
    }
    auto apply = [&](const Source* s, Bytes& x, std::vector<char>* claim) {
      for (const SectionEdit* e : edits[s]) {
        if (e->offset + e->bytes.size() > x.size()) {
          notes.push_back(s->mod + ": '" + e->text + "' is past the end of the " + std::to_string(x.size()) +
                          "-byte section; skipped");
          continue;
        }
        std::copy(e->bytes.begin(), e->bytes.end(), x.begin() + long(e->offset));
        if (claim) std::fill_n(claim->begin() + long(e->offset), e->bytes.size(), 1);
      }
    };
    Bytes result;
    if (!files.empty()) {
      const File& w = files[0];
      result = w.bytes;
      apply(w.s, result, nullptr);
      std::vector<std::string> same, lost;
      for (size_t i = 1; i < files.size(); ++i)
        (files[i].bytes == w.bytes && edits[files[i].s].empty() ? same : lost).push_back(files[i].s->mod);
      for (const auto& [s, list] : edits)
        if (s != w.s && !list.empty() &&
            std::none_of(files.begin(), files.end(), [&](const File& f) { return f.s == s; }))
          lost.push_back(s->mod);
      if (!lost.empty()) notes.push_back(key + ": " + w.s->mod + "'s section over " + List(lost) + " (needs-patch)");
      if (!same.empty()) notes.push_back(key + ": " + w.s->mod + ", " + List(same) + " (identical)");
    } else {
      std::vector<Bytes> mine;
      std::vector<std::vector<char>> claims;
      std::vector<const Source*> who;
      mine.reserve(srcs.size());
      claims.reserve(srcs.size());
      for (const Source* s : srcs) {
        if (edits[s].empty()) continue;
        mine.push_back(orig);
        claims.emplace_back(orig.size(), 0);
        who.push_back(s);
        apply(s, mine.back(), &claims.back());
      }
      std::vector<RecordVersion> list;
      for (size_t i = 0; i < who.size(); ++i) list.push_back({&who[i]->mod, &mine[i], &claims[i]});
      result = MergeRecord(key, orig, list, notes);
    }
    if (result == orig) continue;
    Bytes next;
    std::string err;
    if (!(ebp ? EbpReplaceSection(out, k, result, next, err) : PackReplaceSection(out, k, result, next, err))) {
      notes.push_back(key + ": " + err + "; section change failed");
      continue;
    }
    out = std::move(next);
    ++changed;
  }
}

}  // namespace

Patch ParsePatch(const std::string& src, std::vector<std::string>& errors) {
  Patch out;
  std::set<std::string> fields, added;
  std::istringstream in(src);
  std::string line;
  for (int no = 1; std::getline(in, line); ++no) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    if (no == 1 && line.rfind("\xEF\xBB\xBF", 0) == 0) line.erase(0, 3);
    const std::string t = Trim(line);
    if (t.empty() || t[0] == '#') continue;
    const std::string where = "line " + std::to_string(no) + ": ";
    const std::vector<std::string> words = Tokens(t);
    if (words[0] == "remove") {
      const std::string key = Join(words, 1, words.size());
      std::string table, id;
      if (IsStringKey(words, 1))
        out.string_removes.push_back(key);
      else if (!SplitRecordKey(key, table, id) || !(IsNumber(id) || IsName(id)))
        errors.push_back(where + "remove needs a record or string, like 'remove p 13 r 5' or 'remove s 40'");
      else
        out.removes.push_back(key);
      continue;
    }
    if (words[0] == "e") {
      std::string err;
      if (!ParseSectionLine(t, out, err)) errors.push_back(where + err);
      else if (!out.section_files.empty() && words.size() > 2 && words[2] == "file") {
        for (size_t i = 0; i + 1 < out.section_files.size(); ++i)
          if (out.section_files[i].section == out.section_files.back().section) {
            errors.push_back(where + "section " + words[1] + " given a file twice");
            out.section_files.pop_back();
            break;
          }
      }
      continue;
    }
    if (words[0] == "add" && !(words.size() > 1 && words[1] == "s")) {
      RecordAdd add;
      std::string err;
      if (!ParseAddLine(t, add, err)) errors.push_back(where + err);
      else if (!added.insert(add.key).second) errors.push_back(where + "record " + add.key + " added twice");
      else out.adds.push_back(std::move(add));
      continue;
    }
    const size_t eq = line.find('=');
    if (eq == std::string::npos) {
      errors.push_back(where + "no '='");
      continue;
    }
    const std::vector<std::string> left = Tokens(line.substr(0, eq));
    if (left.empty()) {
      errors.push_back(where + "empty key");
      continue;
    }
    if (IsRecord(Join(left, 0, left.size()))) {
      FieldOp op;
      std::string err;
      if (!ParseFieldLine(line, op, err)) {
        errors.push_back(where + err);
        continue;
      }
      // One absolute change per field and file; relative ones may repeat.
      if (!IsRelative(op.op) && !fields.insert(FieldName(op)).second) {
        errors.push_back(where + "field " + FieldName(op) + " set twice");
        continue;
      }
      out.ops.push_back(std::move(op));
      continue;
    }
    std::string key = Join(left, 0, left.size());
    if (left[0] == "add") {
      // "add s <j> = text": a new string that becomes string j.
      if (left.size() != 3 || !IsNumber(left[2])) {
        errors.push_back(where + "add needs a string index, like 'add s 40 = text'");
        continue;
      }
      key = "a " + left[2];
    }
    size_t at = eq + 1;
    if (at < line.size() && line[at] == ' ') ++at;
    std::string text;
    bool bad = false;
    for (size_t i = at; i < line.size(); ++i) {
      if (line[i] != '\\') {
        text += line[i];
        continue;
      }
      const char e = i + 1 < line.size() ? line[i + 1] : '\0';
      if (e == 'n') text += '\n';
      else if (e == '\\') text += '\\';
      else {
        errors.push_back(where + "unknown escape (use \\n or \\\\)");
        bad = true;
        break;
      }
      ++i;
    }
    if (bad) continue;
    if (!out.strings.emplace(key, text).second) errors.push_back(where + "key '" + key + "' repeated");
  }
  return out;
}

bool Merge(const Bytes& base, const std::vector<Source>& sources, MergeResult& res, std::string& err,
           ResourceRegistry* registry) {
  res = {};
  RawUnits b;
  if (!UnitsOrCode(base, b, err)) return false;
  const std::set<std::string> keys = Keys(b);
  const DataTables tables = Tables(base);

  // Each source's version: its whole copy (or the original), its strings,
  // and its plain sets; plus the records its copy drops and adds.
  struct Version {
    const Source* src;
    RawUnits units;
    std::set<std::string> claimed_strings;
    std::map<std::string, std::vector<char>> claimed;  // record bytes
    std::set<std::string> removes;                      // record keys
    std::set<std::string> str_removes;                  // string keys
    std::vector<std::pair<std::string, Bytes>> copy_adds;  // table, record
  };
  std::vector<Version> versions;
  const Source* restructured = nullptr;
  for (const Source& s : sources) {
    const Bytes& ref = s.has_file ? s.file : base;
    Version v;
    v.src = &s;
    RawUnits& u = v.units;
    std::string e;
    if (!UnitsOrCode(ref, u, e)) {
      res.notes.push_back(s.mod + ": its copy is not a file of the same kind (" + e + "); skipped");
      continue;
    }
    RawUnits patch;
    for (const auto& [key, text] : s.patch.strings) {
      std::string pe;
      if (!EncodeUnits(ref, {{key, text}}, patch, pe)) res.notes.push_back(s.mod + ": patch " + pe + "; line skipped");
    }

    // A copy with more or fewer records: line them up with the original, so
    // its units use original indices again.
    bool fits = true;
    if (s.has_file) {
      const DataTables mine = Tables(s.file);
      for (const auto& [prefix, t] : tables) {
        const auto it = mine.find(prefix);
        if (it == mine.end() || it->second.record_size != t.record_size) {
          fits = false;
          continue;
        }
        const std::vector<Bytes>& now = it->second.records;
        if (now.size() == t.records.size()) continue;
        std::vector<long> match;
        std::vector<size_t> added;
        if (!Align(t.records, now, match, added)) {
          fits = false;
          continue;
        }
        for (size_t i = 0; i < now.size(); ++i) u.erase(prefix + "r " + std::to_string(i));
        for (size_t i = 0; i < t.records.size(); ++i) {
          const std::string key = prefix + "r " + std::to_string(i);
          u[key] = match[i] < 0 ? t.records[i] : now[size_t(match[i])];
          if (match[i] < 0) v.removes.insert(key);
        }
        for (size_t j : added) v.copy_adds.push_back({prefix, now[j]});
      }
    }
    for (const auto& k : keys) {
      const auto it = u.find(k);
      if (it != u.end() && IsRecord(k) && it->second.size() != b.at(k).size()) fits = false;
    }

    if (s.has_file && (!fits || Keys(u) != keys)) {
      if (!restructured) {
        restructured = &s;
        RawUnits own;
        Units(s.file, own, e);
        for (const auto& op : s.patch.ops) {
          const auto it = own.find(op.record);
          if (it == own.end() || op.offset + Width(op.type) > it->second.size()) {
            res.notes.push_back(s.mod + ": '" + op.text + "' does not fit its own copy; skipped");
            continue;
          }
          Apply(patch.count(op.record) ? patch[op.record] : (patch[op.record] = it->second), op);
        }
        if (!s.patch.adds.empty() || !s.patch.removes.empty() || !s.patch.string_removes.empty())
          res.notes.push_back(s.mod + ": add and remove lines do not apply to its own restructured copy; skipped");
        Bytes out;
        std::string re;
        if (!RebuildRaw(s.file, patch, out, re)) {
          res.notes.push_back(s.mod + ": patch on its own copy failed (" + re + ")");
          out = s.file;
        }
        res.out = std::move(out);
        res.notes.push_back(s.mod + ": its copy adds or removes units; used as it is (priority)");
      } else if (Patches(*restructured, s.mod)) {
        res.notes.push_back(s.mod + ": its copy adds or removes units; covered by compatibility patch " +
                            restructured->mod + " (priority)");
      } else {
        res.notes.push_back(s.mod + ": its copy adds or removes units; ignored (needs-patch)");
      }
      continue;
    }
    for (auto& [k, x] : patch) {
      if (!s.patch_for.empty()) v.claimed_strings.insert(k);
      u[k] = std::move(x);
    }
    for (const auto& key : s.patch.removes) v.removes.insert(key);
    for (const auto& key : s.patch.string_removes) v.str_removes.insert(key);
    versions.push_back(std::move(v));
  }
  if (restructured) {
    ApplySections(res.out, {restructured}, false, res.out, res.notes, res.changed);
    for (const auto& v : versions) {
      bool changes = !v.src->patch.ops.empty() || !v.src->patch.adds.empty() || !v.removes.empty() ||
                     !v.copy_adds.empty() || !v.str_removes.empty() || !v.src->patch.section_edits.empty() ||
                     !v.src->patch.section_files.empty();
      for (const auto& k : keys) changes = changes || v.units.at(k) != b.at(k);
      if (!changes) continue;
      if (Patches(*restructured, v.src->mod))
        res.notes.push_back(v.src->mod + ": changes to this file covered by compatibility patch " +
                            restructured->mod + " (priority)");
      else
        res.notes.push_back(v.src->mod + ": changes to this file dropped; " + restructured->mod +
                            " restructures it (needs-patch)");
    }
    return true;
  }

  // The records field lines can address: the original ones, and each added
  // record under its name, starting from the best-ranked mod's template.
  RawUnits origin = b;
  std::map<std::string, const Source*> added_by;  // named key -> best-ranked adder
  auto template_of = [&](const Source& s, const RecordAdd& add, Bytes& out) {
    std::string table, id;
    SplitRecordKey(add.key, table, id);
    const auto t = tables.find(table);
    if (t == tables.end()) {
      res.notes.push_back(s.mod + ": '" + add.text + "': no data table here takes new records; skipped");
      return false;
    }
    if (add.from.empty()) {
      out = add.bytes;
    } else {
      const auto it = b.find(add.from);
      if (it == b.end()) {
        res.notes.push_back(s.mod + ": '" + add.text + "': no record '" + add.from + "'; skipped");
        return false;
      }
      out = it->second;
    }
    if (out.size() == t->second.record_size) return true;
    res.notes.push_back(s.mod + ": '" + add.text + "': a record here is " + std::to_string(t->second.record_size) +
                        " bytes; skipped");
    return false;
  };
  struct Adder {
    Version* v;
    Bytes start;
  };
  std::map<std::string, std::vector<Adder>> named;
  for (auto& v : versions)
    for (const auto& add : v.src->patch.adds) {
      Bytes t;
      if (template_of(*v.src, add, t)) named[add.key].push_back({&v, std::move(t)});
    }
  for (auto& [key, adders] : named) {
    origin[key] = adders[0].start;
    added_by[key] = adders[0].v->src;
    std::vector<std::string> lost;
    for (auto& a : adders) {
      if (a.start == adders[0].start) a.v->units[key] = a.start;
      else lost.push_back(a.v->src->mod);
    }
    if (!lost.empty())
      res.notes.push_back(key + ": added differently; " + adders[0].v->src->mod + "'s record over " + List(lost) +
                          " (priority)");
    else if (adders.size() > 1)
      res.notes.push_back(key + ": added by " + std::to_string(adders.size()) + " mods from the same record (merged)");
  }

  if (registry) {
    for (const auto& [key, adders] : named) {
      const Source& owner = *added_by.at(key);
      const auto add = std::find_if(owner.patch.adds.begin(), owner.patch.adds.end(),
                                    [&](const RecordAdd& a) { return a.key == key; });
      std::string table, id;
      SplitRecordKey(key, table, id);
      const std::string scope = owner.registry_scope + "|" + table;
      if (!registry->Assign(scope, id, tables.at(table).records.size(), add->from, add->bytes))
        res.notes.push_back(key + ": no stable resource id available");
    }
  }

  // An operation is usable when its record exists and the field fits.
  auto usable = [&](const Source& s, const FieldOp& op) {
    const auto it = origin.find(op.record);
    if (it == origin.end()) {
      res.notes.push_back(s.mod + ": no record '" + op.record + "'; '" + op.text + "' skipped");
      return false;
    }
    if (op.offset + Width(op.type) > it->second.size()) {
      res.notes.push_back(s.mod + ": '" + op.text + "' is past the end of a " + std::to_string(it->second.size()) +
                          "-byte record; skipped");
      return false;
    }
    return true;
  };

  // Plain sets into each mod's version; every field line it holds that can
  // apply is kept in `ops`.
  std::vector<std::vector<const FieldOp*>> ops(versions.size());
  for (size_t n = 0; n < versions.size(); ++n) {
    Version& v = versions[n];
    for (const auto& op : v.src->patch.ops) {
      if (!usable(*v.src, op)) continue;
      ops[n].push_back(&op);
      if (op.op != FieldOpKind::kSet) continue;
      auto it = v.units.find(op.record);
      if (it == v.units.end()) it = v.units.emplace(op.record, origin.at(op.record)).first;
      Apply(it->second, op);
      if (v.src->patch_for.empty()) continue;
      auto& mask = v.claimed[op.record];
      mask.resize(it->second.size(), 0);
      std::fill_n(mask.begin() + op.offset, Width(op.type), 1);
    }
  }

  // Removals. A mod that removes a record loses to a higher-ranked mod that
  // changes it, and the other way around.
  auto changes_record = [&](size_t n, const std::string& key) {
    const Version& v = versions[n];
    if (v.claimed.count(key)) return true;
    const auto it = v.units.find(key);
    if (it != v.units.end() && it->second != origin.at(key)) return true;
    return std::any_of(ops[n].begin(), ops[n].end(), [&](const FieldOp* op) { return op->record == key; });
  };
  std::set<std::string> removal_keys, removed;
  for (const auto& v : versions) removal_keys.insert(v.removes.begin(), v.removes.end());
  for (const auto& key : removal_keys) {
    std::string table, id;
    if (!origin.count(key) || !SplitRecordKey(key, table, id) || !tables.count(table)) {
      for (const auto& v : versions)
        if (v.removes.count(key))
          res.notes.push_back(v.src->mod + ": no removable record '" + key + "'; removal skipped");
      continue;
    }
    std::vector<std::string> removers, changers;
    size_t first_remover = versions.size(), first_changer = versions.size();
    for (size_t n = 0; n < versions.size(); ++n) {
      const bool adds = named.count(key) &&
                        std::any_of(named[key].begin(), named[key].end(),
                                    [&](const Adder& a) { return a.v == &versions[n]; });
      if (versions[n].removes.count(key)) {
        removers.push_back(versions[n].src->mod);
        first_remover = std::min(first_remover, n);
      } else if (adds || changes_record(n, key)) {
        changers.push_back(versions[n].src->mod);
        first_changer = std::min(first_changer, n);
      }
    }
    if (first_remover < first_changer) {
      removed.insert(key);
      if (!changers.empty())
        res.notes.push_back(key + ": removed by " + List(removers) + " over " + List(changers) + " (priority)");
      else if (removers.size() > 1)
        res.notes.push_back(key + ": removed by " + List(removers) + " (identical)");
      else
        res.notes.push_back(key + ": removed by " + removers[0]);
    } else {
      res.notes.push_back(key + ": kept by " + List(changers) + " over " + List(removers) + "'s removal (priority)");
    }
  }

  // String removals. A removal and another mod's edit of the same string
  // cannot both hold, so the better-ranked side wins and it needs a patch.
  std::set<std::string> str_removal_keys, str_removed;
  for (const auto& v : versions) str_removal_keys.insert(v.str_removes.begin(), v.str_removes.end());
  for (const auto& key : str_removal_keys) {
    if (!b.count(key) || IsRecord(key)) {
      for (const auto& v : versions)
        if (v.str_removes.count(key))
          res.notes.push_back(v.src->mod + ": no string '" + key + "' to remove; removal skipped");
      continue;
    }
    std::vector<std::string> removers, changers;
    size_t first_remover = versions.size(), first_changer = versions.size();
    for (size_t n = 0; n < versions.size(); ++n) {
      const Version& v = versions[n];
      if (v.str_removes.count(key)) {
        removers.push_back(v.src->mod);
        first_remover = std::min(first_remover, n);
      } else if (v.units.at(key) != b.at(key) || v.claimed_strings.count(key)) {
        changers.push_back(v.src->mod);
        first_changer = std::min(first_changer, n);
      }
    }
    if (changers.empty()) {
      str_removed.insert(key);
      res.notes.push_back(key + ": removed by " + List(removers) + (removers.size() > 1 ? " (identical)" : ""));
    } else if (first_remover < first_changer) {
      str_removed.insert(key);
      res.notes.push_back(key + ": removed by " + List(removers) + " over " + List(changers) + "'s edit (needs-patch)");
    } else {
      res.notes.push_back(key + ": " + List(changers) + "'s edit kept over " + List(removers) +
                          "'s removal (needs-patch)");
    }
  }

  // Absolute changes. Strings: the best-ranked changer wins the whole
  // string. Records: byte by byte.
  auto merge_record = [&](const std::string& k) {
    std::vector<RecordVersion> list;
    for (const auto& v : versions) {
      const auto it = v.units.find(k);
      if (it == v.units.end()) continue;
      const auto c = v.claimed.find(k);
      list.push_back({&v.src->mod, &it->second, c == v.claimed.end() ? nullptr : &c->second});
    }
    return MergeRecord(k, origin.at(k), list, res.notes);
  };
  RawUnits out;
  for (const auto& k : keys) {
    if (removed.count(k) || str_removed.count(k)) continue;
    const Bytes& orig = b.at(k);
    if (IsRecord(k)) {
      Bytes merged = merge_record(k);
      if (merged != orig) out[k] = std::move(merged);
      continue;
    }
    const Version* win = nullptr;
    std::vector<std::string> same, lost;
    for (const auto& v : versions) {
      const Bytes& x = v.units.at(k);
      if (x == orig && !v.claimed_strings.count(k)) continue;
      if (!win) win = &v;
      else if (x == win->units.at(k)) same.push_back(v.src->mod);
      else lost.push_back(v.src->mod);
    }
    if (!win) continue;
    out[k] = win->units.at(k);
    if (!lost.empty()) {
      std::string n = k + ": " + win->src->mod + " over";
      for (const auto& m : lost) n += " " + m;
      res.notes.push_back(n + " (priority)");
    }
    if (!same.empty()) res.notes.push_back(k + ": " + win->src->mod + ", " + List(same) + " (identical)");
  }
  // New strings: the best-ranked version of each final index wins.
  {
    std::map<std::string, const Version*> won;
    for (const auto& v : versions)
      for (const auto& [k, x] : v.units) {
        if (k.rfind("a ", 0) != 0 || b.count(k)) continue;
        const auto it = won.find(k);
        if (it == won.end()) {
          won[k] = &v;
          out[k] = x;
        } else if (it->second->units.at(k) == x) {
          res.notes.push_back(k + ": " + it->second->src->mod + ", " + v.src->mod + " (identical)");
        } else {
          res.notes.push_back(k + ": added string of " + it->second->src->mod + " over " + v.src->mod + " (needs-patch)");
        }
      }
  }
  for (const auto& [key, list] : named)
    if (!removed.count(key)) out[key] = merge_record(key);
  auto rec = [&](const std::string& k) -> Bytes& {
    auto it = out.find(k);
    return it != out.end() ? it->second : (out[k] = origin.at(k));
  };
  // A compatibility patch's "=" settles the field against the mods it patches.
  auto settled_by = [&](const Source& s, const FieldOp& op) -> const Source* {
    for (size_t n = 0; n < versions.size(); ++n) {
      const Source& p = *versions[n].src;
      if (&p == &s || !Patches(p, s.mod)) continue;
      for (const FieldOp* o : ops[n])
        if (o->op == FieldOpKind::kSet && o->record == op.record && o->offset < op.offset + Width(op.type) &&
            op.offset < o->offset + Width(o->type))
          return &p;
    }
    return nullptr;
  };
  auto settled = [&](const Source& s, const FieldOp& op) {
    const Source* p = settled_by(s, op);
    if (p) res.notes.push_back(FieldName(op) + ": " + p->mod + " over " + s.mod + "'s '" + op.text + "' (priority)");
    return p != nullptr;
  };
  // Set-if-original: best-ranked first; applies while the field is still
  // the original.
  for (size_t n = 0; n < versions.size(); ++n)
    for (const FieldOp* op : ops[n]) {
      if (op->op != FieldOpKind::kSetIfOriginal || removed.count(op->record) || settled(*versions[n].src, *op))
        continue;
      Bytes& r = rec(op->record);
      if (FieldEqual(r, origin.at(op->record), *op)) Apply(r, *op);
      else
        res.notes.push_back(FieldName(*op) + ": " + versions[n].src->mod + "'s '" + op->text +
                            "' not applied; another mod changed it (priority)");
    }
  // Relative operations: lowest-ranked mod first, so the best-ranked applies last.
  std::map<std::string, std::vector<std::string>> by_field;
  for (size_t n = versions.size(); n-- > 0;)
    for (const FieldOp* op : ops[n]) {
      const Source& s = *versions[n].src;
      if (!IsRelative(op->op) || removed.count(op->record) || settled(s, *op)) continue;
      Apply(rec(op->record), *op);
      auto& mods = by_field[FieldName(*op)];
      if (mods.empty() || mods.back() != s.mod) mods.push_back(s.mod);
    }
  for (const auto& [field, mods] : by_field) {
    if (mods.size() < 2) continue;
    std::string n = field + ": ";
    for (size_t i = 0; i < mods.size(); ++i) n += (i ? ", then " : "") + mods[i];
    res.notes.push_back(n + " (operation)");
  }

  // The new record lists: kept originals in order, then the additions, from
  // the lowest-ranked mod up.
  struct NewList {
    std::vector<std::pair<std::string, Bytes>> added;  // label, record
    std::vector<Bytes> copied_only;
    std::set<std::string> mods;                        // who adds or removes
  };
  std::map<std::string, NewList> lists;
  for (const auto& key : removed) {
    std::string table, id;
    SplitRecordKey(key, table, id);
    if (named.count(key)) continue;
    NewList& l = lists[table];
    for (const auto& v : versions)
      if (v.removes.count(key)) l.mods.insert(v.src->mod);
  }
  std::set<std::string> placed;
  std::map<std::pair<std::string, Bytes>, std::vector<std::string>> copied;  // who added these bytes
  std::map<std::pair<std::string, Bytes>, size_t> have;                     // times listed
  for (size_t n = versions.size(); n-- > 0;) {
    const Version& v = versions[n];
    for (const auto& add : v.src->patch.adds) {
      if (!named.count(add.key) || removed.count(add.key)) continue;
      std::string table, id;
      SplitRecordKey(add.key, table, id);
      lists[table].mods.insert(v.src->mod);
      if (placed.insert(add.key).second) lists[table].added.push_back({id + " (" + added_by[add.key]->mod + ")", out.at(add.key)});
    }
    // The same record added by two copies counts once.
    std::map<std::pair<std::string, Bytes>, size_t> mine;
    for (const auto& [table, bytes] : v.copy_adds) {
      const auto key = std::make_pair(table, bytes);
      lists[table].mods.insert(v.src->mod);
      auto& who = copied[key];
      if (who.empty() || who.back() != v.src->mod) who.push_back(v.src->mod);
      if (++mine[key] > have[key]) {
        have[key] = mine[key];
        lists[table].added.push_back({"a record from " + v.src->mod + "'s copy", bytes});
        lists[table].copied_only.push_back(bytes);
      }
    }
  }
  for (const auto& [key, who] : copied)
    if (who.size() > 1) res.notes.push_back(key.first + "records added by " + List(who) + " alike (identical)");
  std::map<std::string, Bytes> final_named;
  for (const auto& [key, value] : out)
    if (named.count(key)) final_named[key] = value;
  for (const auto& [key, list] : named) out.erase(key);

  for (auto it = out.begin(); it != out.end();)
    it = (b.count(it->first) && it->second == b.at(it->first)) ? out.erase(it) : std::next(it);
  res.changed = out.size() + str_removed.size();
  if (CodeOnly(base)) res.out = base;
  else if (!RebuildRaw(base, out, str_removed, res.out, err)) return false;
  {
    std::vector<const Source*> all;
    for (const auto& v : versions) all.push_back(v.src);
    ApplySections(base, all, true, res.out, res.notes, res.changed);
  }

  for (const auto& [table, l] : lists) {
    const DataTable& t = tables.at(table);
    std::vector<Bytes> records;
    size_t gone = 0;
    bool moved = false;  // a kept record changes its number
    for (size_t i = 0; i < t.records.size(); ++i) {
      const std::string key = table + "r " + std::to_string(i);
      if (removed.count(key)) {
        ++gone;
        continue;
      }
      moved = moved || gone;
      records.push_back(out.count(key) ? out.at(key) : t.records[i]);
    }
    if (!gone && l.added.empty()) continue;
    const size_t kept = records.size();
    if (registry) {
      for (const auto& [key, entry] : registry->entries()) {
        const std::string suffix = "|" + table;
        if (key.first.size() < suffix.size() || key.first.compare(key.first.size() - suffix.size(), suffix.size(), suffix) != 0)
          continue;
        if (entry.index < records.size()) {
          const std::string name = table + "r " + key.second;
          if (final_named.count(name))
            res.notes.push_back(name + ": stable index " + std::to_string(entry.index) + " is occupied");
          continue;
        }
        records.resize(entry.index, Bytes(t.record_size, 0));
        const std::string name = table + "r " + key.second;
        if (const auto active = final_named.find(name); active != final_named.end()) {
          records.push_back(active->second);
        } else if (!entry.from.empty() && b.count(entry.from)) {
          records.push_back(b.at(entry.from));
        } else if (entry.bytes.size() == t.record_size) {
          records.push_back(entry.bytes);
        } else {
          records.push_back(Bytes(t.record_size, 0));
          res.notes.push_back(name + ": stored template is unavailable; leaving an inactive gap");
        }
        if (final_named.count(name))
          res.notes.push_back(table + "r " + std::to_string(entry.index) + ": new, " + key.second + " (stable id)");
      }
      for (const Bytes& bytes : l.copied_only) records.push_back(bytes);
    } else {
      for (const auto& a : l.added) records.push_back(a.second);
    }
    Bytes next;
    std::string se;
    if (!SetRecords(res.out, table, records, next, se)) {
      res.notes.push_back(table + "records: " + se + "; additions and removals skipped");
      continue;
    }
    res.out = std::move(next);
    res.changed += gone + (registry ? records.size() - kept : l.added.size());
    if (!registry)
      for (size_t i = 0; i < l.added.size(); ++i)
        res.notes.push_back(table + "r " + std::to_string(kept + i) + ": new, " + l.added[i].first);
    if (moved)
      res.notes.push_back(table + "records: those after a removed one moved down; anything that names them by "
                                  "number now reads a different record");
    if (l.mods.size() > 1)
      res.notes.push_back(table + "records: added or removed by " +
                          List(std::vector<std::string>(l.mods.begin(), l.mods.end())) + " (merged)");
  }
  return true;
}

}  // namespace ffxii::text
