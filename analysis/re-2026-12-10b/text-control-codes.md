# FFXII TZA text control codes (static, 2026-12-10) - NOT DECODED, budget hit

Budget: 20 tool calls, static only. Exe `re/orig/FFXII_TZA.exe`, image base 0x120000, VAs are image VAs.
Result: the text renderer's byte dispatch was NOT found. No row below is confirmed from the exe.

## Table (status per byte)

| byte | meaning | args | handler VA | source / confidence |
|------|---------|------|------------|---------------------|
| 0x02 | line break | 0 | not found | static-1210/text-modding.md (data), high |
| 0x03 | page break / wait for input (probable) | 0 | not found | text-modding.md, guess |
| 0x04 | space | 0 | not found | text-modding.md, high |
| 0x0E | unknown (color? icon?) | 5 bytes | not found | text-modding.md byte counts, high on length only |
| 0x0F | escape: code byte + args (args >= 0x80); colors / char-name / button icon are most likely sub-codes here | 1 + n | not found | text-modding.md, meanings unknown |
| 0xB4/0xB5 | literal { } glyphs | 0 | - | text-modding.md |

## What was searched (so the next run does not repeat it)

- Full linear disasm of .text (dis64 121000..8c1635, 2.1M lines, 1.7 s) then awk scans:
  - 4 KB windows with byte compares against 0x0E AND 0x0F AND 0x02/0x03: **zero windows**. So the dispatch is not an if-chain on raw constants; it is a jump table (after `sub`/`add` bias) or a lookup table.
  - Windows with both `cmp x,0xe` and `cmp x,0xf`: 1ec000, 2a3000..2b5000, 369000..36b000, 41e000, 425000, 580000 and others.
- Rejected: `sub_23f8b0` switch at 0x23f9e2 (`add eax,-3; cmp eax,0x20`, byte table 0x11fb9c+base) is a UI state switch, not text. `sub_3698e0` / `sub_369990` (`cmp al,0xf` at 0x369945 / 0x369a05) are string copy/format helpers using `sub_17d2e0`, not a glyph loop.
- Font load: `sub_1b44a0` picks `GameData/D3D11/ArtData/font/<lang>/fontlist.ah` (us = 0x8f8620). UI sprite draw callers are in 0x242700..0x248000 (ps-glyphs.md).

## Next steps (cheapest first)

1. From `sub_1b44a0`, follow the font object global it stores; xref64 that global to find the glyph-metric reader; its caller loop over the string is the renderer.
2. In that loop look for `movzx r, byte [p]` followed by `cmp r,0x20 / jb` (control range below 0x20) and a jump table; dump the table (byte index table + dword offset table, both relative to image base like 0x23f9e9).
3. Alternative: scan the asm for `movzx eax, byte ptr [..]` then `add eax, -2` or `cmp eax, 0x1f/0x0f` within 3 lines followed by `jmp reg` (the awk in this run only matched cmp+jmp, not the bias form for small ranges).
4. Runtime check (cheaper than more static): breakpoint on reads of a known dialog string buffer in the recomp, then step to the dispatch.
