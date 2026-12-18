-- Enemy HP: the area's foe tables (st2e, record 0x38 bytes, max HP u32 at
-- +0x20) are scaled just before actor init (0x23A570) reads them.
-- Damage: 0x3112F0(ctx, user, target, ...) applies a result; ctx+0x24 is the
-- signed HP change (negative is damage). Byte +5 of a battle record is 1 on foes.
local INIT, APPLY = 0x23A570, 0x3112F0
local TABLES = {0x2EBF148, 0x2EBF140}     -- base record and per-level increments
local orig, wrote = {}, {}

local function pct(key) return ffxii.mod.setting(key) / 100 end

local function scale_tables()
  local k = pct("enemy_hp")
  for _, g in ipairs(TABLES) do
    local t = ffxii.read_u64(g)
    if t ~= 0 and ffxii.read_u32(t) == 0x65327473 then
      local count, size, base = ffxii.read_u32(t + 4), ffxii.read_u32(t + 8), ffxii.read_u32(t + 0xC)
      if count < 4096 and size >= 0x38 then
        for i = 0, count - 1 do
          local a = base + i * size + 0x20
          local v = ffxii.read_u32(a)
          if wrote[a] ~= v then orig[a] = v end   -- new or reloaded table
          if orig[a] > 0 then
            local nv = math.clamp(math.floor(orig[a] * k + 0.5), 1, 0x7FFFFFFF)
            if nv ~= v then ffxii.write_u32(a, nv) end
            wrote[a] = nv
          end
        end
      end
    end
  end
end

ffxii.hook(INIT, function(cpu, original)
  scale_tables()
  return original(cpu)
end)

local hits = 0
ffxii.hook(APPLY, function(cpu, original, ctx, user, target)
  if ctx ~= 0 and user ~= 0 and target ~= 0 and user ~= 0xFFFFFFFF then
    local d = ffxii.read_i32(ctx + 0x24)
    if d < 0 then
      local from_foe, to_foe = ffxii.read_u8(user + 5) == 1, ffxii.read_u8(target + 5) == 1
      local k = 1
      if from_foe and not to_foe then k = pct("enemy_damage")
      elseif to_foe and not from_foe then k = pct("party_damage") end
      if k ~= 1 then
        local nd = math.min(-1, math.floor(d * k + 0.5))
        ffxii.write_i32(ctx + 0x24, nd)
        hits += 1
        if hits <= 3 then ffxii.log(string.format("damage %d -> %d", -d, -nd)) end
      end
    end
  end
  return original(cpu)
end)
