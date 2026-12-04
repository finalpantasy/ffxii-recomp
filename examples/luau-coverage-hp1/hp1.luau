-- Coverage-lane test mod (game-over and KO tests): after a save loads, hold
-- the current HP of the party at 1, so the first enemy hits KO them, and KO the
-- reserve members, so a wipe of the active party is a game over.
-- Live HP (memory scan 2026-12-03, Steam save 029, HUD 2942/2781/1422/1139):
-- per-character structs, stride 0x1C8, max HP u32 at +0 and current HP u32 at
-- +0x24. Only +0x24 changed when the party took damage. Ashe 0x21B2B00, Balthier
-- 0x21B2E90, Basch 0x21B3058, Larsa (guest) 0x21B4060. The arrays at 0x209B088
-- and 0x22C80A0 (stride 0xC0) also changed but look like copies; writing them
-- alone did not move the HUD.
-- KO flag (byte diff at each fall, go10, 2026-12-04): u32 status at +0x40 goes
-- from 0x20000000 (or 0x60000000) to 1 when a character falls and back on revive.
-- Writing 0 HP alone does not KO (go9): it leaves a living character at 0 HP.
-- With living reserves a wipe opens "Assign members to the party" (go10), not a
-- game over, so the reserves (Vaan, Penelo, Fran: slots 0, 2, 5; go11)
-- are set to 0 HP with status 1, guarded on their save-029 max HP.
local chars = {0x21B2B00, 0x21B2E90, 0x21B3058, 0x21B4060}
local reserves = {{0x21B2938, 1997}, {0x21B2CC8, 2250}, {0x21B3220, 2999}}
local TICKS = 0x208F570  -- 1/60 s game tick counter, for the log
local loaded, frames, fell = false, 0, {}
ffxii.hook(0x233C10, function(cpu, original)
  loaded = true
  return original(cpu)
end)
-- 0x22A770 runs once per field frame (examples/luau-game-recompute).
ffxii.hook(0x22A770, function(cpu, original)
  if loaded then
    frames += 1
    if frames == 61 then
      for _, r in ipairs(reserves) do
        local b, maxhp = r[1], r[2]
        local m = ffxii.read_u32(b)
        if m == maxhp then
          ffxii.write_u32(b + 0x24, 0)
          ffxii.write_u32(b + 0x40, 1)
          ffxii.log(string.format("hp1: reserve %X (max %d) set KO", b, m))
        else
          ffxii.log(string.format("hp1: reserve %X max %d, expected %d; left alone", b, m, maxhp))
        end
      end
    end
    -- Wait until the save's values are in place (max HP set).
    if frames > 60 then
      for _, b in ipairs(chars) do
        local hp = ffxii.read_u32(b + 0x24)
        if hp == 0 then
          if not fell[b] then ffxii.log(string.format("hp1: %X fell at tick %d", b, ffxii.read_u32(TICKS))) end
          fell[b] = true
        else
          if fell[b] then ffxii.log(string.format("hp1: %X revived at tick %d", b, ffxii.read_u32(TICKS))) end
          fell[b] = false
          if hp > 1 and hp <= ffxii.read_u32(b) then ffxii.write_u32(b + 0x24, 1) end
        end
      end
    end
    if frames % 300 == 61 then
      local s = {}
      for _, b in ipairs(chars) do
        s[#s + 1] = string.format("%X=%d/%d", b, ffxii.read_u32(b + 0x24), ffxii.read_u32(b))
      end
      ffxii.log("hp1 frame " .. frames .. " ticks " .. ffxii.read_u32(TICKS) .. ": " .. table.concat(s, " "))
    end
  end
  return original(cpu)
end)
