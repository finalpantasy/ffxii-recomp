# Script syscalls 0x2b4 and 0x15 (static decode, 2026-12-10)

Source: A:/AI/ffxii-win/re/orig/FFXII_TZA.exe, re64 dis64/xref64/callers64. Table slot = qword at 0x1EED700 + id*32 + 0x20.
File offset for .data = VA - 0x120000 - 0x1CD0000 + 0x1CCE600 (PE section table: .data RVA 0x1CD0000, rawptr 0x1CCE600).
Note: file offset is NOT equal to RVA for .data; reading at VA-0x120000 gives wrong slots.

Common helpers: 0x267e10 = pop next int argument from the script VM (rcx = VM ctx in r9); 0x26b4e0 = push return value (edx) to VM.

## 0x2b4(n): byte read from the save block, not a bit test

Slot 0x1EF2DA0 -> handler 0x351F90.

    n = pop_int(); if (n < 0) n = 0; if (n > 255) n = 255;
    return sub_46b180(n);              // 0x46B180
    sub_46b180(n): return *(u8*)(save_base() + 0x1064 + n);
    save_base() = sub_2ef2b0 = sub_2ef640() + 0x200 = 0x2164280 + 0x200 = 0x2164480

- Returns the full u8 at VA 0x2164480 + 0x1064 + n = **0x21654E4 + n** (save block offset 0x1264 + n from the 0x2164280 save root, or +0x1064 from the 0x200-offset base).
- 0x2b4(8) reads **u8 at 0x21654EC**. It is a 256-byte array of byte values (0x1064..0x1163), not a bit field. The bit-array sibling is the next function, 0x46B1A0: tests bit (n&7) of byte [base+0x1020 + n>>3] (a different syscall).
- lus_a02 gate `(0x80000 OR 0x2b4(8)) == 0x8003C` therefore means **save byte [0x21654EC] == 0x3C (60)**. To pass it, that byte must be exactly 60. Any other value fails, including values with bit 0x3C set plus extra bits.
- Next step (not done): find writers of base+0x1064+8 (script syscall that stores into this array, likely a sibling handler near 0x351F90 that calls a setter for [base+0x1064+n]); xref64 on 0x21654E4..0x21655E3 will catch only rip-relative hits, since access is base+index.

## 0x15(mask): controller button test

Slot 0x1EED9C0 -> handler 0x34E260.

    mask = pop_int();
    return (mask & sub_36ff70()) != 0;   // 1 or 0
    sub_36ff70: return *(u16*)0x2AD9E04;

- Reads **u16 at 0x2AD9E04**, a pad button word. It is written once per frame by the input poller sub_36FDF0 at 0x36FED3 (`mov [rsi+rbp+0x29b9e04], ax`, rbp = 0x120000) from the result of sub_35EDE0. The same poller fills per-pad words at 0x2AD9E20/24/28 from the raw pad readers 0x35EF10/0x35EF70/0x35EFD0 (pad state structs at 0x22CAE90, stride 0x294, 2 pads). Neighbors: 0x2AD9E06, 0x2AD9E08, 0x2AD9E0A, 0x2AD9E0C, 0x2AD9E0E each have their own getter (0x36FF80..0x36FFD0), so they are the other button-state variants (likely held / pressed / released, logical vs raw).
- 0x15(0x8000) is true while button bit 0x8000 is set in that word. So the byu "detection" loop is **not** guard detection: it waits for the player to press a button (bit 0x8000 of the game's logical pad word), alongside the other conditions.
- Which physical button bit 0x8000 maps to, and whether 0x2AD9E04 is "held" or "newly pressed", is not decoded (needs sub_35EDE0). Other native readers of the same word: callers of 0x36FF70 at 0x22AA62, 0x2335FD/0x233606/0x233620/0x233629, 0x23B23E.

## For the coverage run

- lus_a02 0x166 gate: set u8 [0x21654EC] = 0x3C before the map load (or confirm what story step writes it).
- byu_a11 e0 loop: inject pad bit 0x8000 into the logical pad word (scripted input), not a guard state.
