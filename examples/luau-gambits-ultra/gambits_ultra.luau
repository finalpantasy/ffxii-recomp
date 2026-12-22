-- Gambits Ultra: up to 60 gambit slots per character, run in order.
--
-- The first slots are the game's own (the active gambit set, as many as the
-- licenses unlock, up to 12). The rest belong to this mod and live in the mod's
-- save data, never in the game's save. When the game's evaluator finds nothing
-- to do in its own list, the hook writes the next twelve entries into the same
-- battle list, runs the evaluator again and puts the list back.
-- See analysis/formats/gambits.md for the layouts and addresses.

local EVAL = 0x305CC0 -- evaluator(actor, list, group, flag): nonzero when an action started
local WALK = 0x248030 -- per-frame task walker on the game thread
local REBUILD = 0x327DE0 -- (record): builds a character's battle list from the active set
local CHECK = 0x327A10 -- (action, condition, flag): 0 when the pair is allowed
local AVAILABLE = 0x322C50 -- (type, id): nonzero when the id exists; 0x14 is actions
local LEARNED = 0x306480 -- (action, record, 1): 0 when the character can use it, else the reason why not
local OWNED = 0x30B0E0 -- (id): how many of an item, here a gambit, the party owns
local ADDR_OF = 0x20E600 -- file offset or pointer to address

local LISTS, LSTRIDE = 0x2089378, 0x170
local CHUNK = 12 -- a battle list holds 14 entries; the game fills at most 12
local TABLE_PTR = 0x2EBF0D8 -- gambit table header (battle_pack section 7)
local SAVE_PTR = 0x2EBF190 -- [ptr] + 0x5B10 gambit sets, + 0x7370 active set
local PACK_PTR = 0x208E680
local REC, RSTRIDE = 0x21B2914, 0x1C8 -- the six party records
local TICKS = 0x208F570 -- 60 a second at any frame rate
local FLAGS, FLAGS_END = 0x215F1C0, 0x215F200 -- scene flags, one word per layer

local EMPTY = 0xFFFF
local MAX = 60
local NAMES = { "Vaan", "Ashe", "Fran", "Balthier", "Basch", "Penelo" }

local function setting(key, default)
  local v = ffxii.mod.setting(key)
  if v == nil then return default end
  return v
end

local function now() return ffxii.read_u32(TICKS) end
local function u8of(v) return bit32.band(v, 0xFF) end

-- Names ---------------------------------------------------------------------------

local CH = { [0x04] = " " }
for k = 0, 25 do
  CH[0x20 + k] = string.char(65 + k)
  CH[0x3A + k] = string.char(97 + k)
end
for k = 0, 9 do CH[0x85 + k] = string.char(48 + k) end
for k, s in ipairs({ "-", "", "", "", "", "", "", "", "~", "`", "!", "?", "@", "#", "$", "%", "^", "&", "*", "/",
  "_", "+", "-", "=", ",", ".", ";", ":", "\\", "'", "\"", "(", ")", "[", "]", "<", ">" }) do
  CH[0x8E + k] = s
end

