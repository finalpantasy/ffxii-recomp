//! Field walking with position feedback. The left stick is camera-relative,
//! so `walkto` measures how the stick maps to ground motion (two short
//! pushes), steers with that 2x2 map, and keeps it current from each step
//! (Broyden update) so a turning camera does not throw it off.

use crate::{stick, Client};
use std::time::Instant;

/// Player x, y, z (y is up) from the dev port's `pos`.
pub fn pos(c: &mut Client) -> Result<[f64; 3], String> {
    let r = c.req("pos", None)?;
    let v: Vec<f64> = r.split_whitespace().take(3).filter_map(|t| t.parse().ok()).collect();
    if v.len() == 3 { Ok([v[0], v[1], v[2]]) } else { Err(format!("pos: {}", r.trim())) }
}

fn ground(a: [f64; 3], b: [f64; 3]) -> [f64; 2] {
    [b[0] - a[0], b[2] - a[2]]
}

fn len(v: [f64; 2]) -> f64 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

/// Pushes the stick (x, y) for `secs` and returns the ground displacement.
fn push(c: &mut Client, s: [f64; 2], secs: f64) -> Result<[f64; 2], String> {
    let a = pos(c)?;
    stick(c, s[0], s[1], secs)?;
    std::thread::sleep(std::time::Duration::from_millis(120));
    Ok(ground(a, pos(c)?))
}

/// Stick-to-ground-velocity map (columns: right, forward) from the measured
/// pushes. A push a wall blocked, or a right push running nearly parallel
/// to forward, is replaced by the other one turned 90 degrees (the camera's
/// right is forward turned clockwise seen from above, y up); the per-step
/// correction in `walkto` fixes the rest.
fn stick_map(fwd: [f64; 2], right: [f64; 2], secs: f64) -> [[f64; 2]; 2] {
    let ok = |v: [f64; 2]| len(v) >= 0.05;
    let cross = fwd[0] * right[1] - fwd[1] * right[0];
    let (f, r) = if ok(fwd) && ok(right) && cross.abs() >= 0.3 * len(fwd) * len(right) {
        (fwd, right)
    } else if ok(fwd) {
        (fwd, [-fwd[1], fwd[0]])
    } else {
        ([right[1], -right[0]], right)
    };
    [[r[0] / secs, f[0] / secs], [r[1] / secs, f[1] / secs]]
}

/// Walks to ground point (tx, tz). Stops within `tol` units, after
/// `max_secs` of wall time, or when stuck. Returns a one-line report.
pub fn walkto(c: &mut Client, tx: f64, tz: f64, tol: f64, max_secs: f64) -> Result<String, String> {
    const CAL: f64 = 0.4;
    let fwd = push(c, [0.0, 1.0], CAL)?;
    let right = push(c, [1.0, 0.0], CAL)?;
    if len(fwd) < 0.05 && len(right) < 0.05 {
        return Err("stick does not move the player (menu open, cutscene, or not in the field?)".into());
    }
    // m maps stick (sx, sy) to ground velocity: columns are right and fwd.
    let mut m = stick_map(fwd, right, CAL);
    let start = Instant::now();
    let (mut steps, mut stuck, mut side) = (0u32, 0u32, 1.0f64);
    loop {
        let p = pos(c)?;
        let w = [tx - p[0], tz - p[2]];
        let dist = len(w);
        if dist <= tol {
            return Ok(format!("reached {:.2} {:.2} {:.2} (off by {:.2}) in {steps} steps", p[0], p[1], p[2], dist));
        }
        if start.elapsed().as_secs_f64() > max_secs || stuck > 8 {
            let why = if stuck > 8 { "stuck" } else { "out of time" };
            return Ok(format!("{why} at {:.2} {:.2} {:.2}, {:.2} from target after {steps} steps", p[0], p[1], p[2], dist));
        }
        let det = m[0][0] * m[1][1] - m[0][1] * m[1][0];
        if det.abs() < 1e-9 {
            // Degenerate after many corrections: measure forward again.
            let f = push(c, [0.0, 1.0], CAL)?;
            m = stick_map(f, [0.0, 0.0], CAL);
            continue;
        }
        // s = m^-1 w, scaled so the larger axis is full deflection.
        let mut s = [(m[1][1] * w[0] - m[0][1] * w[1]) / det, (-m[1][0] * w[0] + m[0][0] * w[1]) / det];
        let big = s[0].abs().max(s[1].abs()).max(1e-9);
        s = [s[0] / big, s[1] / big];
        let pred = [m[0][0] * s[0] + m[0][1] * s[1], m[1][0] * s[0] + m[1][1] * s[1]];
        let secs = (dist / len(pred).max(1e-3)).clamp(0.12, 0.6);
        let d = push(c, s, secs)?;
        steps += 1;
        if len(d) < 0.15 * len(pred) * secs {
            // Blocked: step sideways (alternating) and try again.
            stuck += 1;
            side = -side;
            push(c, [-s[1] * side, s[0] * side], 0.35)?;
            continue;
        }
        stuck = 0;
        // Broyden: m += ((v - m s) s^T) / (s . s), v = observed velocity.
        let v = [d[0] / secs, d[1] / secs];
        let err = [v[0] - pred[0], v[1] - pred[1]];
        let ss = s[0] * s[0] + s[1] * s[1];
        for i in 0..2 {
            for j in 0..2 {
                m[i][j] += 0.5 * err[i] * s[j] / ss;
            }
        }
    }
}

