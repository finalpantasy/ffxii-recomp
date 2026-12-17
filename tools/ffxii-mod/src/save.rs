// Save files: decode (RC4 over one zlib stream, codec shared with tools/ffxii-story), read the character
// table, gambit sets and owned lists, write gambit sets back, and encode. Writing always copies the original
// file to a timestamped backup first. Layout: analysis/formats/save.md and analysis/formats/gambits.md.
use crate::codec;
use std::path::{Path, PathBuf};

/// The image of the current layout (saves 000-010 and 180-199 of the Steam set).
pub const IMAGE_LEN: usize = 353_936;
pub const REC: usize = 0x1C8;
pub const NCHAR: usize = 40;
/// The two copies of the character table (the second is the one the game runs from after a load).
pub const TABLES: [usize; 2] = [0x2200, 0x4E68C];
pub const SETS: usize = 0x5B10;
pub const SET_LEN: usize = 0x34;
pub const ACTIVE: usize = 0x7370;
pub const OWNED_GAMBITS: usize = 0xBEE4;
pub const OWNED_TECHNICKS: usize = 0xC0E4;
pub const OWNED_MAGICKS: usize = 0xC114;
pub const INVENTORY: usize = 0x6948;
/// The live inventory copy (VA 0x21B7054) the game reads; INVENTORY is the save copy (VA 0x216ABC8).
pub const INVENTORY_LIVE: usize = 0x52DD4;
pub const GIL: usize = 0x08;
pub const PARTY_NAMES: [&str; 6] = ["Vaan", "Ashe", "Fran", "Balthier", "Basch", "Penelo"];

