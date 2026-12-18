-- Photo mode on the recomp's orbit camera (ffxii.camera, src/viewer.cpp):
-- hides the game HUD, keeps the game from reading the pad and keys, and draws
-- simple filters with the recomp's HUD rectangles.
local WALK = 0x248030
local FILTERS = { "None", "Warm", "Cool", "Dusk", "Vignette", "Letterbox" }
local BACK, A, B = 0x0020, 0x1000, 0x2000

local on, filter = false, 1
local yaw, pitch, dist, height = 180, 8, 4, 1
local prev = { toggle = false, cycle = false, exit = false }
local last = os.clock()

local function rect(x, y, w, h, color) return { x = x, y = y, w = w, h = h, color = color } end

local function overlay()
  local f, list = FILTERS[filter], {}
  if f == "Warm" then list[1] = rect(0, 0, 1, 1, 0xFF8A1E26)
  elseif f == "Cool" then list[1] = rect(0, 0, 1, 1, 0x2A6CFF26)
  elseif f == "Dusk" then
    list[1] = rect(0, 0, 1, 1, 0x401A6030)
    list[2] = rect(0, 0, 1, 0.35, 0xFF5A2018)
  elseif f == "Vignette" then
    -- Stacked edge strips, darker toward the border.
    for k = 1, 8 do
      local d = k * 0.014
      list[#list + 1] = rect(0, 0, 1, d, 0x00000018)
      list[#list + 1] = rect(0, 1 - d, 1, d, 0x00000018)
      list[#list + 1] = rect(0, 0, d * 0.6, 1, 0x00000018)
      list[#list + 1] = rect(1 - d * 0.6, 0, d * 0.6, 1, 0x00000018)
    end
  elseif f == "Letterbox" then
    list[1] = rect(0, 0, 1, 0.12, 0x000000FF)
    list[2] = rect(0, 0.88, 1, 0.12, 0x000000FF)
  end
  ffxii.hud.layer("filter", list)
end

local function place()
  ffxii.camera(string.format("set yaw=%.1f pitch=%.1f dist=%.2f height=%.2f", yaw, pitch, dist, height))
end

local function enter()
  place()
  ffxii.camera("target player")
  local ok, why = ffxii.camera("on")
  if not ok then
    ffxii.ui.notice("Photo mode: " .. why)
    return
  end
  on = true
  ffxii.camera("hud off")
  ffxii.input.capture(true)
  filter = table.find(FILTERS, ffxii.mod.setting("filter") or "None") or 1
  overlay()
end

local function leave()
  on = false
  ffxii.camera("off")
  ffxii.camera("hud on")
  ffxii.input.capture(false)
  ffxii.hud.layer("filter", {})
end

local function axis(v)
  if math.abs(v) < 7000 then return 0 end
  return v / 32767
end

local function key(vk) return ffxii.input.key(vk) and 1 or 0 end

ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  local pad, lx, ly, rx, ry = ffxii.input.pad()
  local toggle = ffxii.input.key(0x7A) -- F11
    or (bit32.band(pad, BACK) ~= 0 and bit32.band(pad, B) ~= 0)
  local cycle = bit32.band(pad, A) ~= 0 or ffxii.input.key(0x0D)
  local exit = bit32.band(pad, B) ~= 0
  local now = os.clock()
  local dt = math.min(now - last, 0.1)
  last = now
  if toggle and not prev.toggle then
    if on then leave() else enter() end
  elseif on and exit and not prev.exit then
    leave()
  elseif on then
    if cycle and not prev.cycle then
      filter = filter % #FILTERS + 1
      overlay()
    end
    local speed = (tonumber(ffxii.mod.setting("speed")) or 5) / 5 * dt
    yaw = (yaw + (axis(rx) + key(0x4C) - key(0x4A)) * 90 * speed) % 360 -- J L
    pitch = math.clamp(pitch + (axis(ry) + key(0x49) - key(0x4B)) * 60 * speed, -60, 80) -- I K
    dist = math.clamp(dist - (axis(ly) + key(0x57) - key(0x53)) * 6 * speed, 0.6, 40) -- W S
    local up = (bit32.band(pad, 1) ~= 0 and 1 or 0) + key(0x52) -- D-pad up, R
    local down = (bit32.band(pad, 2) ~= 0 and 1 or 0) + key(0x46) -- D-pad down, F
    height = math.clamp(height + (up - down) * 2 * speed, -2, 12)
    place()
  end
  prev.toggle, prev.cycle, prev.exit = toggle, cycle, exit
end)
