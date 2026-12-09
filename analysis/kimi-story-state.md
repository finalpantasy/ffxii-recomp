# Kimi: story-state save tool

Date: 2026-12-08. Lane: `kimi-lane`.

## Deliverable

`tools/ffxii-story` is a Rust CLI for inspecting and changing story state in a save copy. It supports:

```text
ffxii-story inspect INPUT [--read OFFSET:WIDTH]...
ffxii-story set INPUT OUTPUT [--story N] [--map N] [--entrance N]
              [--flag OFFSET:WIDTH:VALUE]... [--force]
```

Numbers accept decimal or `0x` hexadecimal. Field widths are 1, 2, or 4 bytes. `--map` also updates the load-list map copy at save `+0x4C`. `--flag` changes arbitrary script variables without requiring a built-in list of event flags.

The codec verifies the SAFH header, key rotation, zlib stream, inflated size, and both CRC copies. It preserves the original rotation, repairs CRC at `+0` and `+0xE200`, and decodes the encoded output back for byte-for-byte comparison before creating the output. Input and output must be different files. Existing outputs are refused unless `--force` is explicit.

`flate2` supplies zlib. MD5, RC4, and CRC32 are local and covered by published-vector tests. No game data or saves are committed.

## Static fields and gates

Offsets are relative to the inflated image and guest block base `0x2164280`:

| Field | Offset | Width |
|---|---:|---:|
| Story / `global_flag[0]` | `0x200` | u16 LE |
| Load-list map copy | `0x4C` | u32 LE |
| Entrance | `0x1240` | u32 LE |
| Map | `0x1244` | u32 LE |

The aerodrome EBP variable tables resolve story as save-memory position zero, signed 16-bit. Accesses use variable entry 1 (`48/49 01 00`), so a parser must not assume the older `48/49 00 00` pattern. Generic save-memory variables resolve as `0x200 + pos`, with width determined by the variable-table type.

Verified placement gates:

| Map / object | Gate | EBP evidence |
|---|---|---|
| Rabanastre Aerodrome `0x314`, Archades-destination counter `0x10002A` | story `>= 4000`; no other saved variable in this branch | `rbn_b01.ebp` file offset `0x18E35` |
| Bhujerba Aerodrome `0x317`, `0x10001E` | story `>= 4100` for its late position | `byu_b01.ebp` file offset `0x243B0` |
| Bhujerba Aerodrome `0x317`, `0x10001F` | story `>= 5150` for its late position | `byu_b01.ebp` file offset `0x244B7` |

Story alone is sufficient for these three branches. Other script state can remain inconsistent with a real playthrough. The Nono/Deathgaze-family director deliberately disables that special group above story 5000, so no single story value places every object simultaneously. Side variables such as save `+0x8AA` and `+0xC40` are not needed for the ordinary NPC A/B and were left unchanged.

## Host verification

Build and test:

```bash
CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-kimi \
  cargo test --manifest-path tools/ffxii-story/Cargo.toml
CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-kimi \
  cargo build --release --manifest-path tools/ffxii-story/Cargo.toml
```

Result: 5/5 tests pass (MD5, RC4, CRC32, save roundtrip at rotations 0/1/17/31, and argument parsing).

Real save 029, writing only under `kimi-run/story`:

```bash
S=path/to/FFXII_029
D=A:/AI/ffxii-win/cargo-target-kimi/release/ffxii-story.exe
$D inspect "$S" --read 0xC40:1
$D set "$S" A:/AI/ffxii-win/lanes/kimi-run/story/FFXII_029.base \
  --story 1660 --map 0x317 --entrance 0
$D set "$S" A:/AI/ffxii-win/lanes/kimi-run/story/FFXII_029.late \
  --story 5150 --map 0x317 --entrance 0
```

The original decoded image is 321,168 bytes with rotation 22, story 1660, map `0x215`, entrance 9, CRC `FC982776`, and `+0xC40 = 0`. Both output copies decode at the same size and rotation. The control has story 1660, map `0x317`, entrance 0, CRC `0418C8BF`; the late copy has story 5150, map `0x317`, entrance 0, CRC `2D20F22C`. `+0xC40` remains zero.

## Live one-map A/B

Each side used the same LLD-linked recomp, copied data folder, hidden desktop, dummy audio, 800x600 low settings, BelowNormal priority, port 7770, and a 360-second watchdog. Each was stopped by its recorded PID through `ffxii-dev stop`. The valid runs were control PID 93344 and late PID 93808. An earlier title-only attempt and an original-map run were rejected as placement evidence.

After loading, both runs reported field flags `0x400`, map `0x317`, entrance 0. `ffxii-dev talkables` produced 62 object rows in each:

| Story | Placed | Unplaced | Difference |
|---:|---:|---:|---|
| 1660 | 30 | 32 | Control |
| 5150 | 32 | 30 | Two additional placed objects |

Exactly the predicted rows changed:

| Talk object | Story 1660 | Story 5150 |
|---|---|---|
| `0x10001E` | `(0,0,0)`, unplaced | `(69.28,0,115.99)`, talk point `(67.68,115.99)` |
| `0x10001F` | `(0,0,0)`, unplaced | `(58.46,0,112.00)`, talk point `(60.26,112.00)` |

The late log contains no `FATAL`, `Unimplemented`, or `audit:` line. This verifies the story-only placement prediction and the save codec end to end. It does not claim a coherent full late-game playthrough state.
