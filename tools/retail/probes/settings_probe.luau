-- Appended to queue.luau (QUEUE_EXTRA) so it sees `polls`.
-- Who writes 0x1FD3680..0x1FD368B on the title: 0x20FF10 unpacks the 64-bit
-- settings word at [0x1FC35D0] (or [0x1FC35C8] when byte 0x1FC3601 = 0) into
-- 0x1FD3668..0x1FD3684; 0x20EB60/0x20F250 fill the block at 0x1FD3688.
-- Also logs os.clock every 300 polls to time the queue.
local function probe(va, name, limit)
  local n = 0
  ffxii.hook(va, function(cpu, original, a, b)
    n += 1
    if n <= limit then
      ffxii.log(string.format("probe %s #%d poll %d rcx %X rdx %X ret %X sel %d C8 %X D0 %X",
        name, n, polls, a, b, ffxii.read_u64(cpu.rsp), ffxii.read_u8(0x1FC3601),
        ffxii.read_u64(0x1FC35C8), ffxii.read_u64(0x1FC35D0)))
    end
    original(cpu)
    if n <= limit then
      ffxii.log(string.format("probe %s #%d done: 3680 %X 3684 %X 3688 %X", name, n,
        ffxii.read_u32(0x1FD3680), ffxii.read_u32(0x1FD3684), ffxii.read_u64(0x1FD3688)))
    end
  end)
end
probe(0x20FF10, "unpack", 40)
probe(0x20ED30, "apply", 40)
probe(0x20F3E0, "set3e0", 20)
probe(0x20FCA0, "setca0", 20)
probe(0x210560, "set560", 20)
probe(0x20EB60, "blk_b60", 20)
probe(0x20F250, "blk_250", 20)
local t0, lastp = os.clock(), 0
ffxii.hook(0x861EA2, function(cpu, original)
  original(cpu)
  if polls ~= lastp and polls % 300 == 0 then
    lastp = polls
    ffxii.log(string.format("clock poll %d at %.1f s", polls, os.clock() - t0))
  end
end)
