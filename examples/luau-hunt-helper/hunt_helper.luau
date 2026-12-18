-- Each hunt has one byte in the save script block at 0x2164480 + offset:
-- 0 not taken, 1 accepted, 2 done (analysis/re-2026-12-10/hunts-plan.md).
local WALK = 0x248030
local BLOCK, MAP, BOARD = 0x2164480, 0x21654C4, 0x130
local GATES = {
  0xa2f, 0xa43, 0xa44, 0xa45, 0xa46, 0xa47, 0xa48, 0xa49, 0xa4a, 0xa4b, 0xa4c, 0xa4d,
  0xa4e, 0xa4f, 0xa51, 0xa52, 0xa53, 0xa54, 0xa55, 0xa56, 0xa57, 0xa58, 0xa59, 0xa5c,
  0xa5d, 0xa5e, 0xa5f, 0xa60, 0xa61, 0xa64, 0xa66, 0xa67, 0xa68, 0xa69,
}
local last_map, n = nil, 0

local function report()
  local taken, done = 0, 0
  for _, off in ipairs(GATES) do
    local v = ffxii.read_u8(BLOCK + off)
    if v == 1 then taken += 1 elseif v == 2 then done += 1 end
  end
  local text = string.format("Hunts: %d in progress, %d done, %d not taken", taken, done, #GATES - taken - done)
  ffxii.ui.notice(text)
  ffxii.log(text)
end

ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  n += 1
  if ffxii.mod.setting("show") then
    ffxii.mod.set_setting("show", false)
    report()
  elseif n % 60 == 0 then
    local map = ffxii.read_u16(MAP)
    if map ~= last_map then
      last_map = map
      if map == BOARD and ffxii.mod.setting("at_board") then report() end
    end
  end
end)
