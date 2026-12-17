-- Gambits Plus: longer gambit lists and more gambit sets.
--
-- Longer lists: when no gambit of a character's active set fires, the next set
-- (and the one after, for 36) is tried in order, as if the list went on. Built on
-- examples/luau-gambit-extra-sets: the evaluator 0x305CC0(actor, list, group,
-- flag) walks a list that 0x327DE0 builds at 0x2089378 + character * 0x170;
-- this hook writes another set into it, runs the evaluator again and restores it.
--
-- More sets: the game keeps three sets per character, 0x34 bytes each, at
-- [0x2EBF190] + 0x5B10 + (character * 3 + set) * 0x34 (analysis/gambit-menu.md).
-- A bank is one copy of those three sets for the party. Switching banks (the
-- Mods menu setting) stores the current three in this mod's save state and
-- puts the chosen bank's in their place, so the gambit menu edits whichever
-- bank is in. Banks past the first cost gil once per save.
local EVAL = 0x305CC0
local WALK = 0x248030                     -- per-frame task walker: game thread, has a cpu
local REBUILD = 0x327DE0                  -- (rec8): rebuild one character's battle list
local LISTS, LSTRIDE, NCHAR = 0x2089378, 0x170, 40
local TABLE_PTR, ADDR_OF = 0x2EBF0D8, 0x20E600
local SAVE_PTR = 0x2EBF190
local REC, RSTRIDE = 0x21B2914, 0x1C8     -- party records (rec8), slot 0-5
local GIL = 0x2164288
local WORDS = 3 * 0x34 // 4               -- u32 per character per bank

local state = { current = 1, unlocked = { [1] = true }, banks = {} }
local pending = nil
local busy = false

local function setting(key, default)
  local v = ffxii.mod.setting(key)
  if v == nil then return default end
  return v
end

