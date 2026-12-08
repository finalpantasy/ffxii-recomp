# Kimi: faster lane link loop

Date: 2026-12-08. Lane: `kimi-lane`.

## Result

`tools/lanelink` is a dependency-free Rust replacement for the Python lane-link helper. It reads the actual Ninja link edge, reuses the main tree's 360 generated-code objects, builds only lane/runtime targets, writes reusable response files, and can invoke Clang with LLD directly.

On identical inputs in the quiet-machine comparison:

| Linker | Hyperfine wall time | Relative |
|---|---:|---:|
| GNU `ld` 2.47 | 96.811 s | 1.00× |
| LLD 23.1.5, 4 threads, strip debug, ICF off | 13.458 s | **7.19× faster** |

The direct Rust driver on the lane's own 20 runtime objects took 7.935 s. A complete runtime-only loop—touch `src/main.cpp`, rebuild exactly `CMakeFiles/ffxii_recomp.dir/src/main.cpp.obj` with Ninja, then run the Rust LLD driver—took **9.084 s** including compilation. Its log confirms 360 main generated objects and 20 lane objects.

The LLD output is 222 MiB and the GNU output 233 MiB. Debug stripping keeps the symbol table needed by `hotprof`; ICF is explicitly `none`. The generated objects already compile with `-g0`.

Earlier attempts under competing links/builds took about 150 seconds for LLD and a GNU attempt exceeded 15 minutes while paging. Those aborted or contended runs are not the before/after result. They explain why measurements must be taken without other heavy jobs.

## Commands

Build:

```bash
CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-kimi \
  cargo test --manifest-path tools/lanelink/Cargo.toml
CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-kimi \
  cargo build --release --manifest-path tools/lanelink/Cargo.toml
```

All four parser/response-writer tests pass. The response-writer regression covers separated object, library-path, archive, and `-Xlinker` arguments. Against the coverage build's existing `build.ninja`, the Rust `targets` and `rsp` outputs match the Python helper after insignificant repeated-space normalization. No Python is needed in the recurring loop.

Typical lane use, from MSYS2 after sourcing `env.sh`:

```bash
L=A:/AI/ffxii-win/cargo-target-kimi/release/lanelink.exe
B=A:/AI/ffxii-win/lanes/kimi-build
G=A:/AI/ffxii-win/build/CMakeFiles/ffxii_lifted.dir/generated/full

$L --build "$B" --main-gen "$G" targets > "$B/targets.txt"
ninja -C "$B" -j 12 $(tr '\n' ' ' < "$B/targets.txt")
$L --build "$B" --main-gen "$G" link A:/AI/ffxii-win/lanes/kimi-build/bin/ffxii_recomp.exe \
  --lld --threads 4 --no-debug --no-icf
```

`link` runs from the lane build directory, so relative Ninja inputs and archives resolve correctly. It validates reused object/archive existence before invoking Clang. In LLD mode it removes only GNU's `-Xlinker --no-as-needed`, which LLD's MinGW driver rejects and PE linking does not need.

For response-file-only integration:

```bash
$L --build "$B" --main-gen "$G" rsp "$B/lane.rsp"
clang++ -fuse-ld=lld -Wl,--threads=4 -Wl,--strip-debug -Wl,--icf=none \
  -O3 -DNDEBUG -static @"$B/lane.rsp" -o "$B/bin/ffxii_recomp.exe"
```

The lane and main generated compile rules were checked to have identical flags: `-O3 -DNDEBUG -std=gnu++20 -O2 -g0 -fno-strict-aliasing -fnon-call-exceptions -ffp-contract=off -fno-fast-math -fno-slp-vectorize`, with the same SwARc include directory. No relift or `x86/lifted.h` change occurred.

## Incremental runtime-only scheme

The main generated objects are inputs, not Ninja outputs in the lane. `targets` excludes all 360 and selects the 20 non-generated objects plus local runtime archives. A runtime edit therefore compiles its owning object and any necessary runtime archive only, followed by the 13.46-second LLD link. It does not compile generated game code.

`--changed gen_000,...` retains selected lane-generated objects while reusing the other main objects, preserving the old helper's relift-debug workflow. A true incremental PE linker is not used; with the full relink at this cost it would add complexity without a demonstrated need.

## Optional generated archive

For environments where opening 360 objects is costly:

```bash
$L --build "$B" --main-gen "$G" gen-rsp "$B/gen-objects.rsp"
llvm-ar rcsD "$B/gen-full.a" @"$B/gen-objects.rsp"
$L --build "$B" --main-gen "$G" --gen-archive "$B/gen-full.a" rsp "$B/archive.rsp"
```

This emits the archive at the first generated-object position, bracketed by whole-archive/no-whole-archive. `--gen-archive` rejects `--changed`, preventing stale duplicate generated definitions. Building the 182 MiB deterministic archive took 20.918 s once.

The archive did **not** improve the contended measurement: direct LLD 149.943 s versus archive LLD 147.243 s. That small difference is not a quiet-machine win and the archive is optional, not the recommended default. Direct LLD is simpler and has the measured 13.458-second result.

## Reproduce the timing

With `R` set to a generated response file and the working directory set to its build tree:

```bash
hyperfine --style basic --runs 1 --warmup 0 --export-json gnu.json \
  "A:/msys64/usr/bin/bash.exe -lc 'source /a/AI/ffxii-win/env.sh; cd /a/AI/ffxii-win/lanes/coverage-build; nice -n 10 clang++ -O3 -DNDEBUG -static -Xlinker --no-as-needed @../kimi-build/rust.rsp -o ../kimi-build/bin/gnu-timed.exe'"

hyperfine --style basic --runs 1 --warmup 0 --export-json lld.json \
  "A:/msys64/usr/bin/bash.exe -lc 'source /a/AI/ffxii-win/env.sh; cd /a/AI/ffxii-win/lanes/coverage-build; nice -n 10 clang++ -fuse-ld=lld -Wl,--threads=4 -Wl,--strip-debug -Wl,--icf=none -O3 -DNDEBUG -static @../kimi-build/rust.rsp -o ../kimi-build/bin/lld-timed.exe'"
```

Raw JSON and logs are under `kimi-run/link/`.

## Runtime verification

The direct LLD executable starts and prints the expected CLI usage. The final executable produced by the Rust driver from the lane's own runtime objects passes the same check. This revision returns 2 for no game arguments; that is its normal usage path, not a linker failure.

More importantly, the same LLD executable completed both valid story-state A/B runs on Bhujerba map `0x317`: control and late saves loaded to field flags `0x400`, `talkables` returned 62 objects each, and the expected two story-locked NPCs changed placement. Neither run logged `FATAL`, `Unimplemented`, or an import-audit error. See `analysis/kimi-story-state.md`.
