# Exit-trigger coordinates (static, 2026-12-10)

All 121 (map, slot) rows in `exit-coords-filled.tsv` have x y z: 38 maps, mesh-scanned from the VBF with the existing
`agent-exittrig/target/release/vbfx.exe` (read-only, no build). x y z = centroid of the **largest** triangle tagged
with that slot (`(attr>>3)&0xF`), so the point lies on a real trigger triangle; the area-weighted centroid can fall
off-mesh. Extra columns: source mpk@block, tagged triangle count, bbox, and how the map->mpk link was found.

## Where the floor mesh lives
- Map pack = `ps2data/plan_master/map_ctrl/<area>01/<area>01NN/bin/<area>01NN.mpk` (NN is not the map number).
  `col <map name>` found nothing, because the mpk path has no `ene_a01` in it; run `col map_ctrl/ene01/` etc.
- Each mpk holds two mesh blocks (heuristic: n 3..8, types 0..5). The first, larger block carries the slots
  (e.g. ene0101: 1172 tris/811 verts at 0x275bf0; 63 tris at 0x291790 with none). Assumed to be type 0x18 (floor); not traced to the 0x2F6AB0 table.
- mpk header: u32 0x20 then 32 u32 per-type sizes (ene0101: type slot 0x18 = 0x100440 if index = type+1). Not needed by the scan, unverified.

## Map -> mpk (exit-coords-map2mpk.tsv)
Taken from `prefetchdata/us/maps/<map>.txt`, which lists each neighbor as `<neighbor>.ebp, <area>0100.mpk, <area>01NN.mpk`.
Every match was confirmed by the mpk's slot set covering the slots in slots.tsv. Not in order:
dst_a05=dst0109, dst_a07=dst0108, enw_a05=enw0108, enw_b01..b03=enw0105..0107, gol_a04=gol0108,
gol_b01/c01/d01/d02=gol0104..0107, rui_a01=0105, a02=0106, a04=0109, a05=0111, b01=0104.
Shared meshes: dst_a06 uses dst0104 (per prefetch, same as dst_a04); dst0101 and dst0108 have the same trigger tris (dst_a01/a07 are variants).
enw_c01 = enw0102 is **inferred**, not from prefetch: c01 has the same slots and targets as enw_a02.

## ene_a01 / dst_a01 (first-pass check)
| map | slot | x y z | tris | target |
|---|---|---|---|---|
| ene_a01 | 1 | 219.50 8.17 51.94 | 7 | wdl_a06/2 |
| ene_a01 | 2 | 262.86 -0.03 47.68 | 38 (bbox spans whole map) | ene_a02/1 |
| dst_a01 | 3 | 142.66 3.98 90.67 | 17 | dst_a07/2 |
| dst_a01 | 1 | 182.52 20.78 117.57 | 28 (bbox 247x271) | rbn_a17/3 |

## Caveats
- **Main risk:** 38 of 121 rows, almost all slot 1 or 2, have triangles spread across the whole map, while slot 3 and up stay in tight pads. Values 1 and 2 in bits 3-6 may also be used for something other than exits (or the 0x232020 runtime override remaps them). Slots with wide bboxes (listed below) tag many triangles spread across the map. They may be several exit pads with the
  same slot, or attr bits 3-6 may carry something else on some meshes. Use the given point (a real tagged tri),
  and if it does not fire, check the bbox and tri count in the TSV.
  Wide (>60 units): dst_a01/1 dst_a02/2 dst_a03/1 dst_a03/2 dst_a04/1 dst_a04/2 ene_a01/2 ene_a02/2 ene_a03/2 ene_a04/2 ene_a05/2 ene_a06/2 ene_a07/2 ene_a09/2 enw_a01/2 enw_a02/2 enw_a03/2 enw_b01/1 enw_b01/2 enw_b02/1 enw_b02/2 enw_b03/1 enw_c01/2 gol_a01/1 gol_a01/2 gol_a02/1 gol_a02/2 gol_a03/2 gol_b01/2 gol_d01/1 gol_d01/2 gol_d02/1 gol_d02/2 rui_a01/2 rui_a02/1 rui_a02/2 rui_a02/3 rui_b01/2 
- Coordinates are mesh-local (raw f32 from the mpk). Same frame as the leader position is assumed, not checked live.
- No live run (static brief). The quickest check: walkto x z on ene_a01 slot 1 and confirm a map change to wdl_a06.
- Raw scan output for all 5 areas: `exit-coords-col-raw.tsv` (also lists unused mpks such as dst0105/0110 and rui0101-0103/0107/0108/0110).
