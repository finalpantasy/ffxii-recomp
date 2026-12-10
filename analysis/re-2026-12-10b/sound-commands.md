# Sound command dispatcher 0x7ab5c0 (static, 2026-12-10)

Method: dis64 of 7ab5c0, jump table at 7ac080 (54 dwords, index 0..0x35, `cmp eax,0x35; ja default`, target = 0x120000 + entry), callers64 of 7ab460 (34 sites). Command record: dword type at +0, args from +8. Dispatcher pops one pending node under CS 2ead070, releases CS, switches. Default/exit 7abfac.
Naming is inferred from argument shapes and callee bodies only; "?" marks a guess. No callee was traced beyond one level.

## Types 0..53 -> handler -> action

| T | handler | args (record offset) | callee | meaning |
|---|---|---|---|---|
| 0 | 7ab68a | handle [8], f [c] | 7aa5b0 (after 7aaa20 handle lookup) | set float on sound instance (volume?) when mode flag [+0x64]==? ; walks 7b44c0/7b77e0 backend by type byte 2/8 |
| 1 | 7ab6ad | handle, f | 7aa680 (needs [+0x64]==0) | sibling of 0, other mode (pitch/volume?) |
| 2 | 7ab6d0 | handle, f | 7aa3e0 (needs [+0x64]==1) | sibling, mode 1 |
| 3 | 7ab6f3 | handle, f, f, int[14] | 7aa570 | per-slot (idx+1, bounds [+0x78], stride 0x30) ramp via 7ca560: value, time, slot |
| 4 | 7ab71f | handle, f, f | 7aa550 | ramp via 7ca560 on [+0x40] (fade to target over time) |
| 5 | 7ab747 | f, f (no handle) | 7aad90 | global bus ramp A (target, time; state 1f403e0..), lerp helper 7a9e50 |
| 6 | 7ab75b | f, f | 7aac80 | global bus ramp B (state 1f40410..) |
| 7 | 7ab76f | handle, b[c], b[d] | 7aa4e0 | set bytes +0x80/+0x81 (flags, mute/loop?) |
| 8 | 7ab796 | handle, b, b | 7aa4d0 | set bytes +0x82/+0x83 |
| 9 | 7ab7bd | qword key [8], f [10] | 7b2470 then 7d0a20 | music/stream object set volume (7b4960, 7b7cc0, 7b8230) |
| 10 | 7ab7e9 | key[8], f[10], f[14], int[18] | 7b44c0 -> 7bdfa0 | stream object ramp/play with 3 params (play/fade-in?) |
| 11 | 7ab81e | ptr[8] -> 7ab1e0 obj, f[10], int[14] | vtbl +0x10 | voice vcall slot 2 |
| 12 | 7ab847 | same | vtbl +0x18 | vcall slot 3 |
| 13 | 7ab870 | same | vtbl +0x20 | vcall slot 4 |
| 14 | 7ab899 | f,f,int | vtbl +0x38 | vcall |
| 15 | 7ab8c7 | f,f | vtbl +0x40 | vcall |
| 16 | 7ab8f1 | f x4 | vtbl +0x48 | vcall (4 floats, 3D pos/pan?) |
| 17 | 7ab92b | int, f, f | vtbl +0x90 | vcall |
| 18 | 7ab95c | byte | vtbl +0x50 | vcall (flag set) |
| 19 | 7ab981 | byte | vtbl +0x58 | vcall (flag set) |
| 20 | 7aba18 | byte | vtbl +0x60 | vcall (flag set) |
| 21 | 7aba3d | f, f | vtbl +0x68 | vcall |
| 22 | 7ab9a6 | f | vtbl +0x70 | vcall (single float) |
| 23 | 7ab9cb | f | vtbl +0x78 | vcall |
| 24 | 7ab9f0 | f | vtbl +0x80 | vcall |
| 25 | 7aba67 | f | vtbl +0x88 | vcall |
| 26 | 7aba8f | byte, f, byte | vtbl +0x98 | vcall |
| 27 | 7abac1 | (int)f, f, f | vtbl +0xa0 | vcall |
| 28 | 7abaf4 | key[8], f, int, int, f | 7b77e0 -> 7c8370 | bgm/seq object op |
| 29 | 7abbc5 | key, int | 7c9e70 | seq obj op |
| 30 | 7abb66 | key, byte | 7c91b0 | seq obj flag |
| 31 | 7abb35 | key, f, f | 7c91d0 | seq obj ramp |
| 32 | 7abb91 | key, int, f, f | 7c91f0 | seq obj ramp |
| 33 | 7abbef | key, int | 7c92f0 | seq obj op |
| 34 | 7abc19 | key, int, f, f | 7c1620 | seq obj op |
| 35 | 7abc4d | key | 7c82d0 | seq obj op |
| 36 | 7abc9e | key | 7c7120 | seq obj op |
| 37 | 7abce2 | key | 7c9fb0 | seq obj op |
| 38 | 7abd3e | key | 7cab80 | seq obj op |
| 39 | 7abd6d | key | 7ca7c0 | seq obj op |
| 40 | 7abd97 | key | 7c5760 | seq obj op |
| 41 | 7abdc1 | key | 7c87e0 | seq obj op |
| 42 | 7abdef | key | 7cb320 | seq obj op |
| 43 | 7abe19 | key | 7c9c20 | seq obj op |
| 44 | 7abe4c | key via 7b7fd0 | 7cef60 | other object class op |
| 45 | 7abe9e | key via 7b7fd0 | 7cef10 | other object class op |
| 46 | 7abec5 | obj via 7ac3e0 | vtbl +0x10 | vcall |
| 47 | 7abefd | obj via 7ac3e0 | vtbl +0x20 | vcall |
| 48 | 7abf4d | - | 7acd30 | maintenance/setup |
| 49 | 7abf2c | obj via 7ac3e0 | (call) | op |
| 50 | 7abf63 | - | 7b1210, 7ae550 | op |
| 51 | 7abf7c | - | 7b6350, 7ae550 | op |
| 52 | 7abf90 | - | 7b4a00, 7af560 | op |
| 53 | 7abf9f | - | 7b48f0, 7af540 | op |

