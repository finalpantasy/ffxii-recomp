// Host test for src/text_formats.cpp.
// With no arguments: character table and synthetic-file checks.
// With file arguments (extracted game files, never committed): each text file
// must rebuild byte for byte with no replacements, and replacing one unit
// must change only that unit.

#include "../src/text_formats.h"
#include "../src/text_merge.h"
#include "../src/text_mods.h"
#include "../src/resource_registry.h"

#include <algorithm>
#include <filesystem>
#include <cstdio>
#include <fstream>
#include <iterator>
#include <string>

using namespace ffxii::text;

static int g_fail = 0;
#define CHECK(c)                                                    \
  do {                                                              \
    if (!(c)) {                                                     \
      std::printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);      \
      ++g_fail;                                                     \
    }                                                               \
  } while (0)

static Bytes Enc(const std::string& s, bool nul = false) {
  Bytes b;
  std::string err;
  if (!Encode(s, nul, b, err)) std::printf("encode '%s': %s\n", s.c_str(), err.c_str());
  return b;
}

static void Put32(Bytes& d, uint32_t v) {
  for (int i = 0; i < 4; ++i) d.push_back(uint8_t(v >> (8 * i)));
}

// st2e file with the given raw strings (terminators included).
static Bytes MakeSt2(const std::vector<Bytes>& s) {
  Bytes d = {'s', 't', '2', 'e'};
  Put32(d, uint32_t(s.size()));
  Put32(d, 4);
  Put32(d, 0x20);
  Put32(d, 0);
  const size_t sec = 0x20 + 4 * s.size();
  Put32(d, uint32_t(sec));
  Put32(d, 0);
  Put32(d, 0);
  for (size_t i = 0; i < s.size(); ++i) Put32(d, uint32_t(i));
  Put32(d, 1);
  Put32(d, 12);
  Put32(d, 0);  // size, below
  const size_t tab = d.size();
  Put32(d, uint32_t(s.size()));
  size_t pos = 4 + 4 * (s.size() + 1);
  for (const auto& x : s) {
    Put32(d, uint32_t(pos));
    pos += x.size();
  }
  Put32(d, uint32_t(pos));
  for (const auto& x : s) d.insert(d.end(), x.begin(), x.end());
  const uint32_t size = uint32_t(d.size() - sec);
  for (int i = 0; i < 4; ++i) d[sec + 8 + i] = uint8_t(size >> (8 * i));
  while (d.size() % 4) d.push_back(0);
  (void)tab;
  return d;
}

static void Synthetic() {
  CHECK(Enc("Az") == (Bytes{0x20, 0x53}));
  CHECK(Enc("a b\n09") == (Bytes{0x3A, 0x04, 0x3B, 0x02, 0x85, 0x8E}));
  CHECK(Enc("–!>") == (Bytes{0x8F, 0x99, 0xB3}));
  CHECK(Enc("…×{F0 01}") == (Bytes{0xC5, 0xD9, 0xF0, 0x01}));
  CHECK(Enc("ß“”") == (Bytes{0x84, 0xD1, 0xD2}));
  Bytes b;
  std::string err;
  CHECK(!Encode("{00}", false, b, err));
  CHECK(Encode("a{00}b", true, b, err));
  b.clear();
  CHECK(!Encode("☃", false, b, err));
  CHECK(!Encode("{1", false, b, err));

  Bytes hi = Enc("Hi"), yo = Enc("Yo");
  hi.push_back(0);
  yo.push_back(0);
  const Bytes st2 = MakeSt2({hi, yo, hi});
  CHECK(Detect(st2) == Kind::kSt2e);
  Bytes out;
  CHECK(Rebuild(st2, {}, out, err));
  CHECK(out == st2);
  CHECK(Rebuild(st2, {{"s 1", "Longer text"}}, out, err));
  std::map<std::string, Bytes> u;
  CHECK(Units(out, u, err));
  Bytes want = Enc("Longer text");
  want.push_back(0);
  CHECK(u.size() == 6 && u["s 0"] == hi && u["s 1"] == want && u["s 2"] == hi);
  CHECK(Rebuild(st2, {{"s 0", "{ex00}Ab"}}, out, err));
  CHECK(Units(out, u, err));
  CHECK(u["s 0"] == (Bytes{'e', 'x', '0', '0', 'A', 0, 'b', 0, 0, 0}));
  CHECK(!Rebuild(st2, {{"s 3", "x"}}, out, err));
  {
    // A longer edit switches to the compact layout: duplicates stored once and
    // tails shared, so the table stays within the original size.
    auto z = [](const char* t) { Bytes b = Enc(t); b.push_back(0); return b; };
    const Bytes big = MakeSt2({z("Settings"), z("ings"), z("Yo"), z("Yo"), z("Yo")});
    CHECK(Rebuild(big, {{"s 2", "Yoyo"}}, out, err));
    CHECK(out.size() <= big.size());
    CHECK(Units(out, u, err));
    CHECK(u["s 0"] == z("Settings") && u["s 1"] == z("ings") && u["s 2"] == z("Yoyo") && u["s 3"] == z("Yo") &&
          u["s 4"] == z("Yo"));
  }
  CHECK(!Rebuild(st2, {{"w 0 0", "x"}}, out, err));
}

static Bytes Z(const std::string& s) {
  Bytes b = Enc(s);
  b.push_back(0);
  return b;
}

static bool HasNote(const MergeResult& r, const std::string& n) {
  for (const auto& x : r.notes)
    if (x == n) return true;
  std::printf("missing note '%s'; have:\n", n.c_str());
  for (const auto& x : r.notes) std::printf("  %s\n", x.c_str());
  return false;
}

