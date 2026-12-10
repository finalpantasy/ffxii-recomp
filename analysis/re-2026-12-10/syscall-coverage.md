# Script syscall and opcode coverage (static, 2026-12-10)

Source: agent-bossmap/dis (709 files), agent-ebpdis/stats.txt (708 parsed), syscall table at 0x1EED700 (qword at id*32+0x20, read from re/orig/FFXII_TZA.exe with ptrscan).

## Method and limits
- CALLPOPA operand = syscall id: 2,324,403 sites (stats.txt), 747 distinct ids, counted per file. CALL (0x58) operands are script function indexes, not syscalls (191 distinct). CALLACTPOPA (0x5e, 59,241 sites) uses the same id space; shown in the Act column.
- No run log records a per-syscall or per-opcode trace. Dev logs c*/ hold none. The only direct evidence is the ffxii.hook run 4604 (agent-mrmg/out4.txt, 35 s after warp 0x26A) plus syscalls that notes say ran live (0x0 yield, 0x8d map change, 0x11e, 0x599/0x59a Firemane). That is 22 of 747 ids marked LIVE; the other 725 (2,054,321 sites) are never-traced, not proven unexecuted. Many ran inside live map loads that nobody hooked.
- Handler column: slot qword. 0 means the slot is null (the runtime uses the stub 0x16D6A0, ret 0) or the entry is laid out off-stride: 0x8d is null at +0x20 but notes cite 0x355350, which sits at 0x1EEE8B0 (3 packed qwords 0x1EEE8A0-8B0). Treat null-slot rows as needing a manual table check. Ids >= 0x3000 are outside the 0x1EED700 table (notes: 0x3018/0x3053 undecoded).

## Top 30 never-traced syscalls by CALLPOPA count (parity test targets)

| id | sites | maps | Act sites | handler VA | top maps (sites) |
|---|---|---|---|---|---|
| 0x2b8 | 151026 | 240 | 17420 | 0x352370 | byu_a01(9744), byu_a03(8381), rbn_a02(7405) |
| 0x2f3 | 139721 | 240 | 17232 | 0x3528A0 | byu_a01(9057), rbn_a02(7405), byu_a03(6484) |
| 0xfe | 82189 | 388 | 0 | 0x343E60 | gil_i01(1050), gil_i02(1050), gil_i03(1050) |
| 0xff | 75312 | 380 | 0 | 0x344A20 | gil_i01(1090), gil_i02(1090), gil_i03(1090) |
| 0x11 | 73127 | 551 | 8526 | null slot | byu_a01(4598), rbn_a02(3601), byu_a03(3218) |
| 0x145 | 66975 | 398 | 8905 | 0x34A420 | byu_a01(4498), rbn_a02(3530), byu_a03(3195) |
| 0xd4 | 62114 | 202 | 0 | 0x343760 | alc_f02(3165), ald_a02(3041), alc_f01(2754) |
| 0x9e | 37678 | 402 | 0 | 0x347CD0 | gil_i01(522), gil_i02(522), gil_i03(522) |
| 0xbb | 37481 | 173 | 443 | 0x34AB50 | bul_a03(3321), byu_a08(1540), bul_b01(1494) |
| 0x282 | 34053 | 416 | 139 | null slot | ald_a02(1458), var_a01(1089), var_a05(917) |
| 0x3b2 | 32497 | 137 | 21 | 0x33F530 | bul_a03(4482), bul_b01(3100), dst_b02(1883) |
| 0x7b | 29330 | 292 | 12 | 0x34CC00 | bul_a03(2293), byu_a03(1750), byu_a01(1571) |
| 0x84 | 24379 | 261 | 0 | 0x34DEA0 | bul_a03(2320), byu_a03(1602), bul_b01(1555) |
| 0x2c2 | 24360 | 418 | 101 | 0x34E410 | ald_a02(1267), byu_a03(949), byu_a08(888) |
| 0x1c9 | 24134 | 471 | 0 | 0x356150 | rbl_i02(296), hne_d01(270), mic_a02(256) |
| 0x305c | 24134 | 471 | 0 | out of table | rbl_i02(296), hne_d01(270), mic_a02(256) |
| 0xac | 24134 | 471 | 0 | 0x34FA70 | rbl_i02(296), hne_d01(270), mic_a02(256) |
| 0x10c | 23498 | 362 | 0 | 0x347FD0 | gil_i01(336), gil_i02(336), gil_i03(336) |
| 0x11d | 23257 | 446 | 137 | 0x34E110 | rbn_a04(1102), rbn_a03(1002), byu_a02(946) |
| 0xf7 | 22504 | 105 | 0 | 0x341290 | gil_i01(369), gil_i02(369), gil_i03(369) |
| 0x38a | 21389 | 542 | 7 | 0x34B9A0 | byu_a01(2120), byu_a03(1534), byu_a02(1350) |
| 0x32b | 20334 | 676 | 0 | 0x341D20 | ald_a02(1204), dst_b01(791), dst_b02(619) |
| 0x249 | 20319 | 428 | 178 | 0x34DE90 | byu_a01(1229), byu_a03(1144), byu_a02(925) |
| 0x10d | 19095 | 382 | 0 | 0x3482F0 | gil_i01(290), gil_i02(290), gil_i03(290) |
| 0x3ed | 18922 | 676 | 0 | 0x352170 | ald_a02(1204), bul_b01(507), ald_a01(501) |
| 0x3ee | 18915 | 676 | 0 | 0x3526D0 | ald_a02(1204), bul_b01(507), ald_a01(501) |
| 0x553 | 18913 | 676 | 0 | 0x3563C0 | ald_a02(1204), bul_b01(507), ald_a01(501) |
| 0xd | 18011 | 676 | 0 | 0x346860 | ald_a02(1204), byu_a03(490), ald_a01(478) |
| 0x3e7 | 17196 | 134 | 6 | 0x3505F0 | bul_a03(2241), bul_b01(1550), dst_b02(942) |
| 0x2b | 17006 | 410 | 125 | 0x3558F0 | bul_a03(2002), rbn_a01(899), bul_b01(686) |

