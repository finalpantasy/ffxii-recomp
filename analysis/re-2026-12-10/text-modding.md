# FFXII TZA text system for modders (static, 2026-12-10)

Sources: lanes/coverage/analysis/formats/{text,modding-quickstart,vbf-runtime-read-path}.md, src/overrides.cpp, src/settings.cpp. Nothing was run. Statements marked UNVERIFIED are not backed by those docs.

## 1. Where the text lives (archive FFXII_TZA.vbf, lowercase paths with /)

| Kind | Path | Format |
|---|---|---|
| Dialog, cutscene subtitles | ps2data/plan_master/<lang>/event/<area>/<script>/<script>.ebp | EBP2 script, text section (829 of 1,115 en scripts, 17,327 strings) |
| Menus, help, battle messages | ps2data/image/ff12/test_battle/<lang>/binaryfile/*.bin (27 st2e tables) | st2e string tables |
| Item / ability / command / character names | word table = section 61 of battle_pack.bin (same folder) | word table (sub-table 1 = weapons, armor, items; 3 abilities; 4 battle commands; 8 characters, enemies) |
| Battle messages | section 2 and 57 of battle_pack.bin | st2e |

- The game opens battle_pack.bin only. It never opens battle_message.bin or word.bin, so edit the pack.
- jsondata/cutscenes/<name>.json holds no subtitle text.
- Not covered yet: the in/ copies of menu01.bin and board_*.bin, and every non-us language folder.

## 2. Encoding and control codes

- One byte per glyph, a custom table (not ASCII, not UTF-8). 0x20-0x39 A-Z, 0x3A-0x53 a-z, 0x85-0x8E 0-9, 0x04 space, 0x02 line break, 0xA0-0xAF punctuation (& * / _ + - = , . ; : \ ' " ( )). Full table in text.md. Accented letters past z are unchecked.
- Escapes in ff12text.py JSON: a raw byte shows as {XX}; 0xB4/0xB5 (the { and } glyphs) also show as {XX}; line break shows as \n.
- 0x0E + 5 argument bytes.
- 0x0F + code byte + argument bytes (>= 0x80). Argument count depends on code; the tool uses the count most often seen, but rebuilding is byte-exact either way.
  - Dialog lines usually start `{0F 2F 81 80}{0F 21}{0F 27 81 80}`. Keep this prefix.
  - `{0F 2E 80 80}` = a number (gil amount etc.).
- 0x03 = probably a page break inside a dialog box.
- Colors, character-name and button-icon codes: the docs do NOT decode them. Most 0x0F codes are unknown (text.md "Not done"). To find one: dump a line that shows the color or name in game, and read the {0F xx ..} group. UNVERIFIED which code is which.

## 3. How the game picks the language

- The path carries the folder: us for English (also in, and others for other languages). The archive has per-language folders; the game tries them in order and the earliest existing path wins (title image: us/ before in/).
- The setting is "Language" in the game settings, values jp, en, fr, de, it, es, kr, ch, cn (src/settings.cpp kLanguage). UNVERIFIED: the exact mapping of each value to a folder name (en -> us is the only one seen). Other-language folders were never checked against these tables.
- Practical rule: mod the folder the game actually opens. Boot with FFXII_MODS_LOG=1 and read the opened paths; edit those.

## 4. How the override and text merge works

1. The recomp's VFS open (0x59EE90) checks loose files before the archive. A mod is a folder under <game dir>/mods (or FFXII_MODS_DIR) with mod.ini and files/<archive path>. Paths must be lowercase (a CASE label means it never loads on Linux).
2. src/mods.cpp BuildIndex scans the mods, builds the index, and calls MergeModText (text_mods.h) with the VBF archive (g_vbf) for the originals. Each text file that several mods change, either as a whole copy or as patch/<archive path>.txt lines, is merged unit by unit and served from memory (g_text.files, used in Find). A file only one mod ships whole is served as is. Report goes to mods-report.txt and the log.
3. Merge rules:
   - Strings merge whole. Same bytes = "identical"; different = "priority" (higher priority, then smaller id, wins).
   - Records merge by byte. Relative ops (+= -= *= |= &~=) apply last, lowest rank first.
   - A whole copy that changes the string count cannot merge: the best-ranked one is used, others "needs-patch".
   - Not supported: edits that change the number of strings or entries in the patch route.
4. Patch line keys: `s <i>` string i of an EBP2/st2e file; `w <t> <e>` word table t entry e; in battle_pack.bin prefix `p <k>` (k = section). Index i = position in the ff12text.py dump list. Text uses {XX}, \n, \\. Word entries start `{00}{00}`. One space after = is dropped. Lines starting # are comments.
5. Verification in the docs: byte-exact rebuild of 857 text files; in game, a rebuilt ene_a0200.ebp subtitle and a battle_pack.bin with " (mod)" on command names both showed.

## 5. Worked example

Mod folder: <game>/mods/rename-demo/

    rename-demo/
      mod.ini
      patch/ps2data/image/ff12/test_battle/us/binaryfile/battle_pack.bin.txt   (item name, merge-safe)
      files/ps2data/plan_master/us/event/<area>/<script>/<script>.ebp          (dialog, whole copy)

mod.ini

    id = rename-demo
    name = Rename Demo
    version = 1.0
    priority = 0

### A. Replace one item name (patch, merges with other mods)

1. Find the entry: `python -I tools/ff12text.py dump battle_pack.bin -o pack.json` (extract it first with `python tools/vbf.py extract <vbf> "*test_battle/us/binaryfile/battle_pack.bin" <work>`). Find the item in the word section (section 61, sub-table 1: weapons/armor/items). Note its sub-table t and entry e. (The docs give Broadsword = `w 1 1`, so an item is `p 61 w 1 <e>`.)
2. Patch file lines:

       # rename entry 1 of sub-table 1 (Broadsword)
       p 61 w 1 1 = {00}{00}Mythril Edge

   Keep `{00}{00}` first. English entries may carry a plural suffix after {00}{09} and an article; keep those if the entry has them, since only what you write replaces the entry. Check the dump for the entry's full form.
3. Run `ffxii_recomp --mods-list` and read mods-report.txt: the file should show as patched/merged, no problems.

### B. Replace one dialog line (whole-file copy, or a patch)

1. Find the script: boot with FFXII_MODS_LOG=1 and watch for the .ebp opened during the scene, then `python tools/vbf.py extract <vbf> "*ps2data/plan_master/us/event/<area>/<script>/<script>.ebp" <work>`.
2. `python -I tools/ff12text.py dump <script>.ebp -o lines.json`; edit the `text` of one entry. Keep the leading `{0F 2F 81 80}{0F 21}{0F 27 81 80}` and any `{0F ..}` groups.
3. Either:
   - whole copy: `python -I tools/ff12text.py build <script>.ebp lines.json -o <mod>/files/ps2data/plan_master/us/event/<area>/<script>/<script>.ebp` (blocks other mods that edit the same script), or
   - patch (merge-safe): add `patch/ps2data/plan_master/us/event/<area>/<script>/<script>.ebp.txt` with `s <i> = {0F 2F 81 80}{0F 21}{0F 27 81 80}New line text` where i = index in lines.json.
4. `python tools/vbf.py mods <vbf> <mods dir>`: expect OVERRIDE (or NEW). SAME means no change; CASE means rename to lowercase.
5. Run the game and confirm the line shows in the cutscene. Text longer than the box may not wrap; use \n.

## 6. Gaps

- Color / name / button control code meanings; accented letters past z; non-us language folders; whether records added past a table's original count are used by the game; the `tools/ff12text.py` path is relative to the coverage lane (lanes/coverage/tools/ff12text.py is not in the listing I saw, text.md names it).
