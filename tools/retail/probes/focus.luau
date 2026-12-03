-- Appended to queue.luau (QUEUE_EXTRA). The pad poll 0x7A2140 drops pad input
-- unless GetForegroundWindow (slot 0x8C2800, at 0x7A2229) equals the game
-- window [0x2EA5248]; on a match it sets byte 0x2EA5213. Logs whether each
-- poll matched (on change), plus os.clock every 60 polls.
local last = -1
ffxii.hook(0x7A2140, function(cpu, original)
  ffxii.write_u8(0x2EA5213, 0)
  original(cpu)
  local m = ffxii.read_u8(0x2EA5213)
  if m ~= last then
    last = m
    ffxii.log(string.format("focus: poll %d foreground match %d hwnd %X", polls, m, ffxii.read_u64(0x2EA5248)))
  end
end)
local t0, lastp = os.clock(), 0
ffxii.hook(0x861EA2, function(cpu, original)
  original(cpu)
  if polls ~= lastp and polls % 60 == 0 then
    lastp = polls
    ffxii.log(string.format("clock poll %d at %.1f s", polls, os.clock() - t0))
  end
end)
