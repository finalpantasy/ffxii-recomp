-- trigger.lua: fire a map exit without walking to it (static RE, see reports/exit-triggers.md).
-- Usage: ffxii-dev --port N lua "EXIT_SLOT=3" ; ffxii-dev --port N lua -f trigger.lua ; then move the leader one
-- step (walkto px+1 pz). The floor-attribute override for slot 0 (every ordinary triangle) is rewritten so the
-- next floor update reports jump slot EXIT_SLOT; 0x25B600 then raises event 12 (mapjump) on the script object
-- registered with syscall 0x11e(EXIT_SLOT). Map load clears the mask (0x26E992 zeroes 0x209A3E0..0x209A660).
-- Slot per exit entry: agent-exittrig/slots.tsv (map, ebp entry, slot).
local S = EXIT_SLOT or 1
local SLOT0 = 0x209A5E0           -- override pair for jump slot 0: u32 mask, u32 value (0x232020)
local tbl = ffxii.read_u32(0x209A210 + 8 * S) + ffxii.read_u32(0x209A214 + 8 * S) * 0x100000000
ffxii.write_u32(SLOT0 + 4, bit32.lshift(S, 3))
ffxii.write_u32(SLOT0, 0x78)
return string.format("slot %d -> script object 0x%X; slot-0 floor now reports slot %d; move one step", S, tbl, S)
