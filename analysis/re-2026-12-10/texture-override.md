# Texture replacement for mods (static design, 2026-12-10)

Draft patch: `texture-override.patch` (next to this file), against `lanes/coverage-swarc`.
Checked: `git apply --check --cached` passes against the index (LF), and
`git apply --check --ignore-whitespace` passes against the CRLF working tree. Not built, not run.

## Design

1. **Identity.** Every sampled 2D texture gets `hash = XXH64({XXH64(mip0 rows, packed, no pitch padding), DXGI format, width<<32|height})`, written as 16 upper-case hex digits. Pitch is stripped so the same image hashes the same whether it came from initial data, UpdateSubresource or a Map with driver pitch. The format and size go into the hash so a 1x1 black BC1 and a 1x1 black RGBA8 differ.
2. **When the hash is taken.** At the first moment mip 0 is fully known on the CPU:
   - CreateTexture2D with initial data (subresource 0 of the array).
   - UpdateSubresource of subresource 0 with no box or a box covering the texture.
   - Unmap of a written map of subresource 0 (the HLE already holds the guest shadow plus the host RowPitch, which the patch now records in `DxvkMapping::row_pitch`).
   - Partial UpdateSubresource boxes (atlases, glyph caches, streamed tiles): copied into a packed CPU shadow of mip 0 (cap 64 MB). The texture is marked dirty and hashed at the next bind of one of its views, which is when the game has finished filling it for that use.
3. **Skipped.** Bind flags RT, DS or UAV, no SRV bind, ArraySize != 1, cube, MSAA, STAGING, formats outside the table in `Info()`, and sides under 4 px. Untracked textures cost one null-pointer test per upload.
4. **Volatile content.** A texture whose hash changes 4 times (Bink movie frames via Map/DISCARD, a glyph cache that keeps growing, render-to-CPU readbacks) is marked volatile. It is never hashed again and its replacement is dropped. This bounds per-frame hashing cost.
5. **Swap mechanism (bind-time indirection).** The guest keeps its own texture and SRV. `DxvkObject` gets two `shared_ptr`s: `tex` (TexState on the texture) and `tex_view` (TexView on each whole-chain SRV of it). `GuestInterfaces<ID3D11ShaderResourceView>` (every `*SetShaderResources`) calls `TexBindSrv`, which returns a view of the replacement when one is resolved, else the original. This approach:
   - allows any size, format and mip count, because the guest never sees the replacement texture;
   - covers late uploads (the swap happens when the generation counter moves, with no need to re-create the guest views);
   - reverts automatically when a pooled texture is re-uploaded with other content;
   - keeps COM refcounts untouched (`object->host` is never swapped; `AddRefDxvk`/`ReleaseDxvk` mirror onto host, see com-lifetime.md).
