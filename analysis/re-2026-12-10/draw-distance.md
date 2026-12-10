# draw-distance (static, 2026-12-10)

Scope: far clip, LOD switch, NPC/foe draw radius, grass radius, shadow cascade distance. Static only (re64 tools), 22 min cap.
Result: far clip and shadow cascade splits located with VAs. LOD thresholds, actor draw radius and grass radius NOT located in budget.

## 1. Far clip plane (found, high confidence on the data path; stock value is data-driven, unknown statically)

Camera params struct (0xD0 bytes, `cam`): +0 near, +4 far, +8/+0xC 0x3F490FDB (pi/4, fov pair from ctor 0x3CBAD0), +0x10 cot(fov/2).
Data path, per frame:
- Field camera slots: 8 x 0x110 at 0x2097300, `cam` at slot+0x20 (0x2097320 + n*0x110). Filled by 0x25A2C0 (memcpy from caller data, `rdx`), ctor 0x3CBAD0 does not set near/far, so near/far come from map/camera data. Selected slot (bitmask 0x2098DEC, highest bit) is submitted by 0x259820 -> 0x3829D0(cam, prio 0x14).
- Event/script camera: 0x3ED8A0 opcode 0x401 copies the event packet: near = pkt+0x40 -> 0x2096D30, far = pkt+0x44 -> 0x2096D34 (0x3ED96C/0x3ED975), submitted at prio 0x64 (0x3ED9A2). So cutscene far planes are authored per event.
- 0x3829D0 queues `cam` into one of 8 priority slots at 0x2AED630 + n*0xE0 (+0xD0 active, +0xD4 prio).
- 0x3820C0 picks the winning slot and copies it to 0x2AED560 (0x38222D..0x3822D6). Far = **0x2AED564**, near = 0x2AED560.
Consumers of the far plane after the copy:
- Projection: 0x3CBB30 (`[rcx+4]`) from 0x382651 and 0x3828A9: m[2][2] = -(n+f)/(f-n) (0x3CBB87..0x3CBBA6), m[3][2] = n*f*K/(f-n), K = [0x8F3148].
- Frustum/cull setup: 0x382865 loads [0x2AED564] and passes near/far/fov/aspect to **0x182640** (called 0x382881). This is the engine's view-cull frustum, so the far plane does cull objects (corrects gfx-features.md 6(a), which assumed it only clips).
- 0x474710 (+0x61/+0x6D) reads near/far again (second pass, probably shadow or reflection; 0x1000 constants suggest a 4096-unit screen/viewport space).
Proposed patch (multiplier k, default 1):
- Hook at 0x3822DA (the call to 0x202C70 right after the slot copy) or as a post step of the copy: `Wr<float>(0x2AED564, Rd<float>(0x2AED564) * k)`. Idempotent per frame because 0x3820C0 re-copies from the slot every frame. Covers projection and 0x182640 culling together.
- Optional: k only when the winning slot is a field camera (prio 0x14), leave event cams (prio 0x64) untouched to keep authored cutscene framing.
- Depth precision: near stays; k=2 halves far-region z precision. If z-fighting appears, use reversed-Z in HLE or raise near slightly.
Live check: log [0x2AED560]/[0x2AED564] per frame for field, battle, town, event (this gives the stock values). Then k=2 in Westersand: shot pair + draw count from D3D_RECORD + FPS_OVERLAY. If nothing new appears beyond fog, the limit is per-object/streaming (see 3).

## 2. Shadow cascade distance (found, medium confidence on meaning)

Shadow object `*0x1F812C8`: cascade count +0x13C = 3 (0x1EF389). Split values +0x870/+0x874/+0x878:
- Ctor defaults in 0x1EF2D0: 0x1EF393 = 0x3C03126F (0.008), 0x1EF39D = 0x3C83126F (0.016), 0x1EF3A7 = 0x3D0F5C29 (0.035). Also +0x808 = 5.0 (0x1EF3B1), meaning unknown.
- Overridden from a named-parameter config: parser 0x1C3D50 reads `mCascadePartition0/1/2` (strings 0x8FB348/0x8FB378/0x8FB3A8, alt `_1` names 0x8FB330/0x8FB360/0x8FB390) at 0x1C4760/0x1C478D/0x1C47BA and stores +0x870/+0x874/+0x878 (0x1C4774/0x1C47A1/0x1C47CE). The `%d_%d` variant at 0x1C9199 (sub_1C8D71) suggests per-map or per-scene tables. So stock values are data-driven, ctor values are fallback.
- Values look like fractions of the view depth (0.8%, 1.6%, 3.5% of far). Consumer not traced: no direct [reg+0x870] reader found in 0x1EE000..0x1F1000; the update 0x1EFAD1.. uses +0x828 at 0x1F0410 as a scale (candidate global shadow-distance multiplier, unverified).
Proposed patch: hook after 0x1C47CE (end of partition parse) and after the ctor 0x1EF3A7: multiply +0x870/+0x874/+0x878 by s (s=1.5..2). Pair with ShadowSize 4096 (gfx-features 4) to keep texel density.
Live check: dump the three floats and +0x828 after map load in 3 maps; s=2 shot pair of a far character shadow; watch for shadow cutoff ring moving outward and for blur at the near cascade.

## 3. Not found in budget (open)
- LOD switch distances (characters/props/terrain): Phyre PLODGroup/PLODLevel (0x6C4F70), not traced. `setLodBias` string 0xD4A8A0 referenced from 0x5E79AC (sub_5E7070): likely the Phyre script/binding for a global LOD bias; best next lead.
- NPC/foe spawn or draw radius: not found (start at actor draw-clip debug 0x332440, 0x426500..0x428E40).
- Grass/foliage radius: no string hits (Grass, Foliage-type names absent); likely map-data or shader-side fade.
- Stock far-plane values: data-driven, need the live log in 1.

## Ranking (visible gain per perf cost)
1. Shadow cascade split multiplier (2): cheap (shadow pass cost only), visible on far characters/architecture. Needs consumer confirmation.
2. Far plane x k for field cameras (1): cheap to apply; gain depends on whether 0x182640 is the binding cull limit or per-object radii/streaming are. Fog may hide it. Moderate perf cost (more objects pass cull).
3. LOD bias via setLodBias (3): likely the biggest visible gain on characters/props, unknown cost; needs tracing of 0x5E7070.
4. Actor/NPC radius, grass: unknown location; highest perf risk in crowded maps.
