-- ffxii-dev cheats ("dev powers"), sent after the prelude by the cheat
-- commands (idempotent). Layout found in the coverage lane, 2026-12-06; see
-- analysis/formats/save.md "Live layout".
--
-- Character record rec = 0x21B2914 + slot * 0x1C8 (slots 0-5 Vaan, Ashe,
-- Fran, Balthier, Basch, Penelo):
--   +0x24 u32 max HP   +0x28 u16 max MP   +0x48 u32 HP   +0x4C u16 MP
--   +0x18C u32 EXP   +0x190 u32 LP
--   +0x194 46 bytes license bits (368)   +0x1C2 u8 level
-- Gil: u32 at 0x2164288. Inventory: the game's own give handlers, one per id
-- category, in the table at 0x1EEBCC0 (stride 0x58, index id >> 12, +0x48 the
-- setter: (id, n, mode 0 add / 1 set, 1, 0)); they also update the menus'
-- order lists, which raw count writes do not.
--
-- Anything that calls game code runs as a job on the game thread from a hook
-- on the per-frame task walker 0x248030 (ffxii.call needs the cpu a hook
-- gets); dev.job queues it, dev.take collects the result.

dev.REC, dev.GIL = 0x21B2914, 0x2164288
dev.LEVELUP, dev.EXPFOR, dev.RECALC, dev.QCOUNT, dev.LEARN = 0x30C650, 0x2F8F20, 0x30FED0, 0x324020, 0x323910
dev.CATS = 0x1EEBCC0

function dev.rec(i) return dev.REC + i * dev.STRIDE end

-- "all", one slot, or a comma list; "all" skips members not yet joined.
function dev.pick(sel)
  local out = {}
  if sel == "all" then
    for i = 0, 5 do if ffxii.read_u32(dev.rec(i) + 0x24) > 0 then out[#out + 1] = i end end
  else
    for s in string.gmatch(tostring(sel), "%d+") do
      local i = tonumber(s)
      if i < 0 or i > 5 then error("slot " .. s .. " (0-5)") end
      out[#out + 1] = i
    end
  end
  if #out == 0 then error("no slot in " .. tostring(sel)) end
  return out
end

local function licbits(r)
  local n = 0
  for k = 0, 45 do
    local b = ffxii.read_u8(r + 0x194 + k)
    while b > 0 do n += bit32.band(b, 1); b = bit32.rshift(b, 1) end
  end
  return n
end

function dev.chars(sel)
  local out = {}
  for _, i in ipairs(dev.pick(sel or "all")) do
    local r = dev.rec(i)
    out[#out + 1] = string.format("%d %-8s lv %2d  exp %9d  lp %6d  licenses %3d/368  hp %5d/%-5d mp %4d/%-4d mist %d",
      i, dev.names[i], ffxii.read_u8(r + 0x1C2), ffxii.read_u32(r + 0x18C), ffxii.read_u32(r + 0x190),
      licbits(r), ffxii.read_u32(r + 0x48), ffxii.read_u32(r + 0x24), ffxii.read_u16(r + 0x4C), ffxii.read_u16(r + 0x28), ffxii.read_u8(r + 0x20))
  end
  return table.concat(out, "\n")
end

-- HP and MP to max (status untouched: use revive for KO).
function dev.heal(sel)
  for _, i in ipairs(dev.pick(sel or "all")) do
    local r = dev.rec(i)
    ffxii.write_u32(r + 0x48, ffxii.read_u32(r + 0x24))
    ffxii.write_u16(r + 0x4C, ffxii.read_u16(r + 0x28))
    ffxii.write_u8(r + 0x4E, ffxii.read_u8(r + 0x20))  -- Mist bars: current = charge level
  end
  return dev.chars(sel or "all")
end

-- Status: u32 masks in rec8: +0x64 current, +0x3C permanent (gear), +0x38 immunity. The same
-- bit order as the status mask at +0x18 of the ability records (battle_pack section 14).
-- Names are checked against the cure items' masks (Phoenix Down 0, Gold Needle 1-2, Chronos
-- Tear 3+15, Eye Drops 7, Antidote 8, Echo Herbs 9, Handkerchief 11, Serum 16) and casts
-- (Break 2, Slow 15, Protect 18, Bacchus's Wine 27); Prince's Kiss cures bit 4, Nu Khai Sand
-- bit 5. Changes go through the game's own 0x30E360(rec, source rec, bit, timer, t2, flags 0,
-- mode): mode 3 adds to +0x64 unless +0x38 (immunity) has the bit, 0 removes it (1/4 the
-- same on +0x3C, 2/5 on +0x38). Modes 0 and 3 store the timer at +0xBC + 4 * bit and t2 at
-- +0x13C + 2 * bit; a negative value takes the game's default (0x387730, 0x3876D0). A status
-- whose timer is 0 expires next frame, so a raw write to +0x64 vanishes for timed statuses.
dev.STATUSFN = 0x30E360
dev.STATUS = {ko = 0, petrify = 1, stone = 2, stop = 3, blind = 7, poison = 8, silence = 9,
  oil = 11, slow = 15, disease = 16, protect = 18, berserk = 27}
-- dev.status(cpu, sel, what, on, raw): show the masks; with what (name or bit 0-31) add
-- (on) or remove it through the game (cpu needed), or by a plain write when raw.
function dev.status(cpu, sel, what, on, raw)
  local out = {}
  local b = what and (tonumber(what) or dev.STATUS[string.lower(what)])
  if what and (not b or b < 0 or b > 31) then error("status: unknown status " .. tostring(what)) end
  for _, i in ipairs(dev.pick(sel or "all")) do
    local r = dev.rec(i)
    if b and raw then
      local v = ffxii.read_u32(r + 0x64)
      local m = bit32.lshift(1, b)
      ffxii.write_u32(r + 0x64, on and bit32.bor(v, m) or bit32.band(v, bit32.bnot(m)))
    elseif b then
      ffxii.call(cpu, dev.STATUSFN, r, r, b, 0xFFFFFFFF, 0xFFFFFFFF, 0, on and 3 or 0)
    end
    local v = ffxii.read_u32(r + 0x64)
    local names = {}
    for n, k in pairs(dev.STATUS) do if bit32.btest(v, bit32.lshift(1, k)) then table.insert(names, n) end end
    table.sort(names)
    table.insert(out, string.format("%d now %08X perm %08X immune %08X %s", i, v,
      ffxii.read_u32(r + 0x3C), ffxii.read_u32(r + 0x38), table.concat(names, " ")))
  end
  return table.concat(out, "\n")
end
-- Party leader: byte at [0x2EBF190] + 0x5AA4 (0x21B83B0; a character index, 0x22C8070 copies
-- it), party slots u16 at +0x5A48. 0x327850(index) is the game's setter (then the refresh
-- 0x326500); 0x3271D0 reads it. A plain write leaves the HUD with no leader.
dev.SETLEAD, dev.GETLEAD = 0x327850, 0x3271D0
function dev.lead(cpu, sel)
  if sel then
    local i = dev.pick(sel)[1]
    if not i then error("lead: no such character " .. tostring(sel)) end
    ffxii.call(cpu, dev.SETLEAD, i)
  end
  local i = ffxii.read_u8(ffxii.read_u64(0x2EBF190) + 0x5AA4)
  local names = {[0] = "Vaan", "Ashe", "Fran", "Balthier", "Basch", "Penelo"}
  return "leader " .. i .. " " .. (names[i] or "guest")
