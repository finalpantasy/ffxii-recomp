# Hunt (mark) coverage plan (static, 2026-12-10)

Sources: reports/hunts.md, coverage/analysis/coverage-audit.md (rows 273-274, 311, 340, 396, 419-420), agent-bosstable/{joined,bosses2}.tsv, agent-bossmap/dis/*.txt, agent-bossmap/tmp/names8.tsv, agent-clan/notes.md. No game run.

## 1. What is proven
- Only 1 of 45 hunts is verified end to end: Bill 5 White Mousse (audit row 311, c3400): accept at 0x130 (rbn_a16, notice board talk 10000A), petitioner Sorbet on 0x133 (rbn_a19, Westgate, tp 33.3 64.6, walkto 32.6 64.1, tap b, 14 pages), mark spawns on arrival at 0x34A (grm_e05 West Sluice Control), dev.pinfoes(1) kills it in <10 s, report to Sorbet on 0x133 (12 pages): +2800 gil, Burning Bow, Sluice Gate Key. The board then drops the bill.
- Clan Centurio rank-up verified for ranks 2 and 3 (row 396): Montblanc talk 10001D on 0x12E (rbn_a14), walkto 37.04 55.6, B x12. Rank u8 at 0x2164898, points u32 at 0x216FCE8. Rank 2 (700 pts): 2 Warp Mote + 2 Teleport Stone. Rank 3 (8000): +3 Remedy +2 Teleport Stone. Ranks 4-12 untested; A (monsters-hunted) and B (30-bit popcount @0x216FCC4) not tested individually.
- Not verified: the other 44 marks, their petitioners, rewards, and the "completion" save field (see 4).
- Board bills seen on 0x130: White Mousse V, Ring Wyrm III (Bill 6; accepted by mistake once), Marilith V, Enkelados II (Bill already Accepted in an earlier save).

## 2. Gate rule (static)
`grm_e05` entry 0: `PUSHV v1 [save:u8+0xa48]` -> w1:s8+0xd, then `0x3018` spawn init. Gate byte 0 = no mark, 1 = armed (set by the PETITIONER map when you accept/speak, e.g. rbn_a19 writes 1), 2 = done (written by the mark map itself). Guest address = 0x2164480 + save offset (clan check: +0x418 -> 0x2164898). So the "setter" column of joined.tsv names the giver map, and the gate offset is the single save u8 in 0xa40-0xa6f read before 0x3018.
Cheapest generic recipe per mark: warp to mark map after writing gate byte = 1 (skip accept + petitioner), fight, read byte == 2. Use the same dev memory poke used in c4050 (agent-clan2/sess.sh; command name not recorded in the report, check `$D help`).

## 3. Candidate mark rows (45 arming rows in joined.tsv whose value-1 setter is another map)
Columns: mark map (hex, ebp, place) | gate byte (save off) | setter = giver/petitioner map | note. Species are NOT in map scripts; pair name by pinfoes after the warp. Roster of hunt-like names (names8.tsv idx 94-143): Rogue Tomato, Thextera, Flowering Cactoid, Wraith, Nidhogg, White Mousse(99), Ring Wyrm, Wyvern Lord, Marilith, Enkelados, Croakadile, Ixtab, Feral Retriever, Vorpal Bunny, Mindflayer, Bloodwing, Atomos, Roblon, Braegh, Darksteel, Vyraal, Lindwyrm, Overlord, Goliath, Deathscythe, Deathgaze, Diabolos, Piscodaemon, Wild Malboro, Catoblepas, Fafnir, Pylraster, Chickatrice, Cluckatrice, Rocktoise, Orthros, Gil Snapper, Trickster, Antlion, Carrot, Behemoth King, Ixion, Pandaemonium, Slyt, Fenrir, Phoenix (some are Clan Rank/Gilgamesh/esper-tier, not bills).

| mark map | gate off | setter map (giver) | state |
|---|---|---|---|
| 0x34A grm_e05 West Sluice Control | 0xa48 | rbn_a19 (0x133 Westgate, Sorbet) | VERIFIED: White Mousse, Bill 5 |
| 0x0E3 dst_a01 The Stepping | 0xa43 | rbn_a16 (0x130 board) | unverified |
| 0x0E4 dst_a02 Yardang Labyrinth | 0xa45 | dst_a07 | unverified |
| 0x159 wdl_a01 Galtea Downs | 0xa44 | rbn_a16 | unverified |
| 0x15D wdl_a05 Windtrace Dunes | 0xa49 | slm_a01 | unverified |
| 0x162 wdl_b01 Wyrm's Nest | 0xa49? (low) | rbn_a19 | unverified; Ring Wyrm candidate (name "Wyrm", setter Westgate) |
| 0x240 ztc_a01 Invitation to Heresy | 0xa4b | rbn_a16 | unverified |
| 0x242 ztc_a03 Hourglass Basin | 0xa5f | glf_a02 | unverified |
| 0x190 enw_b03 Simoon Bluff | 0xa4a | rbn_a07 | unverified |
| 0x218 ozm_c01 The Shred | 0xa4c | glf_a03 | unverified |
| 0x108 sav_f01 Starfall Field | 0xa4d | sav_e01 | unverified |
| 0x10E sav_g01 Tracks of the Beast | 0xa66 | sav_f02 | unverified (0xa66 also a clan flag, check) |
| 0x479 grm_g01 Overflow Cloaca | 0xa46 | slm_a01 | unverified |
| 0x167 lus_a03 Transitway 1 | 0xa47 | byu_a04 | unverified |
| 0x16E lus_b02 Site 2 | 0xa64 | byu_a07 | unverified |
| 0x174 lus_d01 Site 9 | 0xa2f (low) | byu_a17 | unverified |
| 0x176 lus_d03 Site 11 | 0xa5c | byu_a03 | unverified |
| 0x171 lus_c01 Tasche Span / 0x178 lus_e01 Site 7 | 0xa12/0xa13 | rbn_a14 / lus_c01 | clan-chain rows, not bills |
| 0x2CA hne_a03 Phase 1 Shaft | 0xa4e | glf_a03 | unverified |
| 0x2CB hne_a04 Phase 1 Dig | 0xa51 | glf_a02 | unverified |
| 0x2CD hne_a06 Pithead Junction B | not found | fon_b01 | unverified, gate offset unresolved |
| 0x221 mfr_b01 Redolent Glade | 0xa5e | vic_a02 | unverified |
| 0x226 mfr_c03 Edge of Reason | 0xa69 | slm_a03 | unverified |
| 0x37D mic_e03 West Annex | 0xa52 | dst_b01 | unverified |
| 0x0DB mnt_b05 Northern Skirts | 0xa53 | nac_a02 | unverified |
| 0x09A frs_a04 Sun-dappled Path | 0xa68 | nac_b01 | unverified |
| 0x0A2 frs_c01 Corridor of Ages | 0xa55 | mnt_d01 | unverified |
| 0x0B2 bog_b04 Overlooking Eternity | 0xa54 | nac_a03 | unverified |
| 0x1D4 pbc_b01 Frozen Brook | 0xa67 | bul_b02 | unverified |
| 0x1DA pbc_c02 Spine of the Icewyrm | 0xa4f | bul_b02 | unverified |
| 0x1DB pbc_c03 Silverflow's End | 0xa60 | bul_b01 | unverified |
| 0x2B7 gil_c02 Gate of Fire | 0xa5d | bul_a03 | unverified |
| 0x093 pla_b04 Garden of Life's Circle | 0xa58 | ald_a01 | unverified |
| 0x0BB rui_a04 Doubt Abandoned | 0xa59 | alc_b06 | unverified |
| 0x0C1 rui_b02 Temptation Eluded | 0xa56 | alc_f03 | unverified |
| 0x20A rwf_c01 They Who Thirst Not | 0xa61 | var_a04 | unverified |
| 0x1FA srb_b04 The Northsward | 0xa57 | var_a14 | unverified |
| 0x1AA bds_b01 / 0x1AF bds_c02 | 0xa5b / 0xa5a | nac_a02 / nac_a03 | unverified (Cloister maps, may be Zeromus/Stillshrine path) |
| 0x47E asp_b03 Air Deck | 0xa40 | alc_e01,byu_b01,nac_b01,rbn_b01,var_b01 | multi-setter, late set piece |
Not hunts (exclude): dor_c01/d01/e01 (floor loops), rbl_g01/h01/i01/i02, dgl_n01 (0xa38, rbn_a14 clan), gil_i11, rwf_d01, lus_c01/e01 (rbn_a14 clan fights: Clan Centurio quests, 0x3B5/0x382).
Count: about 38 rows above are hunt-like (hunt gates 0xa43-0xa69 = 39 bytes), the other of the 45 hunts probably share a map or use a plain spawn with no gate. Reconcile with a name-table dump: the 0xa43-0xa69 range being contiguous is the best static handle.
Petitioner maps by setter family (givers to scan with `talkables`): rbn_a16 (0x130 board, bills only), rbn_a19 (0x133 Sorbet), rbn_a07, rbn_a14 (clan), nac_* Nalbina, byu_* Bhujerba, slm_*, glf_*, vic_a02, bul_*, var_*, alc_*, dst_*, sav_*, mnt_d01, ald_a01, fon_b01. Each non-rbn setter is the petitioner's own town map (talk id unknown: scan `talkables` there; Sorbet = 100013/100012 area on 0x133 near 33 64).

## 4. Reward and completion field
- Reward: from the report-back dialog on the petitioner map (White Mousse = 2800 gil + Burning Bow x1 + Sluice Gate Key). Others unknown; cheapest read is inventory diff before/after (agent-hunt6/*-inv0/inv1.txt pattern) plus gil.
- Completion record: gate byte value 2 on the mark map is the mark-killed state; board "Complete" badge in Clan Primer > Hunts (audit row 247, "6 hunts, Complete badges", Vanguard rank, 183278 pts) is the UI read. The report-claimed flag itself (board bill removal) is not located; the bill-status field on 0x130 board is not decoded. Need: diff save bytes 0xa40-0xa6f and the Clan Primer array before/after report.
- Clan Rank/Montblanc path: each completed hunt adds to the u32 points at 0x216FCE8 and, via kill byte table 0x2164480+0x1064+monsterid, the A count; B (30 bits @0x216FCC4) = per-hunt-type bits for rank 12. Rank 12 needs 1,000,000 pts, A>=44, B=30 (all hunt bits), so it exercises essentially all 45 hunts. Rank table: 2:700/2, 3:8000/4, 4:20000/8, 5:30000/10, 6:40000/12, 7:100000/14, 8:200000/16, 9:250000/24, 10:300000/28, 11:500000/32, 12:1000000/44/30 (pts/A).

## 5. Live recipes (cheapest first)
A. Gate-set per mark (about 1 min each): `start2.sh` with a late save (data-029 story 1660 or data-c316), poke gate byte = 1 at 0x2164480+off (read back 0), `$D warp <mapHex>` (wait 6-35 s, map screen 139603 blocks warp), `$D lua 'return dev.pinfoes(1)'` loop until foe dead (<10 s at lv 99 with gambits), poke read byte, expect 2. Log foe name from pinfoes to fill the name column. One launch can do several marks in sequence.
B. Full chain for one more mark (to prove accept + report with a second petitioner): warp giver map, `talkables 1000`, talk, accept; mark per A; return, report; diff gil and inventory (inv0/inv1) and bytes 0xa40-0xa6f.
C. Montblanc ranks 4-12: set points u32 at 0x216FCE8 to the row threshold (e.g. 20000), rank u8 0x2164898 to 1, flags/kill arrays 0x2165480+0x40 = FF and 0x21654E4+200 = 99 (as in c4050), walkto 37.04 55.6 on 0x12E, talk 10001D, B x12; record rewards (item diff). For rank 12 also set 0x216FCC4 = 0x3FFFFFFF.
Hazards: do not extra-tap on the board (picks next bill); leave the board with dpdown to Done; 2 of 3 launches stall at title after warp, so retry.
Done means: a row per mark with gate offset, foe name from pinfoes, byte 2 after kill, reward diff; checked by pinfoes name plus the byte read-back.
