-- Appended to queue.luau (QUEUE_EXTRA): like cursor_scan.luau, for a cursor or
-- scroll position stored as a float: keeps the f32 slots of .data that moved
-- by the same non-zero step at each of the marks snapB..snapD.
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
    snap = buffer.create(HI - LO)
    for a = LO, HI - 4, 4 do buffer.writeu32(snap, a - LO, ffxii.read_u32(a)) end
    ffxii.log("scanf: snapA taken")
    return
  end
  local keep, n = {}, 0
  if cand == nil then
    for a = LO, HI - 4, 4 do
      local v = buffer.readf32(snap, a - LO)
      local w = ffxii.read_f32(a)
      local d = w - v
      if d == d and d ~= 0 and math.abs(d) < 1e6 and math.abs(d) > 1e-3 then keep[a] = { w, d }; n += 1 end
    end
  else
    for a, e in pairs(cand) do
      local w = ffxii.read_f32(a)
      local d = w - e[1]
      if math.abs(d - e[2]) < 1e-3 * math.max(1, math.abs(e[2])) then keep[a] = { w, d }; n += 1 end
    end
  end
  cand = keep
  ffxii.log(string.format("scanf: %s %d candidates", m, n))
  if n <= 40 then
    for a, e in pairs(keep) do ffxii.log(string.format("scanf:   %X = %g (step %g)", a, e[1], e[2])) end
  end
end)
