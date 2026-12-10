// Standalone test for the XXH64 in texture-override.patch (copied verbatim) vs an
// independent one-shot implementation written from the spec, plus known vectors.
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>
namespace {
constexpr uint64_t kP1 = 0x9E3779B185EBCA87ULL, kP2 = 0xC2B2AE3D27D4EB4FULL,
                   kP3 = 0x165667B19E3779F9ULL, kP4 = 0x85EBCA77C2B2AE63ULL,
                   kP5 = 0x27D4EB2F165667C5ULL;
inline uint64_t Rotl(uint64_t x, int r) { return (x << r) | (x >> (64 - r)); }
inline uint64_t Load64(const uint8_t* p) { uint64_t v; std::memcpy(&v, p, 8); return v; }
inline uint32_t Load32(const uint8_t* p) { uint32_t v; std::memcpy(&v, p, 4); return v; }
inline uint64_t Round(uint64_t acc, uint64_t in) { return Rotl(acc + in * kP2, 31) * kP1; }
inline uint64_t Merge(uint64_t acc, uint64_t v) { return (acc ^ Round(0, v)) * kP1 + kP4; }

struct Xxh64 {
  uint64_t v[4];
  uint64_t seed, total = 0;
  uint8_t buf[32];
  size_t n = 0;
  explicit Xxh64(uint64_t s = 0) : seed(s) {
    v[0] = s + kP1 + kP2; v[1] = s + kP2; v[2] = s; v[3] = s - kP1;
  }
  void Block(const uint8_t* p) { for (int i = 0; i < 4; ++i) v[i] = Round(v[i], Load64(p + 8 * i)); }
  void Update(const void* data, size_t len) {
    const uint8_t* p = static_cast<const uint8_t*>(data);
    total += len;
    if (n) {
      const size_t take = std::min(len, 32 - n);
      std::memcpy(buf + n, p, take);
      n += take; p += take; len -= take;
      if (n < 32) return;
      Block(buf);
      n = 0;
    }
    for (; len >= 32; p += 32, len -= 32) Block(p);
    if (len) { std::memcpy(buf, p, len); n = len; }
  }
  uint64_t Digest() const {
    uint64_t h;
    if (total >= 32) {
      h = Rotl(v[0], 1) + Rotl(v[1], 7) + Rotl(v[2], 12) + Rotl(v[3], 18);
      for (int i = 0; i < 4; ++i) h = Merge(h, v[i]);
    } else {
      h = seed + kP5;
    }
    h += total;
    const uint8_t* p = buf;
    size_t len = n;
    for (; len >= 8; p += 8, len -= 8) h = Rotl(h ^ Round(0, Load64(p)), 27) * kP1 + kP4;
    if (len >= 4) { h = Rotl(h ^ (uint64_t(Load32(p)) * kP1), 23) * kP2 + kP3; p += 4; len -= 4; }
    for (; len; ++p, --len) h = Rotl(h ^ (uint64_t(*p) * kP5), 11) * kP1;
    h ^= h >> 33; h *= kP2; h ^= h >> 29; h *= kP3; h ^= h >> 32;
    return h;
  }
};
}  // namespace

// Independent one-shot reference (spec form, different structure).
static uint64_t rotl(uint64_t x, unsigned r) { return (x << r) | (x >> (64 - r)); }
static uint64_t rd64(const uint8_t* p) { uint64_t v = 0; for (int i = 7; i >= 0; --i) v = (v << 8) | p[i]; return v; }
static uint64_t rd32(const uint8_t* p) { uint64_t v = 0; for (int i = 3; i >= 0; --i) v = (v << 8) | p[i]; return v; }
static const uint64_t P1 = 11400714785074694791ULL, P2 = 14029467366897019727ULL, P3 = 1609587929392839161ULL,
                      P4 = 9650029242287828579ULL, P5 = 2870177450012600261ULL;
