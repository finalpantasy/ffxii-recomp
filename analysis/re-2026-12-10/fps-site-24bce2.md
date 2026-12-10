# fps-site-24bce2: who opens gate 0x2F8F238, and what the chain is (static, 2026-12-10)

## Answer
- Gate writer: **0x26FB90** (only reached through thunk 0x26FF90) sets `byte [0x2F8F238] = 1` at **0x26FD56**. It runs when a map
  effect bank file **`CPS2Data\efb\<name>.efb`** finishes loading. The gate is cleared to 0 at 0x26FBC0 (inside 0x26FB90, before a reload)
  and at **0x26FF69** (0x26FF50, the unload path). Confidence: high (read).
- Feature: a **per-map effect bank** (magic `EFB0001`/`EFB0002` at 0x915780/0x915788), with up to two banks per map. The map's
  **MapRef** table (0x2099D88, filled by 0x268750, which references the string "MapRef" at 0x915720) names the bank IDs. Its effects are
  started by the per-frame **map gimmick/effect controller** 0x3E7EC0 (table 0x2B5D080). It is not battle code, not a summon, not a Mist
  Knack and not a menu. Confidence: medium-high for "per-map environment effect bank"; I could not identify which maps it is.
- 0x24BCE2 handling: **correct at 120+ fps**. The `-=2` at 0x24BCF5 is gated by `par_delay_24b9b0` (frame_rate.cpp case 0x24BCF5,
  `if (!FrameAdvance60()) undo the sub`). The only part left ungated is the `ax < 2 -> 0` branch at 0x24BCE8: an odd delay of 1 can end
  up to one frame body (1/R s) early. That is harmless. Confidence: high for the code path; the start delay itself has never been seen live.

## Chain (all VAs read with dis64/callers64/xref64)
Load side (opens the gate):
1. 0x3304A0 (map setup, called from 0x33037E) -> 0x32FB70 (and 0x32F9B8) registers callback **0x331990** through 0x2EACC0 (`lea rcx,[0x331990]` at 0x32FC08 / 0x32F9E7).
2. 0x331990 calls 0x378A60 twice: once for slot 0 with id = 0x264F40 (MapRef entry word +2), once for slot 1 with id = 0x264F10 (MapRef entry word +0). Entries are 8 bytes at `[0x2099D88]+[+4]`, indexed by map.
3. 0x378A60 unloads the old bank (0x378230 / 0x3784A0 -> 0x26FF50 clears the gate), then 0x377DC0 builds the path `CPS2Data\efb\` + name + `.efb` (string 0xD11110, suffix written at 0x377ED0..0x377EEE) and starts an async load with completion callback **0x3788F0** (`lea rax,[0x3788F0]` at 0x377F26).
4. 0x3788F0 -> 0x26FF90 (jmp) -> **0x26FB90**: checks the 8-byte magic EFB0001/EFB0002 (sets [0x2F8F29D] = 1/2), loops over `w[hdr+8]` effect records (0x24B3A0 per record, 0x3EDAD0), stores count/word fields to 0x2F8F239/0x2F8F23A and the data pointer to 0x2F8F228, then **sets 0x2F8F238 = 1** (0x26FD56).

Play side (needs the gate):
5. Frame body 0x22A490 -> 0x314020 -> 0x3E7EC0 (walks controller table [0x2B5D080]) -> 0x3E8020 -> 0x3E80B8 state switch -> 0x3E8350/0x3E8440/0x3E85B0/0x3E8690 -> **0x26FAD0(id, a, b)**. Other callers: 0x2620E0 (x2) and the thunks 0x473640 (from 0x342880/0x342CB0) / 0x50D360. 0x26FE50 is the stop path (clears bits in 0x2F8F23C[id]).
6. 0x26FAD0: `if gate && 0x24F680(lookup) == 0` -> 0x26F470(bank 0x2F8F228, 0x2F8F23A, 2, id, ...). At **0x26F8B4/0x26F8B8** it copies the record's word `+6` into the new object's start delay `w[obj+0x364]`, sets `+0x378 |= 0x100` and `w[+0x370] = 0x102`.
7. 0x24B9B0 (7 calls per body, list objects) counts `w[+0x364]` down by 2 per call at 0x24BCF5. 0x24BCE2 is the `cmp ax,2` in front of it.

## Why field and battle runs never reached it
The gate needs a map whose MapRef entry has a nonzero efb id **and** a controller entry in [0x2B5D080] that reaches a state calling 0x26FAD0.
The tested scripts (field play, battle actions 0x52-0x181, foe fights) were on maps without such a bank, or never reached that state.

## Scene / save
Not settled statically. I could not tie a specific map or save to it in budget. To find one: decode each map's MapRef entries
(8-byte records, words +0/+2 = efb bank ids), or list the files under `CPS2Data\efb\` in the VBF; the map IDs whose MapRef names a bank are the targets.
Good candidates: maps with scripted environment effects (for example weather or light shafts, falling debris, the Mist in Pharos and Henne Mines). These are unverified guesses.

## The one live check
At 120 fps on a map that loads a bank (a breakpoint or counter on 0x26FD56 fires): count 0x26FAD0 calls and measure the time from
0x26F8B8 (delay set) until the object leaves state 1 in 0x24B9B0. Pass: the time in ms matches 60 fps within 1/60 s.
Cheapest way to find the map: put a counter on 0x26FB90/0x3788F0 during a map-hopping route script and log the map id (0x265920) when it fires.

## Not done
- Not read: the meaning of the 0x3E80B8 states, or 0x37A270/0x37B190 (called from 0x3E8690).
- No map id named. The efb file list in the VBF was not checked.
