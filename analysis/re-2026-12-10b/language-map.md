# Language setting -> folder / voice map (static, FFXII_TZA.exe, 2026-12-10)

Setting "Language" (VA 900b18; list at 1df0030, strings at 8c5904..): jp en fr de it es kr ch cn none (10 pointers, list index 0..9).

## Code
- 17e270: reads the setting string and returns a language id: jp=10, en=1, fr=2, de=3, it=4, es=5, kr=7, ch=8, cn=11, anything else=10. Ids 6 and 9 are never returned.
- 1d9400+0x230 (jump table 1d9770 on that id): builds a 3-byte folder code at [obj+0x1b8]: jp->"jp", en->"us" (default 1d9734, string 9005e0), fr, de, it, es, kr, ch, cn -> same two letters. Ids 6 and 9 -> "us".
- 473e80 (jump table 473ff4, id-1): title image folder /GameData/titleimage/<x>/ : en us, fr fr, de de, it it, es es, jp "in" (string d22658). kr/ch/cn: no folder letters (empty), falls back to the plain path.
- 1b44a0 (fonts, arg = id): id 1..6 -> font/us, 7 -> font/kr, 8 -> font/ch, 11 -> font/cn, everything else (jp 10, 9, <=0) -> font/jp. So fr/de/it/es share font/us.
- 20a800: regex (.*)(\\plan_master\\([a-zA-Z]+)\\event\\)(.*) pulls the language folder out of an event path (905958).

## Table
| setting | id | event/plan_master folder | titleimage | font |
|---|---|---|---|---|
| jp | 10 | jp (the exe also carries plan_master\in paths: 4,520 strings) | in | jp |
| en | 1 | us | us | us |
| fr | 2 | fr | fr | us |
| de | 3 | de | de | us |
| it | 4 | it | it | us |
| es | 5 | es | es | us |
| kr | 7 | kr | (none) | kr |
| ch | 8 | ch | (none) | ch |
| cn | 11 | cn | (none) | cn |
Exe path strings under plan_master: us, uk, de, es, fr, it, in (3,440 each, ch 4,520 with in) plus kr, cn. "uk" is present as a path but nothing in the code above selects it (en gives us). UNVERIFIED: whether "in" vs "jp" is the real archive folder for Japanese event data; the exe uses "in" in the title image and in plan_master strings but writes "jp" in effect_finish\jp and the 3-byte code.

## Voice
No separate voice-language setting found: the same id/folder code serves text and voice. Voice is per-language data in the same folders (.vpc voice files appear under kr/cn/ch event paths in the exe strings; other languages were not searched). UNVERIFIED: whether non-us folders ship alternate voice; en folder "us" is what the game uses for English voice and text.

## To ship a translation (mod)
1. Replace the table files in the folder the target setting resolves to (en -> us). Replacing a language you do not play only works if the user sets Language to it.
2. Replacing us is the only path that needs no setting change; fr/de/it/es need all files of that folder (the game tries the language path first, then falls back per the earlier note).
3. Fonts: fr/de/it/es reuse font/us, so accents must exist there; a new script (non-Latin) needs a font/kr|ch|cn style font entry (fontlist.ah) - only 4 font sets exist (jp us kr ch/cn).
4. Dialog: plan_master/<code>/event/..., menus: test_battle/<code>/binaryfile (per text-modding.md).
Not done: voice/vpc mapping, uk folder usage, consumer of the code at [obj+0x1b8].
