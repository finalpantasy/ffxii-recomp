-- Battle, menu and treasure rules of the first international release, each
-- behind its own setting. Nothing in the game's code changes: every rule works
-- at the start or the end of a function, or by changing a value for the length
-- of one call, so turning a setting off gives the original rule back at once.
local RNG, PTR = 0x379CD0, 0x20E600    -- random number; resource handle -> address

local KEYS = {"effects", "quickenings", "shops", "hunter", "offering", "augments", "shades",
  "horology", "wither", "respawn", "hunter_shared", "guest_gambits", "esper_mp", "guest_exp",
  "guest_control", "guest_items"}

-- ffxii.mod.setting takes a lock and a lookup each time: too slow for battle code.
local on = {}
local function refresh()
  for _, k in ipairs(KEYS) do on[k] = ffxii.mod.setting(k) == true end
end
refresh()

local u8, u16, i32, u32, u64, f32 = ffxii.read_u8, ffxii.read_u16, ffxii.read_i32, ffxii.read_u32,
  ffxii.read_u64, ffxii.read_f32
local s16 = ffxii.read_i16

-- A helper that is called from many places acts only for the calls listed here,
-- told apart by the address they return to (readable before the original runs).
local function at(cpu) return u64(cpu.rsp) end
local function low(v) return bit32.band(v, 0xFFFFFFFF) end
local function has(v, mask) return bit32.band(v, mask) ~= 0 end

local function finish(cpu, value)
  cpu.rax = value
  ffxii.ret(cpu)
end

-- Run the original with one guest value replaced, then put the old one back.
local function with(cpu, original, read, write, addr, value)
  local old = read(addr)
  write(addr, value)
  original(cpu)
  write(addr, old)
end

-- Guests and Espers fight on the party's side with class 7 to 26.
local function guest_state(s)
  if s == 0 or u8(s + 5) ~= 0 then return false end
  local class = u8(s + 4)
  return class >= 7 and class <= 0x1A
end
local function guest(char) return char ~= 0 and guest_state(u64(char + 0x698)) end

---------------------------------------------------------------- active effects
-- Each summon, magick and technick effect has a weight; 24 units may be active
-- at once in the original, 8 in the classic game, whose weights use 4 bits.
local EFFECTS, WEIGHT = 0x2EC3D60, 0x2EC19C4

local function weight(id) return bit32.band(u16(WEIGHT + 8 * id), 0xF) end
local function active(one_to_three)
  local sum, p = 0, u64(EFFECTS)
  while p ~= 0 do
    local st = bit32.band(u8(p + 0x23), 0xF)
    local counts = if one_to_three then (st >= 1 and st <= 3) or st == 5 else st >= 5 and st <= 7
    if counts then sum += weight(u16(p + 0x20)) end
    p = u64(p + 0x28)
  end
  return sum
end

ffxii.hook(0x2FC4A0, function(cpu, original, effect)
  if on.effects and active(false) + weight(u16(effect + 0x20)) > 8 then return finish(cpu, 0) end
  return original(cpu)
end)
ffxii.hook(0x2FCAC0, function(cpu, original, id)
  if not on.effects or u64(0x2EC3D70) == 0 then return original(cpu) end
  finish(cpu, if active(true) + weight(bit32.band(id, 0xFFFF)) <= 8 then 1 else 0)
end)
-- The only caller asks "sum + pending < 24", so add the 16 units in between.
ffxii.hook(0x2FC9B0, function(cpu, original)
  if not on.effects then return original(cpu) end
  finish(cpu, active(false) + 16)
end)

---------------------------------------------------------------- licences
-- 0x323D10 returns 0 when a character may buy a board node. 0x324280 tells
-- whether anyone in the party has it.
ffxii.hook(0x323D10, function(cpu, original, char, node)
  original(cpu)
  if not on.quickenings or cpu.rax ~= 0 then return end
  local t = u64(0x2EBF038)
  if t == 0 then return end
  node = bit32.band(node, 0xFFFF)
  local list = ffxii.call(cpu, PTR, u32(t + 0xC))
  local owned = list ~= 0 and u16(list + node * u16(t + 8) + 6) == 2 and
    bit32.band(ffxii.call(cpu, 0x324280, node), 0xFFFFFFFF) ~= 0
  cpu.rax = if owned then 3 else 0
end)

