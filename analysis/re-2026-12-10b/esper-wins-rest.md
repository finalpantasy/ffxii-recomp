# esper-wins-rest (static, 2026-12-10b)
Source: agent-bossmap/dis/<map>.txt. No map-name strings in the dis, so boss identity is by pattern + game knowledge, not proof.

| boss | map | byte | win write | arm write / reads | confidence |
|---|---|---|---|---|---|
| Zeromus | 0x26A mrm_g01 | +0xA22 | =2 @0x311c (mrm_g01.txt:1123), after `PUSHII 1; CALLPOPA 0x547`, then `666 SYSTEM` | read (gate) @0x274b, 0x27e4, 0x2975, 0x29e7; no story store | high for "mrm_g01 owns +0xA22 boss win"; Zeromus identity by region (Stilshrine) |
| Chaos (candidate) | 0x113 naf_a02 | +0xA41 | =2 @0x33d5 (naf_a02.txt:1971), 0x547 pattern, then +0x221 = 27 (area progress) | armed =1 in naf_a01 @0x6544 (line 463; same script sets story s16=13, +0x221=10); gate reads in naf_a02 @0x244c, 0x3071, 0x3127, 0x439a | low-medium: +0xA41 is the last slot (late/extra boss) and the arm/win pair is in the same region, but naf also carries story writes, so it could be a story boss |
| Famfrit (candidate) | 0x228 rsn_a01 | +0xA28 | =2 @0x45569 (rsn_a01.txt:1549), then story s16 = 1090 | gate reads @0x44684, 0x45181, 0x45195 | medium: win chains into story (fits a story esper fight, Famfrit/Cid at Pharos per prior note) |
| alt for Chaos | 0x234 rsn_d01 | +0xA27 | =2 @0x44131 (line 295); no 0x547, no story, just `CALL 0x470` | reads @0x43ea4, 0x43f2a, 0x43f3e | low: optional-looking fight, unassigned |
| alt | 0x29E dgl_h01 | +0xA1F | =2 @0xa0cb (line 406), no 0x547 | many reads | low: unassigned |

Unresolved: neither Chaos nor Famfrit is pinned; needs the mrm_g01 map-id switch (~0x2ab5) or one live read of +0xA27/+0xA28/+0xA41 after the real fight.