local words = {}
local function word(sub, idx)
  local key = sub * 0x10000 + idx
  if words[key] ~= nil then return words[key] or nil end
  local pack = ffxii.read_u64(PACK_PTR)
  if pack == 0 then return nil end
  local sec = ffxii.read_u32(pack + 4 + 4 * 61)
  if sub >= ffxii.read_u32(sec) then return nil end
  local t = ffxii.read_u32(sec + 4 + 4 * sub)
  words[key] = false
  if idx < 0 or idx >= ffxii.read_u32(t) then return nil end
  local p = ffxii.read_u32(t + 4 + 4 * idx)
  local skip = 0
  while ffxii.read_u8(p) == 0 and skip < 8 do
    p += 1
    skip += 1
  end
  local s = {}
  local b = ffxii.read_u8(p)
  while b ~= 0 and #s < 48 do
    s[#s + 1] = CH[b] or ""
    p += 1
    b = ffxii.read_u8(p)
  end
  if #s > 0 then words[key] = table.concat(s) end
  return words[key] or nil
end

local function action_count()
  local pack = ffxii.read_u64(PACK_PTR)
  if pack == 0 then return 0 end
  local sec = ffxii.read_u32(pack + 4 + 4 * 61)
  return math.min(ffxii.read_u32(ffxii.read_u32(sec + 4)), 0x400)
end

-- Game data -------------------------------------------------------------------------

local function record(ch) return REC + ch * RSTRIDE end
local function joined(ch) return ffxii.read_u32(record(ch) + 0x24) > 0 end

-- Address of one gambit record, or 0 when the id is outside the table.
local function gambit(cpu, cond)
  local hdr = ffxii.read_u64(TABLE_PTR)
  if hdr == 0 or cond < 0x6000 or cond - 0x6000 >= ffxii.read_u32(hdr + 4) then return 0 end
  local base = ffxii.call(cpu, ADDR_OF, ffxii.read_u32(hdr + 0x0C))
  if base == 0 then return 0 end
  return base + (cond - 0x6000) * ffxii.read_u16(hdr + 8)
end

local function cond_name(cpu, cond)
  if cond == EMPTY then return nil end
  local g = gambit(cpu, cond)
  return g ~= 0 and word(6, ffxii.read_u16(g + 0x14) - 0x3000) or string.format("Gambit %d", cond - 0x6000)
end

local function act_name(act)
  if act == EMPTY then return nil end
  return word(0, act) or string.format("Action %d", act)
end

local function allowed(cpu, cond, act)
  return u8of(ffxii.call(cpu, CHECK, act, cond, 0)) == 0
end

local function knows(cpu, ch, act)
  return u8of(ffxii.call(cpu, AVAILABLE, 0x14, act)) ~= 0 and u8of(ffxii.call(cpu, LEARNED, act, record(ch), 1)) == 0
end

-- The active gambit set of a character: 12 slots, on mask at +0x30, count at +0x32.
local function active_set(ch)
  local s = ffxii.read_u64(SAVE_PTR)
  if s == 0 then return 0 end
  local set = ffxii.read_u32(s + 0x7370 + 4 * ch)
  if set > 2 then return 0 end
  return s + 0x5B10 + (ch * 3 + set) * 0x34
end

-- Lists -------------------------------------------------------------------------------
-- A slot is { c = condition, a = action, on = bool }. The mod's own slots are
-- extra[ch][1..60]; presets are named whole lists.

local extra = {}
local presets = {}
local cache = {} -- per character: entries ready for the evaluator

local function blank() return { c = EMPTY, a = EMPTY, on = false } end
local function is_blank(s) return s.c == EMPTY and s.a == EMPTY end
local function copy_slot(s) return { c = s.c, a = s.a, on = s.on } end

local function own(ch)
  local t = extra[ch]
  if not t then
    t = {}
    extra[ch] = t
  end
  for k = #t + 1, MAX do t[k] = blank() end
  return t
end

-- Nine characters a slot: condition, action, on. Trailing empty slots are dropped.
local function pack_list(list)
  local last = 0
  for k, s in ipairs(list) do
    if not is_blank(s) then last = k end
  end
  local out = {}
  for k = 1, last do out[k] = string.format("%04X%04X%d", list[k].c, list[k].a, list[k].on and 1 or 0) end
  return table.concat(out)
end

local function unpack_list(text)
  local out = {}
  if type(text) ~= "string" then return out end
  for k = 1, math.min(#text // 9, MAX) do
    local c, a, on = string.match(string.sub(text, k * 9 - 8, k * 9), "^(%x%x%x%x)(%x%x%x%x)([01])$")
    out[k] = c and { c = tonumber(c, 16), a = tonumber(a, 16), on = on == "1" } or blank()
  end
  return out
end

local function store()
  local lists = {}
  for ch, t in pairs(extra) do
    local s = pack_list(t)
    if s ~= "" then lists[tostring(ch)] = s end
  end
  local named = {}
  for k, p in ipairs(presets) do named[k] = { name = p.name, list = p.list } end
  ffxii.save.set("state", { v = 1, lists = lists, presets = named })
end

local function restore()
  extra, presets, cache = {}, {}, {}
  local s = ffxii.save.get("state")
  if type(s) ~= "table" then return end
  if type(s.lists) == "table" then
    for ch = 0, 5 do
      if s.lists[tostring(ch)] then extra[ch] = unpack_list(s.lists[tostring(ch)]) end
    end
  end
  if type(s.presets) == "table" then
    for _, p in ipairs(s.presets) do
      if type(p) == "table" and type(p.name) == "string" and type(p.list) == "string" then
        presets[#presets + 1] = { name = p.name, list = p.list }
      end
    end
  end
end

-- How many slots the licenses unlock in the game's own list.
local function licensed(ch)
  local b = active_set(ch)
  if b == 0 then return 0 end
  return math.min(ffxii.read_u8(b + 0x32), 12)
end

local function total(ch)
  local lic = licensed(ch)
  if lic == 0 then return 0 end -- gambits are not unlocked yet
  return math.max(lic, tonumber(setting("length", "60")) or MAX)
end

local function get_slot(ch, n)
  local lic = licensed(ch)
  if n > lic then return own(ch)[n - lic] end
  local set = active_set(ch)
  local b = set + (n - 1) * 4
  return {
    c = ffxii.read_u16(b),
    a = ffxii.read_u16(b + 2),
    on = bit32.btest(ffxii.read_u16(set + 0x30), bit32.lshift(1, n - 1)),
  }
end

-- Writes one slot. A pair the game's own menu would refuse is never written, and
-- a game slot with an action the character does not know goes in switched off.
-- Returns false when the pair is refused.
local function put_slot(cpu, ch, n, s)
  local full = s.c ~= EMPTY and s.a ~= EMPTY
  if full and not allowed(cpu, s.c, s.a) then return false end
  cache[ch] = nil
  local lic = licensed(ch)
  if n > lic then
    own(ch)[n - lic] = copy_slot(s)
    return true
  end
  local on = s.on and full and knows(cpu, ch, s.a)
  local set = active_set(ch)
  ffxii.write_u16(set + (n - 1) * 4, s.c)
  ffxii.write_u16(set + (n - 1) * 4 + 2, s.a)
  local mask, bitn = ffxii.read_u16(set + 0x30), bit32.lshift(1, n - 1)
  ffxii.write_u16(set + 0x30, on and bit32.bor(mask, bitn) or bit32.band(mask, bit32.bnot(bitn)))
  ffxii.call(cpu, REBUILD, record(ch))
  return true
end

local function whole_list(ch)
  local t = {}
  for n = 1, total(ch) do t[n] = copy_slot(get_slot(ch, n)) end
  return t
end

-- Replaces a character's list. Returns how many filled slots did not fit or
-- were refused.
local function set_list(cpu, ch, list)
  local lost, n = 0, total(ch)
  for k = 1, math.max(n, #list) do
    local s = list[k] or blank()
    if k > n then
      if not is_blank(s) then lost += 1 end
    elseif not put_slot(cpu, ch, k, s) then
      put_slot(cpu, ch, k, blank())
      lost += 1
    end
  end
  return lost
end

-- Battle ---------------------------------------------------------------------------------

-- Builds the extra entries of a character as ready-made rows, twelve to a pass.
-- Unknown actions and refused pairs are left out, so nothing reaches the
-- evaluator that the game's own menu would not have let through.
local function build(cpu, ch)
  local out, row = {}, nil
  local count = math.max(0, total(ch) - licensed(ch))
  local t = extra[ch] or {}
  for k = 1, math.min(count, #t) do
    local s = t[k]
    if s.on and s.c ~= EMPTY and s.a ~= EMPTY and allowed(cpu, s.c, s.a) and knows(cpu, ch, s.a) then
      local g = gambit(cpu, s.c)
      if g ~= 0 then
        if not row or #row == CHUNK then
          row = {}
          out[#out + 1] = row
        end
        local e = { s.a, 0, ffxii.read_u16(g + 0x0E) }
        for c = 0, 2 do
          e[4 + c * 3] = ffxii.read_u8(g + 0x10 + c)
          e[5 + c * 3] = ffxii.read_u16(g + 8 + c * 2)
          e[6 + c * 3] = ffxii.read_u16(g + 0x18 + c * 2)
        end
        row[#row + 1] = e
      end
    end
  end
  return { at = now(), rows = out }
end

-- Runs the evaluator over the extra rows, then puts the battle list back,
-- whether or not something failed on the way.
local function run_extra(cpu, ch, actor, list, group, flag)
  local c = cache[ch]
  -- rebuilt every two seconds, so newly learned actions count
  if not c or bit32.band(now() - c.at, 0xFFFFFFFF) > 120 then
    c = build(cpu, ch)
    cache[ch] = c
  end
  if #c.rows == 0 then return 0 end
  local keep = {}
  for k = 0, LSTRIDE // 4 - 1 do keep[k] = ffxii.read_u32(list + k * 4) end
  local ok, r = pcall(function()
    local r = 0
    for _, row in ipairs(c.rows) do
      for n, e in ipairs(row) do
        local p = list + 0x20 + (n - 1) * 0x18
        for k = 1, 12 do
          if k ~= 2 then ffxii.write_u16(p + (k - 1) * 2, e[k]) end
        end
      end
      ffxii.write_u8(list, #row)
      r = bit32.band(ffxii.call(cpu, EVAL, actor, list, group, flag), 0xFFFFFFFF)
      if r ~= 0 then break end
    end
    return r
  end)
  for k = 0, LSTRIDE // 4 - 1 do ffxii.write_u32(list + k * 4, keep[k]) end
  if not ok then error(r, 0) end
  return r
end

local busy = false
local logged = false

ffxii.hook(EVAL, function(cpu, original, actor, list, group, flag)
  local off = list - LISTS
  if busy or group ~= 0 or off < 0 or off >= LSTRIDE * 6 or off % LSTRIDE ~= 0 then return original(cpu) end
  local ch = off // LSTRIDE
  if not extra[ch] or setting("enabled", true) == false then return original(cpu) end
  busy = true
  local r = 0
  local ok, err = pcall(function()
    r = bit32.band(ffxii.call(cpu, EVAL, actor, list, group, flag), 0xFFFFFFFF)
    if r == 0 then r = run_extra(cpu, ch, actor, list, group, flag) end
  end)
  busy = false
  if not ok and not logged then
    logged = true
    ffxii.log("gambits ultra: the extra gambits failed: " .. tostring(err))
  end
  cpu.rax = r
  return ffxii.ret(cpu)
end)

-- Screen ------------------------------------------------------------------------------------

local ROWS = 15
local GOLD, TEXT, MUTED, DARK, RED = 0xE8C878FF, 0xF0ECE0FF, 0x9AA0ACFF, 0x6A7080FF, 0xE08070FF
local PRESET_NAMES = { "Attack", "Healer", "Support", "Magick", "Steal", "Boss", "Grinding", "Tank", "Custom" }

local ui = {
  open = false,
  captured = false, -- this screen holds the pad and keys
  closing = false, -- closed, but the buttons that closed it are still held
  mode = "list", -- list, menu, cond, act, name, load, delete
  ch = 0,
  at = 1,
  grab = false,
  items = {}, -- rows of the current picker: { label, value }
  pick = 1,
  back_to = 1, -- menu row to return to
  cond = EMPTY,
  name = "",
  note = "",
  clip = nil, -- copied list
  clip_from = "",
  slot = nil, -- copied slot
}

local function joined_any()
  for ch = 0, 5 do
    if joined(ch) then return true end
  end
  return false
end

local function in_field()
  if ffxii.read_u64(SAVE_PTR) == 0 or ffxii.read_u64(PACK_PTR) == 0 then return false end
  local f = 0
  for p = FLAGS, FLAGS_END, 4 do f = bit32.bor(f, ffxii.read_u32(p)) end
  return joined_any() and not bit32.btest(f, 0x110000) -- not the main menu, an event, loading or the title
end

local function clear_screen() ffxii.hud.layer("gambits", {}) end

local function draw(cpu)
  local d = { { x = 0.12, y = 0.05, w = 0.76, h = 0.9, color = 0x060A12EE } }
  local function text(x, y, s, color, size, align)
    d[#d + 1] = { x = x, y = y, text = s, color = color or TEXT, size = size or 0.8, align = align or "left" }
  end
  local function bar(y, color) d[#d + 1] = { x = 0.13, y = y - 0.004, w = 0.74, h = 0.04, color = color } end

  local tabs = {}
  for ch = 0, 5 do
    if joined(ch) then tabs[#tabs + 1] = ch end
  end
  for k, ch in ipairs(tabs) do
    text(0.12 + 0.76 * (k - 0.5) / #tabs, 0.065, NAMES[ch + 1], ch == ui.ch and GOLD or DARK, 1.0, "center")
  end

  local help = ""
  if ui.mode == "list" then
    local n, lic = total(ui.ch), licensed(ui.ch)
    local first = math.clamp(ui.at - ROWS // 2, 1, math.max(1, n - ROWS + 1))
    for k = first, math.min(n, first + ROWS - 1) do
      local y = 0.125 + (k - first) * 0.045
      local s = get_slot(ui.ch, k)
      if k == ui.at then bar(y, ui.grab and 0x8A6A20C0 or 0x2A4468C0) end
      text(0.165, y, tostring(k), k <= lic and GOLD or MUTED, 0.8, "right")
      if is_blank(s) then
        text(0.24, y, "Empty", DARK)
      else
        local known = s.a == EMPTY or knows(cpu, ui.ch, s.a)
        local col = (s.on and known) and TEXT or DARK
        text(0.185, y, s.on and "On" or "Off", s.on and 0x90D890FF or RED, 0.7)
        text(0.24, y, cond_name(cpu, s.c) or "No gambit", col)
        text(0.60, y, act_name(s.a) or "No action", col)
        if not known then text(0.86, y, "not known", RED, 0.6, "right") end
      end
    end
    if n == 0 then
      text(0.5, 0.4, "This character has no gambit slots yet.", MUTED, 0.9, "center")
    else
      text(0.5, 0.815, string.format("Slot %d of %d. Gold numbers are the game's own slots; the rest run after them.", ui.at, n),
        MUTED, 0.7, "center")
    end
    help = ui.grab and "Up / Down: move the slot    Y or G: drop it"
      or "Confirm: edit    X or Space: on / off    Y or G: move    Start or Tab: more    Left / Right: character"
  elseif ui.mode == "name" then
    text(0.5, 0.3, "Name this preset", GOLD, 1.2, "center")
    text(0.5, 0.4, ui.name .. "_", TEXT, 1.4, "center")
    help = "Type a name, or Up / Down for a ready-made one    Confirm: save    Esc or Cancel: back"
  else
    local titles = { menu = "List options", cond = "When", act = "Do what", load = "Load a preset", delete = "Delete a preset" }
    local title = titles[ui.mode]
    if ui.mode == "cond" or ui.mode == "act" then title = string.format("Slot %d: %s", ui.at, title) end
    if ui.mode == "act" then title = title .. "  (" .. (cond_name(cpu, ui.cond) or "") .. ")" end
    text(0.17, 0.12, title, GOLD, 0.95)
    local n, rows = #ui.items, ROWS - 1
    local first = math.clamp(ui.pick - rows // 2, 1, math.max(1, n - rows + 1))
    for k = first, math.min(n, first + rows - 1) do
      local y = 0.17 + (k - first) * 0.045
      if k == ui.pick then bar(y, 0x2A4468C0) end
      text(0.18, y, ui.items[k][1])
    end
    if n == 0 then text(0.5, 0.4, "Nothing to choose here.", MUTED, 0.9, "center") end
    text(0.86, 0.12, string.format("%d / %d", math.min(ui.pick, n), n), MUTED, 0.7, "right")
    help = "Confirm: choose    Left / Right: page    Cancel: back"
  end
  text(0.5, 0.855, ui.note, GOLD, 0.8, "center")
  text(0.5, 0.905, help, MUTED, 0.65, "center")
  ffxii.hud.layer("gambits", d)
end

local function leave()
  ui.open, ui.closing, ui.grab, ui.mode, ui.note = false, true, false, "list", ""
  clear_screen()
end

local function release_input()
  if ui.captured then
    ui.captured = false
    ffxii.input.capture(false)
  end
end

local function enter()
  -- another mod's screen, or the F5 menu, has the input
  if ffxii.input.busy() or not in_field() then return end
  if not ffxii.input.capture(true) then return end
  ui.captured = true
  if not joined(ui.ch) then
    for ch = 0, 5 do
      if joined(ch) then
        ui.ch = ch
        break
      end
    end
  end
  ui.open, ui.closing, ui.mode, ui.note = true, false, "list", ""
  ui.at = math.clamp(ui.at, 1, math.max(1, total(ui.ch)))
end

-- Conditions and actions to choose from. Foe gambits come first, then ally, then self.
local function pick_conditions(cpu)
  ui.items = {}
  ui.mode, ui.pick = "cond", 1
  local hdr = ffxii.read_u64(TABLE_PTR)
  if hdr == 0 then return end
  local all = setting("owned", true) == false
  local current = get_slot(ui.ch, ui.at).c
  local kinds = { {}, {}, {} }
  for id = 0x6000, 0x6000 + math.min(ffxii.read_u32(hdr + 4), 0x200) - 1 do
    local g = gambit(cpu, id)
    local name = word(6, ffxii.read_u16(g + 0x14) - 0x3000)
    if name and (all or id == current or bit32.band(ffxii.call(cpu, OWNED, id), 0xFFFFFFFF) ~= 0) then
      local t = ffxii.read_u8(g + 0x10)
      local kind = kinds[t == 1 and 1 or t == 2 and 2 or 3]
      kind[#kind + 1] = { name, id }
    end
  end
  for _, kind in ipairs(kinds) do
    for _, it in ipairs(kind) do ui.items[#ui.items + 1] = it end
  end
  for k, it in ipairs(ui.items) do
    if it[2] == current then ui.pick = k end
  end
end

-- Quickenings (0xD0 to 0xE1), summons and foe actions come after the technicks,
-- and the game's own unused entries have lowercase names. Its menu lists neither.
local function listed(act, name) return act < 0xD0 and not string.find(name, "^%l") end

local function pick_actions(cpu, cond)
  ui.items, ui.cond, ui.mode, ui.pick = {}, cond, "act", 1
  local current = get_slot(ui.ch, ui.at).a
  for act = 0, action_count() - 1 do
    local name = word(0, act)
    if name and listed(act, name) and knows(cpu, ui.ch, act) and allowed(cpu, cond, act) then
      ui.items[#ui.items + 1] = { name, act }
      if act == current then ui.pick = #ui.items end
    end
  end
end

-- One of the character's three game sets, as a list without gaps.
local function read_set(ch, set)
  local t = {}
  local b = ffxii.read_u64(SAVE_PTR) + 0x5B10 + (ch * 3 + set) * 0x34
  local mask = ffxii.read_u16(b + 0x30)
  for k = 0, 11 do
    local s = { c = ffxii.read_u16(b + k * 4), a = ffxii.read_u16(b + k * 4 + 2), on = bit32.btest(mask, bit32.lshift(1, k)) }
    if not is_blank(s) then t[#t + 1] = s end
  end
  return t
end

local function open_menu()
  ui.mode, ui.pick = "menu", ui.back_to
  local who = NAMES[ui.ch + 1]
  ui.items = {
    { "Copy " .. who .. "'s whole list", "copy" },
    { ui.clip and ("Paste " .. ui.clip_from .. "'s list over " .. who .. "'s") or "Paste a list (nothing copied yet)", "paste" },
    { "Copy this slot", "copyslot" },
    { ui.slot and "Paste the copied slot here" or "Paste a slot (nothing copied yet)", "pasteslot" },
    { "Insert an empty slot here", "insert" },
    { "Remove this slot and close the gap", "remove" },
    { "Close all gaps", "compact" },
    { "Save this list as a preset", "save" },
    { "Load a preset over this list", "load" },
    { "Delete a preset", "delete" },
    { "Add gambit set 1 to the end", "set0" },
    { "Add gambit set 2 to the end", "set1" },
    { "Add gambit set 3 to the end", "set2" },
    { "Clear every slot after the game's own", "clear" },
  }
end

local function lost_note(done, lost)
  ui.note = lost == 0 and done or string.format("%s %d did not fit.", done, lost)
end

local function filled(list)
  local t = {}
  for _, s in ipairs(list) do
    if not is_blank(s) then t[#t + 1] = s end
  end
  return t
end

local function open_presets(mode)
  ui.mode, ui.pick, ui.items = mode, 1, {}
  for k, p in ipairs(presets) do ui.items[k] = { string.format("%s  (%d gambits)", p.name, #filled(unpack_list(p.list))), k } end
end

local function save_preset(name)
  name = string.match(name, "^%s*(.-)%s*$")
  if name == "" then
    ui.note = "Give the preset a name first."
    return
  end
  local slot = nil
  for k, p in ipairs(presets) do
    if string.lower(p.name) == string.lower(name) then slot = k end
  end
  if not slot and #presets >= 30 then
    ui.note = "There are 30 presets already. Delete one first."
    return
  end
  presets[slot or #presets + 1] = { name = name, list = pack_list(whole_list(ui.ch)) }
  store()
  ui.mode = "list"
  ui.note = (slot and "Replaced preset " or "Saved preset ") .. name .. ". Save the game to keep it."
end

local function run_menu(cpu, what)
  local ch, at = ui.ch, ui.at
  local list = whole_list(ch)
  ui.back_to, ui.mode, ui.note = ui.pick, "list", ""
  if what == "copy" then
    ui.clip, ui.clip_from = list, NAMES[ch + 1]
    ui.note = "Copied. Pick another character, then paste."
  elseif what == "paste" then
    if ui.clip then
      lost_note("Pasted " .. ui.clip_from .. "'s list.", set_list(cpu, ch, ui.clip))
    else
      ui.note = "Copy a list first."
    end
  elseif what == "copyslot" then
    ui.slot = list[at]
    ui.note = "Slot copied."
  elseif what == "pasteslot" then
    if ui.slot then put_slot(cpu, ch, at, ui.slot) else ui.note = "Copy a slot first." end
  elseif what == "insert" then
    if is_blank(list[#list]) then
      table.remove(list)
      table.insert(list, at, blank())
      set_list(cpu, ch, list)
    else
      ui.note = "The last slot is in use. Empty it first."
    end
  elseif what == "remove" then
    table.remove(list, at)
    set_list(cpu, ch, list)
  elseif what == "compact" then
    set_list(cpu, ch, filled(list))
  elseif what == "save" then
    ui.mode, ui.name, ui.pick = "name", PRESET_NAMES[1], 1
  elseif what == "load" or what == "delete" then
    open_presets(what)
  elseif what == "clear" then
    for n = licensed(ch) + 1, total(ch) do put_slot(cpu, ch, n, blank()) end
    ui.note = "Extra slots cleared."
  else
    local add = read_set(ch, tonumber(string.sub(what, 4)))
    local t = filled(list)
    for _, s in ipairs(add) do t[#t + 1] = s end
    lost_note(string.format("Added %d gambits.", #add), set_list(cpu, ch, t))
  end
  store()
end

local function confirm(cpu)
  if ui.mode == "list" then
    if total(ui.ch) > 0 then pick_conditions(cpu) end
    return
  end
  if ui.mode == "name" then
    save_preset(ui.name)
    return
  end
  local it = ui.items[ui.pick]
  if not it then return end
  if ui.mode == "menu" then
    run_menu(cpu, it[2])
  elseif ui.mode == "cond" then
    pick_actions(cpu, it[2])
  elseif ui.mode == "act" then
    ui.mode = "list"
    local ok = put_slot(cpu, ui.ch, ui.at, { c = ui.cond, a = it[2], on = true })
    ui.note = ok and "" or "The game does not allow that pair."
    store()
  elseif ui.mode == "load" then
    local p = presets[it[2]]
    ui.mode = "list"
    lost_note("Loaded " .. p.name .. ".", set_list(cpu, ui.ch, unpack_list(p.list)))
    store()
  elseif ui.mode == "delete" then
    ui.note = "Deleted " .. table.remove(presets, it[2]).name .. "."
    store()
    open_presets("delete")
  end
end

local function cancel(cpu)
  ui.note = ""
  if ui.mode == "list" then
    if ui.grab then ui.grab = false else leave() end
  elseif ui.mode == "act" then
    pick_conditions(cpu)
  elseif ui.mode == "name" or ui.mode == "load" or ui.mode == "delete" then
    open_menu()
  else
    ui.mode = "list"
  end
end

local function step(cpu, by, page)
  if ui.mode == "name" then
    ui.pick = (ui.pick - 1 + math.sign(by)) % #PRESET_NAMES + 1
    ui.name = PRESET_NAMES[ui.pick]
    return
  end
  local n = ui.mode == "list" and total(ui.ch) or #ui.items
  if n == 0 then return end
  local from = ui.mode == "list" and ui.at or ui.pick
  local to = from + by
  if page or ui.grab then to = math.clamp(to, 1, n) else to = (to - 1) % n + 1 end
  if ui.mode ~= "list" then
    ui.pick = to
    return
  end
  if ui.grab and to ~= from then
    -- carry the slot along; the ones in between close up behind it
    local held = copy_slot(get_slot(ui.ch, from))
    local dir = to > from and 1 or -1
    for k = from, to - dir, dir do put_slot(cpu, ui.ch, k, copy_slot(get_slot(ui.ch, k + dir))) end
    put_slot(cpu, ui.ch, to, held)
    store()
  end
  ui.at, ui.note = to, ""
end

local function change_character(by)
  ui.grab, ui.note = false, ""
  for _ = 1, 6 do
    ui.ch = (ui.ch + by) % 6
    if joined(ui.ch) then break end
  end
  ui.at = math.clamp(ui.at, 1, math.max(1, total(ui.ch)))
end

local function toggle_slot(cpu)
  if total(ui.ch) == 0 then return end
  local s = copy_slot(get_slot(ui.ch, ui.at))
  if s.c == EMPTY or s.a == EMPTY then return end
  if not s.on and not knows(cpu, ui.ch, s.a) then
    ui.note = NAMES[ui.ch + 1] .. " does not know " .. (act_name(s.a) or "that action") .. "."
    return
  end
  s.on = not s.on
  put_slot(cpu, ui.ch, ui.at, s)
  store()
end

-- Input ---------------------------------------------------------------------------------------

-- name = { virtual key, pad button }; confirm and cancel follow the game's setting
local BUTTONS = {
  up = { 0x26, 0x0001 }, down = { 0x28, 0x0002 }, left = { 0x25, 0x0004 }, right = { 0x27, 0x0008 },
  pageup = { 0x21, 0x0100 }, pagedown = { 0x22, 0x0200 },
  ok = { 0x0D, 0x1000 }, cancel = { 0x1B, 0x2000 },
  toggle = { 0x20, 0x4000 }, grab = { 0x47, 0x8000 }, menu = { 0x09, 0x0010 }, clear = { 0x2E, 0 },
}
local REPEATS = { up = true, down = true, pageup = true, pagedown = true, left = true, right = true }
local held = {} -- name -> tick of the next repeat
local typed = {}
local combo_held = false

local function pressed(name, t, pad)
  local b = BUTTONS[name]
  local btn = b[2]
  if (name == "ok" or name == "cancel") and ffxii.settings.get("DecideButton") ~= 1 then
    btn = bit32.bxor(btn, 0x3000) -- Circle confirms, as the game ships
  end
  local down = (btn ~= 0 and bit32.btest(pad, btn)) or ffxii.input.key(b[1])
    or (name == "cancel" and ui.mode ~= "name" and ffxii.input.key(0x08))
  if not down then
    held[name] = nil
    return false
  end
  local due = held[name]
  if due == nil then
    held[name] = t + 24
    return true
  end
  if REPEATS[name] and bit32.band(t - due, 0xFFFFFFFF) < 0x80000000 then
    held[name] = t + 5
    return true
  end
  return false
end

-- Letters, digits, space and backspace for a preset name.
local function type_name()
  local changed = false
  local function key(vk, fn)
    local down = ffxii.input.key(vk)
    if down and not typed[vk] then
      fn()
      changed = true
    end
    typed[vk] = down
  end
  local function add(c)
    -- the first letter replaces the suggested name
    if ui.pick > 0 then ui.name, ui.pick = "", 0 end
    if #ui.name < 20 then ui.name ..= (ui.name == "" and string.upper(c) or c) end
  end
  for vk = 0x41, 0x5A do key(vk, function() add(string.char(vk + 32)) end) end
  for vk = 0x30, 0x39 do key(vk, function() add(string.char(vk)) end) end
  key(0x20, function() add(" ") end)
  key(0x08, function()
    ui.pick = 0
    ui.name = string.sub(ui.name, 1, -2)
  end)
  return changed
end

local function all_released(pad)
  if pad ~= 0 then return false end
  for _, b in pairs(BUTTONS) do
    if ffxii.input.key(b[1]) then return false end
  end
  return not ffxii.input.key(0x08)
end

local function frame(cpu)
  local pad = ffxii.input.pad()
  local combo = ffxii.input.key(0x71) or bit32.band(pad, 0xC0) == 0xC0 -- F2, or both sticks clicked
  local hit = combo and not combo_held
  combo_held = combo
  if hit then
    if ui.open then leave() else enter() end
    held = {}
    if ui.open then draw(cpu) end
    return
  end
  if ui.closing and not combo and all_released(pad) then
    ui.closing = false
    release_input()
  end
  if not ui.open then return end
  if not in_field() then
    leave()
    return
  end
  local t = now()
  local p, any = {}, false
  for name in pairs(BUTTONS) do
    p[name] = pressed(name, t, pad)
    any = any or p[name]
  end
  if ui.mode == "name" then
    any = type_name() or any
    -- letters and the space bar belong to the name here
    p.toggle, p.grab, p.menu = false, false, false
  end
  if not any then return end
  local list = ui.mode == "list"
  if p.ok then
    if ui.grab then ui.grab = false else confirm(cpu) end
  elseif p.cancel then
    cancel(cpu)
  elseif p.up then
    step(cpu, -1)
  elseif p.down then
    step(cpu, 1)
  elseif p.pageup then
    step(cpu, 1 - ROWS, true)
  elseif p.pagedown then
    step(cpu, ROWS - 1, true)
  elseif p.left then
    if list then change_character(-1) elseif ui.mode ~= "name" then step(cpu, 2 - ROWS, true) end
  elseif p.right then
    if list then change_character(1) elseif ui.mode ~= "name" then step(cpu, ROWS - 2, true) end
  elseif list and p.toggle then
    toggle_slot(cpu)
  elseif list and p.grab then
    ui.grab = not ui.grab and total(ui.ch) > 0
  elseif list and p.menu then
    ui.grab = false
    if total(ui.ch) > 0 then open_menu() end
  elseif list and p.clear and total(ui.ch) > 0 then
    put_slot(cpu, ui.ch, ui.at, blank())
    store()
  end
  if ui.open then draw(cpu) end
end

local failed = false
ffxii.hook(WALK, function(cpu, original)
  original(cpu)
  if failed then return end
  local ok, err = pcall(frame, cpu)
  if not ok then
    failed = true
    clear_screen()
    release_input()
    ffxii.log("gambits ultra: the list screen stopped: " .. tostring(err))
  end
end)

ffxii.mod.on_change(function() cache = {} end)
ffxii.save.on_new_game(function()
  extra, presets, cache = {}, {}, {}
  ui.clip, ui.slot = nil, nil
end)
ffxii.save.on_load(restore)
ffxii.save.on_save(store)

ffxii.log("gambits ultra: up to 60 slots per character; F2 or both sticks clicked opens the list")
