-- Closed-loop pad queue for the recomp, the twin of the queue in
-- tools/retail/xinput_proxy.c: same lines, same poll counting, same log lines,
-- so a compare run drives retail and the recomp identically
-- (analysis/retail-compare.md, "Closed-loop queue").
--
-- tools/retail/make_queue_mod.sh puts the queue text in front of this file as
--   local QUEUE = [==[ ... ]==]
-- The hook sits on the lifted import stub 0x861EA2 (XInputGetState), which the
-- pad poll 0x7A2140 calls at 0x7A21C0 with ecx = user index, rdx = state.
-- The recomp's virtual pad must be plugged in: the FFXII_TEST_INPUT script
-- needs one pad line (for example "9999 pad a 0.1").

local BUTTONS = {
  up = 0x0001, down = 0x0002, left = 0x0004, right = 0x0008, start = 0x0010, back = 0x0020,
  ls = 0x0040, rs = 0x0080, lb = 0x0100, rb = 0x0200, a = 0x1000, b = 0x2000, x = 0x4000,
  y = 0x8000,
}

local function num(s) -- base-0 like C's %lli: 0x prefix is hex, else decimal
  if s == nil then return nil end
  if string.sub(s, 1, 2) == "0x" or string.sub(s, 1, 2) == "0X" then return tonumber(string.sub(s, 3), 16) end
  return tonumber(s)
end

local q = {}
for raw in string.gmatch(QUEUE, "[^\n]+") do
  local line = string.gsub(raw, "#.*", "")
  line = string.gsub(line, "^%s+", "")
  if string.sub(line, 1, 1) == ">" then
    local w = {}
    for t in string.gmatch(string.sub(line, 2), "%S+") do table.insert(w, t) end
    local op = w[1]
    local it = { op = op }
    local ok = true
    if op == "idle" then
      it.a = num(w[2]); ok = it.a ~= nil
    elseif op == "until" then
      it.button = BUTTONS[string.lower(w[2] or "")]
      it.va = tonumber(w[3] or "", 16); it.size = num(w[4]); it.cmp = w[5]; it.value = num(w[6])
      it.a = num(w[7]) or 9; it.b = num(w[8]) or 90; it.c = num(w[9]) or 60
      ok = it.button ~= nil and it.va ~= nil and it.size ~= nil and it.cmp ~= nil and it.value ~= nil
    elseif op == "wait" then
      it.va = tonumber(w[2] or "", 16); it.size = num(w[3]); it.cmp = w[4]; it.value = num(w[5])
      it.a = num(w[6]) or 36000
      ok = it.va ~= nil and it.size ~= nil and it.cmp ~= nil and it.value ~= nil
    elseif op == "peek" then
      it.va = tonumber(w[2] or "", 16); it.len = num(w[3]); ok = it.va ~= nil and it.len ~= nil
    elseif op == "peekp" then
      it.va = tonumber(w[2] or "", 16); it.off = num(w[3]); it.len = num(w[4])
      ok = it.va ~= nil and it.off ~= nil and it.len ~= nil
    elseif op == "stick" then -- stick <lx> <ly> <polls> [<va> <size> <op> <value>]
      it.lx = num(w[2]); it.ly = num(w[3]); it.a = num(w[4])
      ok = it.lx ~= nil and it.ly ~= nil and it.a ~= nil
      if w[5] ~= nil then
        it.va = tonumber(w[5], 16); it.size = num(w[6]); it.cmp = w[7]; it.value = num(w[8])
        it.cond = true
        ok = ok and it.va ~= nil and it.size ~= nil and it.cmp ~= nil and it.value ~= nil
      end
    elseif op == "check" then
    elseif op == "mark" then
      it.text = string.match(line, "^>%s*mark%s+(.-)%s*$") or ""
    else
      ok = false
    end
    if ok then table.insert(q, it) else ffxii.log("bad queue line: " .. line) end
  end
