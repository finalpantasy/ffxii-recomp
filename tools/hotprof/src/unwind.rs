//! Remote x64 stack unwinding without dbghelp: each module's exception
//! directory (RUNTIME_FUNCTION table) is read from the target once, and
//! unwind codes are interpreted here. Export tables give names for
//! addresses outside the exe (enough to tell NtWaitFor* and friends).

use std::collections::HashMap;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;

pub fn read(h: HANDLE, addr: u64, buf: &mut [u8]) -> bool {
    let mut n = 0usize;
    unsafe { ReadProcessMemory(h, addr as *const _, buf.as_mut_ptr() as *mut _, buf.len(), &mut n) != 0 && n == buf.len() }
}
fn rd_u64(h: HANDLE, addr: u64) -> Option<u64> {
    let mut b = [0u8; 8];
    read(h, addr, &mut b).then(|| u64::from_le_bytes(b))
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(b[o..o + 2].try_into().unwrap())
}

pub struct Module {
    pub base: u64,
    pub end: u64,
    pub name: String,
    /// (begin rva, end rva, unwind info rva), sorted.
    funcs: Vec<(u32, u32, u32)>,
    /// (rva, export name), sorted.
    exports: Vec<(u32, String)>,
    /// Unwind info cache: rva -> raw bytes.
    uinfo: HashMap<u32, Vec<u8>>,
}

impl Module {
    pub fn load(h: HANDLE, base: u64, end: u64, name: String, want_exports: bool) -> Module {
        let mut m = Module { base, end, name, funcs: Vec::new(), exports: Vec::new(), uinfo: HashMap::new() };
        let mut hdr = vec![0u8; 0x1000];
        if !read(h, base, &mut hdr) {
            return m;
        }
        let pe = u32le(&hdr, 0x3C) as usize;
        if pe + 0x18 + 0x70 + 16 * 8 > hdr.len() || &hdr[pe..pe + 4] != b"PE\0\0" {
            return m;
        }
        let opt = pe + 0x18;
        let dirs = opt + 0x70; // PE32+ data directories
        let (exp_rva, exp_size) = (u32le(&hdr, dirs), u32le(&hdr, dirs + 4));
        let (pd_rva, pd_size) = (u32le(&hdr, dirs + 3 * 8), u32le(&hdr, dirs + 3 * 8 + 4));
        if pd_size > 0 {
            let mut pd = vec![0u8; pd_size as usize];
            if read(h, base + pd_rva as u64, &mut pd) {
                m.funcs = pd
                    .chunks_exact(12)
                    .map(|c| (u32le(c, 0), u32le(c, 4), u32le(c, 8)))
                    .filter(|f| f.1 > f.0)
                    .collect();
                m.funcs.sort_unstable();
            }
        }
        if want_exports && exp_size > 0 {
            let mut ed = vec![0u8; 40];
            if read(h, base + exp_rva as u64, &mut ed) {
                let nfun = u32le(&ed, 20) as usize;
                let nnames = u32le(&ed, 24) as usize;
                let (afun, anames, aords) = (u32le(&ed, 28) as u64, u32le(&ed, 32) as u64, u32le(&ed, 36) as u64);
                let mut fun = vec![0u8; nfun * 4];
                let mut names = vec![0u8; nnames * 4];
                let mut ords = vec![0u8; nnames * 2];
                if nfun < 100_000
                    && read(h, base + afun, &mut fun)
                    && read(h, base + anames, &mut names)
                    && read(h, base + aords, &mut ords)
                {
                    for i in 0..nnames {
                        let ord = u16le(&ords, i * 2) as usize;
                        if ord >= nfun {
                            continue;
                        }
                        let rva = u32le(&fun, ord * 4);
                        let mut nb = [0u8; 96];
                        if !read(h, base + u32le(&names, i * 4) as u64, &mut nb) {
                            continue;
                        }
                        let n = nb.iter().position(|&b| b == 0).unwrap_or(nb.len());
                        m.exports.push((rva, String::from_utf8_lossy(&nb[..n]).into_owned()));
                    }
                    m.exports.sort_unstable();
                }
            }
        }
        m
    }

    fn func(&self, rva: u32) -> Option<(u32, u32, u32)> {
        let i = self.funcs.partition_point(|f| f.0 <= rva);
        (i > 0 && rva < self.funcs[i - 1].1).then(|| self.funcs[i - 1])
    }

    pub fn export_name(&self, pc: u64) -> String {
        let rva = (pc - self.base) as u32;
        let i = self.exports.partition_point(|e| e.0 <= rva);
        if i > 0 {
            format!("{}!{}", self.name, self.exports[i - 1].1)
        } else {
            format!("{}!?", self.name)
        }
    }

