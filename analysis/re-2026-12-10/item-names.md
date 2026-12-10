# Item id to name mapping (static, from run/bp battle_pack.bin; checked offline)

Name lookup is by battle_pack section 18 (st2e, 0x40 records, stride 0x0C, data at +0x20). Record index = item id (0000-003F).
Record u16 at +8 = plain index into section 61 word sub-table 0 (545 entries). The earlier fix.diff wrongly split it as sub<<11|idx ("sub-table 21 out of range").
Record +0 u32 is an unrelated order key (not the id); +4 category (0x25 consumable, 0x77/0x76 motes); +A u16 price.

Index equals id+0x52 for 0000-002D and 003D-003F. Motes 002E-003C are reordered: 002E->0x88, 002F->0x89, 0030->0x80, 0031->0x81, 0032->0x82, 0033->0x8A, 0034->0x8B, 0035->0x8C, 0036->0x8D, 0037->0x87, 0038->0x8E, 0039->0x83, 003A->0x84, 003B->0x85, 003C->0x86.
Verified decoding sub 0: 0x87 "Warp Mote", 0x8C "Dispel Mote", 0x88 "Bio Mote", 0x80 "Holy Mote", 0x81 "Scathe Mote". So 0037 = Warp Mote; the old CLI printed id+0x52 labels shifted (inv showed 0035 Warp, 0037 Shock, 003A Dispel; true: 0035 Dispel, 0037 Warp).
(Rows 1D-29 are unnamed placeholders with key 0xFF.)

Other kinds (existing CLI formulas confirmed by decoding the pack):
- Gear 1000-11A3: sub 1 index id-0x1000 (sub1[1]=Broadsword, [2]=Longsword, [3]=Iron Sword, [4]=Zwill Blade). OK as is.
- Loot 2000+: sub 11 index id-0x2000 (Teleport Stone, Earth Stone [32], Sagittarius Gem [64], Bone Fragment [128]; many "Reserve" placeholders). OK as is.
- Sub 12 holds places first (Rabanastre, Nalbina...) then more loot-like names (Black Bottle [100], Crescent Stone [128]); key items 80xx and gambits 60xx NOT resolved here (no calls left); likely sub 12 / sub 6 respectively, unverified.
- Magicks 3000 = sub 0 index id-0x3000 (unchanged, not re-checked).

Patch: item-names.patch (hand-written against lanes/coverage/.../cheat.luau, adds dev.itemword, uses it in dev.items and dev.inventory with id range 0..0x3F). Not applied, not run in game.
