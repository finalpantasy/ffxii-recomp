-- The action a foe has queued or is using is the u16 at actor+0x714 (0xFFFF:
-- none). Its name is entry <id> of word sub-table 0 (magicks, items, commands).
local WALK = 0x248030
local ACTORS, NACTORS, STRIDE = 0x208E688, 0x208E6A0, 0xF50
local ATTACK = 0x96

local CH = { [0x04] = " " }
for k = 0, 25 do CH[0x20 + k] = string.char(65 + k); CH[0x3A + k] = string.char(97 + k) end
for k = 0, 9 do CH[0x85 + k] = string.char(48 + k) end
CH[0xA5], CH[0xA8] = "-", "'"

local names = {}
local function action(id)
  if names[id] ~= nil then return names[id] end
  local pack = ffxii.read_u64(0x208E680)
  if pack == 0 then return nil end
  local t = ffxii.read_u32(ffxii.read_u32(pack + 4 + 4 * 61) + 4)
  if id >= ffxii.read_u32(t) then return nil end
  local p = ffxii.read_u32(t + 4 + 4 * id)
  local skip = 0
  while ffxii.read_u8(p) == 0 and skip < 8 do p += 1; skip += 1 end
  local s = {}
  local b = ffxii.read_u8(p)
  while b ~= 0 and #s < 40 do
    s[#s + 1] = CH[b] or ""
    p += 1
    b = ffxii.read_u8(p)
  end
  names[id] = #s > 0 and table.concat(s) or false
  return names[id]
end

-- How far ahead of the camera a world point is, in the view matrix at
-- 0x2AED580 (row vectors, the camera looks down -z). Behind it: far.
local function depth(x, y, z)
  local d = -(x * ffxii.read_f32(0x2AED588) + y * ffxii.read_f32(0x2AED598)
    + z * ffxii.read_f32(0x2AED5A8) + ffxii.read_f32(0x2AED5B8))
  return d > 0 and d or math.huge
end

local ticks = 0
ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  ticks += 1
  if ticks % 3 ~= 0 then return end
  local list = {}
  local base = ffxii.read_u64(ACTORS)
  if ffxii.mod.setting("enabled") ~= false and base ~= 0 then
    local range = tonumber(ffxii.mod.setting("range")) or 30
    for i = 0, math.min(ffxii.read_u32(NACTORS), 64) - 1 do
      local a = base + i * STRIDE
      if ffxii.read_u8(a + 5) == 1 and bit32.band(ffxii.read_u32(a), 0x04000000) ~= 0 then
        local id, rec = ffxii.read_u16(a + 0x714), ffxii.read_u64(a + 0x698)
        local x, y, z = ffxii.read_f32(a + 0xE0), ffxii.read_f32(a + 0xE4), ffxii.read_f32(a + 0xE8)
        if id ~= 0xFFFF and rec ~= 0 and ffxii.read_i32(rec + 0x48) > 0
            and depth(x, y, z) <= range
            and (id ~= ATTACK or ffxii.mod.setting("attacks") ~= false) then
          local n = action(id)
          if n then
            list[#list + 1] = { text = n, color = id == ATTACK and 0xC8CCD4FF or 0xFF9A5AFF, box = true,
              size = id == ATTACK and 0.7 or 0.9, wx = x, wy = y + 2.3, wz = z, dy = -66, ttl = 0.6 }
          end
        end
      end
    end
  end
  ffxii.hud.layer("next", list)
end)