end
ffxii.log(string.format("script: 0 events, %d queue items", #q))

local function read(va, size)
  if size == 1 then return ffxii.read_u8(va) end
  if size == 2 then return ffxii.read_u16(va) end
  if size == 4 then return ffxii.read_u32(va) end
  return ffxii.read_u64(va)
end

local base, base_set = 0, false -- value at the step's first poll, for "inc"
local stick_x, stick_y = 0, 0 -- left stick held by a "stick" step
local failed = false -- a multi-press until gave up or a wait/stick timed out, since the last check

local function compare(v, cmp, want)
  if cmp == "inc" then return v - base >= want end
  if cmp == "eq" then return v == want end
  if cmp == "ne" then return v ~= want end
  if cmp == "ge" then return v >= want end
  if cmp == "lt" then return v < want end
  return false
end

local function peek_range(va, len)
  local done = 0
  while done < len do
    local n = math.min(256, len - done)
    local parts = table.create(n)
    for i = 0, n - 1 do parts[i + 1] = string.format("%02X ", ffxii.read_u8(va + done + i)) end
    ffxii.log(string.format("peek %X: %s", va + done, table.concat(parts)))
    done += 256
  end
end

local RELEASE = 6
local qi, qpoll, qstart, press_at, presses = 1, 0, 0, -1, 0

local function step()
  qpoll += 1
  while qi <= #q do
    local it = q[qi]
    local inp = qpoll - qstart
    local idx = qi - 1 -- the proxy numbers items from 0
    if not base_set and (it.op == "until" or it.op == "wait" or (it.op == "stick" and it.cond)) then
      base, base_set = read(it.va, it.size), true
    end
    if it.op == "idle" then
      if inp < it.a then return 0 end
    elseif it.op == "wait" then
      local v = read(it.va, it.size)
      if compare(v, it.cmp, it.value) then
        ffxii.log(string.format("q %d poll %d: wait %X met after %d polls, value %d", idx, qpoll, it.va, inp, v))
      elseif inp >= it.a then
        ffxii.log(string.format("q %d poll %d: wait %X timed out, value %d", idx, qpoll, it.va, v))
        failed = true
      else
        return 0
      end
    elseif it.op == "until" then
      local v = read(it.va, it.size)
      local pressing = press_at >= 0 and qpoll - press_at < it.a
      if not pressing and compare(v, it.cmp, it.value) then
        ffxii.log(string.format("q %d poll %d: until %X met after %d presses, value %d", idx, qpoll, it.va, presses, v))
        press_at, presses = -1, 0
      elseif not pressing and presses >= it.c and qpoll - press_at >= it.a + it.b then
        ffxii.log(string.format("q %d poll %d: until %X gave up after %d presses, value %d", idx, qpoll, it.va, presses, v))
        if it.c > 1 then failed = true end
        press_at, presses = -1, 0
      else
        -- a step's first press waits RELEASE polls, so it never merges with
        -- the previous step's press; later presses wait hold + gap
        local due = if press_at < 0 then inp >= RELEASE else qpoll - press_at >= it.a + it.b
        if not pressing and due then
          press_at = qpoll
          presses += 1
          ffxii.log(string.format("q %d poll %d: press %d, value %d", idx, qpoll, presses, v))
        end
        if press_at >= 0 and qpoll - press_at < it.a then return it.button end
        return 0
      end
    elseif it.op == "peek" then
      peek_range(it.va, it.len)
    elseif it.op == "peekp" then
      local p = ffxii.read_u64(it.va)
      if p ~= 0 then
        ffxii.log(string.format("peekp %X -> %X", it.va, p))
        peek_range(p + it.off, it.len)
      else
        ffxii.log(string.format("peekp %X: null", it.va))
      end
    elseif it.op == "stick" then
      if inp == 0 then ffxii.log(string.format("q %d poll %d: stick %d %d for %d polls", idx, qpoll, it.lx, it.ly, it.a)) end
      local hold = inp < it.a
      if it.cond then
        local v = read(it.va, it.size)
        if compare(v, it.cmp, it.value) then
          ffxii.log(string.format("q %d poll %d: stick %X met after %d polls, value %d", idx, qpoll, it.va, inp, v))
          hold = false
        elseif not hold then
          ffxii.log(string.format("q %d poll %d: stick %X timed out, value %d", idx, qpoll, it.va, v))
          failed = true
        end
      end
      if hold then
        stick_x, stick_y = it.lx, it.ly
        return 0
      end
      stick_x, stick_y = 0, 0
    elseif it.op == "check" then
      -- stops the queue if a step since the last check failed
      if failed then
        ffxii.log(string.format("q %d poll %d: check failed, queue stopped", idx, qpoll))
        qi = #q + 1
        ffxii.log(string.format("q done at poll %d", qpoll))
        return 0
      end
      ffxii.log(string.format("q %d poll %d: check passed", idx, qpoll))
    elseif it.op == "mark" then
      ffxii.log(string.format("q %d poll %d: mark %s", idx, qpoll, it.text))
    end
    base_set = false
    qi += 1
    qstart = qpoll
    if qi > #q then ffxii.log(string.format("q done at poll %d", qpoll)) end
  end
  return 0
end

local last, lastb, bump, polls = 0, 0, 0, 0
ffxii.hook(0x861EA2, function(cpu, original, user, state)
  original(cpu)
  if user ~= 0 or cpu.rax ~= 0 then return end
  polls += 1
  if polls == 1 then ffxii.log("xinput: first poll") end
  local mine = step()
  local sx, sy = stick_x, stick_y
  local key = mine * 4294967296 + (sx % 65536) * 65536 + (sy % 65536)
  if key ~= last then -- like the proxy: a new packet when buttons or stick change
    bump += 1
    if mine ~= lastb then ffxii.log(string.format("xinput: buttons %04X", mine)) end
    last, lastb = key, mine
  end
  if mine ~= 0 then ffxii.write_u16(state + 4, bit32.bor(ffxii.read_u16(state + 4), mine)) end
  if sx ~= 0 or sy ~= 0 then -- sThumbLX/LY at +8/+10, as signed 16-bit
    ffxii.write_u16(state + 8, sx % 65536)
    ffxii.write_u16(state + 10, sy % 65536)
  end
  if bump ~= 0 then ffxii.write_u32(state, (ffxii.read_u32(state) + bump) % 4294967296) end
end)
