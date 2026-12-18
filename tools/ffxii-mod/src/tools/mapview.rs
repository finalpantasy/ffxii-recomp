// Map viewer. Readable today: the chests of a map (position, spawn chance, items) from the EBP2 chest records.
// NPC, enemy and spawn-point placements are NOT decoded (analysis/level-editing-research.md) and field pickups
// have no reader in this tool yet, so the result lists them under "not_found".
use crate::chests::Chest;
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::path::Path;

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![(
        "map_view",
        "Everything placed on a map that can be read (chests) and an optional top-down PNG with numbered markers",
        json!({"type":"object","properties":{
            "map":{"type":"string","description":"map name; omit to list maps that have chests"},
            "png":{"type":"string","description":"write a top-down PNG to this path"},
            "size":{"type":"integer","description":"PNG side in pixels (default 512)"}}}),
    )]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    (op == "map_view").then(|| run(ctx, a))
}

const NOT_FOUND: &str = "NPC, enemy and spawn-point placements are not decoded; field pickups have no reader here yet";

fn run(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let all = crate::ops::load_chests(ctx)?;
    let Some(map) = a.get("map").and_then(Value::as_str) else {
        return Ok(json!({"maps": all.iter().map(|m| json!({"map": m.map, "chests": m.chests.len()})).collect::<Vec<_>>(), "not_found": NOT_FOUND}));
    };
    let mc = all.iter().find(|m| m.map.eq_ignore_ascii_case(map)).ok_or_else(|| format!("no chests in map '{map}' (nothing else is readable)"))?;
    let nm = ctx.game()?.namer();
    let chests: Vec<Value> = mc
        .chests
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut j = crate::chests::to_json(c, &nm);
            j["n"] = json!(i + 1);
            j
        })
        .collect();
    let mut out = json!({"map": mc.map, "found": ["chests"], "chests": chests, "not_found": NOT_FOUND, "units": "x and z are tenths of a world unit"});
    if let Some(p) = a.get("png").and_then(Value::as_str) {
        let size = a.get("size").and_then(Value::as_u64).unwrap_or(512).clamp(128, 4096) as u32;
        write_png(Path::new(p), size, size, &render(&mc.chests, size))?;
        out["png"] = json!(p);
        out["legend"] = json!("green: always spawns, yellow: random spawn, orange: mostly gil; numbers match 'n'");
    }
    Ok(out)
}

const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b001, 0b001],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

fn put(img: &mut [u8], size: u32, x: i64, y: i64, c: [u8; 3]) {
    if x >= 0 && y >= 0 && (x as u32) < size && (y as u32) < size {
        let i = ((y as u32 * size + x as u32) * 3) as usize;
        img[i..i + 3].copy_from_slice(&c);
    }
}

/// Top-down render: x to the right, z up, scaled to fit. RGB bytes, `size` x `size`.
pub fn render(chests: &[Chest], size: u32) -> Vec<u8> {
    let mut img = vec![24u8; (size * size * 3) as usize];
    let m = 24.0;
    let (mut x0, mut x1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for c in chests {
        x0 = x0.min(c.x as f64);
        x1 = x1.max(c.x as f64);
        z0 = z0.min(c.z as f64);
        z1 = z1.max(c.z as f64);
    }
    let span = (x1 - x0).max(z1 - z0).max(1.0);
    let k = (size as f64 - 2.0 * m) / span;
    for (i, c) in chests.iter().enumerate() {
        let px = (m + (c.x as f64 - x0) * k) as i64;
        let py = (size as f64 - m - (c.z as f64 - z0) * k) as i64;
        let col = if c.spawn >= 100 { [60, 200, 90] } else if c.gil_chance >= 50 { [230, 140, 40] } else { [230, 210, 60] };
        for dy in -3..=3 {
            for dx in -3..=3 {
                put(&mut img, size, px + dx, py + dy, col);
            }
        }
        for (di, ch) in (i + 1).to_string().bytes().enumerate() {
            for (r, row) in DIGITS[(ch - b'0') as usize].iter().enumerate() {
                for b in 0..3i64 {
                    if row >> (2 - b) & 1 == 1 {
                        put(&mut img, size, px + 6 + di as i64 * 4 + b, py - 3 + r as i64, [255, 255, 255]);
                    }
                }
            }
        }
    }
    img
}

pub fn write_png(path: &Path, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let f = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(rgb).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ch(x: i16, z: i16, spawn: u8) -> Chest {
        Chest { off: 0, slot: 0, x, z, flags: 0, opened: 0, spawn, gil_chance: 0, items: [0xFFFF; 2], armlet: [0xFFFF; 2], gil: [0; 2] }
    }
    #[test]
    fn renders_and_writes_png() {
        let v = vec![ch(-100, -50, 100), ch(300, 200, 40), ch(0, 0, 100)];
        let img = render(&v, 128);
        assert_eq!(img.len(), 128 * 128 * 3);
        assert!(img.chunks(3).any(|p| p == [60, 200, 90]) && img.chunks(3).any(|p| p == [230, 210, 60]));
        let p = std::env::temp_dir().join(format!("ffxii-mapview-{}.png", std::process::id()));
        write_png(&p, 128, 128, &img).unwrap();
        assert_eq!(&std::fs::read(&p).unwrap()[1..4], b"PNG");
        let _ = std::fs::remove_file(p);
    }
    #[test]
    fn real_map_when_archive_exists() {
        let mut ctx = Ctx::new(None, None);
        assert!(call(&mut ctx, "x", &json!({})).is_none());
        if !Path::new(&crate::game::vbf_path(None)).exists() {
            return;
        }
        let l = call(&mut ctx, "map_view", &json!({})).unwrap().unwrap();
        let name = l["maps"][0]["map"].as_str().unwrap().to_string();
        let r = call(&mut ctx, "map_view", &json!({"map": name})).unwrap().unwrap();
        assert!(!r["chests"].as_array().unwrap().is_empty());
        assert!(r["not_found"].as_str().unwrap().contains("NPC"));
    }
}