static void Merging() {
  std::vector<std::string> errs;
  const Patch p = ParsePatch(
      "\xEF\xBB\xBF# comment\r\n"
      "s 0 = One\\nTwo\r\n"
      "  s   1=Back\\\\slash\n"
      "\n"
      "s 2 =  two spaces\n"
      "no equals\n"
      "s 3 = bad \\t escape\n"
      "s 0 = again\n"
      "r 1 0x2 u16 = 0x1234\n"
      "p 13 r 1 0x1A u8 *= 1.5\n"
      "r 0 0 f32 += -0.25\n"
      "r 2 1 i8 =? -5\n"
      "r 3 0 u8 &~= 3\n"
      "r 1 2 u16 = 7\n"
      "r 1 0 u8 = 256\n"
      "r 1 0 f32 |= 1\n"
      "r 1 0 u64 = 1\n"
      "r 1 0 u8 += x\n",
      errs);
  CHECK(p.strings.size() == 3);
  CHECK(p.strings.count("s 0") && p.strings.at("s 0") == "One\nTwo");
  CHECK(p.strings.count("s 1") && p.strings.at("s 1") == "Back\\slash");
  CHECK(p.strings.count("s 2") && p.strings.at("s 2") == " two spaces");
  CHECK(p.ops.size() == 5);
  if (p.ops.size() == 5) {
    CHECK(p.ops[0].record == "r 1" && p.ops[0].offset == 2 && p.ops[0].type == FieldType::kU16 &&
          p.ops[0].op == FieldOpKind::kSet && p.ops[0].ivalue == 0x1234);
    CHECK(p.ops[1].record == "p 13 r 1" && p.ops[1].offset == 0x1A && p.ops[1].op == FieldOpKind::kMul &&
          p.ops[1].value == 1.5);
    CHECK(p.ops[2].type == FieldType::kF32 && p.ops[2].op == FieldOpKind::kAdd && p.ops[2].value == -0.25);
    CHECK(p.ops[3].op == FieldOpKind::kSetIfOriginal && p.ops[3].ivalue == -5);
    CHECK(p.ops[4].op == FieldOpKind::kClear && p.ops[4].ivalue == 3);
  }
  CHECK(errs.size() == 8);  // 3 text, set twice, out of range, float bits, type, number

  const Bytes base = MakeSt2({Z("Hi"), Z("Yo"), Z("Hi"), Z("End")});
  auto src = [](const char* mod, bool has, Bytes file, Replacements s, std::vector<FieldOp> ops = {}) {
    return Source{mod, has, std::move(file), Patch{std::move(s), std::move(ops)}};
  };
  Source a = src("a", false, {}, {{"s 0", "A0"}, {"s 1", "Same"}});
  Source b = src("b", true, MakeSt2({Z("Hi"), Z("Same"), Z("B2"), Z("End")}), {});
  Source c = src("c", false, {}, {{"s 0", "C0"}, {"s 9", "nope"}});
  MergeResult r;
  std::string err;
  CHECK(Merge(base, {a, b, c}, r, err));
  std::map<std::string, Bytes> u;
  CHECK(Units(r.out, u, err));
  CHECK(u["s 0"] == Z("A0") && u["s 1"] == Z("Same") && u["s 2"] == Z("B2") && u["s 3"] == Z("End"));
  CHECK(r.changed == 3);
  CHECK(HasNote(r, "s 0: a over c (priority)"));
  CHECK(HasNote(r, "s 1: a, b (identical)"));
  CHECK(r.notes.size() == 3);  // and c's bad key

  // Field operations on the 4-byte records (record i holds u32 i).
  auto ops = [](const std::string& s) {
    std::vector<std::string> e;
    Patch q = ParsePatch(s, e);
    for (const auto& x : e) std::printf("patch error: %s\n", x.c_str());
    return q.ops;
  };
  auto u32 = [&](const std::string& k) {
    const Bytes& x = u[k];
    return x.size() == 4 ? uint32_t(x[0] | x[1] << 8 | x[2] << 16 | uint32_t(x[3]) << 24) : 0xDEADu;
  };
  // Different fields of one record from two mods both apply; same field: priority.
  Source f1 = src("f1", false, {}, {}, ops("r 1 0 u8 = 10\nr 1 1 u8 = 0x22\nr 2 0 u8 += 5\nr 3 0 u8 =? 9\n"));
  Source f2 = src("f2", false, {}, {}, ops("r 1 1 u8 = 0x33\nr 1 2 u8 = 0x44\nr 2 0 u8 *= 3\nr 3 0 u8 = 7\n"));
  Source f3 = src("f3", false, {}, {}, ops("r 2 0 u8 -= 1\nr 3 1 u16 =? 1\nr 0 0 u32 += 99999999999\nr 9 0 u8 = 1\nr 1 3 u16 = 1\n"));
  CHECK(Merge(base, {f1, f2, f3}, r, err));
  CHECK(Units(r.out, u, err));
  CHECK(u32("r 1") == 0x0044220Au);
  // r 2: (2 - 1) * 3 + 5, lowest rank first.
  CHECK(u32("r 2") == 8u);
  // r 3: f2's set wins over f1's set-if-original; f3's =? on bytes 1-2 applies.
  CHECK(u32("r 3") == 0x00000107u);
  CHECK(u32("r 0") == 0xFFFFFFFFu);  // saturates
  CHECK(u["s 0"] == Z("Hi"));
  CHECK(HasNote(r, "r 1: f1 over f2 (priority)"));
  CHECK(HasNote(r, "r 2 0x0: f3, then f2, then f1 (operation)"));
  CHECK(HasNote(r, "r 3 0x0: f1's 'r 3 0 u8 =? 9' not applied; another mod changed it (priority)"));
  CHECK(HasNote(r, "f3: no record 'r 9'; 'r 9 0 u8 = 1' skipped"));
  CHECK(HasNote(r, "f3: 'r 1 3 u16 = 1' is past the end of a 4-byte record; skipped"));
  CHECK(r.changed == 4);
  // f32 and bit operations.
  Source g = src("g", false, {}, {}, ops("r 1 0 f32 = 1.5\nr 1 0 f32 *= 2\nr 3 0 u32 |= 0x100\nr 3 0 u32 &~= 1\n"));
  CHECK(Merge(base, {g}, r, err));
  CHECK(Units(r.out, u, err));
  CHECK(u32("r 1") == 0x40400000u && u32("r 3") == 0x102u);
  // A text copy and a field op on the same file both apply.
  CHECK(Merge(base, {b, f1}, r, err));
  CHECK(Units(r.out, u, err));
  CHECK(u["s 2"] == Z("B2") && u32("r 2") == 7u);

  // A copy with an extra string cannot merge; the best such copy is used.
  Source d = src("d", true, MakeSt2({Z("Hi"), Z("Yo"), Z("Hi"), Z("End"), Z("New")}), {{"s 4", "Newer"}});
  CHECK(Merge(base, {d, a}, r, err));
  CHECK(Units(r.out, u, err));
  CHECK(u.size() == 10 && u["s 4"] == Z("Newer") && u["s 0"] == Z("Hi"));
  CHECK(HasNote(r, "a: changes to this file dropped; d restructures it (needs-patch)"));

  // No sources: the original comes back.
  CHECK(Merge(base, {}, r, err) && r.out == base && r.changed == 0);
}