## LIVE-marked syscalls (22)

| id | sites | maps | handler | evidence |
|---|---|---|---|---|
| 0x0 | 110751 | 700 | null slot |  |
| 0x547 | 37952 | 690 | 0x355E00 |  |
| 0x8e | 37330 | 690 | 0x356990 |  |
| 0x2a | 22103 | 560 | 0x355540 |  |
| 0xe | 18114 | 695 | 0x346D80 |  |
| 0xc3 | 13372 | 301 | 0x342880 |  |
| 0x8d | 5821 | 693 | null slot |  |
| 0x1e3 | 5352 | 210 | 0x3438A0 |  |
| 0x158 | 4353 | 668 | 0x349D70 |  |
| 0x213 | 3484 | 346 | 0x354710 |  |
| 0xcf | 2991 | 562 | 0x349920 |  |
| 0x176 | 2414 | 324 | 0x355A00 |  |
| 0x288 | 1743 | 311 | 0x343340 |  |
| 0x11e | 1499 | 417 | 0x350FB0 |  |
| 0xd2 | 1101 | 179 | 0x3559B0 |  |
| 0xe8 | 554 | 232 | 0x3522C0 |  |
| 0xec | 525 | 234 | 0x354B20 |  |
| 0xd1 | 288 | 185 | 0x356A50 |  |
| 0x3c9 | 231 | 162 | 0x349890 |  |
| 0x599 | 41 | 33 | 0x34AD70 |  |
| 0x59a | 41 | 33 | 0x34B1C0 |  |
| 0x159 | 30 | 23 | 0x34A050 |  |

## All 747 syscall ids (id, CALLPOPA sites, maps, CALLACTPOPA sites, handler, status)