Families: 0-8 = instance/global float params and ramps (volume/pan/fade); 9-10 = stream/music; 11-27 = vtable voice setters (play/stop-style entries live in these slots, not identified); 28-45 = sequence/object ops keyed by qword; 46-53 = lifecycle/setup. Honest limit: play vs stop vs fade is NOT individually resolved for 11-53; resolving needs the vtable at the 7ab1e0 return object and the 7c/7b callee bodies.

## Producers (34 sites of 7ab460) -> type stored at [rax] after alloc

| Wrapper | type(s) |
|---|---|
| 7a4390 | 2 |
| 7a4410 | 8 |
| 7a44a0 | 7 |
| 7a4530 | 4 |
| 7a45c0 | 3 |
| 7a4660 | 1 |
| 7a46f0 | 0x2e (46) |
| 7a5300 | 0x30 (48) |
| 7a5380 | 0x32 (50) |
| 7a78b0 | 0xa, 0x1c (2 sites) |
| 7a7a20 | 0xd (stores 0x10 before the call in a branch) |
| 7a7b10 | 0x17 |
| 7a7ba0 | 0x18 |
| 7a7c30 | 0x16 |
| 7a7cc0 | 0x14 |
| 7a7d50 | 0x15 |
| 7a7e00 | 0x12 |
| 7a7e90 | 0x10 |
| 7a7f70 | 0xf (also 0xb store nearby) |
| 7a8120 | 0x19 (0xe store nearby) |
| 7a81f0 | 0xe (0xd store nearby) |
| 7a8300 | 0x13 |
| 7a8390 | 0x11 (0xc store nearby) |
| 7a84a0 | 0xb (0xa store nearby) |
| 7a8590 | 0xc (0xf store nearby) |
| 7a8fe0 | 9 |
| 7a90e0 | 0x28 (40) |
| 7a92c0 | 0x23 (35) |
| 7a93a0 | 0x1c, 6 |
| 7a94d0 | 0x21 (33) |
| 7a9550 | 0x1d (29) |
| 7a95d0 | 0x27 (39) |
| 7a9650 | 0x26 (38) |

Count: 34 call sites in 33 wrapper functions (7a78b0 has two). Types produced: 0-4, 5, 6, 7, 8, 9, 0xa-0x19, 0x1c, 0x1d, 0x21, 0x23, 0x26-0x28, 0x2e, 0x30, 0x32. Never produced by these wrappers: 0x1a, 0x1b, 0x1e-0x20, 0x22, 0x24, 0x25, 0x29-0x2d, 0x2f, 0x31, 0x33-0x35 (producers elsewhere or dead). Where a wrapper shows several stores, the call-adjacent one is the main type; others sit in branches of the same function and were not separated.