static void Put32At(Bytes& d, size_t at, uint32_t v) {
  for (int i = 0; i < 4; ++i) d[at + i] = uint8_t(v >> (8 * i));
}
static uint32_t Get32(const Bytes& d, size_t at) {
  return d[at] | d[at + 1] << 8 | d[at + 2] << 16 | uint32_t(d[at + 3]) << 24;
}

// A data table of 8-byte records, with an optional block behind them whose
// offset is at 0x18, laid out like battle_pack's sections.
static Bytes MakeTable(const std::vector<Bytes>& recs, const Bytes& extra = {}) {
  Bytes d = {'s', 't', '2', 'e'};
  Put32(d, uint32_t(recs.size()));
  Put32(d, 8);
  Put32(d, 0x20);
  for (int i = 0; i < 4; ++i) Put32(d, 0);
  for (const auto& r : recs) d.insert(d.end(), r.begin(), r.end());
  if (!extra.empty()) {
    Put32At(d, 0x18, uint32_t(d.size()));
    d.insert(d.end(), extra.begin(), extra.end());
  } else {
    d.resize(d.size() + 4, 0);
  }
  while (d.size() % 8) d.push_back(0);
  return d;
}

// Record i: id 10+i, then bytes that differ from record to record.
static Bytes Rec(int i) {
  const uint8_t k = uint8_t(i);
  return {uint8_t(10 + k), 0, uint8_t(20 * k), uint8_t(k + 1), uint8_t(7 * k), uint8_t(0x40 + k), k, 0x55};
}

// A pack with a text section and the table as section 1.
static Bytes MakePack(const Bytes& table) {
  Bytes text = MakeSt2({Z("Hi")});
  while (text.size() % 8) text.push_back(0);
  Bytes d;
  Put32(d, 2);
  const uint32_t first = 16, second = first + uint32_t(text.size()), end = second + uint32_t(table.size());
  Put32(d, first);
  Put32(d, second);
  Put32(d, end);
  d.insert(d.end(), text.begin(), text.end());
  d.insert(d.end(), table.begin(), table.end());
  return d;
}

static std::vector<Bytes> Records(const Bytes& d, const std::string& prefix = "") {
  const DataTables t = Tables(d);
  const auto it = t.find(prefix);
  return it == t.end() ? std::vector<Bytes>{} : it->second.records;
}

static Patch Pt(const std::string& s) {
  std::vector<std::string> e;
  Patch p = ParsePatch(s, e);
  for (const auto& x : e) std::printf("patch error: %s\n", x.c_str());
  CHECK(e.empty());
  return p;
}
static Source PatchSource(const char* mod, const std::string& text, std::vector<std::string> targets = {}) {
  Source s;
  s.mod = mod;
  s.patch = Pt(text);
  s.patch_for = std::move(targets);
  return s;
}
static Source CopySource(const char* mod, Bytes file) {
  Source s;
  s.mod = mod;
  s.has_file = true;
  s.file = std::move(file);
  return s;
}

static const char* const kMoved =
    "records: those after a removed one moved down; anything that names them by number now reads a different record";

