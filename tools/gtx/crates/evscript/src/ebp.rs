//! EBP2 container reader and instruction decoder.
//!
//! Layout (see `analysis/formats/text.md` and the evscript README for the evidence):
//! file header `EBP2`, u32 section offsets from 0x08; section 0 (slot 0x10, file 0x80 in every
//! script seen) is the script: a header of u32 words, an entry table, per-entry function and label
//! tables, constant tables, a variable descriptor table and the code. The text section is the
//! offset in slot 0x18.
use crate::ops::{Flow, Kind, OpTable};

pub fn u16a(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}
pub fn u32a(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[derive(Debug, Clone)]
pub struct Func {
    pub name: String,
    /// Absolute file offset of the first instruction.
    pub start: usize,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub idx: usize,
    /// The 12 raw words of the entry record (id, flags, code offset, ?, function table, label table, ...).
    pub raw: [u32; 12],
    pub code: usize,
    pub end: usize,
    pub funcs: Vec<Func>,
    /// Absolute file offsets, indexed by label number.
    pub labels: Vec<usize>,
}

#[derive(Debug)]
pub struct Ebp {
    /// File offset of the script section.
    pub s: usize,
    pub hdr: Vec<u32>,
    pub entries: Vec<Entry>,
    pub var_tab: usize,
    pub int_tab: usize,
    pub float_tab: usize,
    pub strings: usize,
    pub text: Option<usize>,
}

fn cstr(d: &[u8], o: usize) -> String {
    let Some(rest) = d.get(o..) else { return String::new() };
    let e = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    rest[..e].iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect()
}

pub fn parse(d: &[u8]) -> Result<Ebp, String> {
    if d.len() < 0x100 || &d[0..4] != b"EBP2" {
        return Err("not an EBP2 file".into());
    }
    let bad = |what: &str| format!("EBP2 truncated or inconsistent: {what}");
    let s = u32a(d, 0x10).ok_or_else(|| bad("section slot"))? as usize;
    if s == 0 {
        return Err("EBP2 has no script section (slot 0x10 is 0)".into());
    }
    let hdr: Vec<u32> = (0..0x24).map(|i| u32a(d, s + i * 4).ok_or_else(|| bad("script header"))).collect::<Result<_, _>>()?;
    let et = s + hdr[6] as usize;
    let ne = u32a(d, et).ok_or_else(|| bad("entry table"))? as usize;
    if ne > 4096 {
        return Err(bad("entry count"));
    }
    let strings = s + hdr[0x4c / 4 - 0] as usize;
    let mut entries = Vec::new();
    for i in 0..ne {
        let b = et + 4 + i * 0x30;
        let mut raw = [0u32; 12];
        for (k, r) in raw.iter_mut().enumerate() {
            *r = u32a(d, b + k * 4).ok_or_else(|| bad("entry record"))?;
        }
        let code = s + raw[2] as usize;
        let (ft, lt) = (s + raw[4] as usize, s + raw[5] as usize);
        let nf = u32a(d, ft).ok_or_else(|| bad("function table"))? as usize;
        let mut funcs = Vec::new();
        for k in 0..nf {
            let no = u32a(d, ft + 4 + k * 8).ok_or_else(|| bad("function name"))? as usize;
            let co = u32a(d, ft + 8 + k * 8).ok_or_else(|| bad("function code"))? as usize;
            funcs.push(Func { name: cstr(d, strings + no), start: code + co });
        }
        let nl = u32a(d, lt).ok_or_else(|| bad("label table"))? as usize;
        let mut labels = Vec::new();
        for k in 0..nl {
            labels.push(code + u32a(d, lt + 4 + k * 4).ok_or_else(|| bad("label"))? as usize);
        }
        entries.push(Entry { idx: i, raw, code, end: 0, funcs, labels });
    }
    let mut starts: Vec<usize> = entries.iter().map(|e| e.code).collect();
    starts.push(et);
    starts.sort();
    for e in entries.iter_mut() {
        e.end = *starts.iter().find(|&&x| x > e.code).unwrap_or(&et);
    }
    let text = u32a(d, 0x18).filter(|&t| t != 0).map(|t| t as usize);
    Ok(Ebp { s, int_tab: s + hdr[8] as usize, float_tab: s + hdr[9] as usize, var_tab: s + hdr[10] as usize, strings, text, hdr, entries })
}

impl Ebp {
    pub fn var_desc(&self, d: &[u8], idx: u16) -> Option<u32> {
        u32a(d, self.var_tab + idx as usize * 8 + 4)
    }
    pub fn int_const(&self, d: &[u8], idx: u16) -> Option<i32> {
        u32a(d, self.int_tab + 4 + idx as usize * 4).map(|x| x as i32)
    }
    pub fn float_const(&self, d: &[u8], idx: u16) -> Option<f32> {
        u32a(d, self.float_tab + 4 + idx as usize * 4).map(f32::from_bits)
    }
    pub fn author(&self, d: &[u8]) -> String {
        cstr(d, self.s + self.hdr[2] as usize)
    }
    pub fn source(&self, d: &[u8]) -> String {
        cstr(d, self.s + self.hdr[3] as usize)
    }
    /// Number of strings in the text section.
    pub fn text_strings(&self, d: &[u8]) -> Vec<Vec<u8>> {
        let Some(t) = self.text else { return Vec::new() };
        let Some(first) = u16a(d, t) else { return Vec::new() };
        let n = first as usize / 4;
        let mut v = Vec::new();
        for i in 0..n {
            let Some(off) = u16a(d, t + i * 4) else { break };
            let st = t + off as usize;
            let Some(rest) = d.get(st..) else { v.push(Vec::new()); continue };
            let e = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
            v.push(rest[..e].to_vec());
        }
        v
    }
}

/// Variable descriptor fields: bits 28-31 type, 24-26 space, 0-23 offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VarDesc(pub u32);
impl VarDesc {
    pub fn ty(self) -> u32 {
        self.0 >> 28
    }
    pub fn space(self) -> u32 {
        (self.0 >> 24) & 7
    }
    pub fn off(self) -> u32 {
        self.0 & 0xff_ffff
    }
    pub fn ty_name(self) -> &'static str {
        ["u8", "s8", "u16", "s16", "s32", "f32", "t6", "t7", "t8", "t9", "ta", "tb", "tc", "td", "te", "tf"][self.ty() as usize]
    }
    pub fn space_name(self) -> &'static str {
        match self.space() {
            0 => "save",
            1 => "w1",
            2 => "actor",
            3 => "data",
            4 => "w4",
            5 => "w5",
            7 => "array",
            _ => "sp6",
        }
    }
    pub fn text(self) -> String {
        format!("{}:{}+{:#x}", self.space_name(), self.ty_name(), self.off())
    }
    /// The story progress variable: save block offset 0, 16-bit.
    pub fn is_story(self) -> bool {
        self.space() == 0 && self.off() == 0 && (self.ty() == 2 || self.ty() == 3)
    }
}

