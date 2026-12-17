// License boards: `board_N.bin` ("licd", u16 width 24, u16 height 24, then 24 x 24 u16 license ids,
// 0xFFFF empty), one per job. The game reads the copies under test_battle/in and test_battle/ch; a
// board edit writes the whole file to both in the mod (boards do not merge cell by cell yet).
use crate::gamedata::License;
use serde_json::{json, Value};

pub const W: usize = 24;
pub const H: usize = 24;
pub const EMPTY: u16 = 0xFFFF;

pub fn path(lang: &str, n: usize) -> String {
    format!("ps2data/image/ff12/test_battle/{lang}/binaryfile/board_{n}.bin")
}
pub const LANGS: [&str; 2] = ["in", "ch"];

#[derive(Clone, PartialEq)]
pub struct Board {
    pub cells: Vec<u16>, // row-major, W * H
}

impl Board {
    pub fn parse(b: &[u8]) -> Result<Board, String> {
        if b.len() < 8 || &b[0..4] != b"licd" {
            return Err("not a licd board".into());
        }
        let (w, h) = (u16::from_le_bytes([b[4], b[5]]) as usize, u16::from_le_bytes([b[6], b[7]]) as usize);
        if w != W || h != H || b.len() < 8 + 2 * W * H {
            return Err(format!("board is {w}x{h}, {} bytes; expected 24x24", b.len()));
        }
        Ok(Board { cells: (0..W * H).map(|i| u16::from_le_bytes([b[8 + 2 * i], b[9 + 2 * i]])).collect() })
    }

    /// Serialize over the original bytes (keeps any trailing data).
    pub fn bytes(&self, orig: &[u8]) -> Vec<u8> {
        let mut o = orig.to_vec();
        for (i, c) in self.cells.iter().enumerate() {
            o[8 + 2 * i..10 + 2 * i].copy_from_slice(&c.to_le_bytes());
        }
        o
    }

    pub fn get(&self, x: usize, y: usize) -> u16 {
        self.cells[y * W + x]
    }
    pub fn set(&mut self, x: usize, y: usize, v: u16) {
        self.cells[y * W + x] = v;
    }

    /// Licenses not reachable from the board's start through orthogonal neighbours.
    pub fn islands(&self) -> Vec<(usize, usize)> {
        let filled: Vec<usize> = (0..W * H).filter(|&i| self.cells[i] != EMPTY).collect();
        let Some(&start) = filled.first() else { return vec![] };
        // The start is the largest connected group; anything outside it is cut off.
        let mut comp = vec![usize::MAX; W * H];
        let mut sizes = vec![];
        for &s in &filled {
            if comp[s] != usize::MAX {
                continue;
            }
            let id = sizes.len();
            let mut stack = vec![s];
            comp[s] = id;
            let mut n = 0;
            while let Some(i) = stack.pop() {
                n += 1;
                let (x, y) = (i % W, i / W);
                let mut nb = vec![];
                if x > 0 { nb.push(i - 1) }
                if x + 1 < W { nb.push(i + 1) }
                if y > 0 { nb.push(i - W) }
                if y + 1 < H { nb.push(i + W) }
                for j in nb {
                    if self.cells[j] != EMPTY && comp[j] == usize::MAX {
                        comp[j] = id;
                        stack.push(j);
                    }
                }
            }
            sizes.push(n);
        }
        let _ = start;
        let main = (0..sizes.len()).max_by_key(|&i| sizes[i]).unwrap_or(0);
        filled.into_iter().filter(|&i| comp[i] != main).map(|i| (i % W, i / W)).collect()
    }
}

/// Boards follow the zodiac order of the job ring (board 3 holds the guns, 9 the bows, 10 the Black Magick).
pub const JOBS: [&str; 12] = ["White Mage", "Uhlan", "Machinist", "Red Battlemage", "Knight", "Monk", "Time Battlemage", "Foebreaker", "Archer", "Black Mage", "Bushi", "Shikari"];

pub fn cells_json(lic: &[License], b: &Board, costs: &std::collections::HashMap<usize, u8>) -> Value {
    let mut v = vec![];
    for y in 0..H {
        for x in 0..W {
            let id = b.get(x, y);
            if id == EMPTY {
                continue;
            }
            let l = lic.get(id as usize);
            let cost = costs.get(&(id as usize)).copied().or(l.map(|l| l.cost)).unwrap_or(0);
            v.push(json!({"x": x, "y": y, "license": id, "name": l.map(|l| l.name.clone()).unwrap_or_default(), "desc": l.map(|l| l.desc.clone()).unwrap_or_default(), "cost": cost, "kind": l.map(|l| l.raw[2]).unwrap_or(0)}));
        }
    }
    Value::Array(v)
}

/// The patch line that sets a license's LP cost (section 12, record field +4).
pub fn cost_line(i: usize, cost: u8) -> String {
    format!("p 12 r {i} 0x4 u8 = {cost}")
}

/// LP costs a mod already sets, from its battle_pack patch lines.
pub fn mod_costs(lines: &[String]) -> std::collections::HashMap<usize, u8> {
    let mut m = std::collections::HashMap::new();
    for l in lines {
        let t: Vec<&str> = l.split_whitespace().collect();
        if t.len() == 8 && t[0] == "p" && t[1] == "12" && t[2] == "r" && t[4] == "0x4" && t[5] == "u8" && t[6] == "=" {
            if let (Ok(i), Ok(c)) = (t[3].parse(), t[7].parse()) {
                m.insert(i, c);
            }
        }
    }
    m
}

pub fn resolve(lic: &[License], v: &Value) -> Result<u16, String> {
    if v.is_null() {
        return Ok(EMPTY);
    }
    if let Some(n) = v.as_u64() {
        return if (n as usize) < lic.len() { Ok(n as u16) } else { Err(format!("no license {n}")) };
    }
    let s = v.as_str().unwrap_or("").trim();
    if s.is_empty() || s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("empty") {
        return Ok(EMPTY);
    }
    if let Ok(n) = s.parse::<usize>() {
        return if n < lic.len() { Ok(n as u16) } else { Err(format!("no license {n}")) };
    }
    lic.iter().find(|l| l.name.eq_ignore_ascii_case(s)).map(|l| l.index as u16).ok_or(format!("no license named '{s}'"))
}
