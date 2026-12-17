// Host VP8 decode for the pre-rendered movies; see vp8_host.h.
//
// The exe bundles libvpx 1.6.0. The movie object (f_0067A480 open,
// f_0067A010 step, f_0067A9D0 close) holds a vpx_codec_ctx_t at +0x2A8 and
// uses only the public API:
//   0x16DEC0 vpx_codec_dec_init_ver(ctx, iface, cfg, flags, ver)
//   0x16DFE0 vpx_codec_decode(ctx, data, size, user_priv, deadline)
//   0x16E040 vpx_codec_get_frame(ctx, iter) -> vpx_image_t*
//   0x16DDD0 vpx_codec_destroy(ctx)
// iface 0x1CDB290 is vpx_codec_vp8_dx_algo. The guest init still runs (its
// decoder state stays valid and is freed by the guest destroy); decode and
// get_frame go to a host libvpx decoder keyed by the guest ctx address, and
// the frame is copied into a guest-owned vpx_image_t (I420, planes and
// strides in guest memory; the movie step reads only planes[0..2] and
// stride[0..2]). VP8 decoding is bit-exact across libvpx versions.
//
// On by default (FFXII_VP8_HOST=0 turns it off); FFXII_VP8_HOST=verify also runs the guest
// decoder and compares every frame byte for byte (the guest frame is used).

#include "hook_registry.h"
#include "vp8_host.h"

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <chrono>
#include <mutex>
#include <unordered_map>

#include <vpx/vp8dx.h>
#include <vpx/vpx_decoder.h>

#define RECOMP_LIFT_X64 1
#include "x86/lifted.h"
#include "x86/runtime.h"

