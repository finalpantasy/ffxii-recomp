// Host test for src/section_container.h and section files in src/mod_index:
// synthetic .ard and offset-table packs, replacement sizes, slots, alignment,
// empty-slot refusal and per-section rank resolution.
#include "../src/section_container.h"
#include "../src/mod_index.h"

#include <cstdio>
#include <filesystem>
#include <fstream>
#include <string>

namespace fs = std::filesystem;
using namespace ffxii::text;
using ffxii::text::Bytes;

static int g_fail = 0;
#define CHECK(x)                                                                 \
  do {                                                                           \
    if (!(x)) {                                                                  \
      std::fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, #x); \
      g_fail++;                                                                  \
    }                                                                            \
  } while (0)

static uint32_t U32(const Bytes& d, size_t at) { return slot_detail::Get(d, at); }

static Bytes Fill(size_t n, uint8_t v) { return Bytes(n, v); }

// Each section's bytes are its own fill value so moves are visible.
static Bytes MakeArd() {
  Bytes d(0xA0, 0);
  std::memcpy(d.data(), "FF12AR03", 8);
  slot_detail::Put(d, 0x08, 0);            // section 0: empty
  slot_detail::Put(d, 0x0C, 0x90);         // section 1: tail
  slot_detail::Put(d, 0x10, 0x30);         // section 2
  slot_detail::Put(d, 0x14, 0x50);         // section 3
  slot_detail::Put(d, 0x18, 0x70);         // section 4
  slot_detail::Put(d, 0x1C, 0xFFFFFFFFu);  // section 5: empty
  for (size_t i = 0x30; i < 0x50; ++i) d[i] = 0x22;
  for (size_t i = 0x50; i < 0x70; ++i) d[i] = 0x33;
  for (size_t i = 0x70; i < 0x90; ++i) d[i] = 0x44;
  for (size_t i = 0x90; i < 0xA0; ++i) d[i] = 0x11;
  return d;
}

static Bytes MakePack() {
  const uint32_t slots[8] = {0x20, 0x40, 0xFFFFFFFFu, 0xC0, 0x140, 0x1C0, 0x240, 0x2C0};
  Bytes d(0x340, 0);
  for (size_t i = 0; i < 8; ++i) slot_detail::Put(d, 4 * i, slots[i]);
  for (size_t i = 0x20; i < 0x340; ++i) d[i] = uint8_t(0xA0 + i / 0x80);
  return d;
}

static bool AllAre(const Bytes& d, size_t from, size_t to, uint8_t v) {
  for (size_t i = from; i < to; ++i)
    if (d[i] != v) return false;
  return true;
}

static void Ard() {
  const Bytes d = MakeArd();
  CHECK(SectionContainerKind(d) && std::string(SectionContainerKind(d)) == "ard");
  std::string err;
  Bytes out;
  // Bigger: 0x25 bytes pad to 0x30 (delta +0x10).
  CHECK(ApplySectionFiles(d, {{3, Fill(0x25, 0xEE)}}, out, err));
  CHECK(out.size() == 0xB0);
  CHECK(U32(out, 0x08) == 0 && U32(out, 0x10) == 0x30 && U32(out, 0x14) == 0x50);
  CHECK(U32(out, 0x18) == 0x80 && U32(out, 0x0C) == 0xA0 && U32(out, 0x1C) == 0xFFFFFFFFu);
  CHECK(AllAre(out, 0x50, 0x75, 0xEE) && AllAre(out, 0x75, 0x80, 0));
  CHECK(AllAre(out, 0x80, 0xA0, 0x44) && AllAre(out, 0xA0, 0xB0, 0x11) && AllAre(out, 0x30, 0x50, 0x22));
  CHECK(U32(out, 0x18) % 0x10 == 0 && U32(out, 0x0C) % 0x10 == 0);
  // Smaller: 5 bytes pad to 0x10 (delta -0x10).
  CHECK(ApplySectionFiles(d, {{3, Fill(5, 0xEE)}}, out, err));
  CHECK(out.size() == 0x90 && U32(out, 0x18) == 0x60 && U32(out, 0x0C) == 0x80 && U32(out, 0x10) == 0x30);
  CHECK(AllAre(out, 0x50, 0x55, 0xEE) && AllAre(out, 0x55, 0x60, 0) && AllAre(out, 0x60, 0x80, 0x44));
  // Two sections at once, ascending, on the current buffer.
  CHECK(ApplySectionFiles(d, {{2, Fill(0x40, 0x55)}, {4, Fill(1, 0x66)}}, out, err));
  CHECK(U32(out, 0x14) == 0x70 && U32(out, 0x18) == 0x90 && U32(out, 0x0C) == 0xA0 && out.size() == 0xB0);
  CHECK(AllAre(out, 0x30, 0x70, 0x55) && AllAre(out, 0x70, 0x90, 0x33) && out[0x90] == 0x66);
  // Empty slots and slots past the table are refused, all or nothing.
  for (int n : {0, 5, 6, 10}) {
    out = {1};
    err.clear();
    CHECK(!ApplySectionFiles(d, {{2, Fill(4, 1)}, {n, Fill(4, 1)}}, out, err));
    CHECK(out == Bytes{1} && !err.empty());
  }
  // Same size gives the same layout.
  CHECK(ApplySectionFiles(d, {{4, Fill(0x20, 0x44)}}, out, err) && out == d);
}

