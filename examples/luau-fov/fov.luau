-- Field of view scale for the gameplay/event camera.
--   FOV_FIELD  : multiplier on the vertical FOV angle in free play and battle (stock 45 deg).
--                0.8 narrows, 1.25 widens. Clamped to 0.5 .. 1.5.
--   FOV_SCENE  : same, for cutscenes and dialog (flag bit 0x10000). 1.0 leaves them stock.
-- Menus, the map and other UI use separate camera slots and are not touched.
FOV_FIELD = FOV_FIELD or 1.25
FOV_SCENE = FOV_SCENE or 1.0

-- 0x3820C0 is the per-frame camera update. It copies the active camera to 0x2AED560
-- (+8 fov, +0x10 cot(fov/2)), adds the float at 0x2AEDF9C to the fov, recomputes cot, and
-- then builds the view/projection and culling data from those. That float is never written
-- by the game (always 0), so it is a safe place to add our change before anything reads it.
local CAM_FOV   = 0x2AED568
local FOV_DELTA = 0x2AEDF9C
local FLAG_LO, FLAG_N = 0x215F1C0, 16
local base, last_delta = 0.7853981, 0.0

local function clamp(v, lo, hi) if v < lo then return lo elseif v > hi then return hi end return v end

local function scene_active()
  local f = 0
  for i = 0, FLAG_N - 1 do f = bit32.bor(f, ffxii.read_u32(FLAG_LO + 4 * i)) end
  return bit32.band(f, 0x10000) ~= 0
end

ffxii.hook(0x3820C0, function(cpu, original)
  local k = scene_active() and FOV_SCENE or FOV_FIELD
  k = clamp(k, 0.5, 1.5)
  local delta = 0.0
  if k ~= 1.0 then
    local want = clamp(base * k, 0.2, 2.2)
    delta = want - base
  end
  ffxii.write_f32(FOV_DELTA, delta)
  original(cpu)
  last_delta = delta
  local b = ffxii.read_f32(CAM_FOV) - delta   -- stock fov of this frame
  if b > 0.2 and b < 2.2 then base = b end
end)
ffxii.log(string.format("fov: field x%.2f scene x%.2f", FOV_FIELD, FOV_SCENE))