static uint64_t rnd(uint64_t a, uint64_t i) { a += i * P2; a = rotl(a, 31); return a * P1; }
static uint64_t ref(const uint8_t* p, size_t len, uint64_t seed) {
  const uint8_t* end = p + len; uint64_t h;
  if (len >= 32) {
    uint64_t a1 = seed + P1 + P2, a2 = seed + P2, a3 = seed, a4 = seed - P1;
    const uint8_t* lim = end - 32;
    do { a1 = rnd(a1, rd64(p)); a2 = rnd(a2, rd64(p + 8)); a3 = rnd(a3, rd64(p + 16)); a4 = rnd(a4, rd64(p + 24)); p += 32; } while (p <= lim);
    h = rotl(a1, 1) + rotl(a2, 7) + rotl(a3, 12) + rotl(a4, 18);
    uint64_t a[4] = {a1, a2, a3, a4};
    for (uint64_t x : a) { h ^= rnd(0, x); h = h * P1 + P4; }
  } else h = seed + P5;
  h += len;
  while (p + 8 <= end) { h ^= rnd(0, rd64(p)); h = rotl(h, 27) * P1 + P4; p += 8; }
  if (p + 4 <= end) { h ^= rd32(p) * P1; h = rotl(h, 23) * P2 + P3; p += 4; }
  while (p < end) { h ^= *p++ * P5; h = rotl(h, 11) * P1; }
  h ^= h >> 33; h *= P2; h ^= h >> 29; h *= P3; h ^= h >> 32; return h;
}

static int fails = 0;
static void check(const char* name, uint64_t got, uint64_t want) {
  if (got != want) { ++fails; std::printf("FAIL %s got %016llX want %016llX\n", name, (unsigned long long)got, (unsigned long long)want); }
  else std::printf("ok   %s %016llX\n", name, (unsigned long long)got);
}
static uint64_t patch(const void* d, size_t n, uint64_t seed, size_t chunk) {
  Xxh64 x(seed); const uint8_t* p = (const uint8_t*)d;
  if (!chunk) chunk = n ? n : 1;
  for (size_t o = 0; o < n; o += chunk) x.Update(p + o, std::min(chunk, n - o));
  return x.Digest();
}
int main() {
  // Published vectors
  check("empty seed0", patch("", 0, 0, 0), 0xEF46DB3751D8E999ULL);
  check("empty seed PRIME32", patch("", 0, 2654435761ULL, 0), 0xAC75FDA2929B17EFULL);
  check("a", patch("a", 1, 0, 0), 0xD24EC4F1A98C6E5BULL);
  check("abc", patch("abc", 3, 0, 0), 0x44BC2CF5AD770999ULL);
  // Cross-check against independent spec implementation: every length 0..300 (covers
  // all 1-31 tails incl. 8/4/1 combos, 32+ block path), several seeds, several chunkings.
  std::vector<uint8_t> buf(300);
  uint32_t s = 12345; for (auto& b : buf) { s = s * 1664525u + 1013904223u; b = uint8_t(s >> 24); }
  const uint64_t seeds[] = {0, 1, 2654435761ULL, 0xFFFFFFFFFFFFFFFFULL};
  const size_t chunks[] = {0, 1, 3, 7, 8, 31, 32, 33, 100};
  int cmp = 0, bad = 0;
  for (uint64_t sd : seeds) for (size_t n = 0; n <= buf.size(); ++n) {
    uint64_t want = ref(buf.data(), n, sd);
    for (size_t c : chunks) { ++cmp; if (patch(buf.data(), n, sd, c) != want) { if (++bad < 10) std::printf("MISMATCH len=%zu seed=%llX chunk=%zu\n", n, (unsigned long long)sd, c); } }
  }
  std::printf("%d comparisons, %d mismatches\n", cmp, bad);
  fails += bad;
  std::printf(fails ? "FAIL\n" : "PASS\n");
  return fails ? 1 : 0;
}
