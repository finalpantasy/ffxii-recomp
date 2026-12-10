# d3d11 stack: com-lifetime + map-nooverwrite + texture-override (static-1210b)

Base: plain copy of `coverage-swarc/platforms/win32/src/win32` (2026-12-10). Patches from
`reports/static-1210/` applied in order with `git apply -p5 --ignore-whitespace`.
Combined diff: `d3d11-stack.patch` (paths `a/platforms/win32/...`, apply from the repo root
with `git apply --ignore-whitespace`; touches d3d11.cpp, dxvk.cpp, dxvk.h, CMakeLists.txt,
adds texture_override.cpp/.h). Not compiled (no builds allowed in this task).

## Apply results
- com-lifetime.patch (dxvk.cpp): clean.
- map-nooverwrite.patch (d3d11.cpp, dxvk.cpp, dxvk.h): clean.
- texture-override.patch: 5 of 7 d3d11.cpp hunks and 1 of 2 dxvk.h hunks clean (offsets
  ~118-125 lines); 2 rejects, plus 1 silent semantic conflict. CMakeLists.txt hunk is outside
  src/win32, so it was applied separately and appended verbatim to the combined patch.

## Conflicts and resolutions
1. dxvk.h `DxvkMapping` (reject). map-nooverwrite added `bool persistent = false;` as the
   5th field; texture-override added `uint32_t row_pitch` as the 5th field. Kept both:
   `persistent` stays 5th, `row_pitch` added after it (6th).
2. Silent conflict from (1), d3d11.cpp Map: texture-override's clean hunk built
   `DxvkMapping{pData, shadow, size, type, mapped.RowPitch}`, which with the merged struct
   would bind RowPitch to `bool persistent` (narrowing error in list-init, or a wrong
   "persistent" mapping that never frees its shadow). Changed to
   `{..., uint32_t(type), false, mapped.RowPitch}`. The map-nooverwrite persistent-shadow
   path `{..., object->shadow, size, type, true}` now also passes `mapped.RowPitch`
   (dynamic buffers only today, so it is informational).
3. dxvk.h `DxvkObject` (same reject). Forward decls `struct TexState; struct TexView;`
   added above it; `tex` / `tex_view` shared_ptrs added after map-nooverwrite's shadow
   fields (`shadow`, `shadow_size`, `shadow_end`, `poison`, `shadow_stale`).
4. d3d11.cpp Unmap (reject). map-nooverwrite replaced the full `memcpy(..., mapping.size)`
   with `CountUnmapBytes(n, ...)` + `if (n) memcpy(..., n)` (n = defined bytes for
   persistent shadows). The `TexOnUpload(object, subresource, nullptr, guest_data,
   mapping.row_pitch, Rd64(c.rsp))` call is placed right after that memcpy, before the
   buffer/deferred-recording logic. Textures are never `persistent`, so n == mapping.size
   there and the texture path still sees a full-subresource upload.

## Checks
- Fresh copy of the base tree + CMakeLists.txt: `git apply --ignore-whitespace
  d3d11-stack.patch` applies cleanly; texture_override.cpp/.h byte-identical to the
  resolved tree, d3d11.cpp/dxvk.cpp/dxvk.h identical ignoring CR at EOL.
- Line endings: base files are CRLF; the source patches carry LF hunks, so the result has
  mixed EOLs (as each single patch already would). Normalize before commit if wanted.
- Not done: compile, run. First build should confirm the two `DxvkMapping{...}` initializers
  and that `TexOnUpload`/`Rd64` are visible in Unmap.
