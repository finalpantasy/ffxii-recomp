//! Balancer: global multipliers for enemies, rewards and prices.
//!
//! Enemy stats live in each area's `.ard` file (hundreds of them), so the balancer is a
//! runtime Luau mod: it scales the area's foe tables when the game loads them, and scales
//! the EXP and LP each kill gives. Shop prices are `*=` operation patches on battle_pack,
//! so they merge with other mods' price changes. The sliders are also `setting =` lines,
//! so the launcher's Mods tab and the in-game Mods menu can change them.

use serde_json::{json, Value};

/// (key, label, min, max, help). Values are percentages; 100 = unchanged.
pub const SLIDERS: [(&str, &str, u32, u32, &str); 5] = [
    ("enemy_hp", "Enemy HP", 10, 1000, "Max HP of enemies that appear after the change."),
    ("enemy_strength", "Enemy strength", 10, 1000, "Strength, Magick and Attack of enemies (their damage grows a bit faster than this)."),
    ("xp", "EXP", 0, 1000, "EXP from each defeated enemy (capped at 999,999 per kill)."),
    ("lp", "LP", 0, 1000, "LP from each defeated enemy (capped at 999 per kill)."),
    ("prices", "Shop prices", 10, 1000, "Buy price of gear and items in shops."),
];

pub fn sliders() -> impl Iterator<Item = &'static (&'static str, &'static str, u32, u32, &'static str)> {
    SLIDERS.iter()
}

/// Only the runtime sliders (prices are a data patch, not a script setting).
pub fn runtime_keys() -> [&'static str; 4] {
    ["enemy_hp", "enemy_strength", "xp", "lp"]
}

pub const SCRIPT: &str = r#"-- Balancer (made with ffxii-mod). Percentages come from this mod's settings.
local function pct(key)
  local v = tonumber(ffxii.mod.setting(key))
  if v == nil then return 1 end
  return v / 100
end

local HP, STR = pct('enemy_hp'), pct('enemy_strength')
local XP, LP = pct('xp'), pct('lp')
ffxii.mod.on_change(function()
  HP, STR, XP, LP = pct('enemy_hp'), pct('enemy_strength'), pct('xp'), pct('lp')
  dirty = true
end)

-- EXP (0x2F8BB0) and LP (0x2F90C0) of one kill, before the reward routine clamps them.
local function scale_ret(va, get, cap)
  ffxii.hook(va, function(cpu, original)
    original(cpu)
    local m = get()
    if m ~= 1 then
      local v = bit32.band(cpu.rax, 0xFFFFFFFF)
      cpu.rax = math.min(cap, math.floor(v * m + 0.5))
    end
  end)
end
scale_ret(0x2F8BB0, function() return XP end, 999999)
scale_ret(0x2F90C0, function() return LP end, 999)

-- Foe tables of the loaded area: st2e headers at these globals, records of 0x38 bytes.
-- The first is the base record (+0x20 max HP), the second the per-level increments.
local TABLES = {0x2EBF148, 0x2EBF140}
local FIELDS = {
  {0x20, 4, function() return HP end, 0x7FFFFFFF},
  {0x26, 1, function() return STR end, 255},
  {0x27, 1, function() return STR end, 255},
  {0x2B, 1, function() return STR end, 255},
}
local orig, wrote = {}, {}
dirty = false

local function rd(a, n) if n == 4 then return ffxii.read_u32(a) end return ffxii.read_u8(a) end
local function wr(a, n, v) if n == 4 then ffxii.write_u32(a, v) else ffxii.write_u8(a, v) end end

local function scan()
  for _, g in ipairs(TABLES) do
    local t = ffxii.read_u64(g)
    if t ~= 0 and ffxii.read_u32(t) == 0x65327473 then -- "st2e"
      local count, size, base = ffxii.read_u32(t + 4), ffxii.read_u32(t + 8), ffxii.read_u32(t + 0xC)
      if count < 4096 and size >= 0x38 then
        for i = 0, count - 1 do
          local r = base + i * size
          for _, f in ipairs(FIELDS) do
            local a = r + f[1]
            local v = rd(a, f[2])
            if wrote[a] ~= v then orig[a] = v end -- new or reloaded table
            if wrote[a] ~= v or dirty then
              local nv = math.min(f[4], math.max(f[1] == 0x20 and 1 or 0, math.floor(orig[a] * f[3]() + 0.5)))
              if nv ~= v then wr(a, f[2], nv) end
              wrote[a] = nv
            end
          end
        end
      end
    end
  end
  dirty = false
end

-- Actor init (0x23A570) reads the foe tables, so scale them just before it runs.
ffxii.hook(0x23A570, function(cpu, original)
  scan()
  return original(cpu)
end)
"#;

pub fn ini_lines(values: &Value) -> Vec<String> {
    sliders()
        .filter(|s| runtime_keys().contains(&s.0))
        .map(|(k, label, lo, hi, help)| {
            let d = values.get(*k).and_then(Value::as_u64).unwrap_or(100);
            format!("setting = {k} | {label} % | slider {lo} {hi} | {d} | {help}")
        })
        .collect()
}

pub fn describe() -> Value {
    Value::Array(sliders().map(|(k, l, lo, hi, h)| json!({"key": k, "label": l, "min": lo, "max": hi, "help": h})).collect())
}
