-- Appended to queue.luau (QUEUE_EXTRA): every 30 polls, when something
-- changed, logs the UI counter 0x1FD36B4, the talk target 0x209A2C0
-- (0x2647D0 returns it; non-zero = something to talk to in range), the field
-- flags (OR of 0x215F1C0..0x215F200, what 0x2E0FA0 returns) and the follow
-- camera's x/z (row 3 of 0x20975A0), so a queue can be built from values
-- retail also has.
local t0, lastp, lasts = os.clock(), 0, ""
ffxii.hook(0x861EA2, function(cpu, original)
  original(cpu)
  if polls == lastp or polls % 30 ~= 0 then return end
  lastp = polls
  local f, words = 0, ""
  for a = 0x215F1C0, 0x215F200, 4 do
    local w = ffxii.read_u32(a)
    f = bit32.bor(f, w)
    if w ~= 0 then words ..= string.format(" %X=%X", a, w) end
  end
  local s = string.format("ctr %d talk %X flags %X cam %.1f %.1f (%08X)%s", ffxii.read_u32(0x1FD36B4),
    ffxii.read_u32(0x209A2C0), f, ffxii.read_f32(0x20975A0 + 48), ffxii.read_f32(0x20975A0 + 56),
    ffxii.read_u32(0x20975A0 + 56), words)
  if s ~= lasts then
    lasts = s
    ffxii.log(string.format("state poll %d at %.1f s: %s", polls, os.clock() - t0, s))
  end
end)
