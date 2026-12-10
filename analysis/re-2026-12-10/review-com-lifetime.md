# Review: com-lifetime.patch (static, 2026-12-10)

Verdict: **approve** (two optional follow-ups below; neither blocks).

Reviewed: the patch, plus `dxvk.cpp`, `dxvk.h`, `com.cpp`, `com.h`, `d3d11.cpp`, `dxgi.cpp` in
lanes/coverage-swarc. Static reading only; nothing built or run.

## What the old code got wrong (confirmed, the patch fixes both)

1. Host leak, dxvk.cpp:91-108 (old). `AddRefDxvk` did `host->AddRef()` + guest AddRef, but
   `ReleaseDxvk` released the host only once, at guest count 0. Sequence: `GetBuffer` (host 1
   for the wrapper) -> guest `AddRef` (host 2) -> guest `Release` x2 -> guest block freed, host
   left at 1 forever. Every guest AddRef leaked one host ref. Visible effects: back buffers kept
   alive (so `ResizeBuffers` can fail with outstanding refs), devices and resources never freed,
   and the recorder sweeps at d3d11.cpp:1127/1210 rarely see `== 1`.
2. Release/Wrap race, old dxvk.cpp:102-105. `com::Release` freed the guest block under `g_mu`
   only; `Objects().erase(host)` ran later under `Mu()`. Sequence: T1 guest `Release` -> refs 0,
   block freed -> T2 `GetBuffer`/`GetResource` -> `WrapDxvk` finds the stale entry ->
   `com::AddRef(freed)` -> FatalF "AddRef on unknown COM object", or, if T3 published a new
   object at the reused address, T2 bumps and returns an unrelated object. A second form: T2
   creates a fresh wrapper in the window, then T1's unconditional `erase(host)` deletes T2's
   entry, so the next wrap of that host makes a second wrapper (two host refs, two guest
   identities). The patch closes both: count-to-zero and erase share one `Mu()` hold, and the
   erase checks `it->second == guest`.

## Paths checked against the new contract (no defect found)

- Every producer hands `WrapDxvk` an owned +1 host ref: QI (d3d11.cpp:685, dxgi.cpp:129),
  GetParent (dxgi.cpp:142), GetDevice on swap chain (dxgi.cpp:402) and device children
  (d3d11.cpp:1523), GetImmediateContext (1470), GetBuffer (dxgi.cpp:841), GetContainingOutput,
  the context getters through `WrapInterfaces` / `WrapResource`, the create calls. The failure
  paths release that ref exactly once: `WrapDxvkKnown` with an unregistered IID (dxvk.cpp:84),
  `WrapResource` default (d3d11.cpp:712), `WrapInterfaces` with a null out (752), the
  `else x->Release()` branches at 1249-1282 and 2234.
- QI across interfaces of one object: a different host pointer gives a separate wrapper with
  its own host ref, and the host object dies after both wrappers release. The same host pointer
  goes to the existing wrapper: the duplicate is dropped under `Mu()` and the guest count rises.
  That host `Release` can never be the last one, because an entry found under `Mu()` means the
  wrapper has not yet passed its erase, so it still holds its ref.
- Final release on T1 racing a wrap of the same host on T2 (any order): if T2 takes `Mu()`
  first, refs go 1 -> 2 -> 1 and nothing is freed. If T1 goes first, the entry is erased, T2
  builds a new wrapper on its own ref, and T1's host `Release` outside the lock drops only the
  old wrapper's ref. No double release and no use of a freed block.
- Create on one thread, release on another: all state sits under `Mu()`/`g_mu`. The
  thread-local `As<>` caches are invalidated by the generation bump in `com::Release`.
  `ReleaseDxvk` reads `object->host` before locking, which is safe while the caller holds a
  guest ref (the COM contract).
- Recorder sweeps d3d11.cpp:1127 (worker thread, `g_ws.dyn`) and 1210 (`g_dyn`): both tables
  own an AddRef'd host ref (471, 1031), and the wrapper now holds exactly one more, so `== 1`
  means what the comment says. The interleavings with a concurrent `ReleaseDxvk` or a getter
  re-wrapping the host either keep the entry or drop the table's own ref. None drops a ref the
  table does not own. The recorder captures every COM argument as `OwnedCom`/`OwnedArr`
  (static_assert at d3d11.cpp:223), so ops in flight keep their hosts alive once the
  wrapper dies.
- Raw host caches that relied on the old leak: `g_pres.swap` is AddRef'd (dxgi.cpp:800/734);
  `g_rec.immediate` is raw but owned by the device, which `g_rec.deferred` keeps alive;
  `g_ws.discarded` is raw but cleared every list, and the buffers it names are pinned by
  `g_ws.dyn` in the same list, so the address cannot be reused within that list.
- Lock order: `Mu()` -> `g_mu` (-> heap) in both `WrapDxvk` and `ReleaseDxvk`. Nothing takes
  `g_mu` and then `Mu()`. `~DxvkObject` (only `HeapFreeProcess`) now runs inside `Mu()`, the
  same order `Publish` already uses under `Mu()`. Host teardown moved out of `Mu()`, which
  removes the old risk of DXVK teardown running under our lock.

## Optional follow-ups (non-blocking)

1. dxvk.cpp ReleaseDxvk (patch hunk, `if (it != end && it->second == guest)`): with both steps
   under `Mu()` the mismatch branch is now unreachable. If it ever fires, an invariant broke
   (two wrappers for one host), and skipping the erase without a word hides it. Add a
   `WarnF` (rate-limited) on mismatch or missing entry.
2. dxvk.cpp ReleaseDxvk: `Mu()` is now taken on every guest `Release`, not only the last one.
   Per-frame Get*/Release pairs (OMGetRenderTargets, GetResource, GetDevice) now contend with
   `WrapDxvk` on the render threads. This is likely small, but measure it with the existing
   frame stats before and after rather than assume.

## Out of scope, pre-existing (not caused by the patch)

- dxvk.cpp:66-70: `Objects()` is keyed by the host pointer only. When a host returns the same
  pointer for a wider IID (DXVK: ID3D11Device/ID3D11Device1, IDXGISwapChain/IDXGISwapChain1,
  IDXGIFactory/IDXGIFactory1), the guest gets the existing wrapper, whose vtable is the
  narrower interface's. A call to a method past the narrow vtable's end reads off its end.
  Ref counting stays correct. The vtable is wrong.
- Behavior change to watch in the next field run: hosts that used to leak now really die.
  Expect `ResizeBuffers` and device teardown to behave like native, and the 600-list sweeps to
  drop more entries.
