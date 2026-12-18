//! Minimal PE reader: map a virtual address to bytes, so the opcode table and the interpreter's
//! jump table can be read straight from the game executable (stage 1 evidence).
pub struct Pe {
    pub data: Vec<u8>,
    pub base: u64,
    sections: Vec<(u32, u32, u32, u32)>, // rva, vsize, raw ptr, raw size
}

fn u16a(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}
fn u32a(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl Pe {
    pub fn parse(data: Vec<u8>) -> Result<Pe, String> {
        if data.get(0..2) != Some(b"MZ") {
            return Err("not a PE (no MZ)".into());
        }
        let pe = u32a(&data, 0x3C).ok_or("short file")? as usize;
        if data.get(pe..pe + 4) != Some(b"PE\0\0") {
            return Err("not a PE (no PE signature)".into());
        }
        let nsec = u16a(&data, pe + 6).ok_or("short")? as usize;
        let opt_size = u16a(&data, pe + 20).ok_or("short")? as usize;
        let opt = pe + 24;
        if u16a(&data, opt) != Some(0x20B) {
            return Err("not a PE32+ image".into());
        }
        let base = data.get(opt + 24..opt + 32).map(|b| u64::from_le_bytes(b.try_into().unwrap())).ok_or("short")?;
        let mut sections = Vec::new();
        for i in 0..nsec {
            let s = opt + opt_size + i * 40;
            sections.push((u32a(&data, s + 12).ok_or("short")?, u32a(&data, s + 8).ok_or("short")?, u32a(&data, s + 20).ok_or("short")?, u32a(&data, s + 16).ok_or("short")?));
        }
        Ok(Pe { data, base, sections })
    }

    /// File offset of an absolute virtual address.
    pub fn file_off(&self, va: u64) -> Option<usize> {
        let rva = va.checked_sub(self.base)? as u32;
        for &(r, vs, p, rs) in &self.sections {
            if rva >= r && rva < r + vs.max(rs) {
                let off = (rva - r) as usize;
                if off < rs as usize {
                    return Some(p as usize + off);
                }
            }
        }
        None
    }

    pub fn bytes(&self, va: u64, n: usize) -> Option<&[u8]> {
        let o = self.file_off(va)?;
        self.data.get(o..o + n)
    }
    pub fn u16(&self, va: u64) -> Option<u16> {
        self.bytes(va, 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn u32(&self, va: u64) -> Option<u32> {
        self.bytes(va, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn u64(&self, va: u64) -> Option<u64> {
        self.bytes(va, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    }
    pub fn cstr(&self, va: u64) -> Option<String> {
        let o = self.file_off(va)?;
        let e = self.data[o..].iter().position(|&b| b == 0)?;
        Some(String::from_utf8_lossy(&self.data[o..o + e]).into_owned())
    }
}