end
-- Battle party (2026-12-08): 9 u16 character slots at [0x2EBF190]+0x5A48, the first 4 active
-- (3 party + guest), then reserve, 0xFFFF empty. The game's party routines (0x3286E0,
-- 0x3287A0, 0x3288F0) copy the slots to scratch 0x22C2580, edit the copy and call
-- 0x3261D0(0), which packs it (active, then reserve) and spawns or removes the actors.
-- dev.lineup(cpu, sel) puts the chosen party members (up to 3, in order) in front, keeps any
-- guest active, sends the rest to reserve, commits through 0x3261D0 and makes the first
-- chosen member leader (0x327850).
dev.SETPARTY, dev.PARTYTMP = 0x3261D0, 0x22C2580
function dev.lineup(cpu, sel)
  local base = ffxii.read_u64(0x2EBF190) + 0x5A48
  local names = {[0] = "Vaan", "Ashe", "Fran", "Balthier", "Basch", "Penelo"}
  if sel then
    local cur = {}
    for k = 0, 8 do cur[k + 1] = ffxii.read_u16(base + 2 * k) end
    local want = dev.pick(sel)
    if #want == 0 or #want > 3 then error("lineup: pick 1-3 of slots 0-5") end
    local new, used = {}, {}
    for _, i in ipairs(want) do new[#new + 1] = i; used[i] = true end
    for k = 1, 4 do local v = cur[k] if v ~= 0xFFFF and v > 5 then new[#new + 1] = v; used[v] = true end end
    while #new < 4 do new[#new + 1] = 0xFFFF end
    for _, v in ipairs(cur) do if v ~= 0xFFFF and not used[v] then new[#new + 1] = v; used[v] = true end end
    while #new < 9 do new[#new + 1] = 0xFFFF end
    for k = 1, 9 do ffxii.write_u16(dev.PARTYTMP + 2 * (k - 1), new[k]) end
    ffxii.call(cpu, dev.SETPARTY, 0)
    ffxii.call(cpu, dev.SETLEAD, want[1])
  end
  local o = {}
  for k = 0, 8 do
    local v = ffxii.read_u16(base + 2 * k)
    if v ~= 0xFFFF then o[#o + 1] = (k == 4 and "| " or "") .. (names[v] or string.format("guest %X", v)) end
  end
  return "party " .. table.concat(o, " ")
end
function dev.gil(v)
  if v then ffxii.write_u32(dev.GIL, math.clamp(v, 0, 99999999)) end
  return "gil " .. ffxii.read_u32(dev.GIL)
end

-- v absolute, or add when rel; clamped to 0..99999.
function dev.lp(sel, v, rel)
  for _, i in ipairs(dev.pick(sel)) do
    local a = dev.rec(i) + 0x190
    ffxii.write_u32(a, math.clamp((rel and ffxii.read_u32(a) or 0) + v, 0, 99999))
  end
  return dev.chars(sel)
end

-- Jobs ------------------------------------------------------------------------
function dev.cheat_init()
  if DEV_HOOK then return end
  DEV_Q, DEV_OUT, DEV_N = {}, {}, 0
  DEV_HOOK = ffxii.hook(0x248030, function(cpu, original)
    if #DEV_Q > 0 then
      local q = DEV_Q
      DEV_Q = {}
      for _, j in ipairs(q) do
        local ok, r = pcall(j.fn, cpu)
        DEV_OUT[j.id] = ok and tostring(r) or ("error: " .. tostring(r))
      end
    end
    original(cpu)
  end)
  if not DEV_HOOK then error("could not hook the task walker 0x248030") end
end
function dev.job(fn)
  dev.cheat_init()
  DEV_N += 1
  table.insert(DEV_Q, {id = DEV_N, fn = fn})
  return DEV_N
end
function dev.take(id)
  local r = DEV_OUT[id]
  DEV_OUT[id] = nil
  return r or "<pending>"
end

local function u32(x) return bit32.band(x, 0xFFFFFFFF) end
-- EXP a character needs to be at level L (the game's formula).
function dev.expfor(cpu, L) return L <= 1 and 0 or u32(ffxii.call(cpu, dev.EXPFOR, L - 1)) end

-- Raises to level L through the game's level-up (stat growth, cap 99), sets
-- EXP to that level's threshold if below it, then recomputes stats.
-- Levels only go up.
function dev.level(cpu, sel, L)
  L = math.clamp(L, 1, 99)
  for _, i in ipairs(dev.pick(sel)) do
    local r = dev.rec(i)
    if L > ffxii.read_u8(r + 0x1C2) then ffxii.call(cpu, dev.LEVELUP, r, L, 2) end
    local need = dev.expfor(cpu, ffxii.read_u8(r + 0x1C2))
    if ffxii.read_u32(r + 0x18C) < need then ffxii.write_u32(r + 0x18C, need) end
    ffxii.call(cpu, dev.RECALC, r, 0)
  end
  return dev.chars(sel)
end

-- Sets EXP to n and levels up to the level n reaches.
function dev.exp(cpu, sel, n)
  for _, i in ipairs(dev.pick(sel)) do
    local r = dev.rec(i)
    local L = ffxii.read_u8(r + 0x1C2)
    while L < 99 and dev.expfor(cpu, L + 1) <= n do L += 1 end
    if L > ffxii.read_u8(r + 0x1C2) then ffxii.call(cpu, dev.LEVELUP, r, L, 2) end
    ffxii.write_u32(r + 0x18C, n)
    ffxii.call(cpu, dev.RECALC, r, 0)
  end
  return dev.chars(sel)
end

-- how: "all", "none", or 92 hex digits (raw bits, no side effects).
-- "all" learns each missing license through the board's own routine
-- 0x323910(rec8, id, 1, flags 1 = no LP cost), so its side effects run: the
-- Quickening abilities, the Mist charge level, Espers. It keeps the game's
-- rules: a Quickening (ids 0-0x11) belongs to one character and each holds at
-- most 3; an Esper (0x12-0x1E) needs the Esper. Plain licenses it refuses are
-- then set directly.
local function hasbit(r, id)
  return bit32.band(ffxii.read_u8(r + 0x194 + bit32.rshift(id, 3)), bit32.lshift(1, id % 8)) ~= 0
end
function dev.licenses(cpu, sel, how)
  local out = {}
  for _, i in ipairs(dev.pick(sel)) do
    local r = dev.rec(i)
    if how == "all" then
      local forced = 0
      for id = 0, 367 do
        if not hasbit(r, id) then ffxii.call(cpu, dev.LEARN, r, id, 1, 1) end
        if id >= 0x1F and not hasbit(r, id) then
          local a = r + 0x194 + bit32.rshift(id, 3)
          ffxii.write_u8(a, bit32.bor(ffxii.read_u8(a), bit32.lshift(1, id % 8)))
          forced = forced + 1
        end
      end
      local q, e = 0, 0
      for id = 0, 0x11 do if hasbit(r, id) then q = q + 1 end end
      for id = 0x12, 0x1E do if hasbit(r, id) then e = e + 1 end end
      out[#out + 1] = string.format("%s: %d Quickenings, %d Espers, %d set directly", dev.names[i], q, e, forced)
    end
    for k = 0, 45 do
      if how == "all" then break end
      local b
      if how == "none" then b = 0
      else b = tonumber(string.sub(how, k * 2 + 1, k * 2 + 2), 16) or error("licenses: all, none or 92 hex digits") end
      ffxii.write_u8(r + 0x194 + k, b)
    end
    -- Mist charge level (rec8+0x20, 0-3) gates Quickenings. Only the board's
    -- learn routine 0x323910 raises it, to min(3, 0x324020 = count of learned
    -- Quickening licenses, ids 0-0x11); it never lowers it. Do the same here.
    local q = u32(ffxii.call(cpu, dev.QCOUNT, r))
    if q > 3 then q = 3 end
    if ffxii.read_u8(r + 0x20) < q then ffxii.write_u8(r + 0x20, q) end
    ffxii.call(cpu, dev.RECALC, r, 0)
  end
  out[#out + 1] = dev.chars(sel)
  return table.concat(out, "\n")
end

-- Gives n of each id in [lo, hi] (mode set: set the count instead of adding).
function dev.give(cpu, lo, hi, n, set)
  local out = {}
  for id = lo, hi do
    local h = ffxii.read_u64(dev.CATS + bit32.rshift(id, 12) * 0x58 + 0x48)
    if h == 0 then error(string.format("no give handler for id %04X", id)) end
    local r = u32(ffxii.call(cpu, h, id, n, set and 1 or 0, 1, 0))
    if hi - lo < 16 then out[#out + 1] = string.format("%04X -> %d", id, r) end
  end
  if #out == 0 then out[1] = string.format("gave %d ids %04X-%04X", hi - lo + 1, lo, hi) end
  return table.concat(out, "\n")
end

-- Names ------------------------------------------------------------------------
-- battle_pack (pointer at 0x208E680) section 61 is the word table: u32 count
-- then sub-table pointers; a sub-table is u32 count then entry pointers; an
-- entry is a few zero bytes, the name, 0. Sub-table 1 is weapons and armor
-- (index = id - 0x1000), 0 magicks/statuses, 3 abilities, 11 key items,
-- 12 loot and places.
local CH = {}
for k = 0, 25 do CH[0x20 + k] = string.char(65 + k); CH[0x3A + k] = string.char(97 + k) end
for k = 0, 9 do CH[0x85 + k] = string.char(48 + k) end
CH[0x04] = " "
do
  local p = {"–", "«", "»", "", "¡", "¿", "„", "", "~", "`", "!", "?", "@", "#", "$", "%", "^", "&", "*", "/",
             "_", "+", "-", "=", ",", ".", ";", ":", "\\", "'", "\"", "(", ")", "[", "]", "<", ">"}
  -- 0x8F..0xB3 per tools/ff12text.py (37 symbols).
  for k, s in ipairs(p) do CH[0x8E + k] = s end
  local acc = {"ù", "ú", "û", "ü", "ß"}
  for k, s in ipairs(acc) do CH[0x7F + k] = s end
end

function dev.wordsub(sub)
  local pack = ffxii.read_u64(0x208E680)
  if pack == 0 then error("battle_pack not loaded") end
  local sec = ffxii.read_u32(pack + 4 + 4 * 61)
  if sub < 0 or sub >= ffxii.read_u32(sec) then error("sub-table " .. sub .. " out of range") end
  local t = ffxii.read_u32(sec + 4 + 4 * sub)
  return t, ffxii.read_u32(t)
end

function dev.word(sub, idx)
  local t, n = dev.wordsub(sub)
  if idx < 0 or idx >= n then return nil end
  local p = ffxii.read_u32(t + 4 + 4 * idx)
  local k = 0
  while ffxii.read_u8(p) == 0 and k < 8 do p += 1; k += 1 end
  local s = {}
  local b = ffxii.read_u8(p)
  while b ~= 0 and #s < 64 do
    s[#s + 1] = CH[b] or string.format("{%02X}", b)
    p += 1
    b = ffxii.read_u8(p)
  end
  return table.concat(s)
end

-- Lines "<id> <name>" (id = base + index) whose name contains filter.
function dev.wordlist(sub, filter, base)
  local _, n = dev.wordsub(sub)
  local f = filter and string.lower(filter) or nil
  local out = {}
  for i = 0, n - 1 do
    local w = dev.word(sub, i)
    if w and w ~= "" and (not f or string.find(string.lower(w), f, 1, true)) then
      out[#out + 1] = string.format("%04X %s", (base or 0) + i, w)
    end
  end
  return table.concat(out, "\n")
end

-- Givable kinds by word-table range: id = base + index.
dev.KINDS = {
  {kind = "item", sub = 0, lo = 0x52, hi = 0x91, base = -0x52},    -- 0000-003F
  {kind = "gear", sub = 1, lo = 0, hi = 0x1A3, base = 0x1000},     -- 1000-11A3
  {kind = "loot", sub = 11, lo = 0, hi = 0x1FF, base = 0x2000},    -- 2000-21FF
  {kind = "magick", sub = 0, lo = 0, hi = 0x51, base = 0x3000},    -- 3000-3051
}

-- Lines "<id> <kind> <name>" for givable names containing filter (exact:
-- equal, case-insensitive); placeholders ("Reserve", "NOT USED") skipped.
function dev.items(filter, exact)
  local f = filter and string.lower(filter) or nil
  local out = {}
  for _, k in ipairs(dev.KINDS) do
    local _, n = dev.wordsub(k.sub)
    for i = k.lo, math.min(k.hi, n - 1) do
      local w = dev.word(k.sub, i)
      if w and w ~= "" and w ~= "NOT USED" and not string.find(w, "Reserve", 1, true) then
        local lw = string.lower(w)
        if not f or (exact and lw == f) or (not exact and string.find(lw, f, 1, true)) then
          out[#out + 1] = string.format("%04X %-6s %s", k.base + i, k.kind, w)
        end
      end
    end
  end
  return table.concat(out, "\n")
end


-- Owned counts, "<id> <kind> <count> <name>", for items, gear and loot whose
-- name contains filter. A give handler called with n = 0 adds nothing and
-- returns the current count (agent-chests: two snapshots matched).
function dev.inventory(cpu, filter)
  local f = filter and string.lower(filter) or nil
  local out = {}
  for _, k in ipairs(dev.KINDS) do
    if k.kind ~= "magick" then
      local _, n = dev.wordsub(k.sub)
      for i = k.lo, math.min(k.hi, n - 1) do
        local id = k.base + i
        local h = ffxii.read_u64(dev.CATS + bit32.rshift(id, 12) * 0x58 + 0x48)
        if h ~= 0 then
          local c = u32(ffxii.call(cpu, h, id, 0, 0, 1, 0))
          if c > 0 and c < 1000 then
            local w = dev.word(k.sub, i) or ""
            if not f or string.find(string.lower(w), f, 1, true) then
              out[#out + 1] = string.format("%04X %-4s %3d %s", id, k.kind, c, w)
            end
          end
        end
      end
    end
  end
  if #out == 0 then return "none" end
  return table.concat(out, "\n")
end
-- Every sub-table entry whose name contains text: "sub/index name".
function dev.findname(text)
  local pack = ffxii.read_u64(0x208E680)
  if pack == 0 then error("battle_pack not loaded") end
  local sec = ffxii.read_u32(pack + 4 + 4 * 61)
  local f = string.lower(text)
  local out = {}
  for sub = 0, ffxii.read_u32(sec) - 1 do
    local _, n = dev.wordsub(sub)
    for i = 0, n - 1 do
      local w = dev.word(sub, i)
      if w and string.find(string.lower(w), f, 1, true) then out[#out + 1] = string.format("%d/%d %s", sub, i, w) end
      if #out >= 64 then return table.concat(out, "\n") end
    end
  end
  return table.concat(out, "\n")
end
-- Gambits -------------------------------------------------------------------------
-- The battle list (VA 0x2089378 + char * 0x170) is built by 0x327DE0(rec8) from
-- the active gambit set, not from the record's slot copy: set block =
-- [0x2EBF190] + 0x5B10 + (char * 3 + active set [base + 0x7370 + 4 * char]) * 0x34,
-- 12 slots of (condition 0x6000 + gambit index, action), u16 on/off mask at
-- +0x30, unlocked slot count at +0x32. Conditions are named in word sub-table 6,
-- actions in sub-table 0 (magicks, items, then commands and technicks).
dev.GAMBITS, dev.GREBUILD, dev.GTABLE = 0x2EBF190, 0x327DE0, 0x2EBF0D8
dev.GCHECK = 0x327A10
dev.GCHECKWHY = {
  [0x1C] = "gambit or action unavailable (game check 0x322C50)", [0x20] = "gambit or action unavailable (game check 0x322C50)",
  [0x1D] = "action cannot target a foe", [0x21] = "action cannot target a foe",
  [0x1E] = "action cannot target an ally", [0x22] = "action cannot target an ally",
  [0x1F] = "action cannot target self", [0x23] = "action cannot target self",
}

-- Gambit records (battle_pack section 7; header pointer at 0x2EBF0D8): u32
-- count at +4, u16 size at +8, entries at +0xC (an offset in the file, a pointer once loaded); a record's name id
-- (+0x14) is 0x3000 + an index into word sub-table 6.
function dev.gname(gi)
  local s = ffxii.read_u64(dev.GTABLE)
  if s == 0 or gi < 0 or gi >= ffxii.read_u32(s + 4) then return nil end
  local e = ffxii.read_u32(s + 0xC) -- a file offset, fixed up to a pointer at load
  if e < s then e = s + e end
  local r = e + gi * ffxii.read_u16(s + 8)
  return dev.word(6, ffxii.read_u16(r + 0x14) - 0x3000)
end

function dev.glookup(text)
  local f = string.lower(text)
  local s = ffxii.read_u64(dev.GTABLE)
  local hits = {}
  for gi = 0, ffxii.read_u32(s + 4) - 1 do
    local w = dev.gname(gi)
    if w then
      local lw = string.lower(w)
      if lw == f then return gi end
      if string.find(lw, f, 1, true) then hits[#hits + 1] = gi end
    end
  end
  if string.match(text, "^%x+$") then return tonumber(text, 16) end
  if #hits == 1 then return hits[1] end
  if #hits == 0 then error(string.format("no gambit named %q", text)) end
  local t = {}
  for k = 1, math.min(#hits, 12) do t[k] = string.format("%02X %s", hits[k], dev.gname(hits[k])) end
  error(string.format("%q matches %d gambits:\n%s", text, #hits, table.concat(t, "\n")))
end

function dev.glist(filter)
  local s = ffxii.read_u64(dev.GTABLE)
  local f = filter and string.lower(filter)
  local out = {}
  for gi = 0, ffxii.read_u32(s + 4) - 1 do
    local w = dev.gname(gi)
    if w and (not f or string.find(string.lower(w), f, 1, true)) then out[#out + 1] = string.format("%02X %s", gi, w) end
  end
  return table.concat(out, "\n")
end

local function gset(i)
  local p = ffxii.read_u64(dev.GAMBITS)
  local ch = ffxii.read_u8(dev.rec(i) + 4)
  local s = ffxii.read_u32(p + 0x7370 + 4 * ch)
  return p + 0x5B10 + (ch * 3 + s) * 0x34, s
end

-- Index in a word sub-table: exact name (case-insensitive), then hex, then a
-- unique substring.
function dev.lookup(sub, text)
  local f = string.lower(text)
  local _, n = dev.wordsub(sub)
  local hits = {}
  for i = 0, n - 1 do
    local w = dev.word(sub, i)
    if w then
      local lw = string.lower(w)
      if lw == f or lw == f .. "." then return i end
      if string.find(lw, f, 1, true) then hits[#hits + 1] = i end
    end
  end
  if string.match(text, "^%x+$") then return tonumber(text, 16) end
  if #hits == 1 then return hits[1] end
  if #hits == 0 then error(string.format("nothing in sub-table %d named %q", sub, text)) end
  local t = {}
  for k = 1, math.min(#hits, 12) do t[k] = string.format("%04X %s", hits[k], dev.word(sub, hits[k])) end
  error(string.format("%q matches %d names:\n%s", text, #hits, table.concat(t, "\n")))
end

function dev.gambits(sel)
  local out = {}
  for _, i in ipairs(dev.pick(sel or "all")) do
    local b, s = gset(i)
    local mask, n = ffxii.read_u16(b + 0x30), ffxii.read_u8(b + 0x32)
    out[#out + 1] = string.format("%d %s (set %d, %d slots)", i, dev.names[i], s + 1, n)
    for k = 0, 11 do
      local cnd, act = ffxii.read_u16(b + k * 4), ffxii.read_u16(b + k * 4 + 2)
      if cnd ~= 0xFFFF or act ~= 0xFFFF then
        out[#out + 1] = string.format("  %2d %-3s %-34s -> %s", k, bit32.btest(mask, bit32.lshift(1, k)) and "on" or "off",
          cnd == 0xFFFF and "-" or (dev.gname(cnd - 0x6000) or string.format("%04X", cnd)),
          act == 0xFFFF and "-" or (dev.word(0, act) or string.format("%04X", act)))
      end
    end
  end
  return table.concat(out, "\n")
end

-- what: "on", "off", "clear", or {cond, act} names. Rebuilds the battle list.
function dev.gambit(cpu, sel, pos, what, cond, act, force)
  local ci = cond and dev.glookup(cond)
  local ai = act and dev.lookup(0, act)
  if what == "set" and not force then
    -- the game's own gambit check (0x327A10): 0 = valid; the menu refuses the rest
    local err = bit32.band(ffxii.call(cpu, dev.GCHECK, ai, 0x6000 + ci, 0), 0xFF)
    local why = dev.GCHECKWHY[err] or (err ~= 0 and string.format("error 0x%X", err))
    if why then
      return string.format("refused by the game's gambit check: %s (add force to set it anyway)", why)
    end
  end
  for _, i in ipairs(dev.pick(sel)) do
    local b = gset(i)
    local mask = ffxii.read_u16(b + 0x30)
    local bitk = bit32.lshift(1, pos)
    if what == "clear" then
      for k = 0, 11 do ffxii.write_u32(b + k * 4, 0xFFFFFFFF) end
      mask = 0
    elseif what == "off" then mask = bit32.band(mask, bit32.bnot(bitk))
    elseif what == "on" then mask = bit32.bor(mask, bitk)
    else
      ffxii.write_u16(b + pos * 4, 0x6000 + ci)
      ffxii.write_u16(b + pos * 4 + 2, ai)
      mask = bit32.bor(mask, bitk)
      if ffxii.read_u8(b + 0x32) <= pos then ffxii.write_u8(b + 0x32, pos + 1) end
    end
    ffxii.write_u16(b + 0x30, mask)
    ffxii.call(cpu, dev.GREBUILD, dev.rec(i))
  end
  return dev.gambits(sel)
end


-- Counts battle actions as they execute: 0x385F60(action id in cx, user, target, ctx)
-- is the action executor (it stores the id at 0x2AEDFD4). dev.acts[id] = times run.
dev.ACTEXEC = 0x385F60
function dev.actwatch()
  if ACT_HOOK then return "already watching" end
  dev.acts, dev.foes, dev.actlast = {}, {}, {}
  ACT_HOOK = ffxii.hook(dev.ACTEXEC, function(cpu, original)
    local id = cpu.rcx % 65536
    dev.acts[id] = (dev.acts[id] or 0) + 1
    dev.actlast[id] = {cpu.rdx, cpu.r8, cpu.r9}
    -- rdx = user record, r8 = target record; foe records have byte +5 = 1
    -- (same layout as party records: max HP +0x24, HP +0x48)
    for _, v in ipairs({cpu.rdx, cpu.r8}) do
      if v > 0x10000 and v < 0x100000000 then
        local ok, f = pcall(ffxii.read_u8, v + 5)
        if ok and f == 1 then
          dev.foes[v] = true
          if dev.pin and ffxii.read_u32(v + 0x48) > 0 then
            ffxii.write_u32(v + 0x24, dev.pin)
            ffxii.write_u32(v + 0x48, dev.pin)
          end
        end
      end
    end
    return original(cpu)
  end)
  return ACT_HOOK and "watching actions" or "could not hook 0x385F60"
end
-- Keep every foe seen by the executor at hp (max and current) so it survives
-- a sweep; dev.pinfoes() stops. Foes already at 0 HP are left dead.
function dev.pinfoes(hp)
  dev.actwatch()
  dev.pin = hp
  local o = {}
  for v in pairs(dev.foes) do
    o[#o + 1] = string.format("foe %X hp %d/%d", v, ffxii.read_u32(v + 0x48), ffxii.read_u32(v + 0x24))
  end
  return (hp and ("pinning foes at " .. hp) or "foes unpinned") .. "\n" .. table.concat(o, "\n")
end
-- dev.act(cpu, id, user, target): run battle action id through the executor 0x385F60 as the
-- game's own callers do (0x30EC23: user and target battle records, a zeroed 0x148-byte context).
-- then 0x3112F0(ctx, user, target, id, 0) applies the result, as 0x307419 and the chain bonus
-- (0x31124D) do; raw skips that step.
-- The context lives in the .data page padding at 0x2F97600 (VirtualSize ends 0x2F97530, the
-- page at 0x2F98000), which no game code addresses. user/target: slot 0-5 (party record
-- dev.rec), "foe" (a live foe the executor has seen, dev.foes), "none" (0, as the chain bonus
-- passes for its user) or a hex record address. Defaults: the leader on a live foe.
dev.SCRATCH = 0x2F97600
function dev.who(s, role)
  if s == nil or s == "" then
    if role == "user" then return dev.rec(ffxii.read_u8(ffxii.read_u64(0x2EBF190) + 0x5AA4)) end
    s = "foe"
  end
  s = tostring(s)
  if s == "none" then return 0 end
  if s == "foe" then
    for v in pairs(dev.foes or {}) do
      if ffxii.read_u32(v + 0x48) > 0 then return v end
    end
    error("act: no live foe seen yet (attack one first; dev.actwatch records them)")
  end
  local n = tonumber(s)
  if n and n >= 0 and n <= 5 then return dev.rec(n) end
  local a = tonumber(s, 16) or tonumber(s)
  if a and a > 0x10000 then return a end
  error("act: " .. s .. " is not a slot 0-5, foe, none or a record address")
end
dev.ACTAPPLY = 0x3112F0
function dev.act(cpu, id, user, target, raw)
  dev.actwatch()
  local u, t = dev.who(user, "user"), dev.who(target, "target")
  for a = 0, 0x148 - 4, 4 do ffxii.write_u32(dev.SCRATCH + a, 0) end
  local before = dev.acts[id] or 0
  ffxii.call(cpu, dev.ACTEXEC, id, u, t, dev.SCRATCH)
  if not raw then ffxii.call(cpu, dev.ACTAPPLY, dev.SCRATCH, u, t, id, 0) end
  local hp = t ~= 0 and string.format(" target hp %d/%d", ffxii.read_u32(t + 0x48), ffxii.read_u32(t + 0x24)) or ""
  return string.format("act %X %s user %X target %X ran %d%s", id, dev.word(0, id) or "?", u, t, (dev.acts[id] or 0) - before, hp)
end
-- Talk objects ------------------------------------------------------------------
-- The talk search (0x25BAD0) walks object groups at 0x2098E10 + g * 0x288; a
-- group's +0x8 points to {u32 count, then object pointers at +8}. An object's
-- position is at [obj + 0xB8] (x y z floats), its flags at +0x1C (the search
-- needs bit 0x4 or 0x400 there), and its talk id (what `npcs` shows as
-- talk-target, built by 0x3589B0) is word +0 | ((word +0x16 & 0x7FF) << 4 |
-- byte +0x15 & 0xF) << 16. Lists crystals, clerks and other static targets
-- that the actor list misses, nearest to (px, pz) first.
dev.TALKGROUPS = 0x2098E10
function dev.talkables(px, pz, maxd)
  local rows = {}
  for g = 0, 3 do
    local p = ffxii.read_u64(dev.TALKGROUPS + g * 0x288 + 8)
    if p ~= 0 then
      local n = ffxii.read_u32(p)
      for i = 0, math.min(n, 512) - 1 do
        local o = ffxii.read_u64(p + 8 + 8 * i)
        if o ~= 0 then
          local id = bit32.bor(ffxii.read_u16(o), bit32.lshift(bit32.bor(bit32.lshift(bit32.band(ffxii.read_u16(o + 0x16), 0x7FF), 4), bit32.band(ffxii.read_u8(o + 0x15), 0xF)), 16))
          -- The talk search (0x25BAD0) takes the point at [o+0xB8] and, when bit 0 of
          -- byte +0x107 is set, adds the offset at +0x40/+0x44/+0x48. Counter clerks
          -- carry a 1.4 offset toward the customer side; the distance below is to that
          -- talk point. A transform at exactly 0,0,0 is an object the map has not placed.
          local q = ffxii.read_u64(o + 0xB8)
          local x, y, z, ox, oz = 0, 0, 0, 0, 0
          if q ~= 0 then
            x, y, z = ffxii.read_f32(q), ffxii.read_f32(q + 4), ffxii.read_f32(q + 8)
            if bit32.band(ffxii.read_u8(q + 0x107), 1) ~= 0 then ox, oz = ffxii.read_f32(q + 0x40), ffxii.read_f32(q + 0x48) end
          end
          local tx, tz = x + ox, z + oz
          local d = math.sqrt((tx - px) ^ 2 + (tz - pz) ^ 2)
          if not maxd or d <= maxd then
            local note = ""
            if x == 0 and y == 0 and z == 0 then note = "  unplaced"
            elseif ox ~= 0 or oz ~= 0 then note = string.format("  talk at %.2f %.2f (offset %.2f %.2f)", tx, tz, ox, oz) end
            rows[#rows + 1] = {d = d, s = string.format("%06X g%d #%d @%X  %.2f %.2f %.2f  d=%.1f flags %08X%s", id, g, i, o, x, y, z, d, ffxii.read_u32(o + 0x1C), note)}
          end
        end
      end
    end
  end
  table.sort(rows, function(a, b) return a.d < b.d end)
  local out = {}
  for _, r in ipairs(rows) do out[#out + 1] = r.s end
  if #out == 0 then return "no talk objects" end
  return table.concat(out, "\n")
end

-- Field actors ------------------------------------------------------------------
-- 0x236820(i) returns actor i: base [0x208E688] + i * 0xF50, count dword 0x208E6A0
-- (party first, then foes and others). Byte +5 is 1 on foes and NPC actors; word +0
-- has bit 0x04000000 on the foes seen in Golmore (c8100). The live field position
-- is x y z at +0xF0 (+0x84 and +0x98 hold older samples).
dev.ACTORS, dev.NACTORS, dev.ACTORSZ = 0x208E688, 0x208E6A0, 0xF50
function dev.foelist(px, pz, all)
  local b, n = ffxii.read_u64(dev.ACTORS), ffxii.read_u32(dev.NACTORS)
  local rows = {}
  if b == 0 then return rows end
  for i = 0, math.min(n, 64) - 1 do
    local a = b + i * dev.ACTORSZ
    local w = ffxii.read_u32(a)
    local foe = ffxii.read_u8(a + 5) == 1 and bit32.band(w, 0x04000000) ~= 0
    if w ~= 0 and (foe or all) then
      local x, y, z = ffxii.read_f32(a + 0xF0), ffxii.read_f32(a + 0xF4), ffxii.read_f32(a + 0xF8)
      if x == x and z == z and not (x == 0 and z == 0) then
        rows[#rows + 1] = {i = i, a = a, w = w, foe = foe, x = x, y = y, z = z, d = math.sqrt((x - px) ^ 2 + (z - pz) ^ 2)}
      end
    end
  end
  table.sort(rows, function(p, q) return p.d < q.d end)
  return rows
end
function dev.fieldfoes(px, pz, all)
  local o = {}
  for _, r in ipairs(dev.foelist(px, pz, all)) do
    o[#o + 1] = string.format("%2d %s @%X w0 %08X  %.2f %.2f %.2f  d=%.1f", r.i, r.foe and "foe  " or "actor", r.a, r.w, r.x, r.y, r.z, r.d)
  end
  return #o > 0 and table.concat(o, "\n") or "no foes placed"
end
-- "x z d" of the k-th nearest foe (1 = nearest), or of actor slot s when s is given.
function dev.foeat(px, pz, k, s)
  for j, r in ipairs(dev.foelist(px, pz, s ~= nil)) do
    if (s and r.i == s) or (not s and j == k) then return string.format("%.3f %.3f %.3f", r.x, r.z, r.d) end
  end
  error(s and ("no placed actor in slot " .. s) or "no foe placed (fewer than " .. k .. ")")
end


-- Walk-in (touch) regions ----------------------------------------------------------
-- Same script groups as the talk search (0x2098E10 + g * 0x288; +0x10 bit 0 active,
-- +0 script base, +8 -> {u32 n, u64 obj[n]}). The per-frame scan 0x25C170 walks list
-- indices [u16 G+0x1DA, + u16 G+0x1D2) and fires event 3 (touch) through 0x25C830 when
-- the player's footprint overlaps the shape. Object: u16 +0 script entry (ebpdis entry
-- number), armed when byte +8 bit 0 and byte +0x14 bit 0x20 are set; shape [obj+0xB8]:
-- x y z at +0, size w d at +0x30/+0x34. An unplaced region sits at 0,0,0: its entry's
-- main only places it (syscall 0x25) behind a guard, often a save byte (rwg_d01 +0xA19).
-- Notes: coverage-run/agent-touch/notes.md (2026-12-09).
dev.SCRIPTGROUPS = 0x2098E10
function dev.touchlist(px, pz, all)
  local rows = {}
  for g = 0, 3 do
    local G = dev.SCRIPTGROUPS + g * 0x288
    local p = ffxii.read_u64(G + 8)
    if bit32.band(ffxii.read_u8(G + 0x10), 1) ~= 0 and p ~= 0 then
      local n = ffxii.read_u32(p)
      local r0, rn = ffxii.read_u16(G + 0x1DA), ffxii.read_u16(G + 0x1D2)
      for i = r0, math.min(r0 + rn, n, 512) - 1 do
        local o = ffxii.read_u64(p + 8 + 8 * i)
        if o ~= 0 then
          local armed = bit32.band(ffxii.read_u8(o + 0x14), 0x20) ~= 0 and bit32.band(ffxii.read_u8(o + 8), 1) ~= 0
          local q = ffxii.read_u64(o + 0xB8)
          local x, y, z, w, d = 0, 0, 0, 0, 0
          if q ~= 0 then x, y, z, w, d = ffxii.read_f32(q), ffxii.read_f32(q + 4), ffxii.read_f32(q + 8), ffxii.read_f32(q + 0x30), ffxii.read_f32(q + 0x34) end
          local placed = not (x == 0 and y == 0 and z == 0)
          if all or (armed and placed) then
            rows[#rows + 1] = {g = g, i = i, e = ffxii.read_u16(o), armed = armed, placed = placed, x = x, y = y, z = z, w = w, d = d,
                               dist = math.sqrt((x - px) ^ 2 + (z - pz) ^ 2)}
          end
        end
      end
    end
  end
  table.sort(rows, function(a, b) return a.dist < b.dist end)
  return rows
end
function dev.touches(px, pz, all)
  local o = {}
  for k, r in ipairs(dev.touchlist(px, pz, all)) do
    o[#o + 1] = string.format("%2d g%d #%d entry %d %s %s  %.2f %.2f %.2f  %.1f x %.1f  d=%.1f", k, r.g, r.i, r.e,
      r.armed and "armed" or "off  ", r.placed and "placed" or "unplaced", r.x, r.y, r.z, r.w, r.d, r.dist)
  end
  return #o > 0 and table.concat(o, "\n") or "no armed, placed touch regions"
end
-- "x y z" of the k-th row of dev.touches(px, pz, false)
function dev.touchat(px, pz, k)
  local r = dev.touchlist(px, pz, false)[k]
  if not r then error("no armed, placed touch region " .. k) end
  return string.format("%.3f %.3f %.3f", r.x, r.y, r.z)
end


function dev.actcounts()
  local ids = {}
  for id in pairs(dev.acts or {}) do ids[#ids + 1] = id end
  table.sort(ids)
  local out = {}
  for _, id in ipairs(ids) do out[#out + 1] = string.format("%02X %-16s %d", id, dev.word(0, id) or "?", dev.acts[id]) end
  return table.concat(out, "\n")
end

return "cheat ok"
