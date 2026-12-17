# gtx savediff

Decodes two saves with a layout file and lists the changed fields by name.

```
gtx savediff A B --layout games/ffxii-save-layout.json [--raw] [--only PREFIX] [--limit N] [--no-unmapped]
```

- JSON on stdout. Exit 0: identical, 1: differences, 2: bad usage or unreadable or undecodable input.
- Each changed field is a finding (`kind: changed`) with `field`, `offset`, `type`, `a`, `b`, `delta`
  and, for enum fields, `a_label`/`b_label`. `kind: size` appears when the decoded blocks differ in length.
  `kind: unmapped` summarizes changed bytes that no named field covers (count, range count, first 50
  ranges), which shows what the layout still lacks.
- `--raw`: both inputs are already-decoded blocks, so the layout's `containers` are skipped.
- `--only PREFIX` lists only fields whose name starts with PREFIX (counts still cover all); `--limit N`
  caps the listed fields; `--no-unmapped` drops the unmapped finding.

## Layout file

```json
{
  "name": "...",
  "containers": [ {"op": "magic", "text": "SAFH"}, {"op": "strip", "bytes": 12},
                  {"op": "rc4", "key": {"md5_rotating": {"text": "...", "len": 31, "rotation_at": 8}}},
                  {"op": "zlib"} ],
  "fields": [ {"name": "map", "offset": "0x1244", "type": "u32", "fmt": "hex"},
              {"name": "chars", "offset": "0x2200", "count": 40, "stride": "0x1C8", "labels": ["optional", "index names"],
               "fields": [ {"name": "hp", "offset": "0x50", "type": "u32"} ]} ]
}
```

Container ops, applied in order to the file bytes: `magic` (`text`, `at`), `strip` (`bytes`), `take`
(`offset`, `len`), `rc4` (`key`: `{"hex"}`, `{"md5_text"}` or `{"md5_rotating": {text, len, rotation_at}}`,
the last meaning MD5 of `len` bytes of the text starting at the u32 stored at `rotation_at` of the original
file), `xor` (`byte`), `zlib`, `gzip`, `expect_len` (`bytes`). Another game with a different container adds ops
in `src/container.rs`.

Fields: `type` is u8/i8/u16/i16/u32/i32/u64/i64/f32/f64, `str` or `bytes` (both with `len`); `enum` maps value
to label; `fmt: "hex"` shows integers in hex; `count` + `stride` makes an array named `name[i]` (or
`name[label]`); `fields` makes a record, whose subfield offsets are relative to the record. Numbers may be
`"0x..."` strings.

## Games

- `games/ffxii-save-layout.json`: FFXII Zodiac Age (header, story/map ids, both 40-record character tables
  from `analysis/formats/save.md`). The key rule comes from `tools/ffxii-story/src/codec.rs`; the doc does not
  give it. It describes the 353,936-byte image (saves 000-010 and 180-199); saves 011-030 inflate to 321,168
  bytes and their later offsets differ, so use `--only` for the header fields there or write a second layout.
- Spira and GAW/FF9: **no layout yet.** I found no save file or format description for either in the repos I
  was allowed to read (searched `A:\dev\gaw` and `A:\dev\spira\studio` for save formats), and I did not invent
  one. A layout needs only the container steps above (or `--raw`) plus real offsets from a file; send me a
  sample or doc and it is a short JSON file.

## Evidence

Unit tests (10, synthetic data, including an encode/decode round trip with key rotation and the RC4 test vector):
`CARGO_TARGET_DIR=A:/AI/ffxii-win/cargo-target-gtx-savediff cargo test --release -p gtx-savediff`.

Real run, two of the owner's own saves (read only, not in git): `evidence/ffxii-001-vs-002.json`
(`FFXII_001` vs `FFXII_002`: both decode, 98 of 1,536 named fields changed, e.g. playtime frames 1643381 to
1744863, slot 1 to 2, character 0 max HP 575 to 606; 342 changed bytes are not in the layout yet). The same save
against itself exits 0 with no findings; a missing file exits 2.

## Proposed INDEX.md row

| gtx savediff | `gtx savediff A B --layout L.json [--raw]` | Diff two saves by named field from a JSON layout (container steps: magic, strip, rc4 with md5 keys, zlib; fields: offset/type/enum/array). FFXII layout in `tools/gtx/games/`. Exit 0 same, 1 differs, 2 bad input. | `tools/gtx/crates/savediff` |