```
2b8	151026	240	17420	352370	never
2f3	139721	240	17232	3528a0	never
0	110751	700	0	0	LIVE
fe	82189	388	0	343e60	never
ff	75312	380	0	344a20	never
11	73127	551	8526	0	never
145	66975	398	8905	34a420	never
d4	62114	202	0	343760	never
547	37952	690	0	355e00	LIVE
9e	37678	402	0	347cd0	never
bb	37481	173	443	34ab50	never
8e	37330	690	0	356990	LIVE
282	34053	416	139	0	never
3b2	32497	137	21	33f530	never
7b	29330	292	12	34cc00	never
84	24379	261	0	34dea0	never
2c2	24360	418	101	34e410	never
1c9	24134	471	0	356150	never
305c	24134	471	0	out-of-table	never
ac	24134	471	0	34fa70	never
10c	23498	362	0	347fd0	never
11d	23257	446	137	34e110	never
f7	22504	105	0	341290	never
2a	22103	560	65	355540	LIVE
38a	21389	542	7	34b9a0	never
32b	20334	676	0	341d20	never
249	20319	428	178	34de90	never
10d	19095	382	0	3482f0	never
3ed	18922	676	0	352170	never
3ee	18915	676	0	3526d0	never
553	18913	676	0	3563c0	never
e	18114	695	0	346d80	LIVE
d	18011	676	0	346860	never
3e7	17196	134	6	3505f0	never
2b	17006	410	125	3558f0	never
5d	16951	172	2	0	never
525	16705	133	0	0	never
3b	16335	228	355	344b90	never
281	13826	189	27	341df0	never
c3	13372	301	0	342880	LIVE
261	12618	191	8	0	never
251	12434	142	3269	0	never
46	12326	415	0	0	never
389	11785	100	0	34afe0	never
303a	11741	464	0	out-of-table	never
83	10698	293	5	34d120	never
42	10376	138	18	0	never
266	10139	146	34	352ce0	never
304d	10026	222	0	out-of-table	never
494	9620	158	10	34f430	never
24	9290	302	64	0	never
52b	9148	429	0	0	never
12	8820	525	0	34d920	never
259	8369	144	122	0	never
c2	7901	178	0	342cb0	never
149	7879	129	5	34c730	never
23d	7660	365	0	34ac30	never
58	7606	480	53	354110	never
534	7522	7	0	0	never
25f	7269	156	161	0	never
4ee	6958	352	0	342d80	never
b9	6903	570	0	0	never
2c0	6709	400	0	33f410	never
1	6562	431	58	34ebc0	never
57	6480	454	47	352fa0	never
20e	6296	115	13	352530	never
3000	6229	471	0	out-of-table	never
3001	6229	471	0	out-of-table	never
3002	6229	471	0	out-of-table	never
3005	6229	471	0	out-of-table	never
3006	6229	471	0	out-of-table	never
3007	6229	471	0	out-of-table	never
3008	6229	471	0	out-of-table	never
3009	6229	471	0	out-of-table	never
3015	6229	471	0	out-of-table	never
3017	6229	471	0	out-of-table	never
3019	6229	471	0	out-of-table	never
3030	6229	471	0	out-of-table	never
3031	6229	471	0	out-of-table	never
304c	6229	471	0	out-of-table	never
3057	6229	471	0	out-of-table	never
3059	6229	471	0	out-of-table	never
3060	6229	471	0	out-of-table	never
3061	6229	471	0	out-of-table	never
76	6106	57	4	34a9f0	never
3b7	5883	299	0	356080	never
8d	5821	693	0	0	LIVE
118	5595	233	0	0	never
503	5511	215	0	348730	never
119	5474	233	0	0	never
20c	5458	175	18	34f210	never
13	5442	364	0	34dd20	never
1e3	5352	210	0	3438a0	LIVE
221	5196	188	0	33fcd0	never
262	5193	76	154	0	never
430	5133	400	0	34ee20	never
b8	5060	461	0	355eb0	never
a6	5053	71	4	0	never
431	4979	302	0	34dd90	never
273	4931	303	0	33f210	never
23f	4876	231	0	0	never
d0	4755	689	0	356270	never
a5	4638	73	10	34b2c0	never
477	4594	372	0	348cb0	never
bf	4537	489	0	0	never
c0	4537	489	0	16d6a0	never
3e6	4446	133	9	350320	never
80	4365	159	56	34d8f0	never
158	4353	668	0	349d70	LIVE
b6	4342	565	0	356650	never
82	4282	129	0	34a090	never
480	4218	335	0	34b1e0	never
f4	4201	82	142	340810	never
229	4115	214	0	341710	never
f5	4092	87	142	340e60	never
542	4002	563	0	34e180	never
436	3852	382	0	3563d0	never
181	3818	234	0	343240	never
2c7	3796	243	0	340260	never
105	3715	158	0	346880	never
398	3667	225	0	34dc30	never
200	3666	73	0	344550	never
3bd	3662	223	0	16d6a0	never
560	3638	223	0	341790	never
62	3607	386	2	0	never
11f	3496	99	0	3513b0	never
120	3494	98	0	351aa0	never
213	3484	346	0	354710	LIVE
121	3439	104	0	351f20	never
473	3428	347	0	0	never
3ef	3253	662	0	352a90	never
4e1	3236	80	0	34a860	never
2ba	3207	338	0	346260	never
22b	3099	146	0	342f80	never
255	3057	335	0	0	never
cf	2991	562	0	349920	LIVE
d3	2983	295	0	0	never
100	2876	517	0	3458d0	never
40b	2860	562	0	33f940	never
3d7	2857	564	0	355430	never
56	2816	704	0	16d6a0	never
9c	2812	562	0	347440	never
3004	2807	471	0	out-of-table	never
3016	2807	471	0	out-of-table	never
3055	2807	471	0	out-of-table	never
3056	2807	471	0	out-of-table	never
23e	2752	353	0	34b0f0	never
1a8	2659	162	0	34cf20	never
260	2577	92	7	0	never
183	2461	257	0	343610	never
176	2414	324	0	355a00	LIVE
47f	2348	92	0	3449a0	never
22a	2314	214	0	0	never
3d1	2286	182	0	34ac10	never
257	2259	341	0	0	never
2e1	2257	396	0	0	never
17e	2249	257	0	3405c0	never
22c	2207	188	0	345010	never
27	2202	189	15	357480	never
33	2169	182	74	342eb0	never
3af	2159	195	0	356500	never
177	2134	335	2	3566d0	never
230	2133	148	0	0	never
536	2124	185	0	0	never
1db	2108	103	0	34c820	never
22d	2084	150	0	345600	never
484	2053	335	1	0	never
483	2052	335	1	0	never
3e5	2048	80	1	34fe70	never
2e0	1998	395	0	0	never
48e	1994	386	0	34da20	never
6a	1960	469	0	356ca0	never
129	1940	184	0	0	never
2be	1926	382	0	355210	never
2bf	1926	382	0	16d6a0	never
302e	1926	382	0	out-of-table	never
3037	1926	382	0	out-of-table	never
3051	1926	382	0	out-of-table	never
3052	1926	382	0	out-of-table	never
414	1926	382	0	0	never
236	1889	440	0	348dd0	never
322	1831	223	0	33fea0	never
3ac	1831	223	0	354950	never
3bb	1831	223	0	3445c0	never
3bc	1831	223	0	3448d0	never
16b	1781	125	0	351000	never
21a	1744	122	0	3565c0	never
288	1743	311	0	343340	LIVE
48d	1705	219	0	346da0	never
61	1656	384	0	0	never
580	1646	370	0	346670	never
4b7	1546	371	0	356530	never
488	1535	40	0	34ce90	never
69	1534	530	0	356970	never
11e	1499	417	0	350fb0	LIVE
4e0	1435	123	0	34a3f0	never
7e	1421	121	0	34f930	never
147	1418	371	0	3415d0	never
471	1380	172	0	345e70	never
248	1378	95	0	34da90	never
dc	1358	182	0	0	never
dd	1358	182	0	34e2a0	never
de	1347	179	0	0	never
3b1	1333	233	0	3571a0	never
5ac	1333	149	0	350f50	never
523	1317	87	0	34f6c0	never
305e	1303	151	0	out-of-table	never
1fe	1259	198	0	349800	never
a1	1240	116	0	348d30	never
3ae	1186	163	0	355060	never
3ad	1185	211	0	354c50	never
47e	1169	192	0	34a2c0	never
f	1162	97	0	349bf0	never
416	1131	94	0	343740	never
a0	1128	201	0	0	never
38	1122	107	0	343220	never
df	1114	107	0	3501d0	never
d2	1101	179	0	3559b0	LIVE
2d	1089	116	0	355dd0	never
18a	1085	40	0	3452d0	never
18b	1077	40	0	0	never
64	1017	336	0	0	never
2b3	1015	120	0	351140	never
2f2	1005	139	0	3459c0	never
a2	1005	193	0	3492a0	never
a3	1005	193	0	16d6a0	never
3cf	998	149	0	34a340	never
a7	998	149	0	34d260	never
415	995	321	0	343330	never
24e	977	57	0	0	never
3fd	939	105	0	0	never
33d	933	287	0	0	never
32	932	129	63	342a70	never
3fe	903	103	0	0	never
417	851	26	0	347710	never
419	844	28	0	346b80	never
5	828	310	0	0	never
24c	826	66	3	0	never
41e	822	20	0	3481c0	never
1a	820	83	0	350b50	never
bd	820	151	0	343760	never
42c	813	22	0	34c900	never
26e	807	174	0	341000	never
489	802	40	0	34d240	never
e6	801	72	1	351340	never
303c	797	40	0	out-of-table	never
365	781	162	0	353ed0	never
24f	775	38	44	0	never
2f7	772	47	0	34c710	never
10e	749	85	4	348dc0	never
14e	746	24	3	343a20	never
1b	737	5	0	3510d0	never
7c	735	130	0	351540	never
4a9	726	84	0	34c170	never
215	711	98	0	3556e0	never
570	691	110	30	352940	never
57f	688	102	400	346a10	never
1ac	680	121	0	34dfc0	never
15a	662	424	0	349b30	never
148	641	117	0	342250	never
223	638	69	2	3401b0	never
239	635	125	0	349960	never
af	633	42	4	350850	never
1aa	607	29	0	34d8d0	never
10f	597	76	0	349360	never
160	583	35	10	34d170	never
48a	582	40	0	0	never
25	580	119	0	3531e0	never
e9	580	269	0	0	never
41b	557	24	0	3463f0	never
e8	554	232	0	3522c0	LIVE
178	547	80	0	356b70	never
2e8	538	42	0	346e30	never
9d	531	99	0	3477b0	never
3d	525	64	4	0	never
3eb	525	139	0	34d460	never
ec	525	234	0	354b20	LIVE
2c	523	150	0	356390	never
ee	521	230	0	0	never
11b	511	148	0	34c9a0	never
26c	511	23	8	357350	never
2d6	505	22	0	0	never
e7	493	120	0	353080	never
4e5	489	13	0	3412b0	never
124	488	68	0	352810	never
3053	483	483	0	out-of-table	never
399	482	23	0	34dfa0	never
487	482	40	0	34cb10	never
3018	471	471	0	out-of-table	never
40d	471	159	0	33fd60	never
55d	459	127	0	356bc0	never
53d	449	237	0	35d020	never
21b	446	127	0	356bf0	never
231	421	202	0	0	never
409	419	131	0	33f1e0	never
eb	415	117	0	354e80	never
23	414	179	1	354910	never
535	412	16	0	33fad0	never
2c3	409	9	0	34ed40	never
17c	408	257	0	33f950	never
52	408	17	0	34fe00	never
172	403	59	0	3546c0	never
ed	403	109	0	0	never
ea	392	122	0	0	never
53b	387	387	0	355400	never
26f	379	36	14	347d90	never
3d2	378	237	0	0	never
3b8	373	235	0	510840	never
573	370	237	0	0	never
63	364	33	10	0	never
e2	364	114	0	34de50	never
16f	360	63	0	353260	never
1da	360	82	0	34cb80	never
475	358	93	0	348540	never
3df	328	72	0	34dca0	never
40a	326	72	0	33f650	never
4d	321	28	6	0	never
3e8	320	80	0	353c50	never
5ba	320	113	0	34d870	never
702d	320	80	0	out-of-table	never
702e	320	80	0	out-of-table	never
17a	315	257	0	33f100	never
59d	314	256	0	340dc0	never
265	299	91	0	3528c0	never
505	298	20	0	348f80	never
3de	294	145	0	355e90	never
549	292	59	0	344ac0	never
5e	289	74	4	0	never
d1	288	185	0	356a50	LIVE
3ec	284	118	0	3514d0	never
109	280	12	0	344190	never
1ae	280	41	0	34ea90	never
3a8	275	162	0	353770	never
327	274	162	0	348b00	never
2e7	268	15	0	346930	never
478	267	64	0	349200	never
3cb	261	237	0	349f80	never
11a	254	12	9	0	never
3d3	252	29	0	34bc50	never
4f6	251	115	0	344980	never
1ab	248	97	0	34dc70	never
406	246	12	0	355480	never
325	245	82	0	3401d0	never
4e	236	14	13	0	never
304e	234	234	0	out-of-table	never
10b	232	4	0	345ef0	never
3c9	231	162	0	349890	LIVE
22	228	107	5	353d00	never
508	221	134	0	349c50	never
23a	220	62	0	349d00	never
38c	219	98	0	0	never
548	216	57	0	344340	never
54a	216	57	0	345570	never
54b	216	57	0	345fc0	never
54c	216	57	0	346af0	never
54d	216	57	0	347530	never
54e	216	57	0	347e30	never
550	216	57	0	348cf0	never
3038	210	210	0	out-of-table	never
42e	207	17	0	34d640	never
42d	206	16	0	34d2b0	never
587	206	104	0	347460	never
50b	205	52	0	3474b0	never
156	204	33	0	347830	never
211	204	61	0	3538f0	never
479	203	62	0	349940	never
227	201	12	0	341250	never
5ad	201	101	0	352250	never
7f	194	41	0	0	never
3ca	187	162	0	349b60	never
c1	187	14	0	342340	never
474	185	88	0	348160	never
1af	183	64	0	34ed90	never
1b5	183	64	0	347f20	never
1bb	183	64	0	352660	never
1c2	183	64	0	354190	never
117	182	5	0	34ace0	never
1cd	181	63	0	510720	never
51	176	117	1	356000	never
334	175	82	0	3444d0	never
2aa	174	31	26	34e160	never
540	173	41	0	350050	never
214	171	31	0	0	never
2086	170	81	0	out-of-table	never
24d	157	10	0	0	never
9f	155	26	0	3480d0	never
206	154	94	0	34fb20	never
207	154	94	0	34fe80	never
208	154	94	0	0	never
209	154	94	0	350f30	never
220	154	20	0	33f890	never
526	154	94	0	34ffe0	never
527	154	94	0	350400	never
528	154	94	0	350940	never
1b9	152	75	0	351f10	never
123	151	14	0	3528f0	never
3a2	148	111	0	0	never
498	148	37	0	341cb0	never
3083	147	131	0	out-of-table	never
50f	145	46	0	351b40	never
3c7	143	108	0	349420	never
5d5	143	33	0	0	never
1ba	140	68	0	3521f0	never
4f5	138	114	0	344610	never
4f1	134	18	11	343ec0	never
b7	132	110	0	356fe0	never
4ec	130	59	0	0	never
1b4	129	41	0	347f20	never
aa	128	17	0	34e5c0	never
3d4	126	24	0	34c150	never
37d	125	46	0	346e10	never
240	124	48	0	34bb00	never
52d	124	24	0	344290	never
1c1	121	41	0	354190	never
1cc	120	8	0	357270	never
79	118	10	0	0	never
e3	117	110	0	0	never
44	113	5	3	0	never
e1	111	106	0	0	never
58b	104	8	0	347790	never
43	102	21	0	0	never
22f	101	38	0	0	never
d5	101	48	0	34a250	never
283	100	3	0	342120	never
5bf	100	100	0	355e80	never
4b4	97	11	0	340420	never
1d1	96	45	0	33ff80	never
514	96	36	0	351e50	never
30d	95	82	0	352430	never
3bf	93	63	0	346eb0	never
1b6	91	33	0	3514f0	never
270	91	25	0	348680	never
332	91	83	0	343d90	never
9a	88	63	0	0	never
23c	86	11	0	34a330	never
2bc	86	42	0	353b20	never
333	86	83	0	344170	never
422	86	9	0	348580	never
43d	86	83	0	0	never
423	83	8	0	348a90	never
18d	82	3	0	34cac0	never
206d	80	80	0	out-of-table	never
206e	80	80	0	out-of-table	never
20b5	80	80	0	out-of-table	never
20b6	80	80	0	out-of-table	never
20b7	80	80	0	out-of-table	never
20bb	80	80	0	out-of-table	never
20bc	80	80	0	out-of-table	never
517	80	80	0	34aab0	never
4b8	75	66	0	3569e0	never
465	74	20	0	342a80	never
466	74	20	0	343080	never
f9	72	6	0	341a90	never
155	71	2	0	34de30	never
1d2	71	40	0	340300	never
10a	70	12	0	344e30	never
57d	70	14	0	345b40	never
435	68	12	2	34ed80	never
3a9	67	4	5	353bb0	never
4a2	67	7	4	352b90	never
4a3	67	7	4	352f20	never
467	66	20	0	3433a0	never
53e	66	50	0	34f060	never
589	65	49	0	347090	never
25a	64	9	3	0	never
b	64	42	179	3512a0	never
4d2	63	4	1	0	never
56b	60	17	0	341400	never
35	59	12	3	344120	never
37	59	12	3	344730	never
47c	59	6	0	351250	never
1c8	56	18	0	355d20	never
37c	56	35	0	0	never
46a	54	21	0	343cc0	never
250	53	3	0	0	never
3a5	52	2	0	352740	never
253	51	2	0	0	never
4d9	51	19	0	348ba0	never
164	50	1	0	350d70	never
34	47	12	3	343e50	never
36	47	12	3	344490	never
41a	47	9	0	346750	never
53a	45	8	0	354d80	never
81	45	4	1	34dc60	never
d9	44	25	0	34a640	never
22e	42	34	0	0	never
106	41	14	0	346d20	never
252	41	8	0	0	never
599	41	33	0	34ad70	LIVE
59a	41	33	0	34b1c0	LIVE
146	40	27	0	0	never
3d8	40	17	0	3556d0	never
302a	39	16	0	out-of-table	never
4dd	39	29	0	343e20	never
a4	39	26	0	34a6a0	never
300b	38	38	0	out-of-table	never
56c	37	14	0	341780	never
464	36	22	0	0	never
c6	35	5	0	344710	never
3092	34	2	0	out-of-table	never
4b9	34	27	0	356d00	never
74	34	3	0	34a180	never
75	34	3	0	34a560	never
c5	33	4	0	343f10	never
c7	33	4	0	345060	never
c8	33	4	0	345a10	never
c9	33	4	0	346560	never
cb	33	4	0	347860	never
170	32	8	0	0	never
ca	32	3	0	347130	never
1b1	31	19	0	34f7c0	never
1b3	31	19	0	3502c0	never
1d	31	13	0	352c00	never
3dd	31	11	0	34d900	never
4c7	31	12	0	0	never
159	30	23	0	34a050	LIVE
1b7	30	8	0	3514f0	never
56a	29	9	0	340ef0	never
1b2	28	14	0	34fde0	never
5f	27	5	0	0	never
3f1	26	25	0	352ea0	never
403	26	25	0	354870	never
4c9	26	8	0	0	never
201	25	3	0	344a80	never
36d	25	12	0	33fa20	never
497	25	25	0	3506d0	never
41d	24	5	0	3463f0	never
4c8	24	2	0	0	never
284	22	2	0	342410	never
49	22	2	0	0	never
1e4	21	12	0	3442d0	never
256	21	1	0	0	never
369	21	12	0	0	never
3f0	21	6	3	340e00	never
135	20	7	0	3542e0	never
16d	20	1	0	352390	never
179	20	7	0	357120	never
1e5	20	12	0	0	never
4d4	20	1	0	0	never
20	19	2	0	353d00	never
366	19	1	0	354e10	never
588	19	1	0	0	never
1c	18	2	0	351610	never
554	18	15	0	347970	never
13e	17	15	0	357170	never
1a3	17	4	0	349730	never
57e	17	9	0	346060	never
20c7	16	16	0	out-of-table	never
368	16	12	0	356460	never
36a	16	12	0	356d20	never
3da	16	15	0	356240	never
476	16	2	0	348930	never
495	16	5	12	34fea0	never
4e4	16	1	0	340d00	never
5cd	16	1	0	341030	never
5ce	16	1	0	3413e0	never
5cf	16	7	0	357230	never
116	15	5	0	349e40	never
1ca	15	13	0	356470	never
1ce	15	13	0	356920	never
36e	15	12	0	33fa20	never
4f9	15	3	0	3460a0	never
7030	15	5	0	out-of-table	never
115	14	9	0	350b00	never
354	14	6	0	0	never
36b	14	12	0	0	never
e5	14	12	0	350fa0	never
13f	13	11	0	0	never
19e	13	3	0	349ed0	never
367	13	6	4	355570	never
3b6	13	10	0	353a60	never
3be	13	12	0	345b50	never
4de	13	3	0	349500	never
56e	13	12	0	50f200	never
575	13	8	0	353660	never
65	13	2	0	0	never
114	12	4	0	351190	never
130	12	2	0	352de0	never
131	12	2	0	353240	never
132	12	2	0	353640	never
133	12	2	0	353aa0	never
134	12	2	0	353e00	never
15d	12	9	0	0	never
263	12	2	0	352020	never
275	12	2	0	0	never
2b9	12	6	0	353530	never
305b	12	12	0	out-of-table	never
3b5	12	10	0	3531a0	never
4bb	12	2	0	0	never
d6	12	3	0	343760	never
344	11	10	0	3473a0	never
345	11	11	0	0	never
3a1	11	2	0	3503b0	never
4d3	11	6	0	0	never
4f4	11	2	2	34e220	never
8c	11	4	0	352db0	never
e4	11	4	0	34fd80	never
2087	10	2	0	out-of-table	never
208d	10	2	0	out-of-table	never
35c	10	10	0	0	never
563	10	2	0	33f6c0	never
fb	10	5	0	3421b0	never
39c	9	2	0	34ed20	never
39e	9	2	0	34f590	never
3d9	9	9	0	355960	never
4c	9	2	0	0	never
66	9	4	0	0	never
6b	9	8	0	0	never
7a	9	2	0	34c880	never
1c0	8	8	0	353d70	never
21f	8	8	0	33f470	never
243	8	2	0	0	never
27f	8	8	0	351850	never
30	8	2	0	0	never
353	8	6	0	0	never
355	8	7	0	0	never
35b	8	8	0	0	never
421	8	1	0	0	never
4ed	8	7	0	342a20	never
5ca	8	4	0	340b70	never
7d	8	6	0	34f2f0	never
19	7	6	0	350510	never
21	7	2	0	354910	never
286	7	2	0	342cf0	never
54	7	6	0	3502e0	never
1a1	6	2	0	34b100	never
25e	6	5	19	0	never
3e1	6	1	0	34e580	never
481	6	1	0	34b6c0	never
5b0	6	3	0	353420	never
7058	6	2	0	out-of-table	never
7059	6	2	0	out-of-table	never
705f	6	2	0	out-of-table	never
7060	6	2	0	out-of-table	never
3dc	5	2	0	34d440	never
41f	5	2	0	347b00	never
420	5	1	0	0	never
434	5	2	0	34e450	never
4be	5	2	0	0	never
55	5	3	0	351c00	never
55b	5	3	0	0	never
55c	5	3	0	345520	never
702f	5	5	0	out-of-table	never
ba	5	2	0	340080	never
ce	5	3	0	349280	never
12a	4	4	0	351970	never
278	4	4	0	0	never
2e5	4	3	0	345080	never
357	4	3	0	34f5a0	never
40e	4	2	0	340700	never
45f	4	1	0	342590	never
4c6	4	2	0	0	never
50e	4	4	0	344ae0	never
546	4	2	0	3460c0	never
5a6	4	1	0	0	never
5d4	4	2	0	33f2f0	never
6c	4	3	0	0	never
705d	4	4	0	out-of-table	never
7067	4	2	0	out-of-table	never
f2	4	3	0	0	never
128	3	3	0	34c0f0	never
14b	3	3	0	342900	never
14f	3	3	0	343ee0	never
16e	3	1	0	3527d0	never
25d	3	2	2	0	never
26	3	2	0	351e00	never
340	3	3	0	348f20	never
3c0	3	1	0	347e00	never
3d6	3	1	0	34ccb0	never
433	3	2	0	34ea80	never
45	3	2	0	0	never
49b	3	3	0	0	never
4a8	3	2	0	353660	never
4bd	3	2	0	0	never
4bf	3	3	0	0	never
4ce	3	3	0	0	never
58c	3	2	0	347c40	never
5a2	3	1	0	34e340	never
5a3	3	1	0	34ea10	never
5b9	3	1	0	34d360	never
5c7	3	2	0	16d6a0	never
60	3	3	0	0	never
8a	3	3	0	353d90	never
fc	3	2	0	3429b0	never
126	2	2	0	352270	never
189	2	1	0	3457a0	never
1f8	2	2	0	34a110	never
285	2	1	0	3429a0	never
2e4	2	2	0	344630	never
34d	2	2	0	3493b0	never
3b9	2	1	0	343ce0	never
3c5	2	2	0	352ad0	never
3c6	2	2	0	352e20	never
3e2	2	2	0	0	never
40f	2	1	0	341190	never
427	2	1	0	34b710	never
428	2	1	0	34bab0	never
48	2	2	0	0	never
4d8	2	2	0	0	never
504	2	1	0	348b40	never
552	2	2	0	356030	never
5a4	2	1	0	34ed70	never
5c3	2	1	0	3568b0	never
5c8	2	2	0	3405a0	never
7055	2	2	0	out-of-table	never
7056	2	2	0	out-of-table	never
705b	2	2	0	out-of-table	never
d8	2	2	0	3460f0	never
14c	1	1	0	343320	never
161	1	1	0	34d470	never
1bd	1	1	0	352ec0	never
200f	1	1	0	out-of-table	never
2012	1	1	0	out-of-table	never
2013	1	1	0	out-of-table	never
2014	1	1	0	out-of-table	never
2022	1	1	0	out-of-table	never
23b	1	1	0	0	never
258	1	1	1	0	never
2d7	1	1	0	0	never
302b	1	1	0	out-of-table	never
308a	1	1	0	out-of-table	never
308b	1	1	0	out-of-table	never
34f	1	1	0	349fa0	never
350	1	1	0	0	never
364	1	1	0	344ae0	never
388	1	1	0	0	never
3a4	1	1	0	0	never
411	1	1	0	342360	never
47d	1	1	0	3518c0	never
4bc	1	1	0	0	never
4c3	1	1	0	0	never
4e8	1	1	0	347f80	never
509	1	1	0	34a1b0	never
561	1	1	0	357440	never
578	1	1	0	3440c0	never
59	1	1	4	0	never
5a8	1	1	0	3500f0	never
5b5	1	1	0	510720	never
5b6	1	1	0	3545b0	never
5b7	1	1	0	354be0	never
5bb	1	1	0	355420	never
5bc	1	1	0	3556a0	never
5d6	1	1	0	342230	never
703b	1	1	0	out-of-table	never
8b	1	1	0	354800	never
d7	1	1	0	345a60	never
da	1	1	2	34ad60	never
```

