//! The capture file: what one side (a recomp run or a retail run) looked like at chosen ticks.
use crate::regions::Region;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const FORMAT: &str = "gtx-parity-capture/1";

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub tick: u64,
    /// The game's own tick counter when taken; `tick` is relative to a base so runs align.
    pub abs: Option<u64>,
    /// Relative tick actually reached when `tick` (the wanted one) was snapshotted; a step can overshoot by a frame.
    pub actual: Option<u64>,
    /// Presented frame count when the snapshot was taken (recomp only).
    pub frame: Option<u64>,
    pub mem: BTreeMap<String, Vec<u8>>,
    /// Path of a PPM, relative to the capture file's folder.
    pub image: Option<String>,
    pub audio: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Capture {
    pub side: String,
    pub label: String,
    pub fps: Option<u32>,
    pub regions: Vec<Region>,
    pub snaps: Vec<Snapshot>,
}

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

pub fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return Err("odd hex length".into());
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string())).collect()
}

impl Capture {
    pub fn to_json(&self) -> Value {
        json!({"format": FORMAT, "side": self.side, "label": self.label, "fps": self.fps,
            "regions": self.regions.iter().map(|r| r.to_json()).collect::<Vec<_>>(),
            "snapshots": self.snaps.iter().map(|s| json!({"tick": s.tick, "abs": s.abs, "actual": s.actual, "frame": s.frame, "image": s.image, "audio": s.audio,
                "mem": s.mem.iter().map(|(k, v)| (k.clone(), Value::String(hex(v)))).collect::<serde_json::Map<_, _>>()})).collect::<Vec<_>>()})
    }
    pub fn from_json(v: &Value) -> Result<Capture, String> {
        if v["format"].as_str() != Some(FORMAT) {
            return Err(format!("not a {FORMAT} file"));
        }
        let mut c = Capture {
            side: v["side"].as_str().unwrap_or("").into(),
            label: v["label"].as_str().unwrap_or("").into(),
            fps: v["fps"].as_u64().map(|x| x as u32),
            ..Default::default()
        };
        for r in v["regions"].as_array().ok_or("no regions")? {
            c.regions.push(Region::from_json(r)?);
        }
        for s in v["snapshots"].as_array().ok_or("no snapshots")? {
            let mut sn = Snapshot { tick: s["tick"].as_u64().ok_or("snapshot without tick")?, frame: s["frame"].as_u64(), abs: s["abs"].as_u64(), actual: s["actual"].as_u64(), ..Default::default() };
            sn.image = s["image"].as_str().map(String::from);
            sn.audio = s["audio"].as_str().map(String::from);
            for (k, h) in s["mem"].as_object().ok_or("snapshot without mem")? {
                sn.mem.insert(k.clone(), unhex(h.as_str().unwrap_or(""))?);
            }
            c.snaps.push(sn);
        }
        c.snaps.sort_by_key(|s| s.tick);
        Ok(c)
    }
    pub fn load(path: &str) -> Result<Capture, String> {
        let t = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        Capture::from_json(&serde_json::from_str(&t).map_err(|e| format!("{path}: {e}"))?).map_err(|e| format!("{path}: {e}"))
    }
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        std::fs::write(path, serde_json::to_string_pretty(&self.to_json()).unwrap()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

// ---------------------------------------------------------------- retail peek logs

/// Result of reading a peek log: the capture plus how many groups were torn or incomplete.
pub struct Imported {
    pub capture: Capture,
    pub torn: usize,
    pub incomplete: usize,
}

/// Parses `peek <VA>: <hex>` lines (the proxy's `ffxii_pad.log` and the recomp's padqueue log
/// share this format; lines of one request are consecutive, 256 bytes each).
/// A group opens at a peek of the 4-byte tick counter at `tick_va` and closes at the next one;
/// the tick read at both ends must match, else the group is torn (the game ran on while the
/// monitor thread copied) and is dropped. Regions are cut out of the bytes the group peeked.
pub fn import_peeks(log: &str, tick_va: u64, regions: &[Region], side: &str, label: &str) -> Imported {
    let mut cap = Capture { side: side.into(), label: label.into(), regions: regions.to_vec(), ..Default::default() };
    let (mut torn, mut incomplete) = (0, 0);
    let mut open: Option<(u32, BTreeMap<u64, u8>)> = None;
    for line in log.lines() {
        let Some(i) = line.find("peek ") else { continue };
        let rest = &line[i + 5..];
        let Some((va, data)) = rest.split_once(':') else { continue };
        let Ok(va) = u64::from_str_radix(va.trim(), 16) else { continue };
        let Ok(bytes) = unhex(data.trim()) else { continue };
        if va == tick_va && bytes.len() >= 4 {
            let t = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            match open.take() {
                None => open = Some((t, BTreeMap::new())),
                Some((t0, map)) => {
                    if t0 != t {
                        torn += 1;
                    } else {
                        let mut sn = Snapshot { tick: t as u64, ..Default::default() };
                        let mut ok = true;
                        for r in regions {
                            if r.va == tick_va && r.len == 4 {
                                sn.mem.insert(r.name.clone(), bytes[..4].to_vec());
                                continue;
                            }
                            let v: Option<Vec<u8>> = (0..r.len as u64).map(|o| map.get(&(r.va + o)).copied()).collect();
                            match v {
                                Some(v) => {
                                    sn.mem.insert(r.name.clone(), v);
                                }
                                None => ok = false,
                            }
                        }
                        if ok {
                            cap.snaps.push(sn);
                        } else {
                            incomplete += 1;
                        }
                    }
                }
            }
        } else if let Some((_, map)) = open.as_mut() {
            for (k, b) in bytes.iter().enumerate() {
                map.insert(va + k as u64, *b);
            }
        }
    }
    if open.is_some() {
        incomplete += 1;
    }
    cap.snaps.sort_by_key(|s| s.tick);
    cap.snaps.dedup_by_key(|s| s.tick);
    Imported { capture: cap, torn, incomplete }
}

/// Lines for the proxy's `ffxii_pad.txt` that sample every region, bracketed by tick peeks,
/// starting at `t0` seconds and repeating `count` times every `period` seconds.
pub fn peek_script(regions: &[Region], tick_va: u64, t0: f64, period: f64, count: usize) -> String {
    let mut s = String::from("# generated by gtx parity retail-script; merge with the input script lines\n");
    for i in 0..count {
        let t = t0 + period * i as f64;
        s.push_str(&format!("{:.3} peek {:x} 4\n", t, tick_va));
        for (j, r) in regions.iter().filter(|r| r.va != tick_va).enumerate() {
            s.push_str(&format!("{:.3} peek {:x} {}\n", t + 0.001 * (j + 1) as f64, r.va, r.len));
        }
        s.push_str(&format!("{:.3} peek {:x} 4\n", t + 0.001 * (regions.len() + 1) as f64, tick_va));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_round_trip() {
        let mut c = Capture { side: "recomp".into(), label: "a".into(), fps: Some(60), ..Default::default() };
        c.regions.push(Region::new("kX", 0x100, 4));
        let mut s = Snapshot { tick: 5, ..Default::default() };
        s.mem.insert("kX".into(), vec![1, 2, 3, 4]);
        c.snaps.push(s);
        let d = Capture::from_json(&c.to_json()).unwrap();
        assert_eq!(d.snaps[0].mem["kX"], vec![1, 2, 3, 4]);
        assert_eq!(d.fps, Some(60));
    }
    #[test]
    fn peek_groups_and_torn() {
        let regs = vec![Region::new("kA", 0x1000, 4), Region::new("kT", 0x2000, 4)];
        let log = "x peek 2000: 0a000000\nx peek 1000: 01020304\nx peek 2000: 0a000000\n\
                   x peek 2000: 0b000000\nx peek 1000: 05060708\nx peek 2000: 0c000000\n\
                   x peek 2000: 0d000000\nx peek 2000: 0d000000\n";
        let im = import_peeks(log, 0x2000, &regs, "retail", "r");
        assert_eq!(im.capture.snaps.len(), 1);
        assert_eq!(im.capture.snaps[0].tick, 10);
        assert_eq!(im.capture.snaps[0].mem["kA"], vec![1, 2, 3, 4]);
        assert_eq!(im.torn, 1);
        assert_eq!(im.incomplete, 1); // the last group never peeked kA
    }
    #[test]
    fn script_has_brackets() {
        let s = peek_script(&[Region::new("kA", 0x1000, 8)], 0x2000, 10.0, 1.0, 2);
        assert_eq!(s.matches(" peek 2000 4").count(), 4);
    }
}