/// The OR of the words the talk/menu flag function 0x2E0FA0 combines
/// (0x215F1C0..0x215F200), as hex: title 339F43 or 339F03 (c88), loading 139B43.
fn flags(c: &mut Client) -> Result<String, String> {
    let r = c.lua("local f = 0 for a = 0x215F1C0, 0x215F200, 4 do f = bit32.bor(f, ffxii.read_u32(a)) end return string.format('%X', f)")?;
    Ok(r.trim().to_string())
}

fn wait_flags(c: &mut Client, want: impl Fn(&str) -> bool, secs: u64) -> Result<String, String> {
    let t = Instant::now();
    loop {
        let f = flags(c)?;
        if want(&f) {
            return Ok(f);
        }
        if t.elapsed().as_secs() > secs {
            return Err(format!("timed out after {secs} s (flags {f})"));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// Luau for the warp hook: 0x233C10 runs as a map loads; before it runs,
/// the save block's map id (+0x1244) and entrance (+0x1240) are replaced
/// by WARP once, then WARP clears so later zone changes are untouched.
const WARP_HOOK: &str = r#"
if not WARPED then
  WARPED = ffxii.hook(0x233C10, function(cpu, original)
    if WARP then
      local B = 0x2164280
      ffxii.log(string.format("warp: map %x ent %d -> %x %d", ffxii.read_u32(B + 0x1244), ffxii.read_u32(B + 0x1240), WARP[1], WARP[2]))
      ffxii.write_u32(B + 0x1244, WARP[1]); ffxii.write_u32(B + 0x1240, WARP[2])
      WARP = nil
    end
    original(cpu)
  end)
end
return WARPED
"#;

fn lua(c: &mut Client, src: &str) -> Result<String, String> {
    c.lua(src)
}

fn tap(c: &mut Client, bits: u16) -> Result<String, String> {
    c.req(&format!("tap {bits:x} 3 4"), None)
}

/// Luau for the fast warp: the field tick 0x248030 calls the game's own
/// map-change request 0x314440(map, entrance, 10, 1) (what the map script's
/// change-map opcode calls, from 0x28027C, 0x31A0F1, 0x3318E5) on the game
/// thread when FW is set. FWR gets "ret 0" when the request is taken and
/// "ret 1" when it is refused (a load already running).
const FAST_HOOK: &str = r#"
if not FWH then
  FWR = "idle"
  FWH = ffxii.hook(0x248030, function(cpu, original)
    if FW then
      local a = FW; FW = nil
      local ok, r = pcall(ffxii.call, cpu, 0x314440, a[1], a[2], 10, 1)
      FWR = ok and ("ret " .. tostring(r)) or ("error " .. tostring(r))
    end
    original(cpu)
  end)
end
return FWH
"#;

/// Changes map from the field through the game's own map-change request:
/// no title round trip, the party, items and story stay as they are in
/// memory (c292: 5-23 s per map against 28-110 s for the reload warp).
pub fn warp_fast(c: &mut Client, map: u32, ent: u32) -> Result<String, String> {
    lua(c, FAST_HOOK)?;
    lua(c, &format!("FWR = 'pending'; FW = {{0x{map:X}, {ent}}}; return true"))?;
    let t = Instant::now();
    loop {
        if t.elapsed().as_secs() > 150 {
            return Err(format!("warp: map 0x{map:X} not reached after 150 s (flags {})", flags(c)?));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
        let s = lua(c, "return string.format('%X %s', ffxii.read_u32(0x2164280 + 0x1244), FWR)")?;
        let mut it = s.split_whitespace();
        let now = it.next().unwrap_or("");
        let res: Vec<&str> = it.collect();
        match res.join(" ").as_str() {
            "pending" => continue,
            "ret 0" => {}
            // Refused while the last load or an arrival script still runs
            // (c488: a request 1 s after landing on 0x31D): ask again.
            "ret 1" if t.elapsed().as_secs() < 40 => {
                std::thread::sleep(std::time::Duration::from_secs(1));
                lua(c, &format!("FWR = 'pending'; FW = {{0x{map:X}, {ent}}}; return true"))?;
                continue;
            }
            r => return Err(format!("warp: the game refused the map change ({r}); wait for the current load to end")),
        }
        if now != format!("{map:X}") {
            continue;
        }
        let f = flags(c)?;
        if f != "400" && f != "0" && f != "41" {
            continue;
        }
        if let Ok(p) = pos(c) {
            if p[0] != 0.0 || p[2] != 0.0 {
                return Ok(format!(
                    "warped to map 0x{map:X} entrance {ent} in {:.1} s: player {:.2} {:.2} {:.2}\n",
                    t.elapsed().as_secs_f64(), p[0], p[1], p[2]
                ));
            }
        }
    }
}

/// Arms the warp for the next map load. With `reload`, also goes through
/// Exit to Title (pause menu) and loads the first save slot entry, so the
/// warp happens now; the save the game reloads decides party and items.
pub fn warp(c: &mut Client, map: u32, ent: u32, reload: bool) -> Result<String, String> {
    lua(c, WARP_HOOK)?;
    lua(c, &format!("WARP = {{0x{map:X}, {ent}}}; return true"))?;
    if !reload {
        return Ok(format!("warp to map 0x{map:X} entrance {ent} armed for the next map load\n"));
    }
    // The pause menu only opens in the field: wait for a player position.
    let t = Instant::now();
    while pos(c).is_err() {
        if t.elapsed().as_secs() > 90 {
            return Err("warp: not in the field after 90 s (warp is armed for the next map load)".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    // Pad Start opens the pause menu; a wall-time Escape press can be dropped.
    tap(c, 0x10)?;
    std::thread::sleep(std::time::Duration::from_secs(2));
    tap(c, 0x4000)?; // X: Exit to Title Menu (the pause menu takes no key for it)
    std::thread::sleep(std::time::Duration::from_secs(2));
    tap(c, 0x1)?; // dpup: Yes
    tap(c, 0x2000)?; // B: confirm
    wait_flags(c, is_title, 120)?;
    std::thread::sleep(std::time::Duration::from_secs(3));
    // B for Continue, newest slot and Yes, then again for any "Load
    // complete." box: keep tapping while the flags still read title. The
    // flags stay 339F43 until that box is closed (c84 stalled there).
    let t = Instant::now();
    while is_title(&flags(c)?) {
        if t.elapsed().as_secs() > 120 {
            return Err("warp: still on the title or load screen after 120 s".into());
        }
        tap(c, 0x2000)?;
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    wait_flags(c, |f| !is_title(f) && f != "139B43", 180)?;
    std::thread::sleep(std::time::Duration::from_secs(8));
    // The field is up once the talk search reports a position (it reads
    // 0 0 0 for a moment while the player is placed).
    let t = Instant::now();
    while pos(c).map_or(true, |p| p[0] == 0.0 && p[2] == 0.0) && t.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let p = pos(c)?;
    let now = lua(c, "return string.format('%X %s', ffxii.read_u32(0x2164280 + 0x1244), tostring(WARP == nil))")?;
    if now.trim() != format!("{map:X} true") {
        return Err(format!("warp: the load did not go to 0x{map:X} (map, hook fired: {}); player {:.2} {:.2} {:.2}", now.trim(), p[0], p[1], p[2]));
    }
    Ok(format!("warped to map 0x{map:X} entrance {ent}: player {:.2} {:.2} {:.2}\n", p[0], p[1], p[2]))
}

fn hexf(v: [f32; 3]) -> String {
    v.iter().flat_map(|f| f.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
}

/// Teleports the player to (x, z). The position `pos` reads is a per-frame
/// copy; the records the game moves the player from sit in
/// 0x2000000..0x3000000 (one per party member, stride 0x130, e.g.
/// 0x2B4E4F0), found by value each hop: every 4-aligned copy of the
/// player's current x y z there (and the copy itself) is overwritten with
/// the game paused. The game also tracks the navigation cell the player is
/// in and follows a position change only between neighbouring cells, so
/// one long jump leaves the stick dead; hops of at most `HOP` units with
/// two frames each let it follow (and set y from the ground). A wall
/// between hops can still strand the player: `tp` back, or warp.
pub fn tp(c: &mut Client, x: f64, z: f64, y: Option<f64>) -> Result<String, String> {
    const HOP: f64 = 1.5;
    let frames: u32 = std::env::var("FFXII_TP_FRAMES").ok().and_then(|s| s.parse().ok()).unwrap_or(2);
    let r = c.req("pos", None)?;
    let va = r.split('@').nth(1).map(str::trim).ok_or_else(|| format!("pos: {}", r.trim()))?.to_string();
    let start = pos(c)?;
    let dist = ((x - start[0]).powi(2) + (z - start[2]).powi(2)).sqrt();
    let n = ((dist / HOP).ceil() as usize).max(1);
    c.req("pause", None)?;
    let res = (|| -> Result<usize, String> {
        let mut recs = 0;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let p = pos(c)?;
            let cur = c.req(&format!("read {va} 12"), None)?.trim().to_string();
            let hits = c.req(&format!("find 2000000 3000000 {cur} 4"), None)?;
            let hits: Vec<&str> = hits.lines().filter(|l| !l.is_empty() && *l != "no hits").collect();
            if hits.is_empty() {
                return Err(format!("no position record found in 0x2000000..0x3000000 (hop {i} of {n})"));
            }
            recs = hits.len();
            let hy = if i == n { y.unwrap_or(p[1]) } else { p[1] };
            let to = hexf([(start[0] + (x - start[0]) * t) as f32, hy as f32, (start[2] + (z - start[2]) * t) as f32]);
            for h in hits.iter().copied().chain(std::iter::once(va.as_str())) {
                c.req(&format!("write {h} {to}"), None)?;
            }
            c.req(&format!("step {frames}"), None)?;
        }
        Ok(recs)
    })();
    c.req("resume", None)?;
    let recs = res?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    let p = pos(c)?;
    let off = ((p[0] - x).powi(2) + (p[2] - z).powi(2)).sqrt();
    Ok(format!("{} {:.2} {:.2} {:.2} in {n} hops ({recs} records)\n", if off < 0.5 { "at" } else { "stopped short; now" }, p[0], p[1], p[2]))
}

/// The title screen's flag word: 339F43, or 339F03 (seen in c88, cause
/// not known).
fn is_title(f: &str) -> bool {
    f == "339F43" || f == "339F03"
}

/// Talk id the game would answer B with right now (`npcs` first line, last field).
fn talk_target(c: &mut Client) -> Result<u32, String> {
    let r = c.req("npcs", None)?;
    let t = r.lines().next().and_then(|l| l.split_whitespace().last()).unwrap_or("0");
    u32::from_str_radix(t, 16).map_err(|e| format!("npcs: {e}: {}", r.trim()))
}

/// Talk point of object `id` from the talk-search groups: [x, z, offset x, offset z].
/// Same walk as `dev.talkables`; the offset (+0x40/+0x48 of the transform when its
/// byte +0x107 bit 0 is set) points to the customer side of a counter.
fn talk_point(c: &mut Client, id: u32) -> Result<[f64; 4], String> {
    let r = c.lua(&format!(r#"
for g = 0, 3 do
  local p = ffxii.read_u64(0x2098E10 + g * 0x288 + 8)
  if p ~= 0 then
    for i = 0, math.min(ffxii.read_u32(p), 512) - 1 do
      local o = ffxii.read_u64(p + 8 + 8 * i)
      if o ~= 0 and bit32.bor(ffxii.read_u16(o), bit32.lshift(bit32.bor(bit32.lshift(bit32.band(ffxii.read_u16(o + 0x16), 0x7FF), 4), bit32.band(ffxii.read_u8(o + 0x15), 0xF)), 16)) == {id} then
        local q = ffxii.read_u64(o + 0xB8)
        if q == 0 then return "unplaced" end
        local ox, oz = 0, 0
        if bit32.band(ffxii.read_u8(q + 0x107), 1) ~= 0 then ox, oz = ffxii.read_f32(q + 0x40), ffxii.read_f32(q + 0x48) end
        return string.format("%f %f %f %f", ffxii.read_f32(q), ffxii.read_f32(q + 8), ox, oz)
      end
    end
  end
end
return "none""#))?;
    let v: Vec<f64> = r.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    if v.len() != 4 {
        return Err(format!("talk {id:X}: {}", if r.trim() == "none" { "no such talk object on this map" } else { r.trim() }));
    }
    if v[0] == 0.0 && v[1] == 0.0 {
        return Err(format!("talk {id:X}: unplaced (transform at 0,0,0)"));
    }
    Ok([v[0] + v[2], v[1] + v[3], v[2], v[3]])
}

/// Stands beside talk object `id` and turns until it is the talk target.
/// Counters (non-zero talk offset) are approached from the offset side, the
/// customer side; other objects from the player's side, then +x, -x, +z, -z.
/// With `open`, presses B, saves `shot` if given, then closes the dialog: A
/// (cancel) first, B only when A changed nothing, until the flag word is back to
/// its value before the talk. A blind B would accept a fare or a shop quantity.
pub fn talk(c: &mut Client, id: u32, open: bool, shot: Option<&std::path::Path>) -> Result<String, String> {
    // Objects spawn a few seconds after a map loads (Archades counters, c108): wait
    // up to 10 s for an unplaced target before giving up.
    let mut tries = 0;
    let [tx, tz, ox, oz] = loop {
        match talk_point(c, id) {
            Err(e) if e.contains("unplaced") && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            r => break r?,
        }
    };
    let p = pos(c)?;
    let sides: Vec<[f64; 2]> = if ox != 0.0 || oz != 0.0 {
        vec![[ox, oz]]
    } else {
        vec![[p[0] - tx, p[2] - tz], [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]]
    };
    const FACE: [[f64; 2]; 9] = [[1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [-1.0, 1.0], [-1.0, 0.0], [-1.0, -1.0], [0.0, -1.0], [1.0, -1.0], [1.0, 0.0]];
    // Counters without a talk offset (wide desks) can need more than 1 unit: try
    // 1.0, then 1.8 and 2.6 from every side; a side the tp cannot reach is skipped.
    let mut from = None;
    'outer: for (dist, s) in [1.0, 1.8, 2.6].into_iter().flat_map(|d| sides.iter().map(move |s| (d, *s))) {
        let l = len(s);
        let (dx, dz) = if l < 0.01 { (1.0, 0.0) } else { (s[0] / l, s[1] / l) };
        let (sx, sz) = (tx + dx * dist, tz + dz * dist);
        if tp(c, sx, sz, None).is_err() {
            continue;
        }
        for f in FACE {
            if talk_target(c)? == id {
                from = Some((sx, sz));
                break 'outer;
            }
            stick(c, f[0], f[1], 0.08)?;
            std::thread::sleep(std::time::Duration::from_millis(350));
        }
    }
    let Some((sx, sz)) = from else {
        return Err(format!("talk {id:X}: talk point {tx:.2} {tz:.2}, not the talk target from any side"));
    };
    let mut out = format!("{id:X} talk point {tx:.2} {tz:.2}, target from {sx:.2} {sz:.2}");
    if !open {
        return Ok(out + "\n");
    }
    let f0 = flags(c)?;
    tap(c, 0x2000)?;
    std::thread::sleep(std::time::Duration::from_millis(2500));
    // A failed shot still closes the dialog: an open one blocks the next tp.
    let mut shot_err = None;
    if let Some(p) = shot {
        match crate::shot(c, p, 2) {
            Ok(_) => out += &format!(", shot {}", p.display()),
            Err(e) => shot_err = Some(e),
        }
    }
    for _ in 0..30 {
        let f = flags(c)?;
        if f == f0 {
            return match shot_err {
                Some(e) => Err(format!("{out}, closed; shot failed: {e}")),
                None => Ok(out + ", closed\n"),
            };
        }
        tap(c, 0x1000)?;
        std::thread::sleep(std::time::Duration::from_millis(1000));
        if flags(c)? == f {
            tap(c, 0x2000)?;
            std::thread::sleep(std::time::Duration::from_millis(1200));
        }
    }
    Err(format!("{out}, still open (flags {}){}", flags(c)?, shot_err.map(|e| format!("; shot failed: {e}")).unwrap_or_default()))
}

/// In the field with control: field flags and a placed player.
pub fn in_field(c: &mut Client) -> bool {
    matches!(flags(c).as_deref(), Ok("400") | Ok("0")) && pos(c).is_ok()
}

/// A placed player (field or a field battle, flags 41): the field tick runs,
/// so the fast map change can be asked for.
fn placed(c: &mut Client) -> bool {
    pos(c).map_or(false, |p| p[0] != 0.0 || p[2] != 0.0)
}

/// `warp` for the CLI and MCP: `armed` only arms the reload hook, `slow`
/// forces the title reload; otherwise the fast field map change when the
/// player is in the field, and the reload from anywhere else.
pub fn warp_any(c: &mut Client, map: u32, ent: u32, armed: bool, slow: bool) -> Result<String, String> {
    if armed {
        warp(c, map, ent, false)
    } else if !slow && placed(c) {
        match warp_fast(c, map, ent) {
            Err(e) if e.contains("refused") && in_field(c) => warp(c, map, ent, true),
            r => r,
        }
    } else {
        warp(c, map, ent, true)
    }
}
