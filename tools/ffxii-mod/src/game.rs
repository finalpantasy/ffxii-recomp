// Read-only access to the player's own game data: the VBF archive and the tables the toolkit edits.
use crate::textfmt;
use crate::vbf::Vbf;
use std::collections::HashMap;

pub const DEFAULT_VBF: &str = "E:/SteamLibrary/steamapps/common/FINAL FANTASY XII THE ZODIAC AGE/FFXII_TZA.vbf";
pub const PACK_DIR: &str = "ps2data/image/ff12/test_battle";
pub const SHOP_PATH: &str = "ps2data/image/ff12/test_battle/in/binaryfile/shop_data.bin";
/// battle_pack.bin section holding the shop stock tree.
pub const SHOP_SECTION: usize = 39;
/// Language folders the game may read battle_pack.bin from; patches go to every one present in the archive.
pub const LANGS: &[&str] = &["us", "in", "de", "es", "fr", "it", "ja", "kr", "ch", "cn"];

pub struct Game {
    pub vbf: Vbf,
    names_cache: Option<HashMap<u16, String>>,
}

/// Locate the archive: --vbf, then FFXII_VBF, then FFXII_GAME_DIR/FFXII_TZA.vbf, then the default Steam path.
pub fn vbf_path(arg: Option<&str>) -> String {
    if let Some(a) = arg {
        return a.to_string();
    }
    if let Ok(v) = std::env::var("FFXII_VBF") {
        return v;
    }
    if let Ok(d) = std::env::var("FFXII_GAME_DIR") {
        return format!("{}/FFXII_TZA.vbf", d.trim_end_matches(['/', '\\']));
    }
    DEFAULT_VBF.to_string()
}