#[derive(Debug, Clone)]
pub struct Ins {
    pub off: usize,
    pub op: u8,
    pub arg: Option<u32>,
    pub len: usize,
}

/// Linear decode of `start..end`. Stops at an unknown opcode or a truncated operand and reports its offset.
pub fn decode(d: &[u8], tab: &OpTable, start: usize, end: usize) -> (Vec<Ins>, Option<(usize, String)>) {
    let mut v = Vec::new();
    let mut p = start;
    let end = end.min(d.len());
    while p < end {
        let op = d[p];
        let Some(def) = tab.get(op) else { return (v, Some((p, format!("unknown opcode {op:#04x}")))) };
        let len = 1 + def.size as usize;
        if p + len > end {
            return (v, Some((p, "operand runs past the end of the code".into())));
        }
        let arg = match def.size {
            0 => None,
            1 => Some(d[p + 1] as u32),
            2 => Some(u16a(d, p + 1).unwrap() as u32),
            _ => Some(u32a(d, p + 1).unwrap()),
        };
        v.push(Ins { off: p, op, arg, len });
        p += len;
    }
    (v, None)
}

/// Branch target (absolute file offset) of an instruction, for label / abs / rel kinds.
pub fn target(tab: &OpTable, en: &Entry, i: &Ins) -> Option<usize> {
    let def = tab.get(i.op)?;
    let a = i.arg?;
    match def.kind {
        Kind::Label if matches!(def.flow, Flow::Jump | Flow::Cond) => en.labels.get(a as usize).copied(),
        Kind::Abs => Some(en.code + a as usize),
        Kind::Rel => {
            let signed = match def.size {
                1 => a as u8 as i8 as i64,
                2 => a as u16 as i16 as i64,
                _ => a as i32 as i64,
            };
            Some((i.off as i64 + i.len as i64 + signed) as usize)
        }
        _ => None,
    }
}
