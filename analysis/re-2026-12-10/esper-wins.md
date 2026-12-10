# esper-wins (static, 2026-12-10)

Source: EBP disassembly `lanes/coverage-run/agent-bossmap/dis/<map>.txt` (VAs below are script offsets in that file), exe `FFXII_TZA.exe`.

## Model (high confidence)
- Save bytes `+0xA00..+0xA41` (u8, same base as the known Ultima `+0xA24`) are one boss state byte per boss/esper/elite map: **0 = not seen, 1 = armed (fight can start), 2 = won**. Every boss map writes `2` exactly once, after the fight end (`CALLPOPA 0x59a` where present) in a block `PUSHII 1; CALLPOPA 0x547; PUSHII 2; POPV <byte>` (36 maps have this exact pattern, rg over dis/).
- The `0 -> 1` step is an "arm on event" script, not a fight-start marker. Zalera proves it: `mic_d01.txt:25-31` fn2 event @0x43997: `if (+0xA1D != 2) +0xA1D = 1` (store @0x439a4). So a byte at 1 during the fight means "armed, not won"; this is why c4653 read `+0xA1D = 1` throughout.
- Touch regions start the fight only when the byte `== 1` (gil_h01 fn2 touch @0xa83a: `PUSHV +0xA24; ==1; POPXNCJMP` then `0x599`; ztc_d01 @0x293a and @0x2ec9 the same for `+0xA25`). Writing 0 (as c4651-c4653 did) only works because the map's event re-arms it to 1.

## Table
| esper | map id / name | gate byte | win write (script VA, file:line) | confidence |
|---|---|---|---|---|
| Zalera | 0x047 mic_d01 | +0xA1D (armed 1 @0x439a4 if !=2; touch fn2 @0x44ccc, 0x599) | +0xA1D = 2 @0x44878 (`mic_d01.txt:1684`), then `666 SYSTEM` | high |
| Ultima | 0x378 gil_h01 | +0xA24 == 1 (fn2 touch @0xa83a, line 4925) | +0xA24 = 2 @0xb38c (`gil_h01.txt:6152`) | high (matches live c4653) |
| Cuchulainn | 0x156 grm_f01 | +0xA1C (touch fn2 @0x4fea, 0x599) | +0xA1C = 2 @0x4d9b (`grm_f01.txt:4849`) | high (map is Garamsythe; pattern) |
| Adrammelech | 0x24E ztc_d01 | +0xA25 == 1 (@0x293a line 1620, @0x2ec9 line 2198) | +0xA25 = 2 @0x26fc, 0x2de8, 0x3377, 0x3906, 0x3e95 (5 copies, one per region; lines 1351/2081/2659/3237/3815) | high |
| Exodus | 0x0DF mnt_c01 | +0xA23 | +0xA23 = 2 @0x16a8 (`mnt_c01.txt:1262`), 0x547 pattern + `666 SYSTEM` | medium (mnt = Mosphoran Highwaste, by name) |
| Zodiark | 0x2DD hne_e01 | +0xA1B | +0xA1B = 2 @0x15bc (`hne_e01.txt:933`), 0x547 pattern + `666 SYSTEM` | medium (hne = Henne Mines) |
| Zeromus | mrm_g01 (Stilshrine) | +0xA22 | +0xA22 = 2 (0x547 pattern hit; VA not pulled) | low: mrm_e01 (+0xA21 = 2 @0x22ff, then a STORY store @0x2320) is the story boss (Mateus), so the optional one is likely mrm_g01 |
| Chaos | not resolved | candidates: naf_a02 +0xA41 (0x547 pattern), dgl_h01 +0xA1F (=2 @0xa0cb, no 0x547) | - | low |
| Famfrit | story (Pharos, Cid) | candidates rsn_d01 +0xA27 (=2 @0x44131), rsn_a01 +0xA28 (=2 @0x45569, then story 1090) | - | low |

Side find: `mrm_g01` @~0x2ab5 is a switch on a map id (0x156 -> +0xA1C, 0x221 -> +0xA0D, 0x1B6 -> +0xA1A, 0xDF -> +0xA23, ...) writing a code to save `s32 +0x910`: a per-boss lookup keyed by map id; reading it fully would pin the remaining map <-> byte pairs.

## Acquired (license board) bit
- Esper ownership is a key item, not the boss byte: ids 0xC012..0xC01E (13 Espers; license ids 0x12-0x1E). The license learn check 0x323D10 returns 5 ("Esper not obtained") without it (`analysis/formats/save.md:210-217`).
- Category 0xC getter 0x2FD420 (disassembled): `tbl = 0x1EEBCC0 + (id>>12)*0x58`; `p = qword [tbl+8]` (= qword at VA **0x1EEC0E8**, zero in the file, filled at runtime); owned = bit `(id & 0xF)` of `word [p + ((id & 0xFFF) >> 4) * 2]`. All 13 espers sit in one word: bits 2..14 of `word [p + 2]`.
- Esper -> id order (which of C012..C01E is which) not resolved here; the menu list at 0x2170436 shows ids in order of acquisition.

## Proof of a win (memory reads)
1. `u8 [save + 0xA1D] == 2` (Zalera), `+0xA24 == 2` (Ultima), `+0xA1C` Cuchulainn, `+0xA25` Adrammelech, `+0xA23` Exodus, `+0xA1B` Zodiark. Use the same save base the c4653 Ultima read used.
2. Ownership: `p = qword [0x1EEC0E8]`; `word [p+2]` gains one new bit after the win (and the key-item list at 0x2170436 gains a 0xC01x id).

## One live check
Load the c4653 post-Zalera state (or rerun its recipe), read `u8 save+0xA1D` (expect 2) and `word [qword[0x1EEC0E8] + 2]` before and after the fight; one new bit = Zalera's key item id.
