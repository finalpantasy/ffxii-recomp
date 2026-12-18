-- 0x3014C0(actor, entry, ...) tests one gambit entry and picks its target.
-- Condition 0x0304 is "lowest HP"; entry +0x06 is the target type (1 foe,
-- 2 ally). While it runs, every actor's HP (stat block at actor +0x698: max
-- u32 +0x24, HP u32 +0x48) reads as hundredths of a percent, then is restored.
local TEST, LOWEST_HP = 0x3014C0, 0x0304
local ACTORS, COUNT, STRIDE = 0x208E688, 0x208E6A0, 0xF50

local used = 0
ffxii.hook(TEST, function(cpu, original, actor, entry)
  if ffxii.read_u16(entry + 0x08) ~= LOWEST_HP then return original(cpu) end
  local target = ffxii.read_u16(entry + 0x06)
  if not ((target == 2 and ffxii.mod.setting("ally")) or (target == 1 and ffxii.mod.setting("foe"))) then
    return original(cpu)
  end
  local base, n = ffxii.read_u64(ACTORS), ffxii.read_u32(COUNT)
  local keep = {}
  if base ~= 0 and n <= 256 then
    for i = 0, n - 1 do
      local s = ffxii.read_u64(base + i * STRIDE + 0x698)
      if s ~= 0 and not keep[s] then
        local hp, max = ffxii.read_u32(s + 0x48), ffxii.read_u32(s + 0x24)
        if max > 0 and hp <= max then
          keep[s] = hp
          if hp > 0 then ffxii.write_u32(s + 0x48, math.max(1, math.floor(hp * 10000 / max))) end
        end
      end
    end
  end
  original(cpu)
  for s, hp in pairs(keep) do ffxii.write_u32(s + 0x48, hp) end
  used += 1
  if used == 1 then ffxii.log("lowest HP evaluated by percentage") end
end)
