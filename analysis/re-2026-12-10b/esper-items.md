# Esper key items 0xC012..0xC01E (static, 2026-12-10)

Mapping is INFERRED, not decoded directly: key item id = 0xC000 + license id (0x12-0x1E, save.md:210-217), and license id - 0x12 = executor/action id - 0x106 (13 Esper actions 0x106-0x112, order from coverage-audit.md:260: Belias = 0x106, Shemhazai = 0x10D .. Zodiark = 0x112, middle names in the listed order). Not confirmed: no boss-map script grants the item (win blocks in mic_d01 @0x44878 and gil_h01 @0xb38c only set the +0xA1D/+0xA24 byte = 2, then `666 SYSTEM`; no PUSHII 0xC01x anywhere); the grant is done by the engine (0x547 or SYSTEM 666), so scripts give no mapping.

| id | esper | source |
|---|---|---|
| 0xC012 | Belias | action 0x106 (audit :260 c73) |
| 0xC013 | Mateus | action 0x107 order |
| 0xC014 | Adrammelech | action 0x108 order |
| 0xC015 | Hashmal | action 0x109 order |
| 0xC016 | Cuchulainn | action 0x10A order |
| 0xC017 | Famfrit | action 0x10B order |
| 0xC018 | Zalera | action 0x10C order |
| 0xC019 | Shemhazai | action 0x10D (audit) |
| 0xC01A | Chaos | action 0x10E |
| 0xC01B | Zeromus | action 0x10F |
| 0xC01C | Exodus | action 0x110 |
| 0xC01D | Ultima | action 0x111 |
| 0xC01E | Zodiark | action 0x112 (audit) |

Check to settle it: read word [qword[0x1EEC0E8]+2] bit (id&0xF) after a win (esper-wins.md live check), or decode sub 0 words 0x106-0x112 from battle_pack section 61 (no decoder run here; Python barred).