impl Game {
    pub fn open(path: &str) -> Result<Game, String> {
        Ok(Game { vbf: Vbf::open(path).map_err(|e| format!("{e} (pass --vbf <FFXII_TZA.vbf> or set FFXII_VBF)"))?, names_cache: None })
    }

    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        self.vbf.read(path)
    }

    pub fn pack_path(lang: &str) -> String {
        format!("{PACK_DIR}/{lang}/binaryfile/battle_pack.bin")
    }

    /// Languages whose battle_pack.bin is in the archive (us first).
    pub fn pack_langs(&self) -> Vec<&'static str> {
        LANGS.iter().copied().filter(|l| self.vbf.has(&Self::pack_path(l))).collect()
    }

    /// Shop stock tree the game reads: battle_pack.bin section 39. (test_battle/in/shop_data.bin is an
    /// identical copy the game never opens.)
    pub fn shop_data(&mut self) -> Result<Vec<u8>, String> {
        let sec = self.pack()?.get(SHOP_SECTION).cloned().ok_or("battle_pack.bin has no shop section")?;
        // The pack pads sections; the tree ends where its rebuild ends.
        let len = crate::shops::build(&crate::shops::parse(&sec)?).len();
        if len > sec.len() || sec[len..].iter().any(|&b| b != 0) {
            return Err("battle_pack.bin section 39 is not a shop tree".into());
        }
        Ok(sec[..len].to_vec())
    }

    pub fn pack(&mut self) -> Result<Vec<Vec<u8>>, String> {
        let d = self.read(&Self::pack_path("us"))?;
        textfmt::pack_sections(&d).ok_or_else(|| "battle_pack.bin: not a pack".into())
    }

    /// Item id -> English name (items, gear, loot, magicks); ids without a known name are absent.
    pub fn names(&mut self) -> Result<&HashMap<u16, String>, String> {
        if self.names_cache.is_none() {
            let secs = self.pack()?;
            let words = textfmt::words_read(&secs[61]);
            let word = |t: usize, i: usize| -> Option<String> {
                let e = words.get(t)?.get(i)?;
                let body = e.get(2..)?;
                let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
                let s = textfmt::decode_text(&body[..end]);
                (!s.trim().is_empty()).then_some(s)
            };
            let mut m = HashMap::new();
            // Consumables: section 18 record +8 is the index into word sub-table 0.
            let s18 = &secs[18];
            if let Some((start, count, size)) = st2e(s18) {
                for i in 0..count.min(0x40) {
                    let r = start + i * size;
                    let idx = u16::from_le_bytes([s18[r + 8], s18[r + 9]]) as usize;
                    if let Some(n) = word(0, idx) {
                        m.insert(i as u16, n);
                    }
                }
            }
            for i in 0..0x52usize {
                if let Some(n) = word(0, i) {
                    m.insert(0x3000 + i as u16, n);
                }
            }
            if let Some(gear) = words.get(1) {
                for i in 0..gear.len() {
                    if let Some(n) = word(1, i) {
                        m.insert(0x1000 + i as u16, n);
                    }
                }
            }
            if let Some(loot) = words.get(11) {
                for i in 0..loot.len() {
                    if let Some(n) = word(11, i) {
                        m.insert(0x2000 + i as u16, n);
                    }
                }
            }
            // Technicks: 0x4000+n is action-name index 0x9E+n.
            for n in 0..0x18usize {
                if let Some(s) = word(0, 0x9E + n) {
                    m.insert(0x4000 + n as u16, s);
                }
            }
            // Gambits: section 7 record i, name index u16 at +0x14 minus 0x3000 into word table 6.
            let s7 = &secs[7];
            if let Some((start, count, size)) = st2e(s7) {
                for i in 0..count {
                    let r = start + i * size;
                    let idx = u16::from_le_bytes([s7[r + 0x14], s7[r + 0x15]]) as usize;
                    if let Some(s) = idx.checked_sub(0x3000).and_then(|k| word(6, k)) {
                        m.insert(0x6000 + i as u16, s);
                    }
                }
            }
            self.names_cache = Some(m);
        }
        Ok(self.names_cache.as_ref().unwrap())
    }

    pub fn name(&mut self, id: u16) -> String {
        if id == 0xFFFF {
            return "(empty)".into();
        }
        match self.names().ok().and_then(|m| m.get(&id).cloned()) {
            Some(n) => n,
            None => format!("{} {id:04X}", kind_name(id)),
        }
    }

    /// Resolve "0x1001", "1001" (hex), or a name (case-insensitive, exact first, then unique prefix).
    pub fn resolve(&mut self, s: &str) -> Result<u16, String> {
        let t = s.trim();
        let hex = t.trim_start_matches("0x").trim_start_matches("0X");
        if !hex.is_empty() && hex.len() <= 4 && hex.chars().all(|c| c.is_ascii_hexdigit()) && (t.starts_with("0x") || t.len() == 4) {
            return u16::from_str_radix(hex, 16).map_err(|e| e.to_string());
        }
        let low = t.to_lowercase();
        let names = self.names()?;
        let mut exact: Vec<u16> = names.iter().filter(|(_, n)| n.to_lowercase() == low).map(|(&k, _)| k).collect();
        exact.sort();
        if let Some(&k) = exact.first() {
            return Ok(k);
        }
        let mut pre: Vec<(u16, String)> = names.iter().filter(|(_, n)| n.to_lowercase().starts_with(&low)).map(|(&k, n)| (k, n.clone())).collect();
        pre.sort();
        match pre.len() {
            1 => Ok(pre[0].0),
            0 => Err(format!("no item named '{t}' (use a hex id such as 0x1001, or `ffxii-mod items --find`)")),
            _ => Err(format!(
                "'{t}' matches {} items: {}",
                pre.len(),
                pre.iter().take(8).map(|(k, n)| format!("{n} ({k:04X})")).collect::<Vec<_>>().join(", ")
            )),
        }
    }
}

pub fn kind_name(id: u16) -> &'static str {
    match id >> 12 {
        0 => "item",
        1 => "gear",
        2 => "loot",
        3 => "magick",
        4 => "technick",
        6 => "gambit",
        8 => "key item",
        0xC => "esper",
        _ => "id",
    }
}

/// (record start, count, record size) of an st2e table.
pub fn st2e(s: &[u8]) -> Option<(usize, usize, usize)> {
    if s.len() < 0x20 || &s[..4] != b"st2e" {
        return None;
    }
    let u = |o: usize| u32::from_le_bytes(s[o..o + 4].try_into().unwrap()) as usize;
    Some((u(0xC), u(4), u(8)))
}

impl Game {
    /// A name lookup that does not borrow the game (for JSON builders).
    pub fn namer(&mut self) -> impl Fn(u16) -> String {
        let m = self.names().map(|m| m.clone()).unwrap_or_default();
        move |id| {
            if id == 0xFFFF {
                return "(empty)".into();
            }
            m.get(&id).cloned().unwrap_or_else(|| format!("{} {id:04X}", kind_name(id)))
        }
    }
}