static void KeyedLists() {
  {
    std::vector<std::string> errs;
    const Patch p = ParsePatch(
        "add p 1 r my.sword = r 2\n"
        "add r raw = 01 02 03 04 05 06 07 08\n"
        "remove p 1 r 3\n"
        "remove r my.sword\n"
        "p 1 r my.sword 2 u8 = 4\n"
        "add r 5 = r 1\n"
        "add s 0 = r 1\n"
        "add r x = zz\n"
        "add r x\n"
        "remove s 1\n"
        "add p 1 r my.sword = r 1\n",
        errs);
    CHECK(p.adds.size() == 2 && p.removes.size() == 2 && p.ops.size() == 1);
    CHECK(p.adds.size() == 2 && p.adds[0].key == "p 1 r my.sword" && p.adds[0].from == "p 1 r 2" &&
          p.adds[1].bytes.size() == 8);
    CHECK(errs.size() == 4 && p.string_removes == std::vector<std::string>{"s 1"} && p.strings.count("a 0"));
  }
  std::vector<Bytes> five;
  for (int i = 0; i < 5; ++i) five.push_back(Rec(i));
  const Bytes extra = {9, 8, 7, 6, 5, 4, 3, 2};
  const Bytes base = MakeTable(five, extra);
  MergeResult r;
  std::string err;
  std::map<std::string, Bytes> u;
  CHECK(Detect(base) == Kind::kSt2e);
  CHECK(Records(base) == five);

  // SetRecords keeps the block behind the records and moves its offset.
  Bytes out;
  CHECK(SetRecords(base, "", five, out, err) && out == base);
  std::vector<Bytes> seven = five;
  seven.push_back(Rec(5));
  seven.push_back(Rec(6));
  CHECK(SetRecords(base, "", seven, out, err));
  CHECK(Records(out) == seven && Get32(out, 4) == 7 && Get32(out, 0x18) == 0x20 + 7 * 8 && out.size() % 8 == 0);
  CHECK(Bytes(out.begin() + Get32(out, 0x18), out.begin() + Get32(out, 0x18) + 8) == extra);
  CHECK(SetRecords(out, "", five, out, err) && out == base);
  CHECK(!SetRecords(base, "", {}, out, err));
  CHECK(Tables(MakeSt2({Z("Hi")})).empty());  // strings: not a record list

  // Two mods add and remove through patches; a third edits an original and
  // an added record by key.
  Source a = PatchSource("a", "add r apple = r 1\nr apple 0 u8 = 100\nremove r 3\n");
  Source b = PatchSource("b", "add r banana = r 2\nr banana 0 u8 = 101\nremove r 0\n");
  Source c = PatchSource("c", "r apple 2 u8 += 3\nr 4 0 u8 = 99\nr 2 0 u8 = 55\n");
  CHECK(Merge(base, {a, b, c}, r, err));
  std::vector<Bytes> now = Records(r.out);
  CHECK(now.size() == 5);
  if (now.size() == 5) {
    Bytes r2 = Rec(2), r4 = Rec(4), banana = Rec(2), apple = Rec(1);
    r2[0] = 55;
    r4[0] = 99;
    banana[0] = 101;
    apple[0] = 100;
    apple[2] = uint8_t(apple[2] + 3);
    // Kept originals 1, 2, 4; then b's addition (lower rank) before a's.
    CHECK(now[0] == Rec(1) && now[1] == r2 && now[2] == r4 && now[3] == banana && now[4] == apple);
  }
  CHECK(Get32(r.out, 0x18) == 0x20 + 5 * 8);
  CHECK(HasNote(r, "r 3: removed by a"));
  CHECK(HasNote(r, "r 0: removed by b"));
  CHECK(HasNote(r, "r 3: new, banana (b)"));
  CHECK(HasNote(r, "r 4: new, apple (a)"));
  CHECK(HasNote(r, "records: added or removed by a, b (merged)"));
  CHECK(HasNote(r, kMoved));
  CHECK(r.changed == 6);
  CHECK(Merge(base, {PatchSource("last", "remove r 4\n")}, r, err));
  CHECK(std::find(r.notes.begin(), r.notes.end(), kMoved) == r.notes.end());  // nothing behind the last record

  // The same addition and removal twice; different sets on one added record.
  Source d = PatchSource("d", "add r apple = r 1\nr apple 0 u8 = 100\nr apple 4 u8 = 1\nremove r 3\n");
  CHECK(Merge(base, {a, d}, r, err));
  now = Records(r.out);
  CHECK(now.size() == 5 && now[4][0] == 100 && now[4][4] == 1);
  CHECK(HasNote(r, "r 3: removed by a, d (identical)"));
  CHECK(HasNote(r, "r apple: a, d (merged)"));
  Source d2 = PatchSource("d2", "add r apple = r 1\nr apple 0 u8 = 100\n");
  CHECK(Merge(base, {a, d2}, r, err));
  CHECK(HasNote(r, "r apple: a, d2 (identical)"));
  // Same name from different templates: the higher rank's record.
  Source e = PatchSource("e", "add r apple = r 4\n");
  CHECK(Merge(base, {e, a}, r, err));
  now = Records(r.out);
  Bytes won = Rec(4);
  won[0] = 100;  // a's field line still applies to the record by its name
  CHECK(now.size() == 5 && now[4] == won);
  CHECK(HasNote(r, "r apple: added differently; e's record over a (priority)"));

  // Removal against change goes by rank, both ways.
  Source edit = PatchSource("edit", "r 3 0 u8 += 1\n");
  Source drop = PatchSource("drop", "remove r 3\n");
  CHECK(Merge(base, {drop, edit}, r, err));
  CHECK(Records(r.out).size() == 4);
  CHECK(HasNote(r, "r 3: removed by drop over edit (priority)"));
  CHECK(Merge(base, {edit, drop}, r, err));
  now = Records(r.out);
  CHECK(now.size() == 5 && now[3][0] == Rec(3)[0] + 1);
  CHECK(HasNote(r, "r 3: kept by edit over drop's removal (priority)"));

  // Two mods on different bytes of one record.
  CHECK(Merge(base, {PatchSource("x", "r 1 0 u8 = 1\n"), PatchSource("y", "r 1 2 u8 = 2\n")}, r, err));
  CHECK(HasNote(r, "r 1: x, y (merged)"));

  // Whole copies that add or remove records line up by content.
  std::vector<Bytes> dropped = {Rec(0), Rec(2), Rec(3), Rec(4)};  // removes record 1
  std::vector<Bytes> grown = five;                                  // adds one, edits record 2
  grown[2][5] = 0x77;
  grown.push_back(Rec(7));
  CHECK(Merge(base, {CopySource("less", MakeTable(dropped, extra)), CopySource("more", MakeTable(grown, extra)),
                     PatchSource("z", "r 4 0 u8 = 42\n")},
              r, err));
  now = Records(r.out);
  CHECK(now.size() == 5);
  if (now.size() == 5) {
    Bytes r4 = Rec(4);
    r4[0] = 42;
    CHECK(now[0] == Rec(0) && now[1] == grown[2] && now[2] == Rec(3) && now[3] == r4 && now[4] == Rec(7));
  }
  CHECK(HasNote(r, "r 1: removed by less"));
  CHECK(HasNote(r, "r 4: new, a record from more's copy"));
  CHECK(HasNote(r, "records: added or removed by less, more (merged)"));
  // A heavy edit next to an addition stays an edit, and equal additions
  // from two copies count once.
  std::vector<Bytes> heavy = five;
  heavy[4] = {200, 201, 202, 203, 204, 205, 206, 207};
  heavy.push_back(Rec(7));
  CHECK(Merge(base, {CopySource("h", MakeTable(heavy, extra)), CopySource("more", MakeTable(grown, extra))}, r, err));
  now = Records(r.out);
  CHECK(now.size() == 6 && now[4] == heavy[4] && now[5] == Rec(7) && now[2] == grown[2]);
  CHECK(HasNote(r, "records added by more, h alike (identical)"));
  // Another record size cannot merge.
  Bytes odd = MakeTable(five, extra);
  Put32At(odd, 8, 4);
  Put32At(odd, 4, 10);
  CHECK(Merge(base, {CopySource("odd", odd), a}, r, err));
  CHECK(r.out == odd);
  CHECK(HasNote(r, "a: changes to this file dropped; odd restructures it (needs-patch)"));

  // Bad references are reported, not applied.
  CHECK(Merge(base, {PatchSource("bad", "remove r 9\nadd r x = r 9\nadd r y = 00 11\nr x 0 u8 = 1\n")}, r, err));
  CHECK(r.out == base && r.changed == 0);
  CHECK(HasNote(r, "bad: no removable record 'r 9'; removal skipped"));
  CHECK(HasNote(r, "bad: 'add r x = r 9': no record 'r 9'; skipped"));
  CHECK(HasNote(r, "bad: 'add r y = 00 11': a record here is 8 bytes; skipped"));
  CHECK(HasNote(r, "bad: no record 'r x'; 'r x 0 u8 = 1' skipped"));

  // Inside a pack section.
  const Bytes pack = MakePack(base);
  CHECK(Detect(pack) == Kind::kPack);
  CHECK(Merge(pack, {PatchSource("a", "add p 1 r new = r 0\np 1 r new 0 u8 = 123\n")}, r, err));
  now = Records(r.out, "p 1 ");
  CHECK(now.size() == 6 && now[5][0] == 123);
  CHECK(Units(r.out, u, err) && u["p 0 s 0"] == Z("Hi"));
  CHECK(HasNote(r, "p 1 r 5: new, new (a)"));
  // A table with strings takes no new records.
  CHECK(Merge(pack, {PatchSource("a", "add p 0 r new = r 0\n")}, r, err));
  CHECK(r.out == pack);

  // Stable resource ids preserve additions and gaps across the mod set.
  ResourceRegistry stable;
  CHECK(Merge(base, {a, b}, r, err, &stable));
  now = Records(r.out);
  CHECK(now.size() == 7 && now[5][0] == 100 && now[6][0] == 101);
  CHECK(stable.Find("|", "apple") != nullptr && stable.Find("|", "banana") != nullptr);
  CHECK(stable.Find("|", "apple")->index == 5 && stable.Find("|", "banana")->index == 6);
  CHECK(Merge(base, {a}, r, err, &stable));
  now = Records(r.out);
  CHECK(now.size() == 7 && now[5][0] == 100 && now[6] == Rec(2));
  CHECK(Merge(base, {b}, r, err, &stable));
  now = Records(r.out);
  CHECK(now.size() == 7 && now[5] == Rec(1) && now[6][0] == 101);
  Source cnew = PatchSource("cnew", "add r cherry = r 4\n");
  CHECK(Merge(base, {cnew}, r, err, &stable));
  now = Records(r.out);
  CHECK(now.size() == 8 && now[7] == Rec(4));
  CHECK(HasNote(r, "r 7: new, cherry (stable id)"));

  // Compatibility patches. m1 and m2 both multiply field 0 of record 1 and
  // change field 2 of record 2; the patch settles both, one back to the
  // original value.
  Source m1 = PatchSource("m1", "r 1 0 u8 *= 2\nr 2 4 u8 = 1\nremove r 3\n");
  Source m2 = PatchSource("m2", "r 1 0 u8 *= 3\nr 2 4 u8 = 2\n");
  const std::string settle = "r 1 0 u8 = 40\nr 2 4 u8 = " + std::to_string(Rec(2)[4]) + "\nr 3 6 u8 = 3\n";
  Source fix = PatchSource("fix", settle, {"M1", "m2"});
  CHECK(Merge(base, {fix, m2, m1}, r, err));
  now = Records(r.out);
  CHECK(now.size() == 5 && now[1][0] == 40 && now[2] == Rec(2) && now[3] == Rec(3));
  CHECK(HasNote(r, "r 1 0x0: fix over m2's 'r 1 0 u8 *= 3' (priority)"));
  CHECK(HasNote(r, "r 1 0x0: fix over m1's 'r 1 0 u8 *= 2' (priority)"));
  CHECK(HasNote(r, "r 2: fix over m2 (priority)"));
  CHECK(HasNote(r, "r 3: kept by fix over m1's removal (priority)"));
  // The same lines in an ordinary mod: operations stack on top of the set,
  // and a set to the original value is no change.
  Source plain = PatchSource("plain", settle);
  CHECK(Merge(base, {plain, m2, m1}, r, err));
  now = Records(r.out);
  CHECK(now[1][0] == 40 * 6 && now[2][4] == 2);

  // A compatibility patch's string set back to the original also counts.
  const Bytes st = MakeSt2({Z("Hi"), Z("Yo")});
  Source s1 = PatchSource("s1", "s 0 = One\n");
  CHECK(Merge(st, {PatchSource("fix", "s 0 = Hi\n", {"s1"}), s1}, r, err));
  CHECK(r.out == st);
  CHECK(HasNote(r, "s 0: fix over s1 (priority)"));
  CHECK(Merge(st, {PatchSource("plain", "s 0 = Hi\n"), s1}, r, err));
  CHECK(Units(r.out, u, err) && u["s 0"] == Z("One"));
  // A restructuring compatibility patch covers the mods it patches.
  Source big = CopySource("fix", MakeSt2({Z("Hi"), Z("Yo"), Z("Both")}));
  big.patch_for = {"s1"};
  CHECK(Merge(st, {big, s1}, r, err));
  CHECK(HasNote(r, "s1: changes to this file covered by compatibility patch fix (priority)"));
}