6. **Color space.** Replacements with an sRGB pair (BC1/2/3/7, RGBA8, BGRA8, BGRX8) are created TYPELESS, and the view uses the sRGB-ness of the guest's view format. The DDS file's own sRGB flag is ignored. Modders author in the color space the dump shows.
7. **Mip chains.** Only mip 0 is hashed, because lower mips derive from it and the game uploads them separately. The replacement uses its own chain (the DDS mip count). A single-mip DDS gets a single mip, so it shimmers at a distance. The loader does not generate mips, because GenerateMips cannot run on BC formats. Ship full chains: `texconv -m 0`. Views with MostDetailedMip != 0 keep the original.
8. **Dump mode.** `FFXII_TEX_DUMP=<dir>` writes each distinct hash once as `<hash>.dds` (DX10 header in the game's format, mip 0, TYPELESS written as UNORM) and appends `hash, w, h, fmt, mips, usage, bind, guest caller` to `<dir>/index.tsv`. Writes happen on a detached writer thread, so the game thread only copies rows. The caller (return address in guest code) identifies which loader made the texture. Feed it into hotprof/symbol maps.
9. **Load mode.** Replacement directories, highest priority first:
   - `mods/<id>/textures` for each enabled mod, in load order, registered by the game layer;
   - then `FFXII_TEX_LOAD=dir;dir`.

   Directories are scanned once into a `hash -> path` map, accepting `<hash>.dds` and `<hash>_<label>.dds`. The first directory wins. After that a lookup is one hash-map probe with no filesystem access. DDS support:
   - any DX10-header 2D format;
   - DXT1/3/5, ATI1/BC4U, ATI2/BC5U;
   - 32-bit RGB masks (RGBA8, BGRA8, BGRX8);
   - cubes and arrays are refused with a log line.

   Each texture is created IMMUTABLE. Replacements are shared by hash (weak cache), so an image the game loads into several textures is uploaded once.
10. **Logging.** `FFXII_TEX_LOG=1` logs the scan summary, each replacement (with a warning when the aspect ratio differs), each volatile texture and each DDS error.

## Hook sites (coverage-swarc, current working tree)

| Site | File:line | Change |
|---|---|---|
| CreateTexture2D | `platforms/win32/src/win32/d3d11.cpp:768-787` (after `Wr64` at 776) | `TexOnCreate(obj, device, desc, initial, caller)` when enabled |
| Map | `d3d11.cpp:991-992` | store `mapped.RowPitch` in `DxvkMapping` |
| Unmap (written map) | `d3d11.cpp:1025` (after shadow -> host memcpy) | `TexOnUpload(obj, sub, nullptr, shadow, row_pitch, caller)` |
| UpdateSubresource | `d3d11.cpp:2110-2126` (before `host->UpdateSubresource` at 2125) | `TexOnUpload(obj, sub, box, src, Arg5 pitch, caller)` |
| CreateShaderResourceView | `d3d11.cpp:1337-1348` (`D3D11_CREATE_VIEW` macro, `if constexpr` SRV only) | `TexOnCreateSrv(view, texture, desc)` |
| *SetShaderResources (VS/PS/GS/HS/DS/CS) | `d3d11.cpp:729-737` `GuestInterfaces` (line 735), used by `D3D11_SET_BINDINGS` at 1666-1686 | SRV specialization calls `TexBindSrv` |
| DxvkObject / DxvkMapping | `platforms/win32/src/win32/dxvk.h:15-30` | `row_pitch`, `tex`, `tex_view` |
| Build | `platforms/win32/CMakeLists.txt:212` | add `texture_override.cpp` to `recomp_d3d11` |
| Game layer (not in patch) | `lanes/coverage/src/mods.cpp:181-199` `Init()` and the reload in `WatchLoop` (~line 174) | register mod texture dirs, below |

Game-layer adapter (lanes/coverage/src/mods.cpp, after `g_index = BuildIndex(...)` in `Init()` and in the reload; `ModInfo::root` is the mod folder):

```cpp
#include "win32/texture_override.h"
// mods are already ordered by priority in g_index.mods (winner first: check RanksAbove order)
recomp::hle::D3d11ClearTextureDirs();
for (const auto& m : g_index.mods)
  if (m.enabled) recomp::hle::D3d11AddTextureDir((std::filesystem::path(m.root) / "textures").string().c_str());
```

`D3d11AddTextureDir` must be exported from `recomp_d3d11` the same way `g_buffer_upload_hook` already reaches `cbscan.cpp`. Each call rescans; for many mods, add a batch setter.

## Risks

1. **Mods Init is lazy.** It runs at the first VBF `Find`. Textures created before that are untracked, which is harmless because nothing has been read from the archive yet. A hot reload (`MODS_WATCH`) does not re-hash textures already resolved against the old directory list. Fix: bump every TexState generation on `D3d11ClearTextureDirs` (needs a registry of live TexStates).
2. **GPU-side content is invisible.** Textures filled by `CopyResource`, `CopySubresourceRegion` from a staging texture, or rendering never get hashed. If FFXII streams through staging copies (check with `FFXII_TEX_LOG` plus the RTLOG inventory), hook `CopySubresourceRegion` with src = STAGING and dst tracked, hashing the staging shadow kept from its Map.
3. **Atlases.** A replacement swaps the whole atlas. Sub-rect replacement would need UV rewriting, so it is out of scope. A partly filled glyph cache hashes at first bind. If its contents depend on text shown, it goes volatile after 4 changes, which is correct.
4. **Size and aspect changes.** Shaders that use `Load()`/texel offsets or texel-size constants from the CPU (blur kernels, palette lookups, font metrics) break at a different resolution. A different aspect ratio stretches UVs. Both are logged. Higher resolution with the same aspect is safe for plain `Sample()`.
5. **Palette / index textures** (R8 or A8 used as lookup) must not be retextured with filtering-sensitive edits. Modders need the index.tsv format column to tell them apart.
6. **Threading.**
   - TexState is per-texture-mutexed.
   - `TexBindSrv` is lock-free on the fast path (two atomic loads).
   - Replacements bound before are kept in `history` until the texture dies, so a view pointer read by a concurrent bind cannot dangle (at most 5 per texture).
   - Under `D3D_RECORD` the substituted host view is captured in the deferred list when recorded, which is correct.
   - The blend worker re-issues texture UpdateSubresource (d3d11.cpp:2137). The hook runs once, before it.
7. **Patch overlap.** `map-nooverwrite.patch` and `com-lifetime.patch` in this folder touch the same Map/Unmap and DxvkObject areas. Expect context conflicts. Rebase after those land.
8. **Dump writer.** The thread is detached, so jobs queued at exit can be lost. The index is appended with fopen per job. That is fine for a dump session, not for shipping.
9. **XXH64 is hand-written in the patch.** Add a unit test against reference vectors (`XXH64("",0)=EF46DB3751D8E999`, `XXH64("a",0)=D24EC4F1A98C6E5B`) before trusting dumped names. A wrong hash would orphan every published mod. Alternatively, vendor `xxhash.h` (BSD-2).
10. **Hash stability is a public API.** Once mods ship, the hash definition (packing, seed, format in key) cannot change. Freeze it with the unit test and a version note in mod.ini docs.

## Performance

- **Disabled** (no dump dir, no replacement files): one cached bool per CreateTexture2D. The added SRV bind path makes one `com::As` lookup instead of the previous one (it replaces `DxvkHost`), plus one null test. That means no measurable change.
- **Enabled, load time.** XXH64 runs at roughly 10-20 GB/s per core, so hashing every texture of an area load is about 100-300 MB, or 10-30 ms total, spread over the load. DDS reads are synchronous on the creating thread: a 4K BC7 with mips (21 MB) takes about 3-8 ms from NVMe. If load stutter shows, move `LoadDds` to a worker. The bind indirection already allows async (the original shows until `gen` moves).
- **Enabled, per frame.** The bind fast path is 2 atomic loads per bound SRV. Volatile detection caps hashing of per-frame uploads (a 720p movie frame costs about 0.3 ms per upload, for at most 4 uploads).
- **Memory.** Replacements are IMMUTABLE GPU textures. The originals stay resident (the guest owns them). Partial-update shadows are capped at 64 MB each and freed when a texture goes volatile. Shadows of non-volatile atlases stay for the texture's life; add a frame-age release if memory matters.
- **Measurement before shipping:**
  - `FFXII_TEX_LOG=1` count of tracked, hashed, volatile and unhashed-but-bound textures per area;
  - hotprof of `TexOnUpload`/`Resolve` on a town load;
  - `hyperfine` of an area load with dump off, dump on, and 200 replacements.
