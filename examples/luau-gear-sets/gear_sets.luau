-- Equipment ids: record +0x50, u16 x 5 (weapon, off-hand, head, body,
-- accessory; 0xFFFF empty). Inventory counts u16 at 0x21B7054: low 10 bits
-- owned, high 6 equipped; index = id (items) or id - 0x1000 + 0x40 (gear).
local WALK = 0x248030
local REC, STRIDE, INV, RECALC = 0x21B2914, 0x1C8, 0x21B7054, 0x30FED0
local CHARS = {Vaan = 0, Ashe = 1, Fran = 2, Balthier = 3, Basch = 4, Penelo = 5}
local SLOTS = 5

local function inv_addr(id)
  if id < 0x40 then return INV + 2 * id end
  if id >= 0x1000 and id < 0x2000 then return INV + 2 * (id - 0x1000 + 0x40) end
  return nil
end

local function worn(c)
  local t = {}
  for i = 1, SLOTS do t[i] = ffxii.read_u16(REC + c * STRIDE + 0x50 + 2 * (i - 1)) end
  return t
end

local function add_equipped(id, d)
  local a = inv_addr(id)
  if not a then return end
  local v = ffxii.read_u16(a)
  ffxii.write_u16(a, bit32.bor(bit32.band(v, 0x3FF), bit32.lshift(math.clamp(bit32.rshift(v, 10) + d, 0, 63), 10)))
end

local function free_count(id)
  local a = inv_addr(id)
  if not a then return 0 end
  local v = ffxii.read_u16(a)
  return bit32.band(v, 0x3FF) - bit32.rshift(v, 10)
end

local function wear(cpu, c, set)
  local r = REC + c * STRIDE
  local now = worn(c)
  local missing = 0
  for i = 1, SLOTS do
    local old, new = now[i], set[i]
    if old ~= new then
      if old ~= 0xFFFF then add_equipped(old, -1) end
      if new ~= 0xFFFF and free_count(new) < 1 then
        missing += 1
        new = old                       -- keep the old piece
      end
      if new ~= 0xFFFF then add_equipped(new, 1) end
      ffxii.write_u16(r + 0x50 + 2 * (i - 1), new)
    end
  end
  ffxii.call(cpu, RECALC, r, 0)
  return missing
end

local function run(cpu, name, verb, n)
  local c = CHARS[name]
  if ffxii.read_u32(REC + c * STRIDE + 0x24) == 0 then
    ffxii.ui.notice(name .. " has not joined")
    return
  end
  local key = name .. n
  if verb == "Save" then
    ffxii.save.set(key, worn(c))
    ffxii.ui.notice(string.format("%s: set %d saved (kept with your next save)", name, n))
  else
    local set = ffxii.save.get(key)
    if not set then
      ffxii.ui.notice(string.format("%s has no set %d", name, n))
      return
    end
    local missing = wear(cpu, c, set)
    ffxii.ui.notice(missing == 0 and string.format("%s wears set %d", name, n)
      or string.format("%s wears set %d; %d piece(s) in use elsewhere", name, n, missing))
  end
  ffxii.log(string.format("%s %s set %d: %s", name, verb, n, table.concat(worn(c), " ")))
end

ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  for _, verb in ipairs({"save", "wear"}) do
    if ffxii.mod.setting(verb) then
      ffxii.mod.set_setting(verb, false)
      run(cpu, ffxii.mod.setting("character"), verb == "save" and "Save" or "Wear", ffxii.mod.setting("set"))
    end
  end
end)