static void ResourceIds() {
  const auto dir = std::filesystem::temp_directory_path() / "ffxii-resource-registry-test";
  std::filesystem::remove_all(dir);
  const std::string path = (dir / "resource-ids.ini").string();
  std::string err;
  ResourceRegistry ids;
  const ResourceEntry* a = ids.Assign("p 13 ", "mod.a", 5, "r 1", {});
  const ResourceEntry* b = ids.Assign("p 13 ", "mod.b", 5, "", {0, 1, 255});
  CHECK(a && b && a->index == 5 && b->index == 6);
  CHECK(ids.Assign("p 13 ", "mod.a", 5, "r 2", {9}) == a);
  CHECK(ids.Assign("p 14 ", "mod.a", 5, "r 1", {})->index == 5);
  CHECK(ids.Assign("p 13 ", "mod.bad", 5, "", {}) == nullptr);
  CHECK(ids.Save(path, err));
  ResourceRegistry loaded;
  const bool loaded_ok = loaded.Load(path, err);
  if (!loaded_ok) std::printf("registry load: %s\n", err.c_str());
  CHECK(loaded_ok);
  CHECK(loaded.entries() == ids.entries());
  CHECK(loaded.entries() == ids.entries());
  CHECK(loaded.Assign("p 13 ", "mod.c", 5, "r 0", {})->index == 7);
  std::ofstream(path, std::ios::trunc) << "p 13 \ta\t5\tr 1\t\np 13 \tb\t5\tr 1\t\n";
  CHECK(!loaded.Load(path, err));
  CHECK(err.find("duplicate table index") != std::string::npos);
  std::filesystem::remove_all(dir);
}

static bool IsRecord(const std::string& k) {
  return k.rfind("r ", 0) == 0 || k.find(" r ") != std::string::npos;
}

static bool ReadFile(const char* p, Bytes& d) {
  std::ifstream f(p, std::ios::binary);
  if (!f) return false;
  d.assign(std::istreambuf_iterator<char>(f), {});
  return true;
}