## Opcodes (all 709 maps; from agent-ebpdis/stats.txt, 0 unknown opcodes)

Never-traced individually; the interpreter at 0x25E570 runs every map loaded live, so the common set is exercised by any map load. Rare opcodes with no live evidence found: below 100 sites.

```
00	5327	NOP
04	1042	SYSTEM
05	58450	OPLOR
06	66254	OPLAND
07	5089	OPOR
08	180	OPEOR
09	40987	OPAND
0a	188388	OPEQ
0b	24558	OPNE
0c	12340	OPGT
0d	32149	OPLS
0e	39027	OPGTE
0f	11331	OPLSE
10	28	OPSLL
11	1817	OPSRL
12	79237	OPADD
13	29945	OPSUB
14	33498	OPMUL
15	6463	OPDIV
16	5445	OPMOD
17	51351	OPNOT
20	53377	POPY
21	13405	REQ
24	3034	REQSW
27	10154	REQEW
2d	116960	RET
2e	4028	RETN
30	671	RETTN
32	4273	REQWAIT
34	2956	REQCHG
36	17277	POPI0
37	6420	POPI1
38	15584	POPI2
39	3195	POPI3
3a	28	POPF0
3b	10	POPF1
3c	9	POPF2
3d	9	POPF3
3e	26385	PUSHI0
3f	4438	PUSHI1
40	1622	PUSHI2
41	2981	PUSHI3
42	29	PUSHF0
43	10	PUSHF1
44	9	PUSHF2
45	9	PUSHF3
46	13290	DVAR
48	781390	PUSHV
49	972718	POPV
4a	13290	PUSHDBG
4b	5617	PUSHP
4e	421086	PUSHI
4f	4388251	PUSHII
50	603190	PUSHF
51	597360	JMP
52	282466	POPCMPYEQJMP
53	11024	POPCMPYLOWJMP
54	21386	POPCMPYLOWEQJMP
55	28	POPCMPYHIGHJMP
56	584	POPCMPYHIGHEQJMP
57	6045	POP2CMPYBTWNJMP
58	334652	CALL
59	1768	CALLACT
5b	7054	POPXCJMP
5c	314765	POPXNCJMP
5d	2324403	CALLPOPA
5e	59241	CALLACTPOPA
5f	2081	REQALL
61	856	REQWAITALL
62	4251	INCINITTAG
63	405	REQIALL
opcode	count	name
```
