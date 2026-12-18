# gtx-evscript

Decoder for the FFXII (Zodiac Age) EBP2 event scripts: opcode table, disassembler, syscall table, story-flag map and
control-flow graphs. Run as `gtx evscript <cmd>`; for fast iteration build the stand-alone
`gtx-evscript` binary (`cargo build --release -p gtx-evscript`).

Scripts come from the owner's own game (`ffxii-dev vbf-extract --glob 'ps2data/plan_master/us/**/*.ebp'`)
into a local folder. Nothing extracted goes into git; this crate holds code, tables and synthetic tests.
Exit codes: 0 pass, 1 findings, 2 bad usage. Output is JSON, listings or self-contained HTML.

## Commands

| Command | What it does |
|---|---|
| `optable [--exe FFXII_TZA.exe]` | Print the opcode table. With `--exe`, re-read all 100 records from the exe's own table (0x1EFEA50) and jump table (0x261DF8) and report any mismatch. |
| `dis FILE..` | Disassemble every entry and function: offsets, bytes, operands, labels, expression notes (`if !(story == 1) goto L`). The text section is listed at the end. |
| `syscalls --exe FFXII_TZA.exe [--jumptables TSV] [--out FILE] [--reaches LO:HI] [--depth N]` | Read the syscall tables and each handler's argument count from the exe, compare with the old statistical counts, and (`--reaches`) list the syscalls whose code gets into an address range. `--out` writes `data/ffxii-syscalls.json`. |
| `flags DIR.. [--only story\|shared\|all] [--story-writes TSV] [--out FILE]` | Which scripts read, write or compare each variable. Story variable summary and a cross-check against `analysis/maps/story-writes.tsv`. |
| `cfg FILE.. [--out DIR]` | One HTML page per script: inline SVG graph per function, no scripts, no network. |
| `verify DIR..` | Structural check of a corpus: every entry decodes to the end, labels and function starts land on instruction starts, label operands in range. |
| `arity DIR [--out FILE]`, `text-calls DIR` | Learn syscall argument counts (the built-in `data/ffxii-arity.json` came from this); rank candidate text syscalls. |

Adapters: `--ops FILE.json` replaces the opcode table (see `games/ffxii-evscript.json` for the full FFXII
table and `games/toy-adapter.json` for a minimal one-byte-opcode example). Fields per opcode: `op`, `name`,
`size` (0/1/2/4), `kind` (none, imm, intconst, var, call, float, req, tag, label, abs, rel, raw),
`flow` (next, jump, cond, ret, halt), `pops`, `pushes`, `conf`, `note`. Top level: `game`, optional
`text_calls` (an id, or `{"id": 330, "arg": 1}`: argument 1, low 24 bits, is the string index). Also `--arity FILE` and `--text-calls ids`.
`dis` shows the string at each known text call (`; text[44] "..."`); with `--no-text` it shows only the
reference (`; text[44] len=449`), which is what committed evidence may contain. A GAW FF9 table plugs in the same way; the
container parser (`ebp.rs`) is FFXII-specific, so another game needs its own container reader as well.

## Evidence

1. **Opcode table.** The interpreter loop is at 0x25E570. It fetches one byte, reads a u16 operand when
   op >= 0x47, dispatches op <= 0x63 through the jump table, and advances by the i16 length in the op table.
   `optable --exe` re-reads all 100 records (name, VM length, operand type, handler): 0 mismatches against the
   built-in table. Per-opcode `conf`: `exe` (behavior read from the handler), `exe-name` (name and length
   from the exe, behavior inferred), `guess` (marked as a guess; the REQ family is here).
2. **Disassembly.** `dis` on map and event scripts: jump targets land on labels, `PUSHV story; PUSHII n;
   OPEQ; POPXNCJMP` renders as the `if` the interpreter executes (POPXNCJMP jumps when the popped value is 0).
3. **Flag map.** Over 1114 scripts: 0 decode errors; 313 distinct story values written by 169 scripts; 495
   scripts with story gates; 45 scripts whose story variable index is not 0. Cross-check against the 421
   pairs in `story-writes.tsv`: 315 confirmed, 106 explained (the pattern scan wrote to v0, which is not the
   story variable in that script), 0 unexplained; 363 decoded story writes the tsv misses.
4. **Verify.** 1114 scripts, 26,390 entries, 13.5M instructions, 156,895 function starts and 1.83M labels
   checked, 0 findings. One file (`evt_t0020`) is not an EBP2 container and is reported as unreadable.
   Independent earlier decode (`lanes/coverage-run/agent-ebpdis`): 708/708 map scripts, 0 unknown opcodes.

## Syscalls (read from the exe)

- **Dispatch.** CALL and CALLPOPA go to 0x2621D0. The id's high bits pick one of 16 namespaces (pointer
  table 0x2B57EF0, filled by 0x3DC2D0: 0, 3, 5, 7 have their own tables, the rest share 0x1F26720), the low
  12 bits index 0x20-byte records `{start, poll, unused, result}`.
- **Argument counts.** `start` and `result` receive the operand stack in r9 and pop their own arguments
  (0x267DB0 float, 0x267E10 int; default-argument wrappers push constants first). The count is the net
  drop of the stack depth, traced through the callees. 1,927 syscalls: 1,827 `exe` (one result on every
  path), 100 `guess` (paths differ, an indirect call or jump holds the stack, or a loop). `dis` and `cfg`
  use this table; `data/ffxii-arity.json` (statistics) is kept only for the comparison.
- **Against the statistics:** of 1,169 ids the corpus calls, 1,056 agree, 66 differ and 47 have no record.
- **Text, confirmed live** (2026-12-17, release v0.4.0 exe, hidden and muted, Luau hook on 0x2621D0 logging
  id and top-of-stack arguments; logs and screenshots under `A:/AI/ffxii-win/gtx-syscalls/evidence/`):
  - `0x82` (5 args): cutscene subtitle. Loading the newest save plays a scripted scene; each new line had
    a `0x82(0, 0x01000000|n, 960, 985, 4)` with n rising by one, and `ene_a0200` `text[16]` was on screen.
  - `0x14a` (2 args): dialog window. Talking to the Aerodrome counter (map 0x314, talk id 100011) logged
    `0x14a(0, 0x0100002C)`, and `rbn_b01` `text[44]` was the window's text.
- **Not confirmed:** `--reaches 0x2e1600:0x2e2000` (the message window module) lists 72 candidates, among
  them 0xd-0x23, 0x8a, 0x8b, 0x1a8 and 0x145. Reaching the module does not show that a call displays text,
  so they are not in the adapter.

## Open items

- Text syscalls other than 0x82 and 0x14a (choices, tutorial boxes, system messages) are not confirmed;
  0x145 and 0x2c2 carried string-like arguments during the talk.
- The 100 `guess` counts are unchecked in game.
- REQ-family semantics are guesses.

## Proposed INDEX row (text only)

| `tools/gtx/crates/evscript` | `gtx evscript`: FFXII EBP2 event-script decoder (opcode table checked against the exe, disassembler, story-flag map, CFG HTML, corpus verify, adapter tables for other games) |