// Word table from entries (padding included).
static Bytes MakeWords(const std::vector<std::vector<Bytes>>& tables) {
  std::vector<Bytes> subs;
  for (const auto& ents : tables) {
    Bytes sub;
    Put32(sub, uint32_t(ents.size()));
    size_t pos = 4 + 4 * (ents.size() + 1);
    for (const auto& e : ents) Put32(sub, uint32_t(pos)), pos += e.size();
    Put32(sub, uint32_t(pos));
    for (const auto& e : ents) sub.insert(sub.end(), e.begin(), e.end());
    subs.push_back(std::move(sub));
  }
  Bytes d;
  Put32(d, uint32_t(subs.size()));
  size_t pos = 4 + 4 * (subs.size() + 1);
  for (const auto& s : subs) Put32(d, uint32_t(pos)), pos += s.size();
  Put32(d, uint32_t(pos));
  for (const auto& s : subs) d.insert(d.end(), s.begin(), s.end());
  return d;
}

// EBP2 script: section 0 at 0x80 (16 x 0x11), the text (section 2) at 0x90
// unless `text` is false, then sections 3 and 4 (16 x 0x33 and 16 x 0x44).
static Bytes MakeEbp(const std::vector<std::string>& strings, bool text = true) {
  Bytes d(0x80, 0);
  d[0] = 'E', d[1] = 'B', d[2] = 'P', d[3] = '2';
  d.insert(d.end(), 16, 0x11);
  const size_t t = d.size();
  if (text) {
    std::vector<Bytes> raw;
    for (const auto& s : strings) raw.push_back(Z(s));
    size_t pos = 4 * raw.size();
    for (const auto& r : raw) {
      d.push_back(uint8_t(pos)), d.push_back(uint8_t(pos >> 8)), d.push_back(0), d.push_back(0);
      pos += r.size();
    }
    for (const auto& r : raw) d.insert(d.end(), r.begin(), r.end());
    while (d.size() % 16) d.push_back(0);
  }
  const size_t s3 = d.size();
  d.insert(d.end(), 16, 0x33);
  const size_t s4 = d.size();
  d.insert(d.end(), 16, 0x44);
  Put32At(d, 0x10, 0x80);
  Put32At(d, 0x18, text ? uint32_t(t) : 0);
  Put32At(d, 0x1C, uint32_t(s3));
  Put32At(d, 0x20, uint32_t(s4));
  return d;
}

static void SectionsAndRemovals() {
  std::vector<std::string> errs;
  const Patch p = ParsePatch(
      "e 3 0x2 = 0102 ff\n"
      "e 4 file sec 4.bin\n"
      "e 2 0 = 00\n"
      "e 3 1 = 0g\n"
      "e 4 file x.bin\n"
      "e 5 file ../x.bin\n"
      "e 5 file C:/x.bin\n"
      "e 3 = 01\n"
      "remove s 1\n"
      "remove w 0 1\n"
      "remove p 2 s 3\n"
      "remove q 1\n",
      errs);
  CHECK(p.section_edits.size() == 1 && p.section_edits[0].section == 3 && p.section_edits[0].offset == 2 &&
        p.section_edits[0].bytes == (Bytes{1, 2, 0xFF}));
  CHECK(p.section_files.size() == 1 && p.section_files[0].section == 4 && p.section_files[0].path == "sec 4.bin");
  CHECK(errs.size() == 7);  // section 2, bad hex, file twice, two paths outside the mod, no offset, bad remove
  CHECK(p.string_removes == (std::vector<std::string>{"s 1", "w 0 1", "p 2 s 3"}));
  std::string err;
  MergeResult r;
  RawUnits u;
  auto U = [&](const Bytes& d) { u.clear(); return Units(d, u, err); };

  // Word padding: unchanged by default, set by trailing {00}s.
  {
    const Bytes w = MakeWords({{Bytes{0x20, 0x21, 0, 0}, Bytes{0x22, 0x23, 0, 0, 0, 0, 0, 0}}});
    CHECK(Detect(w) == Kind::kWords);
    Bytes out;
    CHECK(Rebuild(w, {}, out, err) && out == w);
    CHECK(Rebuild(w, {{"w 0 1", "Xy"}}, out, err) && U(out));
    CHECK(u["w 0 1"] == (Bytes{0x37, 0x52, 0, 0, 0, 0, 0, 0}));
    CHECK(Rebuild(w, {{"w 0 1", "Xy{00}{00}"}}, out, err) && U(out));
    CHECK(u["w 0 1"] == (Bytes{0x37, 0x52, 0, 0}));
    CHECK(Rebuild(w, {{"w 0 0", "Xy{00}{00}{00}"}}, out, err) && U(out));
    CHECK(u["w 0 0"] == (Bytes{0x37, 0x52, 0, 0, 0, 0, 0, 0}));
    CHECK(Merge(w, {PatchSource("a", "remove w 0 0\n")}, r, err) && U(r.out));
    CHECK(u.size() == 1 && u["w 0 0"] == (Bytes{0x22, 0x23, 0, 0, 0, 0, 0, 0}));
    CHECK(HasNote(r, "w 0 0: removed by a"));
  }

  // st2e removals: the paired records go too; removal against an edit.
  {
    const Bytes st = MakeSt2({Z("A"), Z("B"), Z("C")});
    CHECK(Merge(st, {PatchSource("a", "remove s 1\n"), PatchSource("b", "remove s 1\n")}, r, err));
    CHECK(U(r.out));
    CHECK(u.count("s 0") && u.count("s 1") && !u.count("s 2") && u["s 1"] == Z("C"));
    CHECK(u.count("r 1") && !u.count("r 2") && u["r 1"] == (Bytes{2, 0, 0, 0}));
    CHECK(HasNote(r, "s 1: removed by a, b (identical)"));
    CHECK(r.changed == 1);
    CHECK(Merge(st, {PatchSource("a", "remove s 1\n"), PatchSource("b", "s 1 = Bee\n")}, r, err));
    CHECK(U(r.out) && u.size() == 4);
    CHECK(HasNote(r, "s 1: removed by a over b's edit (needs-patch)"));
    CHECK(Merge(st, {PatchSource("b", "s 1 = Bee\n"), PatchSource("a", "remove s 1\n")}, r, err));
    CHECK(U(r.out) && u["s 1"] == Z("Bee"));
    CHECK(HasNote(r, "s 1: b's edit kept over a's removal (needs-patch)"));
    CHECK(Merge(st, {PatchSource("a", "remove s 7\n")}, r, err) && r.out == st);
    CHECK(HasNote(r, "a: no string 's 7' to remove; removal skipped"));
  }

  // EBP2 code sections.
  {
    const Bytes ebp = MakeEbp({"Hi", "Yo"});
    CHECK(Detect(ebp) == Kind::kEbp);
    Bytes s3, s4;
    CHECK(Merge(ebp, {PatchSource("a", "e 3 2 = aabb\n"), PatchSource("b", "e 3 0x2 = aa bb\ne 4 0 = 01\n")}, r,
                err));
    CHECK(r.out.size() == ebp.size() && EbpSection(r.out, 3, s3) && EbpSection(r.out, 4, s4));
    CHECK(s3[1] == 0x33 && s3[2] == 0xAA && s3[3] == 0xBB && s3[4] == 0x33 && s4[0] == 1 && s4[1] == 0x44);
    CHECK(HasNote(r, "e 3: a, b (identical)"));
    CHECK(r.changed == 2);
    CHECK(Merge(ebp, {PatchSource("a", "e 3 0 = 01\n"), PatchSource("b", "e 3 0 = 02\ne 3 15 = 0102\n")}, r,
                err));
    CHECK(EbpSection(r.out, 3, s3) && s3[0] == 1);
    CHECK(HasNote(r, "e 3: a over b (priority)"));
    CHECK(HasNote(r, "b: 'e 3 15 = 0102' is past the end of the 16-byte section; skipped"));
    // A larger section file moves the sections after it; text edits still apply.
    Source a = PatchSource("a", "e 3 file s3.bin\ne 3 1 = 99\nremove s 0\ns 1 = Longer text here\n");
    a.patch.section_files[0].loaded = true;
    a.patch.section_files[0].bytes = Bytes(40, 0x77);
    CHECK(Merge(ebp, {a, PatchSource("c", "e 3 0 = 05\n"), PatchSource("d", "e 4 0 = 06\n")}, r, err));
    CHECK(EbpSection(r.out, 0, s3) && s3 == Bytes(16, 0x11));
    CHECK(EbpSection(r.out, 3, s3) && s3.size() >= 40 && s3[0] == 0x77 && s3[1] == 0x99 && s3[39] == 0x77);
    CHECK(EbpSection(r.out, 4, s4) && s4.size() == 16 && s4[0] == 6 && s4[1] == 0x44);
    CHECK(U(r.out) && u.size() == 1 && u.count("s 0"));
    CHECK(HasNote(r, "e 3: a's section over c (needs-patch)"));
    CHECK(HasNote(r, "s 0: removed by a"));
    Source m = PatchSource("m", "e 3 file gone.bin\n");
    CHECK(Merge(ebp, {m}, r, err) && r.out == ebp);
    CHECK(HasNote(r, "m: e 3: file 'gone.bin' not found; skipped"));
    // A whole copy's changed section counts as its section file.
    Bytes copy = ebp;
    copy[0xA0] = 0x55;
    Source w;
    w.mod = "w";
    w.has_file = true;
    w.file = copy;
    CHECK(Merge(ebp, {w, PatchSource("b", "s 0 = Hey\n")}, r, err));
    CHECK(EbpSection(r.out, 3, s3) && s3[0] == 0x55 && U(r.out) && u["s 0"] == Enc("Hey"));
    // No text section: code edits still merge.
    const Bytes code = MakeEbp({}, false);
    CHECK(Detect(code) == Kind::kNone && IsEbp(code));
    CHECK(Merge(code, {PatchSource("a", "e 4 1 = 07\n")}, r, err));
    CHECK(EbpSection(r.out, 4, s4) && s4[1] == 7 && s4[0] == 0x44);
    // Not an EBP2 file.
    CHECK(Merge(MakeSt2({Z("A")}), {PatchSource("a", "e 3 0 = 01\n")}, r, err));
    CHECK(HasNote(r, "a: 'e' lines apply only to EBP2 scripts and pack containers; skipped"));
  }
}

