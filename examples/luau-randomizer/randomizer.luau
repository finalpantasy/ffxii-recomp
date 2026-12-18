-- All changes are made to the loaded tables in memory, from one seed.
local WALK, INIT = 0x248030, 0x23A570
local PACK = 0x208E680                    -- battle_pack; section 39 = shop stock
local PTRS, JOBS, CELLS, MAGIC = 0x2EBF1F8, 12, 576, 0x6463696C
local TABLES = {0x2EBF148, 0x2EBF140}     -- foe tables, records of 0x38 bytes
local ESPER_LO, ESPER_HI, QUICK_HI = 0x12, 0x1E, 0x11

local SEED = ffxii.mod.setting("seed")
local done_shops, done_boards = false, false

-- Small deterministic generator, so a seed gives the same game every time.
local function rng(stream)
  local s = (SEED * 2654435761 + stream * 40503 + 12345) % 2147483647
  if s == 0 then s = 1 end
  return function(n)
    s = (s * 48271) % 2147483647
    return s % n + 1
  end
end

local function shuffle(t, r)
  for i = #t, 2, -1 do
    local k = r(i)
    t[i], t[k] = t[k], t[i]
  end
  return t
end

local function permutation(set, stream)
  local from = {}
  for v in pairs(set) do from[#from + 1] = v end
  table.sort(from)
  local to = shuffle(table.clone(from), rng(stream))
  local map = {}
  for i, v in ipairs(from) do map[v] = to[i] end
  return map
end

-- Shop stock: a tree of nodes (u16 kind, 0, element size, count, u32 offset).
-- Every list's ids are replaced through one permutation per id family.
local function shops()
  local pack = ffxii.read_u64(PACK)
  if pack == 0 then return false end
  local root = ffxii.read_u32(pack + 4 + 4 * 39)
  if root == 0 or ffxii.read_u8(root) ~= 0x64 then return false end
  local lists, seen = {}, {}
  -- Offsets inside the section may have been turned into pointers at load.
  local function at(off) if off >= root then return off end return root + off end
  local function walk(node, depth)
    if seen[node] or depth > 6 or ffxii.read_u8(node) ~= 0x64 then return end
    seen[node] = true
    local kind, size, count = ffxii.read_u8(node + 1), ffxii.read_u16(node + 4), ffxii.read_u16(node + 6)
    local e = at(ffxii.read_u32(node + 8))
    if count > 512 then return end
    for i = 0, count - 1 do
      local el = e + i * size
      if kind == 2 then lists[el] = true else walk(at(ffxii.read_u32(el + 4)), depth + 1) end
    end
  end
  walk(root, 0)
  local families, cells = {}, {}
  for el in pairs(lists) do
    local id = ffxii.read_u16(el)
    if id ~= 0xFFFF then
      local f = bit32.rshift(id, 12)
      families[f] = families[f] or {}
      families[f][id] = true
      cells[el] = id
    end
  end
  local maps, changed = {}, 0
  for f, set in pairs(families) do maps[f] = permutation(set, 100 + f) end
  for el, id in pairs(cells) do
    local to = maps[bit32.rshift(id, 12)][id]
    if to ~= id then ffxii.write_u16(el, to); changed += 1 end
  end
  ffxii.log(string.format("shops: %d stock entries changed (seed %d)", changed, SEED))
  return true
end

local function boards()
  local ptrs = {}
  for j = 0, JOBS - 1 do
    local p = ffxii.read_u64(PTRS - 8 * j)
    if p == 0 or ffxii.read_u32(p) ~= MAGIC then return false end
    ptrs[j] = p
  end
  local want_boards, want_espers = ffxii.mod.setting("boards"), ffxii.mod.setting("espers")
  local espers = {}
  for id = ESPER_LO, ESPER_HI do espers[id] = true end
  local emap = permutation(espers, 7)
  local changed = 0
  for j = 0, JOBS - 1 do
    local p = ptrs[j]
    local at, ids = {}, {}
    for i = 0, CELLS - 1 do
      local a = p + 8 + 2 * i
      local id = ffxii.read_u16(a)
      if id ~= 0xFFFF then
        if want_boards and id > QUICK_HI and not espers[id] then
          at[#at + 1] = a
          ids[#ids + 1] = id
        elseif want_espers and espers[id] then
          if emap[id] ~= id then ffxii.write_u16(a, emap[id]); changed += 1 end
        end
      end
    end
    shuffle(ids, rng(200 + j))
    for i, a in ipairs(at) do
      if ffxii.read_u16(a) ~= ids[i] then ffxii.write_u16(a, ids[i]); changed += 1 end
    end
  end
  ffxii.log(string.format("job boards: %d squares changed (seed %d)", changed, SEED))
  return true
end

local n = 0
ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  n += 1
  if n % 60 ~= 1 then return end
  if not done_shops and ffxii.mod.setting("shops") then done_shops = shops() end
  if not done_boards and (ffxii.mod.setting("boards") or ffxii.mod.setting("espers")) then done_boards = boards() end
end)

-- Foe strength: the multiplier depends only on the seed and the table row, so
-- an area keeps its values on every visit.
local orig, wrote = {}, {}
local FIELDS = {{0x26, 80, 125}, {0x27, 80, 125}, {0x2B, 80, 125}}
ffxii.hook(INIT, function(cpu, original)
  if ffxii.mod.setting("foes") then
    for ti, g in ipairs(TABLES) do
      local t = ffxii.read_u64(g)
      if t ~= 0 and ffxii.read_u32(t) == 0x65327473 then
        local count, size, base = ffxii.read_u32(t + 4), ffxii.read_u32(t + 8), ffxii.read_u32(t + 0xC)
        if count < 4096 and size >= 0x38 then
          for i = 0, count - 1 do
            local r = rng(1000 + ti * 5000 + i)
            for _, f in ipairs(FIELDS) do
              local a = base + i * size + f[1]
              local v = ffxii.read_u8(a)
              local factor = (f[2] + r(f[3] - f[2] + 1) - 1) / 100
              if wrote[a] ~= v then orig[a] = v end
              local nv = math.clamp(math.floor(orig[a] * factor + 0.5), 0, 255)
              if nv ~= v then ffxii.write_u8(a, nv) end
              wrote[a] = nv
            end
          end
        end
      end
    end
  end
  return original(cpu)
end)