---------------------------------------------------------------- shops
-- A shop has one stock list per story stage and the original sells every list
-- up to the current stage. The classic game sells only the current one.
ffxii.hook(0x2FA920, function(cpu, original, shop, mode)
  shop, mode = low(shop), low(mode)
  local t = u64(0x2EBF158)
  if not on.shops or mode ~= 1 or t == 0 or shop >= u16(t + 6) then return original(cpu) end
  local rec = ffxii.call(cpu, PTR, u32(t + 8)) + u16(t + 4) * shop
  local head = ffxii.call(cpu, PTR, u32(rec + 4))
  local current = ffxii.call(cpu, 0x2FAD40, rec)
  if head == 0 or current == 0 then return original(cpu) end
  local offset, stride = current - ffxii.call(cpu, PTR, u32(head + 8)), u16(head + 4)
  local k = if stride > 0 then offset // stride else -1
  if k < 0 or k >= u16(head + 6) or offset % stride ~= 0 then return original(cpu) end
  return with(cpu, original, u16, ffxii.write_u16, head + 6, k + 1)
end)

---------------------------------------------------------------- treasure
local IN_PARTY, CHAR = 0x31B9F0, 0x2367A0
local opening = false    -- inside 0x2FAFD0, which rolls what a chest holds

local function has_hunter(char)
  if char == 0 then return false end
  local s = u64(char + 0x698)
  if s == 0 or has(bit32.bor(u32(s + 0x64), u32(s + 0x3C)), 0x80000003) then return false end
  return has(u8(s + 0x6B), 2) or has(u8(s + 0x7B), 2)
end
local function party_hunter(cpu)
  for slot = 0, 3 do
    local id = bit32.band(ffxii.call(cpu, IN_PARTY, slot, 1), 0xFFFFFFFF)
    if id ~= 0xFFFFFFFF then
      local char = ffxii.call(cpu, CHAR, id)
      if has_hunter(char) then return char end
    end
  end
  return 0
end

-- 0x3272A0 finds the party leader, whose augment improves a chest.
ffxii.hook(0x3272A0, function(cpu, original)
  original(cpu)
  if not (opening and on.hunter_shared) then return end
  local leader = cpu.rax
  if has_hunter(leader) then return end
  local found = party_hunter(cpu)
  cpu.rax = if found ~= 0 then found else leader
end)

-- With the augment a chest gives its rare item on a roll of 95 to 99, and on
-- 90 to 99 in the classic game.
ffxii.hook(RNG, function(cpu, original)
  if not (opening and on.hunter) or at(cpu) ~= 0x2FB0B2 then return original(cpu) end
  original(cpu)
  local roll = cpu.rax
  local r = bit32.band(roll, 0xFFFFFFFF) % 100
  if r >= 90 and r < 95 and has_hunter(ffxii.call(cpu, 0x3272A0)) then roll += 5 end
  cpu.rax = roll
end)

-- A chest keeps its state (there, not there, opened) until three other
-- locations have been visited, then rolls again.
local SPAWN, NONE, TAKEN = 1, 2, 3
local visited, chests = {}, {}   -- newest first; ["zone:chest"] = state

