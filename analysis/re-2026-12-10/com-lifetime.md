# com-lifetime: DxvkObject refcount leak and Release/Wrap race (static, 2026-12-10)

Patch: `A:/AI/ffxii-win/lanes/coverage-run/reports/static-1210/com-lifetime.patch` (one file, `platforms/win32/src/win32/dxvk.cpp`).
Checked: `git apply --check --cached` (index, LF) and `git apply --check --ignore-whitespace` (worktree, CRLF; worktree == HEAD) both pass in coverage-swarc. Not built, not run.
Source: audit findings 1 and 2 in `lanes/coverage/analysis/re-2026-12-09/hle-audit-gfx.md`.

## Refcount model

Two counters per wrapped object: the guest count (`com::Object::refs`, guarded by com.cpp `g_mu`) and the host COM count (owned by d3d11/DXVK). `Objects()` maps host pointer -> guest pointer under `Mu()`.

Every wrap path hands `WrapDxvk` a host pointer that carries one fresh host reference. I checked all 50 call sites in d3d11.cpp and dxgi.cpp: Create* (buffers, textures, views, states, shaders, layouts, class linkage, deferred context, command list), QueryInterface, IDXGIObject::GetParent, CreateDXGIFactory(1), EnumAdapters/Outputs, GetBuffer, GetDevice, GetImmediateContext, GetResource, and the context getters (IAGetInputLayout, IAGetIndexBuffer, OMGetRenderTargets via WrapInterfaces, RSGetState, etc.). All are D3D11/DXGI APIs that return +1. Failure paths (`WrapDxvkKnown` unknown IID, `WrapResource` unknown dimension, null out pointers) release that reference themselves.

- New host pointer: the wrapper keeps the reference; guest count = 1.
- Known host pointer (cached state object, same-IID QI, any getter): `WrapDxvk` drops the duplicate host reference and bumps the guest count.

So the invariant is: **a live wrapper holds exactly 1 host reference; guest refs live only in the guest count.**

Before:
| op | guest count | host refs held by wrapper |
|---|---|---|
| wrap (new) | 1 | 1 |
| wrap (existing) / getter / QI same IID | +1 | +0 |
| guest AddRef | +1 | **+1** |
| guest Release (not last) | -1 | 0 |
| guest Release (last) | 0 | -1 |

Each explicit guest AddRef left one host reference that nothing ever released, so the host object (buffer, texture, view, swap chain backbuffer, device) outlived the guest forever. Getters did not leak; only `AddRef` did.

After: the guest AddRef row is `+1 / +0`; the table is balanced. The final guest Release drops the single host reference.

## Hunks (one hunk, two functions)

1. `AddRefDxvk`: removes `object->host->AddRef()`. Keeps the `As<DxvkObject>` check so a non-DXVK pointer still returns 0. Adds a comment stating the model.
2. `ReleaseDxvk`: takes `Mu()` before `com::Release(guest)`; on reaching 0 erases the `Objects()` entry inside the same hold (only if it still maps to this guest pointer); calls `host->Release()` after leaving `Mu()`.
   - Race closed: before, thread A could free and poison the guest block in `com::Release`, then thread B in `WrapDxvk` (for example `CreateSamplerState` returning the same cached host object) found the stale entry and called `com::AddRef` on the freed block (`FatalF("AddRef on unknown COM object")`, or revival of an unrelated block if the address was reused). Now B either runs before A's hold (sees count >= 1, bumps it, A's Release no longer reaches 0) or after it (no entry, builds a new wrapper with its own host reference).
   - Host Release outside the lock is safe: between the erase and `host->Release()`, B may get the same host pointer with its own +1 and make a fresh wrapper; A then drops only the old wrapper's reference. The object cannot be freed and its address reused before A's Release, so the erase-by-host key is unambiguous.
   - Lock order is `Mu()` -> `g_mu` -> process heap, the order `WrapDxvk` (`Mu()` -> `com::Publish`) already uses. `com::Release` destroys the `DxvkObject` (frees Map shadow blocks via `HeapFreeProcess`) while `Mu()` is held; that takes no lock of ours.

## Double-release check

- No path in d3d11.cpp or dxgi.cpp calls `com::AddRef`/`com::Release` on DXVK wrappers directly; `AddRefDxvk`/`ReleaseDxvk` are only reached from the `IUnknown::AddRef/Release` HLE entries (d3d11.cpp:1291/1294, the device-child macro 1486/1489, dxgi.cpp:187/190).
- Internal holders take their own host references and release them themselves: `OwnedCom`/`OwnedArr` (d3d11.cpp:185-216), recorder tables `g_ws.dyn` (471) and `g_dyn` (1031), DumpFrame/overlay (dxgi.cpp:516-633, d3d11.cpp:1896-2017). None borrow the wrapper's reference.
- So after the fix the host count is: 1 (wrapper) + internal holders + driver-internal. The final guest Release brings it to holders only; no path drops a reference it did not take.

## Risks

1. Behavior change in the recorder sweeps (d3d11.cpp:1127, 1210, `FFXII_D3D_RECORD`/`D3D_INTERP` only): they free a buffer when `Release() == 1` ("only this table holds it"). Before, any buffer the guest had ever AddRef'd never reached 1, so it was never swept. Now such buffers are swept once the guest drops them, as intended. If the recorder secretly relied on that leak to keep a buffer alive after the guest released it, it now sees it freed; that would be a recorder bug, but watch for it in a recorder run.
2. Guest over-release now surfaces earlier. If the game (or another HLE path) has an unbalanced Release that the leaked host refs were masking, the host object now dies at guest count 0 as on native Windows. The guest count logic is unchanged, so `FatalF("Release on unknown COM object")` behavior is the same as before; only host lifetime changes.
3. `ReleaseDxvk` now takes `Mu()` on every call, not only the last. `Mu()` is held for a map lookup and a decrement; contention only matters if several guest threads release DXVK objects at high rate. If a profile shows it, a fast path is possible (atomic CAS on refs > 1 without Mu), but not needed for correctness.
4. Pre-existing, not fixed here: `Objects()` is keyed by the raw host pointer, not by (pointer, IID). A QI for another interface that returns the same pointer (for example `ID3D11Device1` from `ID3D11Device`, or `ID3D11Resource` from a texture, both single-inheritance in d3d11/DXVK) returns the existing wrapper with the old vtable. Refcounts stay balanced; the vtable may be wrong. Related to audit finding 5.

## Stress check to run later

1. Counter build (debug env, for example `RECOMP_COM_STATS=1` extended): log per-frame totals of guest AddRef, guest Release, wrap-new, wrap-existing and final releases; plus `Objects().size()` every 600 frames. Expected: `Objects().size()` stays flat in a static scene loop.
2. Host count probe: for each wrapper at final release, call `host->AddRef(); n = host->Release();` before the drop and log any `n > 1 + known internal holders` (should be none for state objects and views after the fix; before the fix, every AddRef'd object shows it).
3. Memory A/B: same scripted 10 min loop (area transitions + menu open/close, both renderers), compare GPU dedicated memory and process private bytes at minute 1 and minute 10 before vs after. Expected: before grows with each transition, after plateaus. Re-run the existing warp memory A/B test.
4. Race test (synthetic, no game): two threads, 1e6 iterations each, of `CreateSamplerState(same desc)` -> guest AddRef -> Release -> Release through the HLE entry points. Before: eventual `FatalF("AddRef on unknown COM object")`; after: none, and `Objects()` ends empty.
5. Recorder run with `FFXII_D3D_RECORD=1` for 5 min to cover risk 1 (no device-removed, no missing geometry).
