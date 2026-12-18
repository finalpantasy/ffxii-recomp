-- The 12 job boards are loaded as "licd" blocks (u16 width 24, height 24, then
-- 576 u16 licence ids, 0xFFFF empty); pointers at 0x2EBF1F8 - 8 * job.
local WALK, APPLY = 0x248030, 0x3112F0
local PTRS, JOBS, SIDE = 0x2EBF1F8, 12, 24
local CELLS = SIDE * SIDE
local MAGIC = 0x6463696C

local originals       -- [job] = cells, for turning the option off
local applied = false
local n = 0

local function board(j)
  local p = ffxii.read_u64(PTRS - 8 * j)
  if p == 0 or ffxii.read_u32(p) ~= MAGIC or ffxii.read_u32(p + 4) ~= 0x00180018 then return nil end
  return p
end

local function read(p)
  local t = {}
  for i = 0, CELLS - 1 do t[i] = ffxii.read_u16(p + 8 + 2 * i) end
  return t
end

local function write(p, t)
  for i = 0, CELLS - 1 do ffxii.write_u16(p + 8 + 2 * i, t[i]) end
end

local function neighbours(i)
  local x, y, out = i % SIDE, i // SIDE, {}
  if x > 0 then out[#out + 1] = i - 1 end
  if x < SIDE - 1 then out[#out + 1] = i + 1 end
  if y > 0 then out[#out + 1] = i - SIDE end
  if y < SIDE - 1 then out[#out + 1] = i + SIDE end
  return out
end

-- Start from the first board; every licence it lacks goes where another board
-- has it, or else in the free cell nearest to that spot that touches the board.
local function merge(all)
  local out, placed, count = {}, {}, 0
  for i = 0, CELLS - 1 do
    out[i] = all[0][i]
    if out[i] ~= 0xFFFF then placed[out[i]] = true; count += 1 end
  end
  local function fits(i)
    if out[i] ~= 0xFFFF then return false end
    for _, k in ipairs(neighbours(i)) do
      if out[k] ~= 0xFFFF then return true end
    end
    return false
  end
  for j = 1, JOBS - 1 do
    for i = 0, CELLS - 1 do
      local id = all[j][i]
      if id ~= 0xFFFF and not placed[id] then
        local queue, seen, head = {i}, {[i] = true}, 1
        while queue[head] do
          local c = queue[head]
          head += 1
          if fits(c) then
            out[c] = id; placed[id] = true; count += 1
            break
          end
          for _, k in ipairs(neighbours(c)) do
            if not seen[k] then seen[k] = true; queue[#queue + 1] = k end
          end
        end
      end
    end
  end
  return out, count
end

local function update()
  local want = ffxii.mod.setting("board")
  local ptrs = {}
  for j = 0, JOBS - 1 do
    ptrs[j] = board(j)
    if not ptrs[j] then return end
  end
  if want and not applied then
    originals = {}
    for j = 0, JOBS - 1 do originals[j] = read(ptrs[j]) end
    local merged, count = merge(originals)
    for j = 0, JOBS - 1 do write(ptrs[j], merged) end
    applied = true
    ffxii.log(string.format("shared licence board: %d licences on all %d job boards", count, JOBS))
  elseif not want and applied then
    for j = 0, JOBS - 1 do write(ptrs[j], originals[j]) end
    applied = false
    ffxii.log("job boards restored")
  end
end

ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  n += 1
  if n % 60 == 1 then update() end
end)

local capped = 0
ffxii.hook(APPLY, function(cpu, original, ctx, user)
  if ctx ~= 0 and user ~= 0 and user ~= 0xFFFFFFFF and ffxii.mod.setting("cap") then
    local d = ffxii.read_i32(ctx + 0x24)
    if d > 9999 or d < -9999 then
      ffxii.write_i32(ctx + 0x24, math.clamp(d, -9999, 9999))
      capped += 1
      if capped <= 3 then ffxii.log(string.format("damage %d capped to 9999", math.abs(d))) end
    end
  end
  return original(cpu)
end)
