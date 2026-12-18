-- A live bestiary. The effect apply 0x3112F0 shows Libra (action 0xB1) and the
-- blow that takes a foe's HP (battle record +0x48) to zero; the species name is
-- the string at [actor+0x18]. Entries are kept in this mod's save data.
local APPLY, WALK = 0x3112F0, 0x248030
local ACTORS, NACTORS, STRIDE = 0x208E688, 0x208E6A0, 0xF50
local LIBRA, PAGE = 0xB1, 12
local BACK, X = 0x0020, 0x4000

local CH = { [0x04] = " " }
for k = 0, 25 do CH[0x20 + k] = string.char(65 + k); CH[0x3A + k] = string.char(97 + k) end
for k = 0, 9 do CH[0x85 + k] = string.char(48 + k) end
CH[0xA5], CH[0xA8] = "-", "'"

local book = {} -- name -> { kills, level, hp, seen (by Libra) }

ffxii.save.on_new_game(function() book = {} end)
ffxii.save.on_load(function() book = ffxii.save.get("book") or {} end)
ffxii.save.on_save(function() ffxii.save.set("book", book) end)

local function name_of(actor)
  local p = ffxii.read_u64(actor + 0x18)
  if p == 0 then return nil end
  local s, k = {}, 0
  while ffxii.read_u8(p) == 0 and k < 8 do p += 1; k += 1 end
  local b = ffxii.read_u8(p)
  while b ~= 0 and #s < 40 do
    s[#s + 1] = CH[b] or ""
    p += 1
    b = ffxii.read_u8(p)
  end
  -- Drop the "A", "B" that tells two of one species apart.
  local n = table.concat(s):gsub(" [A-Z]$", "")
  return n ~= "" and n or nil
end

local function foe(record)
  local base = ffxii.read_u64(ACTORS)
  if base == 0 then return nil end
  for i = 0, math.min(ffxii.read_u32(NACTORS), 64) - 1 do
    local a = base + i * STRIDE
    if ffxii.read_u32(a) ~= 0 and ffxii.read_u8(a + 5) == 1 and ffxii.read_u64(a + 0x698) == record
        and bit32.band(ffxii.read_u32(a), 0x04000000) ~= 0 then
      return name_of(a)
    end
  end
  return nil
end

local function entry(name)
  local e = book[name]
  if not e then
    e = { kills = 0 }
    book[name] = e
    if ffxii.mod.setting("notice") ~= false then ffxii.ui.notice("Bestiary: " .. name) end
  end
  return e
end

local open, page = false, 1
local dirty = false

ffxii.hook(APPLY, function(cpu, original, ctx, user, target, id)
  if target == 0 or ffxii.mod.setting("enabled") == false then return original(cpu) end
  local before = ffxii.read_i32(target + 0x48)
  original(cpu)
  local after = ffxii.read_i32(target + 0x48)
  local killed = before > 0 and after <= 0
  local libra = bit32.band(id, 0xFFFF) == LIBRA
  if not (killed or libra) then return end
  local name = foe(target)
  if not name then return end
  local e = entry(name)
  if killed then e.kills += 1 end
  if libra then
    e.seen = true
    e.level = ffxii.read_u8(target + 0x1C2)
    e.hp = ffxii.read_i32(target + 0x24)
  end
  dirty = true
end)

local function draw()
  if not open then
    ffxii.hud.layer("book", {})
    return
  end
  local names = {}
  for n in pairs(book) do names[#names + 1] = n end
  table.sort(names)
  local pages = math.max(1, math.ceil(#names / PAGE))
  page = math.clamp(page, 1, pages)
  local list = { { x = 0.2, y = 0.1, w = 0.6, h = 0.8, color = 0x060A12E6 } }
  local function text(x, y, s, color, size, align)
    list[#list + 1] = { x = x, y = y, text = s, color = color or 0xF0ECE0FF, size = size or 0.9, align = align or "left" }
  end
  text(0.5, 0.13, "Bestiary", 0xE8C878FF, 1.5, "center")
  text(0.24, 0.22, "Foe", 0x9AA0ACFF, 0.8)
  text(0.56, 0.22, "Level", 0x9AA0ACFF, 0.8, "right")
  text(0.66, 0.22, "HP", 0x9AA0ACFF, 0.8, "right")
  text(0.76, 0.22, "Defeated", 0x9AA0ACFF, 0.8, "right")
  for k = 1, PAGE do
    local n = names[(page - 1) * PAGE + k]
    if not n then break end
    local e, y = book[n], 0.23 + k * 0.047
    text(0.24, y, n)
    text(0.56, y, e.seen and tostring(e.level) or "?", nil, nil, "right")
    text(0.66, y, e.seen and tostring(e.hp) or "?", nil, nil, "right")
    text(0.76, y, tostring(e.kills), nil, nil, "right")
  end
  if #names == 0 then text(0.5, 0.42, "No foes recorded yet.", nil, nil, "center") end
  text(0.5, 0.85, string.format("Page %d of %d. F6 or Back + X closes.", page, pages), 0x9AA0ACFF, 0.7, "center")
  ffxii.hud.layer("book", list)
end

local prev = {}
ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  local pad = ffxii.input.pad()
  local now = {
    toggle = ffxii.input.key(0x75) or (bit32.band(pad, BACK) ~= 0 and bit32.band(pad, X) ~= 0), -- F6
    up = ffxii.input.key(0x21) or bit32.band(pad, 1) ~= 0,
    down = ffxii.input.key(0x22) or bit32.band(pad, 2) ~= 0,
  }
  local changed = false
  if now.toggle and not prev.toggle then
    open, changed = not open, true
    ffxii.input.capture(open)
  end
  if open and now.up and not prev.up then page -= 1; changed = true end
  if open and now.down and not prev.down then page += 1; changed = true end
  prev = now
  if changed or (open and dirty) then dirty = false; draw() end
end)
