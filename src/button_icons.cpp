// Controller button pictures: the game's Xbox set, PlayStation or Nintendo.
//
// The button pictures are one 512x256 sheet of 8-bit palette indices, texture 0 of
// ps2data/image/ff12/myoshiok/<lang>/packfiles/texpack_ys.bin (TIM2 at file 0x40, its eXt
// sprite table at 0xC0, 8 bytes per sprite: u16 x, u16 y, u8 w, u16 h << 4, u8 tint; pixels at
// 0x200). The game keeps the file in memory ([0x208F598] -> file + 0x40) and reads the sprite
// table every time it draws a prompt, so switching sets only rewrites table entries and works at
// once. The sheet already holds both the Xbox pictures (sprites 10-19, 24, 25) and the PS4 ones
// (face buttons 0-3, L/R boxes 33/34, digits 20/21, L3/R3, TOUCH PAD, OPTIONS). The pictures
// the PlayStation and Nintendo sets need but the sheet lacks (L1, L2, ZL, -, ...) are built from
// its own pieces, by nearest copies of index pixels into unused parts of the sheet, when the file
// is read (before the game uploads it). The game squeezes a sprite into the box of the picture it
// replaces, so each built picture keeps about the shape of the Xbox one.
//
// The file has 16 palettes of 256 colors (CSM1 order: entries 8-15 and 16-23 of every 32 swap).
// The PC game draws the sheet with palette 15, made for the Xbox pictures; the PlayStation
// pictures were made for palette 0, where indices run from dark to light, so on PC they came out
// in the wrong colors (a red triangle, a green cross). Pictures are built in palette 0's indices
// (the glyph overlays compare index values as brightness), and then every PlayStation piece and
// built picture is moved to the palette-15 index of the nearest color.
#include "button_icons.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

