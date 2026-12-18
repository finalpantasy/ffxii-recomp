-- Watches the live party records; when an active member's EXP or LP rises, each
-- reserve member gets a share. Records: 0x21B2914 + slot * 0x1C8 (slots 0-5),
-- EXP u32 +0x18C, LP u32 +0x190, level u8 +0x1C2, max HP u32 +0x24, status +0x64.
-- Battle party: 9 u16 slots at [0x2EBF190]+0x5A48, the first 4 active.
local WALK = 0x248030                     -- per-frame task walker: game thread
local REC, STRIDE = 0x21B2914, 0x1C8
local BASE_PTR = 0x2EBF190
local LEVELUP, EXPFOR, RECALC = 0x30C650, 0x2F8F20, 0x30FED0

local last = {}       -- [slot] = {exp, lp}
local n = 0

local function reset() last = {} end
ffxii.save.on_load(reset)
ffxii.save.on_new_game(reset)

local function roles()
  local base = ffxii.read_u64(BASE_PTR)
  if base == 0 then return nil end
  local active, reserve = {}, {}
  for k = 0, 8 do
    local c = ffxii.read_u16(base + 0x5A48 + 2 * k)
    if c <= 5 then
      if k < 4 then active[#active + 1] = c else reserve[#reserve + 1] = c end
    end
  end
  return active, reserve
end

local function give(cpu, slot, exp, lp)
  local r = REC + slot * STRIDE
  if lp > 0 then
    ffxii.write_u32(r + 0x190, math.min(99999, ffxii.read_u32(r + 0x190) + lp))
  end
  if exp <= 0 then return end
  local total = math.min(99999999, ffxii.read_u32(r + 0x18C) + exp)
  ffxii.write_u32(r + 0x18C, total)
  local level = ffxii.read_u8(r + 0x1C2)
  local to = level
  while to < 99 and bit32.band(ffxii.call(cpu, EXPFOR, to), 0xFFFFFFFF) <= total do to += 1 end
  if to > level then
    ffxii.call(cpu, LEVELUP, r, to, 2)
    ffxii.call(cpu, RECALC, r, 0)
    ffxii.log(string.format("reserve slot %d reached level %d", slot, to))
  end
end

local busy = false
ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  n += 1
  if n % 15 ~= 0 or busy then return end
  local active, reserve = roles()
  if not active then return end
  busy = true
  local share = ffxii.mod.setting("share") / 100
  local gain_exp, gain_lp = 0, 0
  for _, c in ipairs(active) do
    local r = REC + c * STRIDE
    local exp, lp = ffxii.read_u32(r + 0x18C), ffxii.read_u32(r + 0x190)
    local p = last[c]
    if p then
      local de, dl = exp - p[1], lp - p[2]
      if de > 0 and de < 500000 then gain_exp = math.max(gain_exp, de) end
      if dl > 0 and dl < 1000 then gain_lp = math.max(gain_lp, dl) end
    end
    last[c] = {exp, lp}
  end
  if (gain_exp > 0 or gain_lp > 0) and share > 0 then
    local exp = math.floor(gain_exp * share)
    local lp = ffxii.mod.setting("lp") and math.floor(gain_lp * share + 0.5) or 0
    for _, c in ipairs(reserve) do
      local r = REC + c * STRIDE
      local down = bit32.band(ffxii.read_u32(r + 0x64), 1) ~= 0
      if ffxii.read_u32(r + 0x24) > 0 and (not down or ffxii.mod.setting("ko")) then give(cpu, c, exp, lp) end
    end
    ffxii.log(string.format("shared %d EXP, %d LP with %d reserves", exp, lp, #reserve))
  end
  -- Reserve gains above are ours; do not count them when a member is swapped in.
  for _, c in ipairs(reserve) do
    local r = REC + c * STRIDE
    last[c] = {ffxii.read_u32(r + 0x18C), ffxii.read_u32(r + 0x190)}
  end
  busy = false
end)