local function visit(zone)
  if visited[1] == zone then return end
  local i = table.find(visited, zone)
  if i then table.remove(visited, i) end
  table.insert(visited, 1, zone)
  while #visited > 3 do
    local gone = table.remove(visited) .. ":"
    for k in pairs(chests) do
      if string.sub(k, 1, #gone) == gone then chests[k] = nil end
    end
  end
end
local function zone_now(cpu) return bit32.band(ffxii.call(cpu, 0x3148F0), 0xFFFFFFFF) end

ffxii.hook(0x2FAED0, function(cpu, original, chest)
  if not on.respawn then return original(cpu) end
  local zone = zone_now(cpu)
  visit(zone)
  local key = zone .. ":" .. u16(chest)
  local known = chests[key]
  if known then
    return with(cpu, original, u8, ffxii.write_u8, chest + 0xA, if known == SPAWN then 100 else 0)
  end
  original(cpu)
  local rax = cpu.rax
  chests[key] = if bit32.band(rax, 0xFFFFFFFF) ~= 0 then SPAWN else NONE
end)

ffxii.hook(0x2FAFD0, function(cpu, original, chest)
  if on.respawn then chests[zone_now(cpu) .. ":" .. u16(chest)] = TAKEN end
  opening = true
  original(cpu)
  opening = false
end)

ffxii.save.on_save(function()
  ffxii.save.set("visited", visited)
  ffxii.save.set("chests", chests)
end)
ffxii.save.on_load(function()
  visited = ffxii.save.get("visited") or {}
  chests = ffxii.save.get("chests") or {}
end)
ffxii.save.on_new_game(function() visited, chests = {}, {} end)

---------------------------------------------------------------- damage rules
local SCALE = 0x2AEE054       -- f32 damage multiplier of the hit being worked out

-- Offering pays for magicks with gil: 10 times a base price, or 50 times.
ffxii.hook(0x2F95D0, function(cpu, original, char, item)
  original(cpu)
  if not on.offering or char == 0 then return end
  local s = u64(char + 0x698)
  if s == 0 or not (has(u8(s + 0x6C), 1) or has(u8(s + 0x7C), 1)) then return end
  item = bit32.band(item, 0xFFFF)
  if u8(s + 5) == 1 or not ((item >= 0xD0 and item <= 0xE1) or (item >= 0x106 and item <= 0x112)) then
    cpu.rax = bit32.band(cpu.rax, 0xFFFFFFFF) * 5
  end
end)

-- The same HP the game compares with: the maximum, twice it with Bubble.
local function at_full_hp(s)
  local flags = bit32.bor(u32(s + 0x64), u32(s + 0x3C))
  local hp, max = i32(s + 0x48), i32(s + 0x24)
  if has(flags, 0x10000) then max = math.max(hp, 1)
  elseif has(flags, 0x10000000) then max *= 2 end
  return hp == max
end
local function near(a, b) return math.abs(a - b) < 0.01 end

-- Spellbreaker and Serenity. The two factors are told from the product.
local FACTORS = {{1.7, 1.2}, {1.4, 1.2}, {1.5, 1.2}, {2.38, 1.44}, {3, 2.4}}
ffxii.hook(0x38B150, function(cpu, original)
  if not on.augments then return original(cpu) end
  local before = f32(SCALE)
  original(cpu)
  if before == 0 then return end
  local ratio = f32(SCALE) / before
  for _, f in ipairs(FACTORS) do
    if near(ratio, f[1]) then ffxii.write_f32(SCALE, before * f[2]); return end
  end
end)

-- Adrenaline (bit 4) and Focus (bit 8).
ffxii.hook(0x38BC00, function(cpu, original, attacker, target, ctx)
  local bits = if on.augments then u8(ctx + 0x1B) else 0
  if not has(bits, 12) then return original(cpu) end
  local scale = f32(SCALE)
  if has(bits, 4) and has(u32(ctx + 4), 0x20000000) then
    scale *= if has(ffxii.call(cpu, 0x2F8E90, attacker), 7) then 2 else 1.2
  end
  if has(bits, 8) and at_full_hp(attacker) then scale *= 1.2 end
  ffxii.write_f32(SCALE, scale)
  with(cpu, original, u8, ffxii.write_u8, ctx + 0x1B, bit32.band(bits, 0xF3))
end)

-- Souleater: 1.4 instead of 1.7, or 2 for kind 13.
ffxii.hook(0x38E7C0, function(cpu, original, attacker, target, ctx)
  original(cpu)
  local base = f32(0x2AEE058) - f32(0x2AEE05C)
  if not on.augments or base < 0 then return end
  local out = if u8(ctx + 0x18) == 13 then 0x2AEE008 else 0x2AEE004
  ffxii.write_i32(out, math.floor(f32(SCALE) * 1.4 * base))
end)

-- Shades of Black picks from the stronger half of the list 12% of the time.
ffxii.hook(0x387130, function(cpu, original)
  if not on.shades then return original(cpu) end
  local first = if ffxii.call(cpu, RNG) % 100 < 88 then 0x12 else 0x1B
  finish(cpu, first + ffxii.call(cpu, RNG) % 8)
end)

ffxii.hook(0x38E720, function(cpu, original)      -- Horology does half the damage
  original(cpu)
  if on.horology then ffxii.write_u32(0x2AEE004, u32(0x2AEE004) // 2) end
end)
ffxii.hook(0x38E770, function(cpu, original, user, target)   -- Charge: level + 0 to 2 MP
  if not on.horology then return original(cpu) end
  local level = u8(target + 0x1C2)
  local mp = level
  if level > 2 then mp += ffxii.call(cpu, RNG) % level % 3 end
  ffxii.write_u32(0x2AEE010, mp)
  finish(cpu, mp)
end)

-- Wither and Addle take half as much, and they and Numerology can miss: the
-- effect lists get entry 0, the accuracy check, in front.
for va, out in pairs({[0x38E870] = 0x2AEE034, [0x38E8B0] = 0x2AEE038}) do
  local field = if va == 0x38E870 then 0x2A else 0x2B
  ffxii.hook(va, function(cpu, original, user, target)
    original(cpu)
    if not on.wither then return end
    local v = u8(target + field)
    if v ~= 0 then ffxii.write_i32(out, v // 2) end
  end)
end

local LISTS = {
  {0x1EFA150, {0xFFFFFFFF, 0xB, 0x2F, 0x88, 0xFFFFFFFF, 0}, {0, 0xFFFFFFFF, 0xB, 0x2F, 0x88, 0xFFFFFFFF}},
  {0x1EFA168, {0xFFFFFFFF, 0xB, 0x2F, 0x89, 0xFFFFFFFF, 0}, {0, 0xFFFFFFFF, 0xB, 0x2F, 0x89, 0xFFFFFFFF}},
}
-- The Numerology list has no room for one more entry, so it moves to unused
-- space (0x2F97540) and the pointer to it changes.
local NUMEROLOGY, RETAIL_LIST, SPARE = 0x1EF9880, 0x1EFA230, 0x2F97540
local function same(addr, t)
  for i, v in ipairs(t) do if u32(addr + 4 * i - 4) ~= v then return false end end
  return true
end
local function put(addr, t)
  for i, v in ipairs(t) do ffxii.write_u32(addr + 4 * i - 4, v) end
end
local function update_lists()
  for _, l in ipairs(LISTS) do
    local from, to = l[2], l[3]
    if not on.wither then from, to = to, from end
    if same(l[1], from) then put(l[1], to) end
  end
  if on.wither and u64(NUMEROLOGY) == RETAIL_LIST then
    put(SPARE, {0, 0xFFFFFFFF, 0x31, 0x90, 0xFFFFFFFF})
    ffxii.write_u64(NUMEROLOGY, SPARE)
  elseif not on.wither and u64(NUMEROLOGY) == SPARE then
    ffxii.write_u64(NUMEROLOGY, RETAIL_LIST)
  end
end

---------------------------------------------------------------- guests and Espers
-- Their gambits open but cannot be edited. Two list modes of this screen refuse
-- the confirm button for guests; mode 0x4B9 gets the same answer.
ffxii.hook(0x284EC0, function(cpu, original)
  local ctx = if on.guest_gambits then u64(0x209AC30) else 0
  if ctx == 0 then return original(cpu) end
  local menu, window = u64(ctx + 0xF8), u64(ctx + 0xD8)
  local mode = if window ~= 0 then u64(window + 0x268) else 0
  if menu == 0 or mode == 0 or u32(mode) ~= 0x4B9 then return original(cpu) end
  local pressed = u16(0x2F9736A)
  if not has(pressed, u16(menu + 0x11C)) or has(pressed, u16(menu + 0x11E)) or
     has(pressed, u16(menu + 0x120)) then return original(cpu) end
  local tab = ffxii.read_i8(menu + 0x117)
  local column = if tab >= 0 then u64(menu + 8 * tab + 0xC0) else 0
  local row = if column ~= 0 then i32(column + 0xC0) else -1
  local info = if row >= 0 and row < 32 then u64(ctx + 8 * row + 0xAC8) else 0
  if info == 0 or not has(u8(info), 2) then return original(cpu) end
  return with(cpu, original, u32, ffxii.write_u32, mode, 0x4B5)
end)

ffxii.hook(0x303BD0, function(cpu, original, char)     -- may an ability be used? (MP check)
  if not on.esper_mp or not guest(char) then return original(cpu) end
  return with(cpu, original, s16, ffxii.write_i16, u64(char + 0x698) + 0x4C, 0x7FFF)
end)

-- Experience: guests get none, and do not count when it is shared out.
local sharing = false
ffxii.hook(0x2F8BB0, function(cpu, original, member)
  if not on.guest_exp then return original(cpu) end
  if guest_state(member) then return finish(cpu, 0) end
  sharing = true
  original(cpu)
  sharing = false
end)
ffxii.hook(0x31B810, function(cpu, original)
  local ours = sharing and at(cpu) == 0x2F8C9B
  original(cpu)
  if ours and guest(cpu.rax) then cpu.rax = 0 end
end)

-- Control: no battle commands for guests and Espers, and no leading the party.
-- Records in the party list have bit 2 for guests; the functions test 1 and 8.
ffxii.hook(0x35BB20, function(cpu, original)
  local from = if on.guest_control then at(cpu) else 0
  original(cpu)
  if from ~= 0x27C306 and from ~= 0x299C40 then return end
  local rec = cpu.rax
  if rec ~= 0 and has(u8(rec), if from == 0x27C306 then 2 else 6) then cpu.rax = 0 end
end)
local in_command, held = false, 0
ffxii.hook(0x276D30, function(cpu, original)
  if not on.guest_control then return original(cpu) end
  in_command, held = true, 0
  original(cpu)
  in_command = false
  if held ~= 0 then ffxii.write_u8(held, bit32.band(u8(held), 0xFE)) end
  held = 0
end)
ffxii.hook(0x2732E0, function(cpu, original)
  local ours = in_command and held == 0 and at(cpu) == 0x276FD0
  original(cpu)
  if not ours then return end
  local rec = cpu.rax
  if rec ~= 0 and bit32.band(u8(rec), 3) == 2 then
    ffxii.write_u8(rec, u8(rec) + 1)
    held = rec
  end
end)
local choosing = false
ffxii.hook(0x31EB20, function(cpu, original)
  choosing = on.guest_control
  original(cpu)
  choosing = false
end)
ffxii.hook(0x236820, function(cpu, original)
  local ours = choosing and at(cpu) == 0x31F757
  original(cpu)
  if ours and guest(cpu.rax) then cpu.rax = 0 end
end)

-- Items: guests and Espers neither need nor use up the party's stock.
ffxii.hook(0x3037A0, function(cpu, original, char)
  if on.guest_items and guest(char) then return finish(cpu, 0) end
  return original(cpu)
end)
ffxii.hook(0x30EF20, function(cpu, original, char, ability)
  if not on.guest_items or ability == 0 or not guest(char) then return original(cpu) end
  return with(cpu, original, u16, ffxii.write_u16, ability + 0x22, 0xFFFF)
end)

---------------------------------------------------------------- once a second
local n = 0
ffxii.mod.on_change(function() refresh(); update_lists() end)
ffxii.hook(0x248030, function(cpu, original)
  original(cpu)
  n += 1
  if n % 60 ~= 1 then return end
  refresh()
  update_lists()
  if on.respawn then visit(zone_now(cpu)) end
end)
