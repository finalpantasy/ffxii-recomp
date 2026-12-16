-- story runner poll: force x4 speed, skip a playing movie, report state
function dev.srpoll()
  ffxii.write_u32(0x1FD4A98, 2); ffxii.write_u8(0x2064AD2, 1)
  local m = ffxii.read_u64(0x1F81218); local mv = 0
  if m ~= 0 then mv = ffxii.read_u32(m + 4); if mv == 3 then ffxii.write_u32(m + 4, 5) end end
  return string.format("%d %d", mv, ffxii.read_u16(0x2164480))
end
return "sr ok"