local function length_sets()
  local n = tonumber(setting("length", 24)) or 24
  return math.clamp(n // 12, 1, 3)
end

local function price()
  local p = setting("price", 10000)
  if p == "Free" then return 0 end
  return tonumber(p) or 10000
end

-- ---- longer lists ------------------------------------------------------------

local function gambit_record(cpu, id)
  local hdr = ffxii.read_u64(TABLE_PTR)
  if hdr == 0 then return 0 end
  local base = ffxii.call(cpu, ADDR_OF, ffxii.read_u32(hdr + 0x0C))
  if base == 0 then return 0 end
  return base + (id - 0x6000) * ffxii.read_u16(hdr + 0x08)
end

local function build(cpu, list, ch, set)
  local s = ffxii.read_u64(SAVE_PTR) + 0x5B10 + (set + ch * 3) * 0x34
  local mask = ffxii.read_u16(s + 0x30)
  local n = 0
  for i = 0, 11 do
    local cond, act = ffxii.read_u16(s + i * 4), ffxii.read_u16(s + i * 4 + 2)
    if bit32.band(mask, bit32.lshift(1, i)) ~= 0 and cond ~= 0xFFFF and act ~= 0xFFFF and n < 14 then
      local g = gambit_record(cpu, cond)
      if g ~= 0 then
        local e = list + 0x20 + n * 0x18
        ffxii.write_u16(e + 0x00, act)
        ffxii.write_u16(e + 0x04, ffxii.read_u16(g + 0x0E))
        for c = 0, 2 do
          ffxii.write_u16(e + 0x06 + c * 6, ffxii.read_u8(g + 0x10 + c))
          ffxii.write_u16(e + 0x08 + c * 6, ffxii.read_u16(g + 0x08 + c * 2))
          ffxii.write_u16(e + 0x0A + c * 6, ffxii.read_u16(g + 0x18 + c * 2))
        end
        n += 1
      end
    end
  end
  ffxii.write_u8(list, n)
  return n
end

ffxii.hook(EVAL, function(cpu, original, actor, list, group, flag)
  local off = list - LISTS
  local extra = length_sets() - 1
  if busy or extra <= 0 or group ~= 0 or off < 0 or off >= LSTRIDE * NCHAR or off % LSTRIDE ~= 0 then
    return original(cpu)
  end
  busy = true
  local r = bit32.band(ffxii.call(cpu, EVAL, actor, list, group, flag), 0xFFFFFFFF)
  if r == 0 then
    local ch = off // LSTRIDE
    local active = ffxii.read_i32(ffxii.read_u64(SAVE_PTR) + 0x7370 + ch * 4)
    local keep = {}
    for k = 0, LSTRIDE // 4 - 1 do keep[k] = ffxii.read_u32(list + k * 4) end
    for step = 1, extra do
      local set = (active + step) % 3
      if r == 0 and build(cpu, list, ch, set) > 0 then
        r = bit32.band(ffxii.call(cpu, EVAL, actor, list, group, flag), 0xFFFFFFFF)
      end
    end
    for k = 0, LSTRIDE // 4 - 1 do ffxii.write_u32(list + k * 4, keep[k]) end
  end
  busy = false
  cpu.rax = r
  return ffxii.ret(cpu)
end)

-- ---- banks --------------------------------------------------------------------

-- A bank holds all three sets of every character (40 * 3 * 0x34 bytes).
local function blocks_of(ch)
  return ffxii.read_u64(SAVE_PTR) + 0x5B10 + ch * 3 * 0x34
end

local function read_window()
  local bank = {}
  for ch = 0, NCHAR - 1 do
    local b, t = blocks_of(ch), {}
    for k = 0, WORDS - 1 do t[k + 1] = ffxii.read_u32(b + k * 4) end
    bank[ch + 1] = t
  end
  return bank
end

local function write_window(bank)
  for ch = 0, NCHAR - 1 do
    local b = blocks_of(ch)
    local t = bank and bank[ch + 1]
    for set = 0, 2 do
      local s = b + set * 0x34
      local count = ffxii.read_u8(s + 0x32)  -- licensed slot count stays the character's own
      for k = 0, 12 do
        local w = t and t[set * 13 + k + 1] or (k < 12 and 0xFFFFFFFF or 0)
        ffxii.write_u32(s + k * 4, w)
      end
      ffxii.write_u8(s + 0x32, count)
    end
  end
end

local function switch(cpu, to)
  if to == state.current then return end
  if not state.unlocked[to] then
    local cost = price()
    local gil = ffxii.read_u32(GIL)
    if gil < cost then
      ffxii.ui.notice(string.format("Gambit bank %d costs %d gil (you have %d).", to, cost, gil))
      ffxii.mod.set_setting("bank", state.current)
      return
    end
    ffxii.write_u32(GIL, gil - cost)
    state.unlocked[to] = true
    ffxii.ui.notice(cost > 0 and string.format("Gambit bank %d bought for %d gil.", to, cost)
                    or string.format("Gambit bank %d opened.", to))
  else
    ffxii.ui.notice(string.format("Gambit bank %d.", to))
  end
  state.banks[state.current] = read_window()
  write_window(state.banks[to])
  state.banks[to] = nil  -- it lives in the game's own sets now
  state.current = to
  for slot = 0, 5 do ffxii.call(cpu, REBUILD, REC + slot * RSTRIDE) end
end

ffxii.hook(WALK, function(cpu, original)
  if pending then
    local to = pending
    pending = nil
    local ok, err = pcall(switch, cpu, to)
    if not ok then ffxii.log("bank switch failed: " .. tostring(err)) end
  end
  return original(cpu)
end)

ffxii.mod.on_change(function(key)
  if key == "bank" then
    pending = math.clamp(math.floor(tonumber(ffxii.mod.setting("bank")) or 1), 1, 8)
  end
end)

-- ---- save state ------------------------------------------------------------------

ffxii.save.on_new_game(function()
  state = { current = 1, unlocked = { [1] = true }, banks = {} }
  ffxii.mod.set_setting("bank", 1)
end)

ffxii.save.on_load(function()
  local s = ffxii.save.get("state")
  if type(s) == "table" and type(s.current) == "number" then
    state = { current = s.current, unlocked = {}, banks = {} }
    for k, v in pairs(s.unlocked or {}) do state.unlocked[tonumber(k)] = v end
    for k, v in pairs(s.banks or {}) do state.banks[tonumber(k)] = v end
    state.unlocked[1] = true
  else
    state = { current = 1, unlocked = { [1] = true }, banks = {} }
  end
  ffxii.mod.set_setting("bank", state.current)
end)

ffxii.save.on_save(function()
  local unlocked, banks = {}, {}
  for k, v in pairs(state.unlocked) do unlocked[tostring(k)] = v end
  for k, v in pairs(state.banks) do banks[tostring(k)] = v end
  ffxii.save.set("state", { current = state.current, unlocked = unlocked, banks = banks })
end)

ffxii.log(string.format("Gambits Plus: lists of %d, bank %d", length_sets() * 12, state.current))
