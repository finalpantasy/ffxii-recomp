-- Example: load any save into another map (see analysis/formats/save.md).
-- At 0x233C10 (runs right after a save is copied into the save block) the
-- map id and entrance in the save's map record are replaced, so the game
-- loads the party into that map. MAP is a map id (tools/map_ids.py); entrance
-- 0 exists for the first map of each region.
local MAP, ENT = 0x17C, 7          -- Ogir-Yensa refinery
local BLK = 0x2164280              -- save block in guest memory
ffxii.hook(0x233C10, function(cpu, original)
  ffxii.log(string.format("warp: map %x entrance %d -> map %x entrance %d",
    ffxii.read_u32(BLK + 0x1244), ffxii.read_u32(BLK + 0x1240), MAP, ENT))
  ffxii.write_u32(BLK + 0x1244, MAP)
  ffxii.write_u32(BLK + 0x1240, ENT)
  original(cpu)
end)