pub struct SaveFile {
    pub path: PathBuf,
    pub image: Vec<u8>,
    pub rotation: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Slot {
    pub cond: u16,
    pub action: u16,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct GambitSet {
    pub slots: [Slot; 12],
    pub count: u8,
}

impl SaveFile {
    pub fn open(path: &Path) -> Result<SaveFile, String> {
        let blob = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let s = codec::decode(&blob)?;
        if s.image.len() != IMAGE_LEN {
            return Err(format!(
                "{}: this save uses an older layout ({} bytes); load it in the game and save again to convert it",
                path.display(),
                s.image.len()
            ));
        }
        Ok(SaveFile { path: path.to_path_buf(), image: s.image, rotation: s.rotation })
    }

    pub fn u8(&self, o: usize) -> u8 {
        self.image[o]
    }
    pub fn u16(&self, o: usize) -> u16 {
        u16::from_le_bytes([self.image[o], self.image[o + 1]])
    }
    pub fn u32(&self, o: usize) -> u32 {
        u32::from_le_bytes(self.image[o..o + 4].try_into().unwrap())
    }
    pub fn put16(&mut self, o: usize, v: u16) {
        self.image[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    pub fn put32(&mut self, o: usize, v: u32) {
        self.image[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn inv_index(id: u16) -> Option<usize> {
        match id >> 12 {
            0 if id < 0x40 => Some(id as usize),
            1 => Some((id - 0x1000) as usize + 0x40),
            2 => Some((id - 0x2000) as usize + 0x1E4),
            _ => None,
        }
    }
    /// Move the equipped count (high 6 bits of the inventory word) of a gear id by `d`.
    pub fn add_equipped(&mut self, id: u16, d: i32) {
        let Some(i) = Self::inv_index(id) else { return };
        if id == 0xFFFF {
            return;
        }
        for base in [INVENTORY, INVENTORY_LIVE] {
            let o = base + 2 * i;
            if o + 2 > self.image.len() {
                continue;
            }
            let w = self.u16(o);
            let n = ((w >> 10) as i32 + d).clamp(0, 63) as u16;
            self.put16(o, (w & 0x3FF) | (n << 10));
        }
    }
    /// Equipped count of a gear id.
    pub fn equipped(&self, id: u16) -> u16 {
        Self::inv_index(id).map(|i| self.u16(INVENTORY_LIVE + 2 * i) >> 10).unwrap_or(0)
    }

    /// Record start in the live table (fields as in save.md: +0x58 equipment, +0x1CA level ...).
    pub fn rec(&self, c: usize) -> usize {
        TABLES[1] + c * REC
    }
    pub fn level(&self, c: usize) -> u8 {
        self.u8(self.rec(c) + 0x1CA)
    }
    pub fn gil(&self) -> u32 {
        self.u32(GIL)
    }
    /// Party slots: 9 u16 character indexes at live base + 0x5A48 (active first, 0xFFFF empty).
    pub fn party(&self) -> Vec<usize> {
        (0..9).map(|i| self.u16(TABLES[1] + 0x5A48 + 2 * i)).filter(|&v| v != 0xFFFF).map(|v| v as usize).collect()
    }
    pub fn active_set(&self, c: usize) -> usize {
        (self.u32(TABLES[1] + ACTIVE + 4 * c) as usize).min(2)
    }
    /// License bit n (save.md: 46 bytes at record +0x19C).
    pub fn has_license(&self, c: usize, n: usize) -> bool {
        n < 368 && self.u8(self.rec(c) + 0x19C + n / 8) & (1 << (n % 8)) != 0
    }
    pub fn gambit_set(&self, c: usize, s: usize) -> GambitSet {
        let b = TABLES[1] + SETS + (c * 3 + s) * SET_LEN;
        let mask = self.u16(b + 0x30);
        let mut g = GambitSet { count: self.u8(b + 0x32), ..Default::default() };
        for i in 0..12 {
            g.slots[i] = Slot { cond: self.u16(b + 4 * i), action: self.u16(b + 4 * i + 2), on: mask & (1 << i) != 0 };
        }
        g
    }
    /// Slots the character's licenses unlock (record +0xC2).
    pub fn slot_count(&self, c: usize) -> usize {
        (self.u8(self.rec(c) + 0xC2) as usize).min(12)
    }

    /// Write one set into every copy the game keeps: both tables' set blocks and, for the active set, the
    /// slots in both character records.
    pub fn set_gambit_set(&mut self, c: usize, s: usize, g: &GambitSet) {
        let mut mask = 0u16;
        for (i, sl) in g.slots.iter().enumerate() {
            if sl.on && sl.cond != 0xFFFF && sl.action != 0xFFFF {
                mask |= 1 << i;
            }
        }
        let active = self.active_set(c);
        for t in TABLES {
            let b = t + SETS + (c * 3 + s) * SET_LEN;
            for (i, sl) in g.slots.iter().enumerate() {
                self.put16(b + 4 * i, sl.cond);
                self.put16(b + 4 * i + 2, sl.action);
            }
            self.put16(b + 0x30, mask);
            if s == active {
                let r = t + c * REC;
                for (i, sl) in g.slots.iter().enumerate() {
                    self.put16(r + 0x90 + 4 * i, sl.cond);
                    self.put16(r + 0x90 + 4 * i + 2, sl.action);
                }
                self.put16(r + 0xC0, mask);
            }
        }
    }

    pub fn id_list(&self, at: usize, max: usize) -> Vec<u16> {
        (0..max).map(|i| self.u16(at + 2 * i)).take_while(|&v| v != 0xFFFF).collect()
    }
    /// Count owned of an item/gear/loot id (low 10 bits of the inventory word).
    pub fn owned(&self, id: u16) -> u16 {
        let idx = match id >> 12 {
            0 if id < 0x40 => id as usize,
            1 => (id - 0x1000) as usize + 0x40,
            2 => (id - 0x2000) as usize + 0x1E4,
            _ => return 0,
        };
        let o = INVENTORY_LIVE + 2 * idx;
        if o + 2 > self.image.len() {
            return 0;
        }
        self.u16(o) & 0x3FF
    }

    /// Copy the original file to `<name>.<yyyymmdd-hhmmss>.bak` beside it, then write the edited save.
    pub fn write(&mut self) -> Result<PathBuf, String> {
        codec::repair_crc(&mut self.image)?;
        let blob = codec::encode(&self.image, self.rotation)?;
        let backup = backup_path(&self.path);
        std::fs::copy(&self.path, &backup).map_err(|e| format!("backup {}: {e}", backup.display()))?;
        let tmp = self.path.with_extension("ffxii-mod-tmp");
        std::fs::write(&tmp, &blob).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &self.path).map_err(|e| format!("{}: {e}", self.path.display()))?;
        Ok(backup)
    }
}

pub fn backup_path(p: &Path) -> PathBuf {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (y, mo, d, h, mi, s) = civil(secs);
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut out = p.with_file_name(format!("{name}.{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.bak"));
    let mut n = 1;
    while out.exists() {
        out = p.with_file_name(format!("{name}.{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}-{n}.bak"));
        n += 1;
    }
    out
}

/// UTC civil time from Unix seconds (Howard Hinnant's days-from-civil inverse).
fn civil(t: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = t.div_euclid(86_400);
    let sod = t.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y, m, d, (sod / 3600) as u32, (sod / 60 % 60) as u32, (sod % 60) as u32)
}

/// The game's save folder: `Documents/My Games/FINAL FANTASY XII THE ZODIAC AGE/<id>/`.
pub fn save_dirs() -> Vec<PathBuf> {
    let mut out = vec![];
    let docs = std::env::var("USERPROFILE").map(|h| PathBuf::from(h).join("Documents"));
    if let Ok(d) = docs {
        let root = d.join("My Games").join("FINAL FANTASY XII THE ZODIAC AGE");
        if let Ok(rd) = std::fs::read_dir(&root) {
            for e in rd.flatten() {
                if e.path().is_dir() {
                    out.push(e.path());
                }
            }
        }
    }
    out
}

pub fn list_saves(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    n.starts_with("FFXII_") && n.len() == 9 && n[6..].chars().all(|c| c.is_ascii_digit())
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}
