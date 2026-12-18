-- Damage numbers over the target of each action.
--
-- The effect apply 0x3112F0(ctx, user, target, id) changes the target's current
-- HP (battle record +0x48), so the number is the HP difference around it: it is
-- what the game really did, whatever formula or mod produced it. Critical hits
-- have bit 0 of [[ctx+0x10]+0x18] (step 0x389140); ctx+0x20 bit 4 is the x2
-- element step, read here as "weakness" (analysis/re-2026-12-10b, hypothesis).
-- Id 0xFFFF with no user is the status tick (poison, regen).
local APPLY = 0x3112F0
local ACTORS, NACTORS, STRIDE = 0x208E688, 0x208E6A0, 0xF50

local function setting(key, default)
  local v = ffxii.mod.setting(key)
  if v == nil then return default end
  return v
end

-- World position above the actor that owns this battle record.
local function head(record)
  local base = ffxii.read_u64(ACTORS)
  if base == 0 then return nil end
  for i = 0, math.min(ffxii.read_u32(NACTORS), 64) - 1 do
    local a = base + i * STRIDE
    if ffxii.read_u32(a) ~= 0 and ffxii.read_u64(a + 0x698) == record then
      local p = a + 0xE0 -- live position
      return ffxii.read_f32(p), ffxii.read_f32(p + 4) + 1.9, ffxii.read_f32(p + 8)
    end
  end
  return nil
end

local count = 0

ffxii.hook(APPLY, function(cpu, original, ctx, user, target, id)
  if target == 0 or not setting("enabled", true) then return original(cpu) end
  local before = ffxii.read_i32(target + 0x48)
  original(cpu)
  local delta = before - ffxii.read_i32(target + 0x48)
  local tick = bit32.band(id, 0xFFFF) == 0xFFFF
  local crit, weak = false, false
  if not tick and ctx ~= 0 then
    local flags = ffxii.read_u64(ctx + 0x10)
    crit = delta > 0 and flags ~= 0 and bit32.band(ffxii.read_u8(flags + 0x18), 1) ~= 0
    weak = delta > 0 and bit32.band(ffxii.read_u8(ctx + 0x20), 0x10) ~= 0
  end
  if delta == 0 then return end
  if delta < 0 and not setting("heals", true) then return end
  local x, y, z = head(target)
  if not x then return end
  count += 1
  local text, color = tostring(math.abs(delta)), 0xFFFFFFFF
  local size = tonumber(setting("size", 2)) or 2
  if delta < 0 then color = 0x7CFF8AFF
  elseif crit then color, text, size = 0xFFD23CFF, text .. "  CRIT", size + 0.4
  elseif weak then color, text = 0xFF8A3CFF, text .. "  WEAK" end
  ffxii.hud.add({ text = text, color = color, size = size * 0.8, wx = x, wy = y, wz = z,
    dx = (count % 3 - 1) * 26, rise = 46, ttl = tick and 0.9 or 1.4 })
end)
