// See dxvk_embed.h. CMake passes the two DLL paths (FFXII_DXVK_WIN_DIR) as
// FFXII_DXVK_D3D11_PATH / FFXII_DXVK_DXGI_PATH; without them nothing is embedded.
#include "dxvk_embed.h"

#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <vector>

#if defined(FFXII_DXVK_D3D11_PATH) && defined(FFXII_DXVK_DXGI_PATH)
#define FFXII_DXVK_BLOB(sym, path)                                       \
  __asm__(".section .rdata,\"dr\"\n"                                     \
          ".balign 16\n"                                                 \
          ".globl " #sym "\n" #sym ":\n"                                 \
          ".incbin \"" path "\"\n"                                       \
          ".globl " #sym "_end\n" #sym "_end:\n"                         \
          ".text\n");
FFXII_DXVK_BLOB(ffxii_dxvk_d3d11, FFXII_DXVK_D3D11_PATH)
FFXII_DXVK_BLOB(ffxii_dxvk_dxgi, FFXII_DXVK_DXGI_PATH)
extern "C" const unsigned char ffxii_dxvk_d3d11[], ffxii_dxvk_d3d11_end[];
extern "C" const unsigned char ffxii_dxvk_dxgi[], ffxii_dxvk_dxgi_end[];
#define FFXII_DXVK_HAVE 1
#endif

namespace ffxii::dxvk_embed {
namespace {

bool Same(const std::filesystem::path& p, const unsigned char* data, size_t size) {
  std::error_code ec;
  if (std::filesystem::file_size(p, ec) != size || ec) return false;
  std::ifstream f(p, std::ios::binary);
  std::vector<char> have((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
  return have.size() == size && std::memcmp(have.data(), data, size) == 0;
}

bool Write(const std::filesystem::path& p, const unsigned char* data, size_t size,
           std::string& error) {
  if (Same(p, data, size)) return true;
  std::filesystem::path tmp = p;
  tmp += ".tmp";
  {
    std::ofstream f(tmp, std::ios::binary | std::ios::trunc);
    f.write(reinterpret_cast<const char*>(data), std::streamsize(size));
    if (!f) {
      error = "cannot write " + tmp.string();
      return false;
    }
  }
  std::error_code ec;
  std::filesystem::rename(tmp, p, ec);
  if (ec) {
    error = "cannot replace " + p.string() + ": " + ec.message();
    std::filesystem::remove(tmp, ec);
    return false;
  }
  return true;
}

}  // namespace

bool Embedded() {
#ifdef FFXII_DXVK_HAVE
  return true;
#else
  return false;
#endif
}

bool Extract(const std::string& dir, std::string& error) {
#ifdef FFXII_DXVK_HAVE
  std::error_code ec;
  std::filesystem::create_directories(dir, ec);
  const std::filesystem::path d(dir);
  if (!Write(d / "dxvk_dxgi.dll", ffxii_dxvk_dxgi, size_t(ffxii_dxvk_dxgi_end - ffxii_dxvk_dxgi), error) ||
      !Write(d / "dxvk_d3d11.dll", ffxii_dxvk_d3d11, size_t(ffxii_dxvk_d3d11_end - ffxii_dxvk_d3d11), error))
    return false;
  std::fprintf(stderr, "[dxvk] embedded DLLs ready in %s\n", dir.c_str());
  return true;
#else
  (void)dir;
  error = "this build carries no DXVK DLLs";
  return false;
#endif
}

}  // namespace ffxii::dxvk_embed