static void Pack() {
  const Bytes d = MakePack();
  CHECK(SectionContainerKind(d) && std::string(SectionContainerKind(d)) == "pack");
  std::string err;
  Bytes out;
  // Smaller: 0x10 bytes in a 0x80 section pad to 0x40 (delta -0x40).
  CHECK(ApplySectionFiles(d, {{1, Fill(0x10, 0xEE)}}, out, err));
  CHECK(out.size() == 0x300 && U32(out, 0) == 0x20 && U32(out, 4) == 0x40 && U32(out, 8) == 0xFFFFFFFFu);
  CHECK(U32(out, 12) == 0x80 && U32(out, 16) == 0x100 && U32(out, 28) == 0x280);
  CHECK(AllAre(out, 0x40, 0x50, 0xEE) && AllAre(out, 0x50, 0x80, 0));
  // Bigger: 0x81 bytes pad to 0xC0 (delta +0x40).
  CHECK(ApplySectionFiles(d, {{3, Fill(0x81, 0xEE)}}, out, err));
  CHECK(out.size() == 0x380 && U32(out, 12) == 0xC0 && U32(out, 16) == 0x180 && U32(out, 28) == 0x300);
  for (size_t s = 0; s < 0x20; s += 4) CHECK(U32(out, s) == 0xFFFFFFFFu || U32(out, s) % 0x40 == 0 || s == 0);
  CHECK(AllAre(out, 0xC0, 0x141, 0xEE) && AllAre(out, 0x141, 0x180, 0));
  // The table-size slot (section 0) stays; its section can be replaced.
  CHECK(ApplySectionFiles(d, {{0, Fill(0x30, 0xEE)}}, out, err) && U32(out, 0) == 0x20 && U32(out, 4) == 0x80);
  CHECK(!ApplySectionFiles(d, {{2, Fill(4, 1)}}, out, err));  // 0xFFFFFFFF
  CHECK(!ApplySectionFiles(d, {{8, Fill(4, 1)}}, out, err));  // past the table
  // Unknown containers.
  CHECK(!SectionContainerKind(Bytes(64, 0x7F)));
  CHECK(!ApplySectionFiles(Bytes(64, 0x7F), {{0, Fill(4, 1)}}, out, err) && err.find("unknown container") == 0);
}

static void Paths() {
  std::string c;
  int n = -1;
  CHECK(ParseSectionPath("a/b/gol_a.ard.dir/section_004.bin", c, n) && c == "a/b/gol_a.ard" && n == 4);
  CHECK(ParseSectionPath("x.bin.dir/section_12", c, n) && c == "x.bin" && n == 12);
  CHECK(!ParseSectionPath("a/b.dir/sect_004.bin", c, n));
  CHECK(!ParseSectionPath("a/b.dir/section_.bin", c, n));
  CHECK(!ParseSectionPath("a/b.dir/section_4x.bin", c, n));
  CHECK(!ParseSectionPath("a/b/section_004.bin", c, n));
}

static void Put(const fs::path& p, const std::string& s) {
  fs::create_directories(p.parent_path());
  std::ofstream(p, std::ios::binary) << s;
}

static void Ranks() {
  using namespace ffxii::mods;
  const fs::path root = fs::temp_directory_path() / "ffxii_section_container_test";
  fs::remove_all(root);
  const std::string ard = "ps2data/x/gol_a.ard";
  Put(root / "a/mod.ini", "id = a\npriority = 10\n");
  Put(root / "a/files" / (ard + ".dir/section_004.bin"), "A4");
  Put(root / "a/files" / (ard + ".dir/section_002.bin"), "A2");
  Put(root / "b/mod.ini", "id = b\npriority = 5\n");
  Put(root / "b/files" / (ard + ".dir/Section_4.bin"), "B4");
  Put(root / "b/files" / ard, "whole");
  Put(root / "b/files" / (ard + ".dir/section_001.bin.dir/section_000.bin"), "nested");
  Put(root / "other.bin.dir/section_007.bin", "L7");
  const Index ix = Build(root.string());
  auto name = [&](const Entry& e) { return ix.mods[e.mod].id; };
  CHECK(ix.sections.count(ard) && ix.sections.at(ard).size() == 2);
  const auto& s4 = ix.sections.at(ard).at(4);
  CHECK(s4.size() == 2 && name(s4[0]) == "a" && name(s4[1]) == "b");
  CHECK(ix.sections.at(ard).at(2).size() == 1);
  CHECK(ix.sections.count("other.bin") && ix.sections.at("other.bin").at(7).size() == 1);
  // Section paths are not files; the whole copy is, and the container gets a copies entry.
  CHECK(!ix.Find(ard + ".dir/section_004.bin"));
  CHECK(ix.Find(ard) && name(*ix.Find(ard)) == "b");
  CHECK(ix.copies.count(ard) && ix.copies.at(ard).size() == 1 && name(ix.copies.at(ard)[0]) == "b");
  CHECK(ix.copies.count("other.bin") && ix.copies.at("other.bin").empty());
  bool conflict = false, nested = false;
  for (const auto& c : ix.conflicts)
    if (c.path == ard + ".dir/section_004" && c.winner == "a" && c.losers.size() == 1 && c.losers[0] == "b")
      conflict = true;
  for (const auto& e : ix.errors)
    if (e.find("nested .dir") != std::string::npos) nested = true;
  CHECK(conflict && nested);
  CHECK(ix.Report().find("sections " + ard) != std::string::npos);
  fs::remove_all(root);
}

int main() {
  Ard();
  Pack();
  Paths();
  Ranks();
  if (g_fail) return std::printf("%d failed\n", g_fail), 1;
  std::printf("section_container_test: ok\n");
  return 0;
}
