# ffxii-mod modding tools

Tools under `tools/ffxii-mod/src/tools/`. Every action is an op (CLI and MCP). Tests that need the game archive skip when it is missing.

## Event timeline editor (`events.rs`)

Lists EBP2 event scripts and decodes them into a timeline of their text lines.

Ops:
- `events_list {lang, map, find, limit, offset}` lists `ps2data/plan_master/<lang>/event/**.ebp`.
- `event_show {script}` returns the entry functions and the instruction count. Its timeline lists the text calls in code order, each with entry, pc, syscall and line index. It also gives every text line (`s <i>`, flagged if the timeline uses it), the syscall counts and the decode errors.
- `event_set_line {mod, script, line, text, whole}` encodes the new text and rebuilds the script. It then checks three things: the line reads back, no other line changed, and the decoded calls and instruction count are unchanged. Only after that does it snapshot the mod and write either a `patch/` line (`s <i> = text`) or the whole file under `files/`.

What is decoded:
- The header, entry table, code ranges and integer table.
- The 100-opcode table with its operand sizes (CALL is 0x58).
- A constant stack fed by PUSHI/PUSHII/PUSHI0-3. Text line ids are read from it for syscalls 0x82 (5 arguments, id in the second) and 0x14A (2 arguments).

What is not decoded: camera, wait and actor commands. They count as syscalls only, with no named fields.

Verified by tests: `op_table_sizes`, `op_events_list`, `op_event_show` and `op_event_set_line`. The last one writes both modes and decodes the written file again to find the edited line. An out-of-range line is refused.

Gaps:
- Timing values and opcode-level edits are not offered, because no field has been proven.
- An edited line was not checked in game by this tool. The text-merge path itself was checked before (`win-text4.log`).

## Texture workbench (`textures.rs`)

Ops:
- `tex_list {find, limit, offset}` gives each `.dds.phyre` path with its size, format, mip count and engine hash. The hash is XXH64 over [xxh64(mip0), dxgi, w<<32|h], as in the recomp's texture loader.
- `tex_export {path, out}` writes mip 0 to a PNG. Only the ARGB8 and BC5 formats are mapped. Other formats get no engine hash and are not exported or imported.
- `tex_import {mod, path, png}` encodes to the original format with a full mip chain. It writes `<mod>/textures/<hash>.dds` after a snapshot, then runs a texcheck: it parses the DDS again and checks the size, format, mip count and level byte sizes.
- `tex_diff {a, b}` compares two images per pixel.

Verified by tests: `xxh64_vectors` (published vectors), `op_tex_list`, and `op_tex_export_import_diff` (round trip on an ARGB8 character texture).

Gaps:
- The in-game load of an imported texture was not run by this tool. The loader path was verified before (`lanes/coverage-run/tload4`).
- Only ARGB8 is covered by the round-trip test. BC5 export and import are untested, and BC1-BC3/BC7 are not supported.

## Model swap (`models.rs`)

Ops:
- `models_list {find, limit, offset}` lists `*.dae.phyre` models under `chr/`, grouped by model root folder, with a file count.
- `model_check {target, source}` matches files by relative path, with the model id replaced by `{id}`. For each matched `.dae.phyre` it compares the class instance counts for PSkeletonJointBounds, PSkinBoneRemap, PNode and PMeshSegment from the cluster list headers. It also compares the texture and shader import names, and lists the files each side lacks (animation-like names are counted). It warns on every difference.
- `model_swap {mod, target, source}` runs the check, snapshots the mod and writes each matched source file at the target's archive path under `files/`. It then reads each file back.

Verified by tests: `root_and_key`, `op_models_list`, and `op_model_check_and_swap`. In that test a model checks clean against itself, and the bytes of a two-model swap match the source.

Gaps:
- In game: not run.
- Bone names and hierarchy are not compared, only counts.
- Animation compatibility is judged by file names only.
- Files without a counterpart stay original. That can mix the two models' parts.

## Sound bank tool (`sound.rs`)

Ops:
- `sound_list {find, limit, offset}` lists `.sab`, `.mab`, `.seb` and `.snd` files.
- `sound_entries {file}` shows the sabf/mabf magic, declared size and bank name, plus each stream's codec, offset, size, channels and rate. Streams are found by scanning for Ogg pages and HCA headers. An HCA stream's size is its header size plus blocks times block size.
- `sound_export {file, entry, out}` writes `.ogg` (page-walked) or the raw `.hca`. The output is checked to parse back to its own length.
- `sound_replace {mod, file, entry, input, whole}` replaces one stream with a file that matches it in codec, channels and rate (and cipher type, for HCA) and is no larger. The rest of the slot is zero-padded. It checks that the stream list parses back unchanged before the snapshot and write. With `whole`, it replaces the full bank if the magic matches.

Archive census, every 20th bank:
- All streams found in `.sab`/`.mab` are HCA. No Ogg Vorbis was found.
- `.seb` (SeBlock) and `.snd` (PKFL) hold no stream the scan recognizes.

Verified by tests: `op_sound_list_entries` and `op_sound_export_replace`. The second test exports an HCA stream, writes it back into its slot (the bank comes out byte-identical) and refuses an oversized input.

Gaps:
- Nothing is decoded or encoded: no WAV, Vorbis or HCA codec. Replacement HCA files must come from an outside encoder with the same cipher type.
- The sead material table is not parsed. The declared stream size and loop points stay at the old values, and a shorter stream is untested in game.
- The SeBlock and PKFL layouts are not decoded.
- The Ogg path is untested on game data, because the archive has no Ogg streams.
- In game: not run.
