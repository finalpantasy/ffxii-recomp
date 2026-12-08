-- ffxii-dev helpers, sent to the dev port's Luau state before helper
-- commands (idempotent). Game knowledge from the coverage lane (2026-12-04):
-- party member structs, stride 0x1C8, slots 0-5 = Vaan, Ashe, Fran,
-- Balthier, Basch, Penelo (the game's own order; Steam save 029: max HP 1997, 1422, 2250, 2942,
-- 2781, 2999); slot 13 = the guest (Larsa in save 029, 0x21B4060).
--   +0x00 u32 max HP    +0x24 u32 current HP
--   +0x40 u32 status: 1 = KO (alive was 0x20000000 or 0x60000000; the game
--          writes 0 then 0x20000000 on revive)
-- Writing 0 HP alone does not KO: the character stays alive at 0 HP.
-- With living reserves, a wipe of the active party opens "Assign members to
-- the party", not a game over.
dev = dev or {}
dev.BASE, dev.STRIDE = 0x21B2938, 0x1C8
dev.TICKS = 0x208F570  -- 1/60 s game tick counter
dev.names = {[0] = "Vaan", "Ashe", "Fran", "Balthier", "Basch", "Penelo", [13] = "guest"}
dev.slots = {0, 1, 2, 3, 4, 5, 13}
dev.calls = dev.calls or {}

function dev.addr(i) return dev.BASE + i * dev.STRIDE end
function dev.ticks() return ffxii.read_u32(dev.TICKS) end

-- OR of the words the talk/menu flag function 0x2E0FA0 combines
-- (0x215F1C0..0x215F200): bit 0 blocks the menu, bit 4 talk; 0x339F43 at the
-- title menu, 0x139203 while loading.
function dev.flags()
  local f = 0
  for a = 0x215F1C0, 0x215F200, 4 do f = bit32.bor(f, ffxii.read_u32(a)) end
  return f
end

function dev.party()
  -- map and entrance: the save block (0x2164280) keeps them current on every map
  -- change (seen after an airship landing), not only at save time.
  local out = {string.format("ticks %d flags %X map %X entrance %d", dev.ticks(), dev.flags(),
    ffxii.read_u32(0x2164280 + 0x1244), ffxii.read_u32(0x2164280 + 0x1240))}
  for _, i in ipairs(dev.slots) do
    local b = dev.addr(i)
    local max = ffxii.read_u32(b)
    if max > 0 and max < 100000 then
      out[#out + 1] = string.format("%2d %-8s hp %5d/%-5d status %08X  @%X", i, dev.names[i] or "?",
        ffxii.read_u32(b + 0x24), max, ffxii.read_u32(b + 0x40), b)
    end
  end
  return table.concat(out, "\n")
end

local function each(sel, fn)
  if sel == "all" then
    for _, i in ipairs(dev.slots) do if ffxii.read_u32(dev.addr(i)) > 0 then fn(i) end end
  else
    fn(tonumber(sel))
  end
end

function dev.hp(sel, v) each(sel, function(i) ffxii.write_u32(dev.addr(i) + 0x24, v) end) return dev.party() end
function dev.ko(sel)
  each(sel, function(i)
    ffxii.write_u32(dev.addr(i) + 0x24, 0)
    ffxii.write_u32(dev.addr(i) + 0x40, 1)
  end)
  return dev.party()
end
function dev.revive(sel, v)
  each(sel, function(i)
    local b = dev.addr(i)
    ffxii.write_u32(b + 0x40, 0)
    ffxii.write_u32(b + 0x24, v or ffxii.read_u32(b))
  end)
  return dev.party()
end

-- Counts calls of a lifted function (stays hooked for the process's life).
function dev.watch(va)
  if dev.calls[va] then return "already watched" end
  dev.calls[va] = 0
  local ok = ffxii.hook(va, function(cpu, original)
    dev.calls[va] += 1
    return original(cpu)
  end)
  return ok and "watching" or "refused (not a lifted function entry)"
end
function dev.counts()
  local out = {}
  for va, n in pairs(dev.calls) do out[#out + 1] = string.format("%X %d", va, n) end
  return table.concat(out, "\n")
end
return "prelude ok"
