-- Steal odds over foes.
--
-- The Steal handler 0x390390 reads the species loot table ([actor+0xE60]):
-- common +0x32, uncommon +0x34, rare +0x36. It rolls rare (3%), else uncommon
-- (10%), else common (55%); with Thief's Cuffs three independent rolls of 6%,
-- 30% and 80%. [actor+0x6A0]+0x14 keeps a bit per slot until it is stolen.
local WALK = 0x248030
local ACTORS, NACTORS, STRIDE = 0x208E688, 0x208E6A0, 0xF50

local function setting(key, default)
  local v = ffxii.mod.setting(key)
  if v == nil then return default end
  return v
end

-- Item names: battle_pack section 61, the game's word table.
local CH = { [0x04] = " " }
for k = 0, 25 do CH[0x20 + k] = string.char(65 + k); CH[0x3A + k] = string.char(97 + k) end
for k = 0, 9 do CH[0x85 + k] = string.char(48 + k) end
for k, s in ipairs({ "!", "?" }) do CH[0x99 + k - 1] = s end
CH[0xA5], CH[0xA8] = "-", "'"

local names = {}
local function word(sub, idx)
  local pack = ffxii.read_u64(0x208E680)
  if pack == 0 then return nil end
  local sec = ffxii.read_u32(pack + 4 + 4 * 61)
  if sub >= ffxii.read_u32(sec) then return nil end
  local t = ffxii.read_u32(sec + 4 + 4 * sub)
  if idx < 0 or idx >= ffxii.read_u32(t) then return nil end
  local p = ffxii.read_u32(t + 4 + 4 * idx)
  local skip = 0
  while ffxii.read_u8(p) == 0 and skip < 8 do p += 1; skip += 1 end
  local s = {}
  local b = ffxii.read_u8(p)
  while b ~= 0 and #s < 48 do
    s[#s + 1] = CH[b] or ""
    p += 1
    b = ffxii.read_u8(p)
  end
  return #s > 0 and table.concat(s) or nil
end

local function item(id)
  local n = names[id]
  if n then return n end
  if id < 0x40 then n = word(0, 0x52 + id)
  elseif id >= 0x1000 and id < 0x11A4 then n = word(1, id - 0x1000)
  elseif id >= 0x2000 and id < 0x2200 then n = word(11, id - 0x2000)
  elseif id >= 0x3000 and id < 0x3052 then n = word(0, id - 0x3000) end
  if n then names[id] = n end
  return n or string.format("item %04X", id)
end

-- How far ahead of the camera a world point is, in the view matrix at
-- 0x2AED580 (row vectors, the camera looks down -z). Behind it: far.
local function depth(x, y, z)
  local d = -(x * ffxii.read_f32(0x2AED588) + y * ffxii.read_f32(0x2AED598)
    + z * ffxii.read_f32(0x2AED5A8) + ffxii.read_f32(0x2AED5B8))
  return d > 0 and d or math.huge
end

local shown, was_down = true, false
local ticks = 0

ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  local down = ffxii.input.key(0x7B) -- F12
  if down and not was_down then shown = not shown end
  was_down = down
  ticks += 1
  if ticks % 3 ~= 0 then return end
  local list = {}
  local base = ffxii.read_u64(ACTORS)
  if shown and setting("enabled", true) and base ~= 0 then
    local range = tonumber(setting("range", 25)) or 25
    local cuffs = setting("cuffs", false)
    local chance = cuffs and { "80", "30", "6" } or { "48", "10", "3" }
    for i = 0, math.min(ffxii.read_u32(NACTORS), 64) - 1 do
      local a = base + i * STRIDE
      if ffxii.read_u8(a + 5) == 1 and bit32.band(ffxii.read_u32(a), 0x04000000) ~= 0 and #list < 60 then
        local x, y, z = ffxii.read_f32(a + 0xE0), ffxii.read_f32(a + 0xE4), ffxii.read_f32(a + 0xE8)
        local rec, state, loot = ffxii.read_u64(a + 0x698), ffxii.read_u64(a + 0x6A0), ffxii.read_u64(a + 0xE60)
        if loot ~= 0 and state ~= 0 and rec ~= 0 and ffxii.read_i32(rec + 0x48) > 0
            and depth(x, y, z) <= range then
          local left = ffxii.read_u8(state + 0x14)
          local lines = {}
          for slot = 0, 2 do
            local id = ffxii.read_u16(loot + 0x32 + 2 * slot)
            if id ~= 0xFFFF and id ~= 0 then
              local taken = bit32.band(left, bit32.lshift(1, slot)) == 0
              lines[#lines + 1] = { taken and (item(id) .. "  taken") or (item(id) .. "  " .. chance[slot + 1] .. "%"),
                taken and 0x9AA0ACFF or (slot == 2 and 0xFFD23CFF or 0xFFFFFFFF) }
            end
          end
          for k, l in ipairs(lines) do
            list[#list + 1] = { text = l[1], color = l[2], size = 0.9, wx = x, wy = y + 2.3, wz = z,
              dy = (k - #lines) * 21, ttl = 0.6 }
          end
        end
      end
    end
  end
  ffxii.hud.layer("odds", list)
end)
