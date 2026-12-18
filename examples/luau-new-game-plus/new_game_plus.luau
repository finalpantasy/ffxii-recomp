-- While a save is being played the mod keeps a snapshot of the party's licences,
-- LP, level/EXP, gil and owned items. A New Game in the same process picks it
-- up; each character receives their part when they join, and the pending part
-- is stored with the new game's saves.
local WALK = 0x248030
local REC, STRIDE, INV = 0x21B2914, 0x1C8, 0x21B7054
local GIL, BASE_PTR = 0x2164288, 0x2EBF190
local LEVELUP, RECALC = 0x30C650, 0x30FED0
local LICBYTES = 46
local INV_WORDS = 0x200                  -- items, gear and loot counts

local snap            -- snapshot of the last played save (this process)
local apply           -- snapshot being given to the new game
local n = 0

local function capture()
  local s = {gil = ffxii.read_u32(GIL), chars = {}, inv = {}}
  for c = 0, 5 do
    local r = REC + c * STRIDE
    if ffxii.read_u32(r + 0x24) > 0 then
      local lic = {}
      for k = 1, LICBYTES do lic[k] = ffxii.read_u8(r + 0x194 + k - 1) end
      s.chars[tostring(c)] = {lic = lic, lp = ffxii.read_u32(r + 0x190),
        level = ffxii.read_u8(r + 0x1C2), exp = ffxii.read_u32(r + 0x18C)}
    end
  end
  for i = 0, INV_WORDS - 1 do
    local v = bit32.band(ffxii.read_u16(INV + 2 * i), 0x3FF)
    if v > 0 then s.inv[tostring(i)] = v end
  end
  return s
end

local function give_shared(a)
  ffxii.write_u32(GIL, math.max(ffxii.read_u32(GIL), a.gil))
  for i, v in pairs(a.inv) do
    local addr = INV + 2 * tonumber(i)
    local w = ffxii.read_u16(addr)
    if v > bit32.band(w, 0x3FF) then ffxii.write_u16(addr, bit32.bor(bit32.band(w, 0xFC00), v)) end
  end
end

local function give_char(cpu, c, p)
  local r = REC + c * STRIDE
  for k = 1, LICBYTES do
    ffxii.write_u8(r + 0x194 + k - 1, bit32.bor(ffxii.read_u8(r + 0x194 + k - 1), p.lic[k]))
  end
  ffxii.write_u32(r + 0x190, math.max(ffxii.read_u32(r + 0x190), p.lp))
  if ffxii.mod.setting("levels") and p.level > ffxii.read_u8(r + 0x1C2) then
    ffxii.call(cpu, LEVELUP, r, p.level, 2)
    ffxii.write_u32(r + 0x18C, math.max(ffxii.read_u32(r + 0x18C), p.exp))
  end
  ffxii.call(cpu, RECALC, r, 0)
end

ffxii.save.on_new_game(function()
  apply = ffxii.mod.setting("enabled") and snap or nil
  snap = nil
  if apply then ffxii.log("New Game+: carrying over the last party") end
end)
ffxii.save.on_load(function()
  apply = ffxii.save.get("pending")
  snap = nil
end)
ffxii.save.on_save(function() ffxii.save.set("pending", apply) end)

local function step(cpu)
  local base = ffxii.read_u64(BASE_PTR)
  if base == 0 or ffxii.read_u32(REC + 0x24) == 0 and not apply then return end
  if apply then
    local joined = {}
    for k = 0, 8 do
      local c = ffxii.read_u16(base + 0x5A48 + 2 * k)
      if c <= 5 then joined[#joined + 1] = c end
    end
    if #joined == 0 then return end
    if apply.inv then
      give_shared(apply)
      apply.inv, apply.gil = nil, nil
    end
    for _, c in ipairs(joined) do
      local p = apply.chars[tostring(c)]
      if p and ffxii.read_u32(REC + c * STRIDE + 0x24) > 0 then
        give_char(cpu, c, p)
        apply.chars[tostring(c)] = nil
        ffxii.ui.notice("New Game+: a party member regained their licences")
        ffxii.log("New Game+: restored slot " .. c)
      end
    end
    if next(apply.chars) == nil then apply = nil end
  else
    snap = capture()
  end
end

ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  n += 1
  if n % 120 == 0 then step(cpu) end
end)
