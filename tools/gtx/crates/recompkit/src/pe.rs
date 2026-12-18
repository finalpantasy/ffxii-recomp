//! Read-only PE parser: a Rust port of `tools/inspect_pe.py` (same fields, same numbers), extended
//! with PE32, export, TLS, debug and unwind-metadata parsing. Nothing here executes the target.
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const DIR_NAMES: [&str; 16] = [
    "export", "import", "resource", "exception", "security", "base_relocation", "debug", "7", "8", "tls",
    "load_config", "11", "12", "delay_import", "14", "15",
];
pub const SCN_CODE: u32 = 0x20;
pub const SCN_EXEC: u32 = 0x2000_0000;

#[derive(Debug, Clone, Default)]
pub struct Section {
    pub name: String,
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_offset: u32,
    pub raw_size: u32,
    pub characteristics: u32,
    pub entropy: Option<f64>,
    pub zero_ratio: Option<f64>,
    pub int3_ratio: Option<f64>,
}

impl Section {
    pub fn executable(&self) -> bool {
        self.characteristics & (SCN_EXEC | SCN_CODE) != 0
    }
    pub fn contains_rva(&self, rva: u32) -> bool {
        rva >= self.virtual_address && (rva - self.virtual_address) < self.virtual_size.max(self.raw_size)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Import {
    pub dll: String,
    /// `Ok(name)` or `Err(ordinal)`.
    pub functions: Vec<Result<String, u16>>,
}

#[derive(Debug, Clone, Default)]
pub struct Unwind {
    pub entries: u64,
    pub chained: u64,
    pub with_exception_handler: u64,
    pub with_termination_handler: u64,
    pub unreadable: u64,
    pub outside_code: u64,
    pub covered_bytes: u64,
    /// handler RVA -> number of functions using it.
    pub handlers: BTreeMap<u32, u64>,
    /// (begin RVA, end RVA) of every unchained entry, sorted.
    pub functions: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, Default)]
pub struct Export {
    pub rva: u32,
    pub ordinal: u32,
    pub name: Option<String>,
    pub forwarder: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CodeView {
    pub pdb_file: String,
    pub guid: String,
    pub age: u32,
}

pub struct Pe {
    pub file_size: usize,
    pub sha256: String,
    pub machine: u16,
    pub timestamp: u32,
    pub is64: bool,
    pub image_base: u64,
    pub entry_rva: u32,
    pub subsystem: u16,
    pub characteristics: u16,
    pub dll_characteristics: u16,
    pub directories: Vec<(String, u32, u32)>,
    pub sections: Vec<Section>,
    pub imports: Vec<Import>,
    pub delay_imports: Vec<Import>,
    pub exports: Vec<Export>,
    pub tls_callbacks: Vec<u64>,
    pub codeview: Option<CodeView>,
    pub unwind: Unwind,
    pub warnings: Vec<String>,
}

fn rd<const N: usize>(d: &[u8], off: usize) -> Result<[u8; N], String> {
    d.get(off..off + N)
        .map(|s| s.try_into().unwrap())
        .ok_or_else(|| format!("read past end of file at 0x{off:x}"))
}
fn u16at(d: &[u8], o: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(rd(d, o)?))
}
fn u32at(d: &[u8], o: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(rd(d, o)?))
}
fn u64at(d: &[u8], o: usize) -> Result<u64, String> {
    Ok(u64::from_le_bytes(rd(d, o)?))
}

fn cstr(d: &[u8], off: usize) -> Result<String, String> {
    if off >= d.len() {
        return Err(format!("string offset outside file: 0x{off:x}"));
    }
    let end = d[off..].iter().take(4096).position(|&b| b == 0).ok_or_else(|| format!("unterminated string at 0x{off:x}"))?;
    Ok(String::from_utf8_lossy(&d[off..off + end]).to_string())
}

pub fn entropy(b: &[u8]) -> Option<f64> {
    if b.is_empty() {
        return None;
    }
    let mut c = [0u64; 256];
    for &x in b {
        c[x as usize] += 1;
    }
    let n = b.len() as f64;
    Some(-c.iter().filter(|&&v| v > 0).map(|&v| (v as f64 / n) * (v as f64 / n).log2()).sum::<f64>())
}

pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
        0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
        0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
        0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut block = |chunk: &[u8]| {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let mj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(mj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    };
    let full = data.len() / 64 * 64;
    for c in data[..full].chunks_exact(64) {
        block(c);
    }
    let mut tail = data[full..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for c in tail.chunks_exact(64) {
        block(c);
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// `2019-11-12T09:48:07+00:00` from a Unix time.
pub fn iso_utc(t: u32) -> String {
    let days = (t / 86400) as i64;
    let rem = t % 86400;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00", rem / 3600, rem % 3600 / 60, rem % 60)
}

impl Pe {
    pub fn parse(data: &[u8]) -> Result<Pe, String> {
        if !data.starts_with(b"MZ") {
            return Err("not a DOS/PE image".into());
        }
        let pe_off = u32at(data, 0x3C)? as usize;
        if data.get(pe_off..pe_off + 4) != Some(b"PE\0\0") {
            return Err("missing PE signature".into());
        }
        let coff = pe_off + 4;
        let machine = u16at(data, coff)?;
        let nsec = u16at(data, coff + 2)? as usize;
        let timestamp = u32at(data, coff + 4)?;
        let opt_size = u16at(data, coff + 16)? as usize;
        let characteristics = u16at(data, coff + 18)?;
        let opt = coff + 20;
        let magic = u16at(data, opt)?;
        let is64 = match magic {
            0x20B => true,
            0x10B => false,
            m => return Err(format!("unknown optional-header magic 0x{m:x}")),
        };
        let entry_rva = u32at(data, opt + 16)?;
        let image_base = if is64 { u64at(data, opt + 24)? } else { u32at(data, opt + 28)? as u64 };
        let subsystem = u16at(data, opt + 68)?;
        let dll_characteristics = u16at(data, opt + 70)?;
        let (count_off, dirs_off) = if is64 { (opt + 108, opt + 112) } else { (opt + 92, opt + 96) };
        let ndir = u32at(data, count_off)? as usize;
        let mut directories = Vec::new();
        for i in 0..ndir.min(16) {
            directories.push((DIR_NAMES[i].to_string(), u32at(data, dirs_off + i * 8)?, u32at(data, dirs_off + i * 8 + 4)?));
        }
        while directories.len() < 16 {
            directories.push((DIR_NAMES[directories.len()].to_string(), 0, 0));
        }
        let mut sections = Vec::new();
        let sec_off = opt + opt_size;
        for i in 0..nsec {
            let o = sec_off + i * 40;
            let raw = rd::<8>(data, o)?;
            let name: String = raw.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
            let vsize = u32at(data, o + 8)?;
            let va = u32at(data, o + 12)?;
            let rsize = u32at(data, o + 16)?;
            let roff = u32at(data, o + 20)?;
            let flags = u32at(data, o + 36)?;
            let blob = data.get(roff as usize..(roff as usize).saturating_add(rsize as usize).min(data.len())).unwrap_or(&[]);
            let (z, c3) = if blob.is_empty() {
                (None, None)
            } else {
                let n = blob.len() as f64;
                (
                    Some(blob.iter().filter(|&&b| b == 0).count() as f64 / n),
                    Some(blob.iter().filter(|&&b| b == 0xCC).count() as f64 / n),
                )
            };
            sections.push(Section {
                name,
                virtual_address: va,
                virtual_size: vsize,
                raw_offset: roff,
                raw_size: rsize,
                characteristics: flags,
                entropy: entropy(blob),
                zero_ratio: z,
                int3_ratio: c3,
            });
        }
        let mut pe = Pe {
            file_size: data.len(),
            sha256: sha256_hex(data),
            machine,
            timestamp,
            is64,
            image_base,
            entry_rva,
            subsystem,
            characteristics,
            dll_characteristics,
            directories,
            sections,
            imports: vec![],
            delay_imports: vec![],
            exports: vec![],
            tls_callbacks: vec![],
            codeview: None,
            unwind: Unwind::default(),
            warnings: vec![],
        };
        macro_rules! soft {
            ($what:expr, $e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(e) => {
                        pe.warnings.push(format!("{}: {}", $what, e));
                        Default::default()
                    }
                }
            };
        }
        pe.imports = soft!("imports", pe.read_imports(data, false));
        pe.delay_imports = soft!("delay imports", pe.read_imports(data, true));
        pe.exports = soft!("exports", pe.read_exports(data));
        pe.tls_callbacks = soft!("tls", pe.read_tls(data));
        pe.codeview = soft!("debug", pe.read_codeview(data));
        pe.unwind = soft!("exception table", pe.read_unwind(data));
        Ok(pe)
    }

    pub fn dir(&self, name: &str) -> (u32, u32) {
        self.directories.iter().find(|d| d.0 == name).map(|d| (d.1, d.2)).unwrap_or((0, 0))
    }

    pub fn file_offset(&self, rva: u32) -> Result<usize, String> {
        for s in &self.sections {
            if s.contains_rva(rva) {
                let delta = rva - s.virtual_address;
                if delta >= s.raw_size {
                    return Err(format!("RVA 0x{rva:x} is not file-backed"));
                }
                return Ok(s.raw_offset as usize + delta as usize);
            }
        }
        Err(format!("RVA 0x{rva:x} has no section mapping"))
    }

    pub fn section_of(&self, rva: u32) -> Option<&Section> {
        self.sections.iter().find(|s| s.contains_rva(rva))
    }

    fn thunks(&self, d: &[u8], rva: u32) -> Result<Vec<Result<String, u16>>, String> {
        let mut out = vec![];
        if rva == 0 {
            return Ok(out);
        }
        let off = self.file_offset(rva)?;
        let w = if self.is64 { 8 } else { 4 };
        for i in 0..65536 {
            let v = if self.is64 { u64at(d, off + i * w)? } else { u32at(d, off + i * w)? as u64 };
            if v == 0 {
                return Ok(out);
            }
            if v >> (w * 8 - 1) & 1 == 1 {
                out.push(Err((v & 0xFFFF) as u16));
            } else {
                out.push(Ok(cstr(d, self.file_offset(v as u32)? + 2)?));
            }
        }
        Err(format!("unterminated import thunk table at RVA 0x{rva:x}"))
    }

    fn read_imports(&self, d: &[u8], delay: bool) -> Result<Vec<Import>, String> {
        let (rva, _) = self.dir(if delay { "delay_import" } else { "import" });
        let mut out = vec![];
        if rva == 0 {
            return Ok(out);
        }
        let off = self.file_offset(rva)?;
        let stride = if delay { 32 } else { 20 };
        for i in 0..4096 {
            let o = off + i * stride;
            if delay {
                let f: Vec<u32> = (0..8).map(|k| u32at(d, o + k * 4)).collect::<Result<_, _>>()?;
                if f.iter().all(|&x| x == 0) {
                    return Ok(out);
                }
                let (mut name, mut names) = (f[1], f[4]);
                if f[0] & 1 == 0 {
                    // Old-style descriptors hold virtual addresses.
                    name = name.wrapping_sub(self.image_base as u32);
                    names = names.wrapping_sub(self.image_base as u32);
                }
                out.push(Import { dll: cstr(d, self.file_offset(name)?)?, functions: self.thunks(d, names)? });
            } else {
                let f: Vec<u32> = (0..5).map(|k| u32at(d, o + k * 4)).collect::<Result<_, _>>()?;
                if f.iter().all(|&x| x == 0) {
                    return Ok(out);
                }
                let tr = if f[0] != 0 { f[0] } else { f[4] };
                out.push(Import { dll: cstr(d, self.file_offset(f[3])?)?, functions: self.thunks(d, tr)? });
            }
        }
        Err("unterminated import descriptor table".into())
    }

    fn read_exports(&self, d: &[u8]) -> Result<Vec<Export>, String> {
        let (rva, size) = self.dir("export");
        if rva == 0 {
            return Ok(vec![]);
        }
        let o = self.file_offset(rva)?;
        let base = u32at(d, o + 16)?;
        let nfn = u32at(d, o + 20)? as usize;
        let nnm = u32at(d, o + 24)? as usize;
        if nfn > 1 << 20 || nnm > 1 << 20 {
            return Err("implausible export counts".into());
        }
        let (aft, nt, ot) = (u32at(d, o + 28)?, u32at(d, o + 32)?, u32at(d, o + 36)?);
        let mut names: BTreeMap<usize, String> = BTreeMap::new();
        for i in 0..nnm {
            let nrva = u32at(d, self.file_offset(nt)? + i * 4)?;
            let idx = u16at(d, self.file_offset(ot)? + i * 2)? as usize;
            names.insert(idx, cstr(d, self.file_offset(nrva)?)?);
        }
        let mut out = vec![];
        for i in 0..nfn {
            let frva = u32at(d, self.file_offset(aft)? + i * 4)?;
            if frva == 0 {
                continue;
            }
            let forwarder = if frva >= rva && frva < rva + size { Some(cstr(d, self.file_offset(frva)?)?) } else { None };
            out.push(Export { rva: frva, ordinal: base + i as u32, name: names.get(&i).cloned(), forwarder });
        }
        Ok(out)
    }

    fn read_tls(&self, d: &[u8]) -> Result<Vec<u64>, String> {
        let (rva, _) = self.dir("tls");
        if rva == 0 {
            return Ok(vec![]);
        }
        let o = self.file_offset(rva)?;
        let (cb, w) = if self.is64 { (u64at(d, o + 24)?, 8) } else { (u32at(d, o + 12)? as u64, 4) };
        if cb == 0 {
            return Ok(vec![]);
        }
        let mut off = self.file_offset((cb - self.image_base) as u32)?;
        let mut out = vec![];
        for _ in 0..64 {
            let v = if self.is64 { u64at(d, off)? } else { u32at(d, off)? as u64 };
            if v == 0 {
                break;
            }
            out.push(v);
            off += w;
        }
        Ok(out)
    }

    fn read_codeview(&self, d: &[u8]) -> Result<Option<CodeView>, String> {
        let (rva, size) = self.dir("debug");
        if rva == 0 {
            return Ok(None);
        }
        let o = self.file_offset(rva)?;
        for i in 0..(size as usize / 28).min(32) {
            let e = o + i * 28;
            if u32at(d, e + 12)? == 2 {
                let p = u32at(d, e + 24)? as usize;
                if d.get(p..p + 4) == Some(b"RSDS") {
                    let g = rd::<16>(d, p + 4)?;
                    let guid = format!(
                        "{:08X}-{:04X}-{:04X}-{}-{}",
                        u32::from_le_bytes(g[0..4].try_into().unwrap()),
                        u16::from_le_bytes(g[4..6].try_into().unwrap()),
                        u16::from_le_bytes(g[6..8].try_into().unwrap()),
                        g[8..10].iter().map(|b| format!("{b:02X}")).collect::<String>(),
                        g[10..16].iter().map(|b| format!("{b:02X}")).collect::<String>()
                    );
                    let path = cstr(d, p + 24)?;
                    // Only the file name: build paths often hold a user name.
                    let file = path.rsplit(['\\', '/']).next().unwrap_or("").to_string();
                    return Ok(Some(CodeView { pdb_file: file, guid, age: u32at(d, p + 20)? }));
                }
            }
        }
        Ok(None)
    }

    fn read_unwind(&self, d: &[u8]) -> Result<Unwind, String> {
        let mut u = Unwind::default();
        let (rva, size) = self.dir("exception");
        if rva == 0 || !self.is64 {
            return Ok(u);
        }
        u.entries = size as u64 / 12;
        let o = self.file_offset(rva)?;
        for i in 0..u.entries as usize {
            let e = o + i * 12;
            let (b, en, ui) = (u32at(d, e)?, u32at(d, e + 4)?, u32at(d, e + 8)?);
            let info = if ui & 1 == 1 { None } else { self.file_offset(ui).ok() };
            let Some(io) = info else {
                u.unreadable += 1;
                continue;
            };
            let flags = d.get(io).copied().unwrap_or(0) >> 3;
            if flags & 4 != 0 {
                u.chained += 1;
                continue;
            }
            if self.section_of(b).map_or(true, |s| !s.executable()) {
                u.outside_code += 1;
            }
            u.covered_bytes += en.saturating_sub(b) as u64;
            u.functions.push((b, en));
            if flags & 3 != 0 {
                let ncodes = d.get(io + 2).copied().unwrap_or(0) as usize;
                let hoff = io + 4 + ((ncodes + 1) & !1) * 2;
                if let Ok(h) = u32at(d, hoff) {
                    *u.handlers.entry(h).or_insert(0) += 1;
                }
                if flags & 1 != 0 {
                    u.with_exception_handler += 1;
                }
                if flags & 2 != 0 {
                    u.with_termination_handler += 1;
                }
            }
        }
        u.functions.sort();
        Ok(u)
    }

    pub fn imported_function_count(&self) -> usize {
        self.imports.iter().map(|i| i.functions.len()).sum()
    }

    pub fn imports_named(&self, dll: &str, name: &str) -> bool {
        self.imports.iter().chain(&self.delay_imports).any(|i| {
            i.dll.eq_ignore_ascii_case(dll) && i.functions.iter().any(|f| f.as_ref().map_or(false, |n| n == name))
        })
    }
    pub fn imports_any_name(&self, name: &str) -> bool {
        self.imports.iter().chain(&self.delay_imports).any(|i| i.functions.iter().any(|f| f.as_ref().map_or(false, |n| n == name)))
    }

    pub fn code_bytes(&self) -> (u64, u64) {
        let mut fb = 0;
        let mut vs = 0;
        for s in self.sections.iter().filter(|s| s.executable()) {
            fb += s.raw_size as u64;
            vs += s.virtual_size as u64;
        }
        (fb, vs)
    }

    /// The `tools/inspect_pe.py` document, key for key (PE32+ files; PE32 files use the same keys).
    pub fn inspect_json(&self, file_name: &str) -> Value {
        let imp = |v: &Vec<Import>| -> Vec<Value> {
            v.iter()
                .map(|i| {
                    json!({"dll": i.dll, "function_count": i.functions.len(), "functions": i.functions.iter().map(|f| match f {
                        Ok(n) => json!({"name": n}),
                        Err(o) => json!({"ordinal": o}),
                    }).collect::<Vec<_>>()})
                })
                .collect()
        };
        let mut dirs = serde_json::Map::new();
        for (n, r, s) in &self.directories {
            dirs.insert(n.clone(), json!({"rva": r, "size": s}));
        }
        let (_, exc) = self.dir("exception");
        let (_, rel) = self.dir("base_relocation");
        json!({
            "file_name": file_name,
            "file_size": self.file_size,
            "sha256": self.sha256,
            "machine": format!("0x{:04x}", self.machine),
            "pe_timestamp": self.timestamp,
            "pe_timestamp_utc": iso_utc(self.timestamp),
            "image_base": format!("0x{:x}", self.image_base),
            "entry_rva": format!("0x{:x}", self.entry_rva),
            "subsystem": self.subsystem,
            "characteristics": format!("0x{:04x}", self.characteristics),
            "directories": dirs,
            "sections": self.sections.iter().map(|s| json!({
                "name": s.name, "virtual_address": s.virtual_address, "virtual_size": s.virtual_size,
                "raw_offset": s.raw_offset, "raw_size": s.raw_size, "characteristics": s.characteristics,
                "entropy": s.entropy, "zero_ratio": s.zero_ratio, "int3_ratio": s.int3_ratio})).collect::<Vec<_>>(),
            "exception_entry_count": exc / 12,
            "base_relocation_bytes": rel,
            "imports": imp(&self.imports),
            "delay_imports": imp(&self.delay_imports),
            "imported_dll_count": self.imports.len(),
            "imported_function_count": self.imported_function_count(),
            "delay_imported_dll_count": self.delay_imports.len(),
            "delay_imported_function_count": self.delay_imports.iter().map(|i| i.functions.len()).sum::<usize>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_vectors() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        let long = vec![b'a'; 1000];
        assert_eq!(sha256_hex(&long), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    #[test]
    fn iso_time() {
        assert_eq!(iso_utc(1573552087), "2019-11-12T09:48:07+00:00");
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00+00:00");
    }

    #[test]
    fn entropy_basics() {
        assert_eq!(entropy(&[]), None);
        assert_eq!(entropy(&[7; 100]).unwrap().abs(), 0.0);
        let all: Vec<u8> = (0..=255).collect();
        assert!((entropy(&all).unwrap() - 8.0).abs() < 1e-12);
    }
}
