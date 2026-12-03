-- Appended to queue.luau (QUEUE_EXTRA): logs os.clock every 60 polls so
-- frame dumps (which log seconds) can be lined up with queue steps.
local t0, lastp = os.clock(), 0
ffxii.hook(0x861EA2, function(cpu, original)
  original(cpu)
  if polls ~= lastp and polls % 60 == 0 then
    lastp = polls
    ffxii.log(string.format("clock poll %d at %.1f s", polls, os.clock() - t0))
  end
end)
