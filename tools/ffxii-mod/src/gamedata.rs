// Battle data the save tools need: gambit conditions (section 7), abilities (section 14), licenses (section 12)
// and their names (section 61 word tables). Layouts: analysis/formats/gambits.md.
use crate::game::{st2e, Game};
use crate::textfmt;

#[derive(Clone, Debug)]
pub struct Gambit {
    pub id: u16, // 0x6000 + index (what the save stores)
    pub name: String,
    pub cost: u32,
    pub targets: [u8; 3], // case target types: 1 foe, 2 ally, 4 self
    pub conds: [u16; 3],
}

#[derive(Clone, Debug)]
pub struct Ability {
    pub id: u16, // action id (index into section 14 and word sub-table 0)
    pub name: String,
    pub target: u8, // +0x0C: 0x8 foe, 0x4 ally, 0x1 self
    pub mp: u8,
}

#[derive(Clone, Debug)]
pub struct License {
    pub index: usize,
    pub name: String,
    pub desc: String,
    pub cost: u8,
    pub raw: [u8; 8],
    pub contents: Vec<u16>,
}

pub struct Data {
    pub gambits: Vec<Gambit>,
    pub abilities: Vec<Ability>,
    pub licenses: Vec<License>,
    pub words: Vec<Vec<String>>,
    pub gear: Vec<crate::equip::Gear>,
}

fn rd16(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}

impl Data {
    pub fn load(g: &mut Game) -> Result<Data, String> {
        let secs = g.pack()?;
        let wt = textfmt::words_read(&secs[61]);
        let words: Vec<Vec<String>> = wt
            .iter()
            .map(|t| {
                t.iter()
                    .map(|e| {
                        let body = e.get(2..).unwrap_or(&[]);
                        let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
                        textfmt::decode_text(&body[..end]).trim().to_string()
                    })
                    .collect()
            })
            .collect();
        let w = |t: usize, i: usize| words.get(t).and_then(|v| v.get(i)).cloned().unwrap_or_default();
        let mut gambits = vec![];
        let s7 = &secs[7];
        if let Some((st, n, sz)) = st2e(s7) {
            for i in 0..n {
                let r = st + i * sz;
                let nid = rd16(s7, r + 0x14);
                let name = if nid >= 0x3000 { w(6, (nid - 0x3000) as usize) } else { String::new() };
                if name.is_empty() {
                    continue;
                }
                gambits.push(Gambit {
                    id: 0x6000 + i as u16,
                    name,
                    cost: rd16(s7, r + 6) as u32,
                    targets: [s7[r + 0x10], s7[r + 0x11], s7[r + 0x12]],
                    conds: [rd16(s7, r + 8), rd16(s7, r + 0xA), rd16(s7, r + 0xC)],
                });
            }
        }
        let mut abilities = vec![];
        let s14 = &secs[14];
        if let Some((st, n, sz)) = st2e(s14) {
            for i in 0..n {
                let r = st + i * sz;
                abilities.push(Ability { id: i as u16, name: w(0, i), target: s14[r + 0xC], mp: s14[r + 0xA] });
            }
        }
        let mut licenses = vec![];
        let s12 = &secs[12];
        if let Some((st, n, sz)) = st2e(s12) {
            for i in 0..n {
                let r = st + i * sz;
                let contents = (0..8).map(|k| rd16(s12, r + 8 + 2 * k)).filter(|&v| v != 0xFFFF).collect();
                licenses.push(License { index: i, name: w(3, i), desc: w(10, i), cost: s12[r + 4], raw: s12[r..r + 8].try_into().unwrap(), contents });
            }
        }
        let gear = crate::equip::parse(&secs[13], words.get(1).map(|v| v.as_slice()).unwrap_or(&[]));
        Ok(Data { gambits, abilities, licenses, words, gear })
    }

    pub fn gambit(&self, id: u16) -> Option<&Gambit> {
        self.gambits.iter().find(|g| g.id == id)
    }
    pub fn ability(&self, id: u16) -> Option<&Ability> {
        self.abilities.get(id as usize)
    }
    pub fn gambit_name(&self, id: u16) -> String {
        if id == 0xFFFF {
            return String::new();
        }
        self.gambit(id).map(|g| g.name.clone()).unwrap_or_else(|| format!("gambit {id:04X}"))
    }
    pub fn action_name(&self, id: u16) -> String {
        if id == 0xFFFF {
            return String::new();
        }
        self.ability(id).map(|a| a.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("action {id:04X}"))
    }
    pub fn action_by_name(&self, name: &str) -> Option<u16> {
        let l = name.to_lowercase();
        self.abilities.iter().find(|a| a.name.to_lowercase() == l).map(|a| a.id)
    }
    pub fn gambit_by_name(&self, name: &str) -> Option<u16> {
        let l = name.to_lowercase();
        self.gambits.iter().find(|g| g.name.to_lowercase() == l).map(|g| g.id)
    }

    /// The menu's pair check (0x327A10, gambits.md): the gambit's first case target type must match what the
    /// ability can target. Pairs it refuses can crash the game (Ally: any -> Steal faults), so writes use it.
    pub fn pair_ok(&self, cond: u16, action: u16) -> Result<(), String> {
        if cond == 0xFFFF || action == 0xFFFF {
            return Ok(());
        }
        let g = self.gambit(cond).ok_or_else(|| format!("unknown gambit {cond:04X}"))?;
        let a = self.ability(action).ok_or_else(|| format!("unknown action {action:04X}"))?;
        let t = a.target;
        let ok = match g.targets[0] {
            1 => t & 0x8 != 0,
            2 => t & 0x4 != 0,
            4 => t & 0x5 != 0,
            _ => true,
        };
        if ok {
            Ok(())
        } else {
            Err(format!("'{}' cannot be used with '{}' (the game refuses this pair)", a.name, g.name))
        }
    }
}