namespace ffxii::vp8host {
namespace {

using recomp::Ctx;

constexpr uint64_t kInit = 0x16DEC0, kDecode = 0x16DFE0, kGetFrame = 0x16E040, kDestroy = 0x16DDD0;
constexpr uint64_t kVp8Iface = 0x1CDB290;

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

struct Dec {
  vpx_codec_ctx_t host{};
  vpx_codec_iter_t iter = nullptr;
  uint64_t img = 0;      // guest vpx_image_t (0x88 bytes) + planes
  uint64_t img_cap = 0;  // bytes reserved at img
  uint64_t frames = 0, bad = 0;
  double ms = 0;
};

std::mutex g_mu;
std::unordered_map<uint64_t, Dec*> g_decs;
bool g_verify = false;
recomp::GuestFn g_orig_decode, g_orig_get_frame, g_orig_destroy;

Dec* Get(uint64_t ctx, bool create) {
  std::lock_guard<std::mutex> lk(g_mu);
  auto it = g_decs.find(ctx);
  if (it != g_decs.end()) return it->second;
  if (!create) return nullptr;
  Dec* d = new Dec;
  vpx_codec_dec_cfg_t cfg{};
  cfg.threads = 4;
  if (vpx_codec_dec_init(&d->host, vpx_codec_vp8_dx(), &cfg, 0) != VPX_CODEC_OK) {
    std::fprintf(stderr, "[vp8host] host init failed: %s\n", vpx_codec_error(&d->host));
    delete d;
    return nullptr;
  }
  std::fprintf(stderr, "[vp8host] host decoder for guest ctx %llX (%s)\n", (unsigned long long)ctx,
               vpx_codec_iface_name(vpx_codec_vp8_dx()));
  g_decs[ctx] = d;
  return d;
}

bool Ours(uint64_t ctx) { return ctx && Rd<uint64_t>(ctx + 8) == kVp8Iface && Rd<uint64_t>(ctx + 0x30); }

double NowMs() {
  return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

// vpx_codec_decode(ctx, data, data_sz, user_priv, deadline)
// FFXII_VP8_STATS=1: log movie frames decoded per 10 s of wall time (movie cadence check
// at any frame rate; a 30 fps movie should show about 300 whatever the game's rate).
void CountDecode() {
  static const bool on = std::getenv("FFXII_VP8_STATS") != nullptr;
  if (!on) return;
  using clock = std::chrono::steady_clock;
  static clock::time_point start = clock::now();
  static uint64_t n = 0;
  n++;
  const double s = std::chrono::duration<double>(clock::now() - start).count();
  if (s >= 10.0) {
    std::fprintf(stderr, "[vp8host] %llu frames decoded in %.2f s (%.2f/s)\n",
                 static_cast<unsigned long long>(n), s, double(n) / s);
    n = 0;
    start = clock::now();
  }
}

void Decode(Ctx& c) {
  CountDecode();
  const uint64_t ctx = c.rcx, data = c.rdx;
  const uint32_t size = uint32_t(c.r8);
  if (!Ours(ctx) || !data || !size) {
    g_orig_decode(c);
    return;
  }
  Dec* d = Get(ctx, true);
  if (!d) {
    g_orig_decode(c);
    return;
  }
  uint32_t guest_res = 0;
  if (g_verify) {
    g_orig_decode(c);
    guest_res = c.eax;
  }
  const double t0 = NowMs();
  const vpx_codec_err_t res = vpx_codec_decode(&d->host, G(data), size, nullptr, 0);
  d->ms += NowMs() - t0;
  d->iter = nullptr;
  if (res != VPX_CODEC_OK)
    std::fprintf(stderr, "[vp8host] decode error %d: %s\n", int(res), vpx_codec_error(&d->host));
  if (g_verify) {
    if (guest_res != uint32_t(res))
      std::fprintf(stderr, "[vp8host] VERIFY decode result guest %u host %d\n", guest_res, int(res));
    return;
  }
  Wr<uint32_t>(ctx + 0x10, uint32_t(res));
  c.rax = uint32_t(res);
  c.rsp += 8;
}

uint64_t GuestImage(Dec* d, const vpx_image_t* h, uint32_t ys, uint32_t cs) {
  const uint32_t cw = (h->d_w + 1) >> 1, ch = (h->d_h + 1) >> 1;
  const uint64_t need = 0x100 + uint64_t(ys) * h->d_h + 2ull * cs * ch;
  if (need > d->img_cap) {
    if (d->img) recomp::g_proc->vm.Release(d->img);
    const uint64_t cap = (need + 0xFFFF) & ~0xFFFFull;
    d->img = recomp::g_proc->vm.Reserve(0, cap);
    if (!d->img || !recomp::g_proc->vm.Commit(d->img, cap, recomp::Prot::RW)) {
      std::fprintf(stderr, "[vp8host] guest image alloc of %llu bytes failed\n", (unsigned long long)cap);
      d->img = d->img_cap = 0;
      return 0;
    }
    d->img_cap = cap;
  }
  const uint64_t img = d->img, y = img + 0x100, u = y + uint64_t(ys) * h->d_h, v = u + uint64_t(cs) * ch;
  for (uint32_t r = 0; r < h->d_h; r++) std::memcpy(G(y + uint64_t(r) * ys), h->planes[0] + r * h->stride[0], h->d_w);
  for (uint32_t r = 0; r < ch; r++) {
    std::memcpy(G(u + uint64_t(r) * cs), h->planes[1] + r * h->stride[1], cw);
    std::memcpy(G(v + uint64_t(r) * cs), h->planes[2] + r * h->stride[2], cw);
  }
  // vpx_image_t, libvpx 1.6 x64 layout.
  std::memset(G(img), 0, 0x88);
  Wr<uint32_t>(img + 0x00, uint32_t(h->fmt));
  Wr<uint32_t>(img + 0x04, uint32_t(h->cs));
  Wr<uint32_t>(img + 0x08, uint32_t(h->range));
  Wr<uint32_t>(img + 0x0C, h->w);
  Wr<uint32_t>(img + 0x10, h->h);
  Wr<uint32_t>(img + 0x14, h->bit_depth);
  Wr<uint32_t>(img + 0x18, h->d_w);
  Wr<uint32_t>(img + 0x1C, h->d_h);
  Wr<uint32_t>(img + 0x20, h->r_w);
  Wr<uint32_t>(img + 0x24, h->r_h);
  Wr<uint32_t>(img + 0x28, h->x_chroma_shift);
  Wr<uint32_t>(img + 0x2C, h->y_chroma_shift);
  Wr<uint64_t>(img + 0x30, y);
  Wr<uint64_t>(img + 0x38, u);
  Wr<uint64_t>(img + 0x40, v);
  Wr<int32_t>(img + 0x50, int32_t(ys));
  Wr<int32_t>(img + 0x54, int32_t(cs));
  Wr<int32_t>(img + 0x58, int32_t(cs));
  Wr<int32_t>(img + 0x60, h->bps);
  Wr<uint64_t>(img + 0x70, y);
  return img;
}

uint64_t Compare(Dec* d, uint64_t gimg, const vpx_image_t* h) {
  uint64_t diff = 0;
  for (int p = 0; p < 3; p++) {
    const uint32_t w = p ? (h->d_w + 1) >> 1 : h->d_w, hh = p ? (h->d_h + 1) >> 1 : h->d_h;
    const uint64_t gp = Rd<uint64_t>(gimg + 0x30 + 8 * p);
    const int32_t gs = Rd<int32_t>(gimg + 0x50 + 4 * p);
    for (uint32_t r = 0; r < hh; r++) {
      const uint8_t* a = G(gp + int64_t(r) * gs);
      const uint8_t* b = h->planes[p] + r * h->stride[p];
      for (uint32_t x = 0; x < w; x++) diff += a[x] != b[x];
    }
  }
  (void)d;
  return diff;
}

// vpx_codec_get_frame(ctx, iter)
void GetFrame(Ctx& c) {
  const uint64_t ctx = c.rcx, iterp = c.rdx;
  Dec* d = (iterp && Ours(ctx)) ? Get(ctx, false) : nullptr;
  if (!d) {
    g_orig_get_frame(c);
    return;
  }
  if (Rd<uint64_t>(iterp) == 0) d->iter = nullptr;
  const vpx_image_t* h = vpx_codec_get_frame(&d->host, &d->iter);
  if (g_verify) {
    g_orig_get_frame(c);
    const uint64_t gimg = c.rax;
    if (!!gimg != !!h) {
      std::fprintf(stderr, "[vp8host] VERIFY frame presence guest %d host %d\n", int(!!gimg), int(!!h));
    } else if (h) {
      d->frames++;
      const uint64_t diff = Compare(d, gimg, h);
      if (diff) d->bad++;
      if (diff || d->frames <= 3 || (d->frames & (d->frames - 1)) == 0)
        std::fprintf(stderr, "[vp8host] verify frame %llu %ux%u: %llu bytes differ (%llu bad frames)\n",
                     (unsigned long long)d->frames, h->d_w, h->d_h, (unsigned long long)diff,
                     (unsigned long long)d->bad);
    }
    return;
  }
  uint64_t img = 0;
  if (h) {
    if (h->fmt != VPX_IMG_FMT_I420) std::fprintf(stderr, "[vp8host] unexpected image format %d\n", int(h->fmt));
    img = GuestImage(d, h, (h->d_w + 31) & ~31u, (((h->d_w + 1) >> 1) + 15) & ~15u);
    Wr<uint64_t>(iterp, 1);
    d->frames++;
    if ((d->frames & (d->frames - 1)) == 0)
      std::fprintf(stderr, "[vp8host] frame %llu %ux%u, host decode %.2f ms/frame\n", (unsigned long long)d->frames,
                   h->d_w, h->d_h, d->ms / double(d->frames));
  }
  c.rax = img;
  c.rsp += 8;
}

// vpx_codec_destroy(ctx)
void Destroy(Ctx& c) {
  const uint64_t ctx = c.rcx;
  Dec* d = nullptr;
  {
    std::lock_guard<std::mutex> lk(g_mu);
    auto it = g_decs.find(ctx);
    if (it != g_decs.end()) {
      d = it->second;
      g_decs.erase(it);
    }
  }
  if (d) {
    std::fprintf(stderr, "[vp8host] destroy ctx %llX after %llu frames, %.2f ms/frame host decode\n",
                 (unsigned long long)ctx, (unsigned long long)d->frames, d->frames ? d->ms / double(d->frames) : 0.0);
    vpx_codec_destroy(&d->host);
    if (d->img) recomp::g_proc->vm.Release(d->img);
    delete d;
  }
  g_orig_destroy(c);
}

}  // namespace

int Install() {
  const char* e = std::getenv("FFXII_VP8_HOST");
  // On by default; FFXII_VP8_HOST=0 (or off) keeps the bundled guest decoder for A/B checks.
  if (e && (std::strcmp(e, "0") == 0 || std::strcmp(e, "off") == 0)) return 0;
  g_verify = e && std::strcmp(e, "verify") == 0;
  int n = 0;
  n += ::ffxii::hooks::Install(kDecode, Decode, &g_orig_decode, "vp8_host");
  n += ::ffxii::hooks::Install(kGetFrame, GetFrame, &g_orig_get_frame, "vp8_host");
  n += ::ffxii::hooks::Install(kDestroy, Destroy, &g_orig_destroy, "vp8_host");
  (void)kInit;
  std::fprintf(stderr, "[vp8host] %d of 3 hooks installed%s (host %s)\n", n, g_verify ? ", verify mode" : "",
               vpx_codec_version_str());
  return n;
}

}  // namespace ffxii::vp8host
