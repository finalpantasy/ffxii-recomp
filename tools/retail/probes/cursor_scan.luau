-- Appended to queue.luau (QUEUE_EXTRA): finds a menu cursor in .data. At the
-- queue marks snapA..snapD it reads every byte of 0x1DF0000..0x2F98000 and
-- keeps the addresses whose byte rose by exactly 1 at each mark (one Down
-- press between marks), then logs the survivors with their values.
local LO, HI = 0x1DF0000, 0x2F98000
local snap, cand, seen = nil, nil, {}
local function at_mark()
  local it = q[qi - 1]
  if it and it.op == "mark" and not seen[qi] then seen[qi] = true; return it.text end
  return nil
end
ffxii.hook(0x861EA2, function(cpu, original)
  original(cpu)
  local m = at_mark()
  if m == nil or string.sub(m, 1, 4) ~= "snap" then return end
  if m == "snapA" then
    local b = buffer.create(HI - LO)
    for a = LO, HI - 4, 4 do buffer.writeu32(b, a - LO, ffxii.read_u32(a)) end
    snap = b
    ffxii.log("scan: snapA taken")
    return
  end
  local keep = {}
  local n = 0
  if cand == nil then
    for a = LO, HI - 1 do
      local v = buffer.readu8(snap, a - LO)
      local w = ffxii.read_u8(a)
      if w == (v + 1) % 256 then keep[a] = w; n += 1 end
    end
  else
    for a, v in pairs(cand) do
      local w = ffxii.read_u8(a)
      if w == (v + 1) % 256 then keep[a] = w; n += 1 end
    end
  end
  cand = keep
  ffxii.log(string.format("scan: %s %d candidates", m, n))
  if n <= 40 then
    for a, w in pairs(keep) do ffxii.log(string.format("scan:   %X = %d", a, w)) end
  end
end)
