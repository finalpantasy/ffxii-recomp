# gtx-evscript

Decoder for the FFXII (Zodiac Age) EBP2 event scripts: opcode table, disassembler, story-flag map and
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
| `flags DIR.. [--only story\|shared\|all] [--story-writes TSV] [--out FILE]` | Which scripts read, write or compare each variable. Story variable summary and a cross-check against `analysis/maps/story-writes.tsv`. |
| `cfg FILE.. [--out DIR]` | One HTML page per script: inline SVG graph per function, no scripts, no network. |
| `verify DIR..` | Structural check of a corpus: every entry decodes to the end, labels and function starts land on instruction starts, label operands in range. |
| `arity DIR [--out FILE]`, `text-calls DIR` | Learn syscall argument counts (the built-in `data/ffxii-arity.json` came from this); rank candidate text syscalls. |

Adapters: `--ops FILE.json` replaces the opcode table (see `games/ffxii-evscript.json` for the full FFXII
table and `games/toy-adapter.json` for a minimal one-byte-opcode example). Fields per opcode: `op`, `name`,
`size` (0/1/2/4), `kind` (none, imm, intconst, var, call, float, req, tag, label, abs, rel, raw),
`flow` (next, jump, cond, ret, halt), `pops`, `pushes`, `conf`, `note`. Top level: `game`, optional
`text_calls`. Also `--arity FILE` and `--text-calls ids`. A GAW FF9 table plugs in the same way; the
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

## Open items

- No syscall is confirmed to show text, so listings carry the whole text section instead of inline strings
  unless `text_calls` is given.
- REQ-family semantics are guesses. Syscall arity is statistical (mode of stack depth over the corpus),
  not read from the exe; unknown arity consumes the whole stack.
- Not run against the live game; the behavior checks are from the handlers and the exe tables only.

## Proposed INDEX row (text only)

| `tools/gtx/crates/evscript` | `gtx evscript`: FFXII EBP2 event-script decoder (opcode table checked against the exe, disassembler, story-flag map, CFG HTML, corpus verify, adapter tables for other games) |