    fn unwind_info(&mut self, h: HANDLE, rva: u32) -> Option<&Vec<u8>> {
        if !self.uinfo.contains_key(&rva) {
            let mut head = [0u8; 4];
            if !read(h, self.base + rva as u64, &mut head) {
                return None;
            }
            let count = head[2] as usize;
            let len = 4 + ((count + 1) & !1) * 2 + 12; // codes (even) + chained/handler room
            let mut b = vec![0u8; len];
            if !read(h, self.base + rva as u64, &mut b) {
                return None;
            }
            self.uinfo.insert(rva, b);
        }
        self.uinfo.get(&rva)
    }
}

/// GPRs in x64 order: rax rcx rdx rbx rsp rbp rsi rdi r8..r15.
pub struct Regs {
    pub r: [u64; 16],
    pub rip: u64,
}

/// One frame up. False at the end of the stack or on a bad read.
pub fn step(h: HANDLE, mods: &mut [Module], regs: &mut Regs) -> bool {
    let pc = regs.rip;
    let Some(m) = mods.iter_mut().find(|m| pc >= m.base && pc < m.end) else {
        return false;
    };
    let rva = (pc - m.base) as u32;
    let Some(mut f) = m.func(rva) else {
        // Leaf function: return address at rsp.
        let Some(ret) = rd_u64(h, regs.r[4]) else { return false };
        regs.rip = ret;
        regs.r[4] += 8;
        return ret != 0;
    };
    let mut first = true;
    loop {
        let off_in_fn = rva.wrapping_sub(f.0);
        let Some(ui) = m.unwind_info(h, f.2).cloned() else { return false };
        let flags = ui[0] >> 3;
        let prolog = ui[1] as u32;
        let count = ui[2] as usize;
        let frame_reg = (ui[3] & 15) as usize;
        let frame_off = ((ui[3] >> 4) as u64) * 16;
        // Frame pointer: rsp comes from it, if the prolog set it already.
        if frame_reg != 0 && first {
            let mut set = false;
            let mut i = 0;
            while i < count {
                let code_off = ui[4 + i * 2] as u32;
                let op = ui[5 + i * 2] & 15;
                if op == 3 && (off_in_fn >= code_off || off_in_fn >= prolog) {
                    set = true;
                }
                i += slots(op, ui[5 + i * 2] >> 4);
            }
            if set {
                regs.r[4] = regs.r[frame_reg].wrapping_sub(frame_off);
            }
        }
        let mut i = 0;
        while i < count {
            let code_off = ui[4 + i * 2] as u32;
            let opinfo = ui[5 + i * 2] >> 4;
            let op = ui[5 + i * 2] & 15;
            let n = slots(op, opinfo);
            // In the primary function, codes past the current offset have
            // not run yet (still in the prolog).
            let applies = !first || off_in_fn >= code_off || off_in_fn >= prolog;
            if applies {
                match op {
                    0 => {
                        let v = rd_u64(h, regs.r[4]).unwrap_or(0);
                        regs.r[opinfo as usize] = v;
                        regs.r[4] += 8;
                    }
                    1 => {
                        let sz = if opinfo == 0 {
                            u16le(&ui, 4 + (i + 1) * 2) as u64 * 8
                        } else {
                            u32le(&ui, 4 + (i + 1) * 2) as u64
                        };
                        regs.r[4] += sz;
                    }
                    2 => regs.r[4] += opinfo as u64 * 8 + 8,
                    3 => {}
                    4 => {
                        let o = u16le(&ui, 4 + (i + 1) * 2) as u64 * 8;
                        regs.r[opinfo as usize] = rd_u64(h, regs.r[4] + o).unwrap_or(0);
                    }
                    5 => {
                        let o = u32le(&ui, 4 + (i + 1) * 2) as u64;
                        regs.r[opinfo as usize] = rd_u64(h, regs.r[4] + o).unwrap_or(0);
                    }
                    10 => {
                        // Machine frame: rip and rsp from the interrupt frame.
                        let base = regs.r[4] + if opinfo == 1 { 8 } else { 0 };
                        regs.rip = rd_u64(h, base).unwrap_or(0);
                        regs.r[4] = rd_u64(h, base + 24).unwrap_or(0);
                        return regs.rip != 0;
                    }
                    _ => {}
                }
            }
            i += n;
        }
        if flags & 4 != 0 {
            // Chained: continue with the parent RUNTIME_FUNCTION.
            let o = 4 + ((count + 1) & !1) * 2;
            if ui.len() < o + 12 {
                return false;
            }
            f = (u32le(&ui, o), u32le(&ui, o + 4), u32le(&ui, o + 8));
            first = false;
            continue;
        }
        break;
    }
    let Some(ret) = rd_u64(h, regs.r[4]) else { return false };
    regs.rip = ret;
    regs.r[4] += 8;
    ret != 0
}

fn slots(op: u8, info: u8) -> usize {
    match op {
        1 => if info == 0 { 2 } else { 3 },
        4 => 2,
        5 => 3,
        8 => 2,
        9 => 3,
        _ => 1,
    }
}