#include "guest_types.h"
#include "hook_registry.h"
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace ffxii::button_icons {
namespace {

constexpr uint64_t kSheetPtr = 0x208F598;  // -> the sheet file + 0x40
constexpr uint32_t kTim = 0x40, kEntries = 0xC0, kPixels = 0x200, kPixelsEnd = kPixels + 512 * 256;
constexpr uint32_t kClut = kPixelsEnd, kClutEnd = kClut + 16 * 1024;
constexpr int kStride = 512;

std::atomic<int> g_set{kXbox};
std::atomic<uint64_t> g_painted{0};  // guest address of the file buffer that holds our pictures
std::atomic<uint64_t> g_sheet{0};    // guest address of the last retail sheet the game read

struct Rect {
  int x, y, w, h;
};

// The retail sprite entries this code relies on (checked before anything is changed).
struct Known {
  int id;
  uint8_t bytes[8];
};
constexpr Known kKnown[] = {
    {0, {0x7a, 0x00, 0x64, 0x00, 0x1c, 0xc0, 0x01, 0x0b}},   // square
    {1, {0x30, 0x00, 0x02, 0x00, 0x18, 0x80, 0x01, 0x01}},   // circle
    {2, {0x00, 0x00, 0x62, 0x00, 0x1e, 0xe0, 0x01, 0x02}},   // cross
    {3, {0x96, 0x00, 0x4a, 0x00, 0x1a, 0x80, 0x01, 0x0c}},   // triangle
    {4, {0x5c, 0x00, 0x64, 0x00, 0x1c, 0xc0, 0x01, 0x08}},   // +
    {10, {0x02, 0x01, 0x02, 0x00, 0x26, 0x80, 0x02, 0x00}},  // A
    {11, {0x2a, 0x01, 0x02, 0x00, 0x26, 0x80, 0x02, 0x00}},  // B
    {12, {0x52, 0x01, 0x02, 0x00, 0x26, 0x80, 0x02, 0x00}},  // X
    {13, {0x7a, 0x01, 0x02, 0x00, 0x26, 0x80, 0x02, 0x00}},  // Y
    {14, {0x02, 0x01, 0x2b, 0x00, 0x30, 0xf0, 0x01, 0x00}},  // LB
    {15, {0x36, 0x01, 0x2b, 0x00, 0x30, 0xf0, 0x01, 0x00}},  // RB
    {16, {0x0b, 0x01, 0x4c, 0x00, 0x1e, 0x10, 0x03, 0x00}},  // LT
    {17, {0x3e, 0x01, 0x4c, 0x00, 0x1e, 0x10, 0x03, 0x00}},  // RT
    {18, {0x72, 0x01, 0x2b, 0x00, 0x2b, 0x70, 0x02, 0x00}},  // BACK
    {19, {0xa4, 0x01, 0x2b, 0x00, 0x2b, 0x70, 0x02, 0x00}},  // START
    {20, {0x98, 0x00, 0x64, 0x00, 0x14, 0x80, 0x01, 0x08}},  // digit 1
    {21, {0x46, 0x00, 0x66, 0x00, 0x14, 0x80, 0x01, 0x08}},  // digit 2
    {22, {0x64, 0x00, 0xbb, 0x00, 0x14, 0x80, 0x01, 0x00}},  // small L
    {23, {0x7a, 0x00, 0xbb, 0x00, 0x14, 0x80, 0x01, 0x00}},  // small R
    {24, {0x08, 0x01, 0x8b, 0x00, 0x20, 0x70, 0x02, 0x00}},  // LS
    {25, {0x08, 0x01, 0xb7, 0x00, 0x20, 0x70, 0x02, 0x00}},  // RS
    {28, {0xb6, 0x00, 0x8c, 0x00, 0x48, 0x60, 0x03, 0x0d}},  // OPTIONS
    {29, {0x0b, 0x00, 0x8a, 0x00, 0x4e, 0x00, 0x03, 0x0d}},  // TOUCH PAD
    {31, {0x2f, 0x00, 0xbc, 0x00, 0x1e, 0x80, 0x01, 0x00}},  // L3
    {32, {0x2f, 0x00, 0xd6, 0x00, 0x1e, 0x80, 0x01, 0x00}},  // R3
    {33, {0x28, 0x00, 0x3c, 0x00, 0x32, 0x20, 0x02, 0x09}},  // L box
    {34, {0x5c, 0x00, 0x3c, 0x00, 0x32, 0x20, 0x02, 0x09}},  // R box
};
constexpr int kSwitched[] = {10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 24, 25};

// Source pieces (sheet pixels).
constexpr Rect kDigit1{152, 100, 20, 24}, kDigit2{70, 102, 20, 24}, kSmallL{100, 187, 20, 24},
    kSmallR{122, 187, 20, 24}, kLBox{40, 60, 50, 34}, kRBox{92, 60, 50, 34}, kL3{47, 188, 30, 24},
    kR3{47, 214, 30, 24}, kTouch{11, 138, 78, 48}, kOptions{182, 140, 72, 54};

// Built pictures, in sheet space no retail sprite uses (checked to be all zero first).
enum Built { kL1, kR1, kL2, kR2, kZL, kZR, kTouchPad, kOpts, kL3Pad, kR3Pad, kMinus, kNL, kNR, kBuiltCount };
constexpr Rect kAt[kBuiltCount] = {
    {304, 130, 50, 34}, {356, 130, 50, 34}, {408, 130, 30, 49}, {440, 130, 30, 49}, {472, 130, 30, 49},
    {458, 182, 30, 49}, {304, 182, 78, 71}, {384, 182, 72, 65}, {416, 1, 30, 37},   {448, 1, 30, 37},
    {480, 4, 28, 28},   {362, 92, 48, 31},  {412, 92, 48, 31}};
// Tint byte of each built picture: the one of the piece it is made from.
constexpr uint8_t kTint[kBuiltCount] = {9, 9, 9, 9, 9, 9, 0x0d, 0x0d, 0, 0, 8, 9, 9};

// What each set shows in place of sprites 10-19, 24, 25: >= 0 a retail sprite, < 0 a built one.
constexpr int B(Built b) { return -1 - int(b); }
constexpr int kMap[kSetCount][12] = {
    {10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 24, 25},
    // A B X Y -> cross circle square triangle; LB RB LT RT -> L1 R1 L2 R2; BACK START -> TOUCH PAD OPTIONS.
    {2, 1, 0, 3, B(kL1), B(kR1), B(kL2), B(kR2), B(kTouchPad), B(kOpts), B(kL3Pad), B(kR3Pad)},
    // The labels Nintendo prints in the same places: B A Y X, L R ZL ZR, - +.
    {11, 10, 13, 12, B(kNL), B(kNR), B(kZL), B(kZR), B(kMinus), 4, 24, 25},
};

uint8_t* G(uint64_t va) { return recomp::g_guest_base + va; }

struct Sheet {
  uint8_t* file;  // file start
  uint8_t& at(int x, int y) const { return file[kPixels + y * kStride + x]; }
  uint8_t* entry(int id) const { return file + kEntries + 8 * id; }
};

bool Retail(const Sheet& s) {
  if (std::memcmp(s.file + kTim, "TIM2", 4) != 0 || std::memcmp(s.file + 0x80, "eXt", 3) != 0) return false;
  for (const Known& k : kKnown)
    if (std::memcmp(s.entry(k.id), k.bytes, 8) != 0) return false;
  return true;
}

const uint8_t* KnownBytes(int id) {
  for (const Known& k : kKnown)
    if (k.id == id) return k.bytes;
  return nullptr;
}

// --- Building pictures ---------------------------------------------------------

void Clear(const Sheet& s, const Rect& r) {
  for (int y = 0; y < r.h; y++) std::memset(&s.at(r.x, r.y + y), 0, size_t(r.w));
}

// Copies `src` to (dx, dy). Over: only glyph pixels bright enough to be the letter or its dark
// rim (the faint outer glow stays out, so a glyph on a box does not get a dark halo).
void Copy(const Sheet& s, const Rect& src, int dx, int dy, bool over = false) {
  for (int y = 0; y < src.h; y++)
    for (int x = 0; x < src.w; x++) {
      const uint8_t v = s.at(src.x + x, src.y + y);
      if (!over || v >= 0x12) s.at(dx + x, dy + y) = v;
    }
}

// The letter part of a glyph (index >= 0x80), relative to the rect.
Rect Core(const Sheet& s, const Rect& r) {
  int x0 = r.w, y0 = r.h, x1 = -1, y1 = -1;
  for (int y = 0; y < r.h; y++)
    for (int x = 0; x < r.w; x++)
      if (s.at(r.x + x, r.y + y) >= 0x80) x0 = std::min(x0, x), x1 = std::max(x1, x), y0 = std::min(y0, y), y1 = std::max(y1, y);
  return x1 < 0 ? Rect{0, 0, r.w, r.h} : Rect{x0, y0, x1 - x0 + 1, y1 - y0 + 1};
}

// Places glyph `g` with its letter centered on (cx, top..): cx is the letter's center column,
// top its first row, both relative to `cell`.
void Place(const Sheet& s, const Rect& g, const Rect& cell, int cx, int top) {
  const Rect c = Core(s, g);
  Copy(s, g, cell.x + cx - (c.x + c.w / 2), cell.y + top - c.y, true);
}

// An empty box of any size, cut from the PS4 L box: 7 columns of left edge, 14 of right edge
// (border and shadow), 6 rows of top, 12 of bottom; the rest repeats column 30 (right of the "L")
// and stretches rows 6-21.
void Box(const Sheet& s, const Rect& d) {
  constexpr int L = 7, R = 14, T = 6, Bm = 12, kMidCol = 30, kMidTop = 6, kMidRows = 16;
  for (int y = 0; y < d.h; y++) {
    const int sy = y < T ? y : y >= d.h - Bm ? kLBox.h - (d.h - y) : kMidTop + (y - T) * kMidRows / std::max(1, d.h - T - Bm);
    for (int x = 0; x < d.w; x++) {
      const int sx = x < L ? x : x >= d.w - R ? kLBox.w - (d.w - x) : kMidCol;
      s.at(d.x + x, d.y + y) = s.at(kLBox.x + sx, kLBox.y + sy);
    }
  }
}

// A drawn glyph in the sheet's style: white letter, dark rim fading out. `in(x, y)` says which
// pixels of a w x h cell are letter.
template <class F>
void Draw(const Sheet& s, int dx, int dy, int w, int h, F in, bool over) {
  static constexpr uint8_t kRim[] = {0xFE, 0x29, 0x17, 0x0B, 0x04};
  for (int y = 0; y < h; y++)
    for (int x = 0; x < w; x++) {
      int d = 5;
      for (int oy = -4; oy <= 4; oy++)
        for (int ox = -4; ox <= 4; ox++) {
          const int k = std::max(std::abs(ox), std::abs(oy));
          if (k < d && x + ox >= 0 && y + oy >= 0 && x + ox < w && y + oy < h && in(x + ox, y + oy)) d = k;
        }
      if (d > 4) continue;
      const uint8_t v = kRim[d];
      if (!over || v >= 0x12) s.at(dx + x, dy + y) = v;
    }
}

// A "Z" of the same size as the sheet's letters (12 x 16 letter in a 20 x 24 glyph).
bool ZPixel(int x, int y) {
  if (x < 4 || x > 15 || y < 4 || y > 19) return false;
  if (y <= 6 || y >= 17) return true;
  const float xc = 14.0f - float(y - 4) * 9.0f / 15.0f;
  return std::fabs(float(x) - xc) < 2.0f;
}

// Box with one letter on top of another (L over 2, Z over L): the PS4 and Switch triggers in
// the Xbox trigger's tall shape.
void Stacked(const Sheet& s, const Rect& cell, const Rect* top_glyph, bool z_top, const Rect& bottom) {
  Box(s, cell);
  const int cx = (cell.w - 6) / 2, gap = 2;
  const Rect b = Core(s, bottom);
  const int letter_h = 16;
  const int total = letter_h + gap + b.h, first = std::max(4, (cell.h - 10 - total) / 2 + 2);
  if (z_top) {
    Draw(s, cell.x + cx - 10, cell.y + first - 4, 20, 24, ZPixel, true);
  } else {
    Place(s, *top_glyph, cell, cx, first);
  }
  Place(s, bottom, cell, cx, first + letter_h + gap);
}

// Color of palette `row`, entry `i`, premultiplied by its alpha (0-128).
void Color(const Sheet& s, int row, int i, int out[4]) {
  int r = i & 31;
  r = r >= 8 && r < 16 ? r + 8 : r >= 16 && r < 24 ? r - 8 : r;
  const uint8_t* c = s.file + kClut + row * 1024 + 4 * ((i & ~31) + r);
  for (int k = 0; k < 3; k++) out[k] = c[k] * c[3];
  out[3] = c[3] * 255;
}

// Moves the PlayStation pieces and the built pictures from palette 0 to palette 15.
void ToPalette15(const Sheet& s) {
  uint8_t map[256];
  for (int v = 0; v < 256; v++) {
    int want[4], best = 0;
    long long best_d = -1;
    Color(s, 0, v, want);
    for (int u = 0; u < 256; u++) {
      int got[4];
      Color(s, 15, u, got);
      long long d = 0;
      for (int k = 0; k < 4; k++) d += (long long)(want[k] - got[k]) * (want[k] - got[k]);
      if (best_d < 0 || d < best_d) best_d = d, best = u;
    }
    map[v] = uint8_t(best);
  }
  static bool done[256][512];
  std::memset(done, 0, sizeof done);
  auto remap = [&](const Rect& r) {
    for (int y = r.y; y < r.y + r.h; y++)
      for (int x = r.x; x < r.x + r.w; x++)
        if (!done[y][x]) done[y][x] = true, s.at(x, y) = map[s.at(x, y)];
  };
  for (int id : {0, 1, 2, 3, 4, 20, 21, 22, 23, 28, 29, 31, 32, 33, 34}) {
    const uint8_t* e = KnownBytes(id);
    remap(Rect{e[0] | e[1] << 8, e[2] | e[3] << 8, e[4], (e[5] | e[6] << 8) >> 4});
  }
  for (const Rect& r : kAt) remap(r);
}

// Builds every picture; false (sheet untouched) if the space they go to is not empty.
bool Build(const Sheet& s) {
  for (const Rect& r : kAt)
    for (int y = 0; y < r.h; y++)
      for (int x = 0; x < r.w; x++)
        if (s.at(r.x + x, r.y + y)) return false;
  // L1/R1: the PS4 L and R boxes have room on the right for the digit the PS4 version draws.
  const Rect boxes[2] = {kLBox, kRBox};
  for (int i = 0; i < 2; i++) {
    const Rect& cell = kAt[i == 0 ? kL1 : kR1];
    Copy(s, boxes[i], cell.x, cell.y);
    const Rect letter = Core(s, Rect{boxes[i].x, boxes[i].y, 22, boxes[i].h});
    Place(s, kDigit1, cell, 30, letter.y);
  }
  Stacked(s, kAt[kL2], &kSmallL, false, kDigit2);
  Stacked(s, kAt[kR2], &kSmallR, false, kDigit2);
  Stacked(s, kAt[kZL], nullptr, true, kSmallL);
  Stacked(s, kAt[kZR], nullptr, true, kSmallR);
  // Switch L and R: a box the shape of LB with the letter in the middle.
  Box(s, kAt[kNL]);
  Place(s, kSmallL, kAt[kNL], (kAt[kNL].w - 6) / 2, 6);
  Box(s, kAt[kNR]);
  Place(s, kSmallR, kAt[kNR], (kAt[kNR].w - 6) / 2, 6);
  // TOUCH PAD, OPTIONS, L3 and R3 padded to the Xbox pictures' shapes (L3/R3 at the bottom,
  // like the letters under the Xbox stick arrow).
  Copy(s, kTouch, kAt[kTouchPad].x, kAt[kTouchPad].y + (kAt[kTouchPad].h - kTouch.h) / 2);
  Copy(s, kOptions, kAt[kOpts].x, kAt[kOpts].y + (kAt[kOpts].h - kOptions.h) / 2);
  Copy(s, kL3, kAt[kL3Pad].x, kAt[kL3Pad].y + kAt[kL3Pad].h - kL3.h);
  Copy(s, kR3, kAt[kR3Pad].x, kAt[kR3Pad].y + kAt[kR3Pad].h - kR3.h);
  // Switch "-": the "+" glyph's bar, drawn.
  Draw(s, kAt[kMinus].x, kAt[kMinus].y, 28, 28, [](int x, int y) { return y >= 13 && y <= 14 && x >= 4 && x <= 23; },
       false);
  ToPalette15(s);
  return true;
}

// --- Switching -----------------------------------------------------------------

// Sprite entry k of kSwitched as `set` shows it.
void Entry(int set, int k, bool painted, uint8_t e[8]) {
  const int src = painted || kMap[set][k] >= 0 ? kMap[set][k] : kSwitched[k];
  if (src >= 0) {
    std::memcpy(e, KnownBytes(src), 8);
    return;
  }
  const Rect& r = kAt[-1 - src];
  const uint16_t hf = uint16_t(r.h << 4);
  e[0] = uint8_t(r.x), e[1] = uint8_t(r.x >> 8), e[2] = uint8_t(r.y), e[3] = uint8_t(r.y >> 8);
  e[4] = uint8_t(r.w), e[5] = uint8_t(hf), e[6] = uint8_t(hf >> 8), e[7] = kTint[-1 - src];
}

// Without the built pictures (another mod filled their space) the PlayStation
// pieces were never moved to palette 15, so every set shows the Xbox pictures.
void Write(const Sheet& s, int set, bool painted) {
  if (!painted) set = kXbox;
  for (int k = 0; k < 12; k++) Entry(set, k, painted, s.entry(kSwitched[k]));
}

// The sheet in memory, if the game has it and it is ours to change.
bool Resident(Sheet& s) {
  uint64_t p;
  std::memcpy(&p, G(kSheetPtr), 8);
  // Only the buffer the read hook checked: a pointer left over after the game
  // freed the file must not be written through.
  if (p < kTim + 0x10000 || p - kTim != g_sheet.load()) return false;
  s.file = G(p - kTim);
  return std::memcmp(s.file + kTim, "TIM2", 4) == 0;
}

recomp::GuestFn g_orig_read = nullptr;

// 0x215110(reader, dst, length) -> bytes: one read of an archive file. texpack_ys.bin is read
// whole, so the sheet and its palettes are complete in this buffer when the read returns.
void ReadHook(recomp::Ctx& c) {
  const auto* reader = guest::At<guest::VbfReader>(c.rcx);
  const uint64_t pos = reader->position, dst = c.rdx;
  g_orig_read(c);
  const uint64_t got = uint32_t(c.rax);
  if (pos != 0 || got < kClutEnd) return;
  Sheet s{G(dst)};
  if (!Retail(s)) return;
  g_sheet.store(dst);
  const bool built = Build(s);
  if (built) g_painted.store(dst);
  Write(s, g_set.load(), built);
  std::fprintf(stderr, "[button-icons] sheet at 0x%llX: %s, %s\n", (unsigned long long)dst,
               built ? "pictures built" : "no free space, Xbox pictures only",
               Name(g_set.load()));
}

}  // namespace

const char* Name(int set) {
  static const char* const kNames[] = {"xbox", "playstation", "nintendo"};
  return set >= 0 && set < kSetCount ? kNames[set] : "xbox";
}

int FromName(const char* name) {
  if (!name) return -1;
  const std::string n = name;
  for (int i = 0; i < kSetCount; i++)
    if (n == Name(i) || n == std::to_string(i)) return i;
  if (n == "ps" || n == "ps4" || n == "ps5") return kPlayStation;
  if (n == "switch") return kNintendo;
  return -1;
}

int Get() { return g_set.load(); }

void Set(int set) {
  if (set < 0 || set >= kSetCount) return;
  g_set.store(set);
  Sheet s{};
  if (!Resident(s)) return;
  const bool painted = g_painted.load() == uint64_t(s.file - recomp::g_guest_base);
  // Only a sheet whose entries are all still the retail ones or ours.
  for (int k = 0; k < 12; k++) {
    bool ok = false;
    for (int other = 0; other < kSetCount && !ok; other++) {
      uint8_t e[8];
      Entry(other, k, painted, e);
      ok = std::memcmp(e, s.entry(kSwitched[k]), 8) == 0;
    }
    if (!ok) return;
  }
  Write(s, set, painted);
  std::fprintf(stderr, "[button-icons] %s\n", Name(set));
}

void Install() {
  if (!hooks::Install(0x215110, ReadHook, &g_orig_read, "button_icons"))
    std::fprintf(stderr, "[button-icons] cannot hook the archive read; Xbox pictures only\n");
}

}  // namespace ffxii::button_icons