// Added strings ("add s <j> = text"): the new string takes final index j.
static void AddedStrings() {
  std::string err;
  MergeResult r;
  RawUnits u;
  auto U = [&](const Bytes& d) { u.clear(); return Units(d, u, err); };
  const Bytes ebp = MakeEbp({"Hi", "Yo", "Ok"});
  Bytes out;
  CHECK(Rebuild(ebp, {{"a 1", "New"}}, out, err));
  CHECK(U(out) && u.size() == 4 && u["s 0"] == Enc("Hi") && u["s 2"] == Enc("Yo") && u["s 3"] == Enc("Ok"));
  CHECK(u["s 1"] == Enc("New"));
  CHECK(Rebuild(ebp, {{"a 4", "End"}, {"a 0", "Top"}}, out, err));
  CHECK(U(out) && u.size() == 5);
  CHECK(u["s 0"] == Enc("Top") && u["s 1"] == Enc("Hi") && u["s 4"] == Enc("End"));
  CHECK(!Rebuild(ebp, {{"a 4", "Far"}}, out, err));  // past the end
  CHECK(!Rebuild(MakeSt2({Z("A")}), {{"a 0", "X"}}, out, err));
  // Patch lines; removal and addition together (removals first).
  CHECK(Merge(ebp, {PatchSource("a", "remove s 0\nadd s 1 = Mid\n")}, r, err) && U(r.out));
  CHECK(u.size() == 3 && u["s 0"] == Enc("Yo") && u["s 1"] == Enc("Mid") && u["s 2"] == Enc("Ok"));
  // Two mods adding at the same index: the better-ranked one wins.
  CHECK(Merge(ebp, {PatchSource("a", "add s 3 = One\n"), PatchSource("b", "add s 3 = Two\n")}, r, err) && U(r.out));
  CHECK(u.size() == 4 && u["s 3"] == Enc("One"));
  CHECK(HasNote(r, "a 3: added string of a over b (needs-patch)"));
  CHECK(Merge(ebp, {PatchSource("a", "add s 3 = One\n"), PatchSource("b", "add s 3 = One\n")}, r, err));
  CHECK(HasNote(r, "a 3: a, b (identical)"));
  std::vector<std::string> errs;
  ParsePatch("add s x = No\nadd s 1 2 = No\n", errs);
  CHECK(errs.size() == 2);
  // Sections of a pack container: bytes edited, or the whole section replaced (longer, binary).
  {
    const Bytes pack = MakePack(MakeTable({Rec(0), Rec(1)}));
    CHECK(IsPack(pack) && !IsPack(ebp));
    Bytes sec1;
    CHECK(PackSection(pack, 1, sec1));
    CHECK(Merge(pack, {PatchSource("a", "e 1 0x20 = ee\n")}, r, err));
    Bytes now;
    CHECK(PackSection(r.out, 1, now) && now.size() == sec1.size() && now[0x20] == 0xEE && sec1[0x20] != 0xEE);
    Source s = PatchSource("b", "e 1 file big.bin\n");
    s.patch.section_files[0].loaded = true;
    s.patch.section_files[0].bytes = Bytes(50, 0x5A);
    CHECK(Merge(pack, {s}, r, err));
    CHECK(PackSection(r.out, 1, now) && now.size() == 50 && now[0] == 0x5A);
    Bytes sec0, sec0n;
    CHECK(PackSection(pack, 0, sec0) && PackSection(r.out, 0, sec0n) && sec0 == sec0n);
    CHECK(Merge(pack, {PatchSource("c", "e 9 file x.bin\n")}, r, err));
    CHECK(r.out == pack);
  }
}

