-- The game already autosaves into slot 000 on every area change. This turns on
-- the recomp's rolling copies of each slot file (ffxii.backups).
local function apply()
  ffxii.backups(tonumber(ffxii.mod.setting("keep")) or 10)
end
ffxii.mod.on_change(apply)
apply()
