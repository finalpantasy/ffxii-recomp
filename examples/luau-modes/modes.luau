local WALK, APPLY, STATUS, CHANGE_MAP = 0x248030, 0x3112F0, 0x30E360, 0x314440
local REC, STRIDE = 0x21B2914, 0x1C8
local ACTORS, COUNT, ASTRIDE = 0x208E688, 0x208E6A0, 0xF50
local MAP, ENTRANCE_DEFAULT = 0x21654C4, 0
local ANY = 0xFFFFFFFF

local fallen = {}             -- ["slot"] = true, stored with the save
local wave, seen_foes, quiet, n = 1, false, 0, 0
local cur_map = nil

local function load_state() fallen = ffxii.save.get("fallen") or {}; wave = 1; seen_foes = false end
ffxii.save.on_load(load_state)
ffxii.save.on_new_game(load_state)
ffxii.save.on_save(function() ffxii.save.set("fallen", fallen) end)

local function hardcore(cpu)
  if not ffxii.mod.setting("hardcore") then
    fallen = {}
    return
  end
  for c = 0, 5 do
    local r = REC + c * STRIDE
    if ffxii.read_u32(r + 0x24) > 0 then
      local down = bit32.band(ffxii.read_u32(r + 0x64), 1) ~= 0
      if down and not fallen[tostring(c)] then
        fallen[tostring(c)] = true
        ffxii.ui.notice("Hardcore: a party member has fallen for good")
        ffxii.log("fallen: slot " .. c)
      elseif not down and fallen[tostring(c)] then
        ffxii.call(cpu, STATUS, r, r, 0, ANY, ANY, 0, 3)
        ffxii.log("hardcore: kept slot " .. c .. " down")
      end
    end
  end
end

local function living_foes()
  local base, count, alive = ffxii.read_u64(ACTORS), ffxii.read_u32(COUNT), 0
  if base == 0 or count > 256 then return 0 end
  for i = 0, count - 1 do
    local a = base + i * ASTRIDE
    if ffxii.read_u8(a + 5) == 1 and bit32.band(ffxii.read_u32(a), 0x04000000) ~= 0 then
      local s = ffxii.read_u64(a + 0x698)
      if s ~= 0 and ffxii.read_u32(s + 0x48) > 0 then alive += 1 end
    end
  end
  return alive
end

local function survival(cpu)
  if not ffxii.mod.setting("survival") then
    wave, seen_foes, quiet = 1, false, 0
    return
  end
  local map = ffxii.read_u16(MAP)
  if map ~= cur_map then
    cur_map, wave, seen_foes, quiet = map, 1, false, 0
  end
  local alive = living_foes()
  if alive > 0 then
    seen_foes, quiet = true, 0
  elseif seen_foes then
    quiet += 1
    if quiet >= 8 then                    -- about 4 s with none left
      wave += 1
      seen_foes, quiet = false, 0
      ffxii.ui.notice("Wave " .. wave)
      ffxii.log(string.format("wave %d on map %X", wave, map))
      ffxii.call(cpu, CHANGE_MAP, map, ffxii.read_u16(MAP + 2), 10, 1)
    end
  end
end

ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  n += 1
  if n % 30 ~= 0 then return end
  hardcore(cpu)
  survival(cpu)
end)

ffxii.hook(APPLY, function(cpu, original, ctx, user, target)
  if wave > 1 and ctx ~= 0 and user ~= 0 and target ~= 0 and user ~= ANY then
    local d = ffxii.read_i32(ctx + 0x24)
    if d < 0 then
      local k = 1 + (wave - 1) * ffxii.mod.setting("step") / 100
      local from_foe, to_foe = ffxii.read_u8(user + 5) == 1, ffxii.read_u8(target + 5) == 1
      if from_foe and not to_foe then
        ffxii.write_i32(ctx + 0x24, math.floor(d * k))
      elseif to_foe and not from_foe then
        ffxii.write_i32(ctx + 0x24, math.min(-1, -math.floor(-d / k)))
      end
    end
  end
  return original(cpu)
end)