int main(int argc, char** argv) {
  std::setvbuf(stdout, nullptr, _IONBF, 0);
  // --apply <in> <out> <key> <text> [<key> <text>...]: for cross-checks with ff12text.py.
  if (argc >= 4 && std::string(argv[1]) == "--apply") {
    Bytes d, out;
    std::string err;
    Replacements rep;
    for (int i = 4; i + 1 < argc; i += 2) rep[argv[i]] = argv[i + 1];
    if (!ReadFile(argv[2], d) || !Rebuild(d, rep, out, err)) return std::printf("apply: %s\n", err.c_str()), 1;
    std::ofstream(argv[3], std::ios::binary).write(reinterpret_cast<const char*>(out.data()), out.size());
    return 0;
  }
  // --mods <mods root> <FFXII_TZA.vbf>: the text merge report for a mods folder.
  if (argc == 4 && std::string(argv[1]) == "--mods") {
    ffxii::vbf::Archive arc;
    std::string err;
    if (!arc.Open(argv[3], err)) return std::printf("%s\n", err.c_str()), 1;
    const ffxii::mods::Index ix = ffxii::mods::Build(argv[2]);
    const ffxii::text::ModTextMerges m = ffxii::text::MergeModText(ix, arc);
    std::printf("%s%s%zu merged files, %zu problems\n", ix.Report().c_str(), m.report.c_str(), m.files.size(),
                m.problems);
    return m.problems ? 1 : 0;
  }
  Synthetic();
  Merging();
  KeyedLists();
  ResourceIds();
  SectionsAndRemovals();
  AddedStrings();
  int files = 0, texts = 0, units = 0, records = 0, tables = 0;
  for (int i = 1; i < argc; ++i) {
    Bytes d;
    if (!ReadFile(argv[i], d)) {
      std::printf("cannot read %s\n", argv[i]);
      ++g_fail;
      continue;
    }
    ++files;
    const Kind k = Detect(d);
    if (k == Kind::kNone) continue;
    ++texts;
    std::string err;
    Bytes out;
    if (!Rebuild(d, {}, out, err) || out != d) {
      std::printf("FAIL identity %s (%s): %s size %zu -> %zu\n", argv[i], KindName(k), err.c_str(), d.size(),
                  out.size());
      ++g_fail;
      continue;
    }
    std::map<std::string, Bytes> u;
    if (!Units(d, u, err)) {
      std::printf("FAIL units %s: %s\n", argv[i], err.c_str());
      ++g_fail;
      continue;
    }
    units += int(u.size());
    // Record lists: writing a table back changes nothing; a longer list keeps
    // every other table and unit.
    bool lists_ok = true;
    for (const auto& [prefix, t] : Tables(d)) {
      std::vector<Bytes> more = t.records;
      more.push_back(t.records.front());
      Bytes longer, shorter;
      std::map<std::string, Bytes> v;
      lists_ok = SetRecords(d, prefix, t.records, out, err) && out == d &&
                 SetRecords(d, prefix, more, longer, err) && Tables(longer)[prefix].records == more &&
                 Units(longer, v, err) && v.size() == u.size() + 1 &&
                 SetRecords(longer, prefix, t.records, shorter, err) && Tables(shorter)[prefix].records == t.records;
      for (const auto& [key, raw] : u) lists_ok = lists_ok && v[key] == raw;
      ++tables;
      if (!lists_ok) {
        std::printf("FAIL record list %s [%s]: %s\n", argv[i], prefix.c_str(), err.c_str());
        ++g_fail;
        break;
      }
    }
    // Records: invert the first byte of the first and last record in place.
    std::vector<std::string> recs, texts;
    for (const auto& kv : u) (IsRecord(kv.first) ? recs : texts).push_back(kv.first);
    records += int(recs.size());
    if (!recs.empty()) {
      RawUnits ch;
      for (const auto& key : {recs.front(), recs.back()}) {
        ch[key] = u[key];
        ch[key][0] ^= 0xFF;
      }
      std::map<std::string, Bytes> v;
      if (!RebuildRaw(d, ch, out, err) || out.size() != d.size() || !Units(out, v, err) || v.size() != u.size()) {
        std::printf("FAIL record edit %s: %s\n", argv[i], err.c_str());
        ++g_fail;
        continue;
      }
      for (const auto& [key, raw] : u)
        if (v[key] != (ch.count(key) ? ch[key] : raw)) {
          std::printf("FAIL record edit %s: unit %s\n", argv[i], key.c_str());
          ++g_fail;
          break;
        }
    }
    if (texts.empty()) continue;
    // Replace the first and the last text unit with longer text.
    const std::string a = texts.front(), z = texts.back();
    if (!Rebuild(d, {{a, "Mod text A"}, {z, "Longer mod text Z, 123"}}, out, err)) {
      std::printf("FAIL edit %s [%s]: %s\n", argv[i], a.c_str(), err.c_str());
      ++g_fail;
      continue;
    }
    std::map<std::string, Bytes> v;
    if (!Units(out, v, err) || v.size() != u.size()) {
      std::printf("FAIL edit units %s: %zu -> %zu\n", argv[i], u.size(), v.size());
      ++g_fail;
      continue;
    }
    for (const auto& [key, raw] : u) {
      if (key == a || key == z) continue;
      if (v[key] != raw) {
        std::printf("FAIL edit %s: unit %s changed\n", argv[i], key.c_str());
        ++g_fail;
        break;
      }
    }
    if (Detect(out) != k) {
      std::printf("FAIL edit %s: kind changed\n", argv[i]);
      ++g_fail;
    }
  }
  std::printf("%d files, %d text files, %d units (%d records), %d record tables, %d failures\n", files, texts, units,
              records, tables, g_fail);
  return g_fail ? 1 : 0;
}
