-- Coverage-lane test mod (game-over and KO tests): after a save loads, hold
-- the current HP of the party at 1, so the first enemy hits KO them and the
-- game reaches its game over.
-- Live HP (memory scan 2026-12-03, Steam save 029, HUD 2942/2781/1422/1139):
-- per-character structs, stride 0x1C8, max HP u32 at +0 and current HP u32 at
-- +0x24. Only +0x24 changed when the party took damage. Ashe 0x21B2B00, Balthier
-- 0x21B2E90, Basch 0x21B3058, Larsa (guest) 0x21B4060. The arrays at 0x209B088
-- and 0x22C80A0 (stride 0xC0) also changed but look like copies; writing them
-- alone did not move the HUD.
-- `chars` limits it (KO and revive test: {0x21B2E90}). Do not write 0 to hold a
-- character down: it leaves a living character at 0 HP (go9, 2026-12-04).
-- The party revives its fallen (gambits, Phoenix Down), so no game over yet.
local chars = {0x21B2B00, 0x21B2E90, 0x21B3058, 0x21B4060}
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
