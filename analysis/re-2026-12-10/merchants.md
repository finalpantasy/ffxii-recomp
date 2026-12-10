# merchants (static, 2026-12-10) - PARTIAL

Result: the shop-open syscall was NOT isolated statically. Shop NPC scripts carry dialog setup only; no shop-id literal was found beside a distinct call. Do not trust a script-derived shop id table. Live `talkables` per map is the reliable source.

## What the scripts show
- Talk object id format (live) 0x1000NN / 0x3000NN is not equal to entry index; entry raw[8] (id<<16) did not match Yugri's live 0x100006 (see below). Mapping unresolved.
- Yugri 0x12A = rbn_a10. Entries 6-13 (raw[8] 0x60000-0x60007) are the shared townsperson template (wander + dialog, no shop). The shop-style NPC is entry 16 (id 0x40d, raw[8]=0x100000, code 0x5b64..0x6578): its talk fn calls 0x3ed, 0x3ee, 0x32b, 0x553, 0x547 (the same set as `return_magicshop` fn16 in rbn_a03 @0x1f01e), plus 0x415/0x416/0x419/0x41b/0x40d/0x47c/0x5ac and CALL 0x53c. Best candidates for "open shop": 0x415 (guarded by CALL 0x290 >= f34) or 0x553/0x3ed/0x3ee pair; unproven.
- Story gate seen in entry 16 talk: save var v16 [save:u8+0x416] switch at @0x5b7b (per-NPC talk state); no story-value (v0) compare seen at the top. Entry 6 template gates dialog on STORY (v0) 62 and 350..375, not shop.
- rbn_a03 has fns return_magicshop/wazashop/armorshop/weaponshop (fn16-19 @0x1f01e/0x1f0a9/0x1f134/0x1f1bf): return-from-shop camera/actor reset, no shop id. slm_a01/slm_a02 have `shopnpc_bindon` fn2/fn3 (@0x21ac8, 0x21bc5 / 0x233a8, 0x23551): the only named shop NPC functions; best next lead for the shop-open call (diff vs generic NPC).
- Loose signature (0x3ed+0x3ee+0x41b+0x419 in one entry) hits: rbn_a10 entry 16, byu_b01 entry 16 (0x317), byu_a01 entry 15, bul_b01 entry 3/8-25, bul_b02 entry 8, rbn_a16 entries 2/38 (0x130 Sandsea), var_a04 entry 2. Treat as shop-NPC candidates only.
- Bazaar: no distinct open call found in script. Live shops.md: Bazaar is the 3rd Yugri/Muthru menu entry; availability evaluated in the Sell path by guest 0x30B270 (128 recipes at [0x2EBF058]+4, record = idx*0x24, flags at 0x21B82D4+idx; sold-loot counters 0x21B80D4+loot_id-0x2000). Recipe table is engine data, not in map scripts.

## Live sweep list (known, verified in shops.md / coverage-audit)
| warp map | map name | talk id | what | gate |
|---|---|---|---|---|
| 0x12A | rbn_a10 Yugri's Magicks | 100006 | magick shop + Bazaar + Sell | none seen; bazaar needs sold-loot counts |
| 0x12B | rbn_a11 Batahn's Technicks | 100012 | technick shop | none seen |
| 0x12C | rbn_a12 Yamoora's Gambits | 10000C | gambit shop | none seen |
| 0x122 | rbn_a02 Muthru Bazaar | 300016 | Provisioner (sell/buy) | none seen |
| 0x127 | rbn_a07 Amal's Weaponry | ? use `talkables 60` | weapons | unknown |
| 0x128 | rbn_a08 Panamis's Protectives | ? | armor | unknown |
| 0x129 | rbn_a09 Migelo's Sundries | ? | items | unknown |
| 0x317 | byu_b01 (Bhujerba candidate) | ? | shop-sig entry 16 | unknown |
| 0x130 | rbn_a16 Sandsea | ? | shop-sig entries 2/38 | unknown |
Procedure per map: `$D warp <id>`, `$D talkables 60 | grep "talk at"`, tp near, `$D talk <id>`, tap b x3. Other towns (Bhujerba, Nalbina, Mt Bur-Omisace bul_b01, Phon Coast, Balfonheim, Giza etc.) not enumerated; run the same signature scan on those maps live.

## Not done
Shop id extraction, NPC placement coordinates, exact story gates for all shops, map names for non-rbn shops. Reason: shop syscall unknown after ~25 tool calls.
