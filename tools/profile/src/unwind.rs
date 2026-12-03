//! Remote x64 stack unwinding from a module's `.pdata`/`.xdata`, read out
//! of the target process (no dbghelp: its symbol loading stalled for minutes
//! on the 400+ MB recomp exe while a game thread sat suspended).
//!
//! Follows the documented x64 unwind rules: prologue codes not yet executed
//! at the sampled offset are skipped, chained unwind info is followed, a
//! frame register re-bases rsp, and an epilogue (add rsp / lea rsp / pops
//! followed by ret or jmp) is emulated when rip sits inside one. A function
//! with no table entry is a leaf: its return address is at [rsp].

use std::collections::HashMap;
use std::ffi::c_void;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;

pub fn read(h: HANDLE, a: u64, buf: &mut [u8]) -> bool {
    let mut got = 0usize;
    let ok = unsafe { ReadProcessMemory(h, a as *const c_void, buf.as_mut_ptr() as *mut c_void, buf.len(), &mut got) };
    ok != 0 && got == buf.len()
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// One module's function table: (begin, end, unwind info) RVAs, sorted.
pub struct Table {
    pub base: u64,
    pub size: u64,
    funcs: Vec<(u32, u32, u32)>,
}

impl Table {
    pub fn load(h: HANDLE, base: u64, size: u64) -> Table {
        let mut t = Table { base, size, funcs: Vec::new() };
        let mut hdr = [0u8; 0x400];
        if !read(h, base, &mut hdr) {
            return t;
        }
        let pe = u32_at(&hdr, 0x3C) as usize;
        if pe + 0x90 + 8 > hdr.len() {
            return t;
        }
        // PE32+: data directory 3 (exception) at optional header + 112 + 3*8.
        let opt = pe + 24;
        let dir = opt + 112 + 3 * 8;
        let (rva, len) = (u32_at(&hdr, dir) as u64, u32_at(&hdr, dir + 4) as usize);
        if rva == 0 || len == 0 {
            return t;
        }
        let mut pd = vec![0u8; len];
        if !read(h, base + rva, &mut pd) {
            return t;
        }
        t.funcs = pd
            .chunks_exact(12)
            .map(|c| (u32_at(c, 0), u32_at(c, 4), u32_at(c, 8)))
            .filter(|f| f.0 < f.1)
            .collect();
        t.funcs.sort_unstable_by_key(|f| f.0);
        t
    }

    fn find(&self, rva: u32) -> Option<(u32, u32, u32)> {
        let i = self.funcs.partition_point(|f| f.0 <= rva);
        if i == 0 {
            return None;
        }
        let f = self.funcs[i - 1];
        (rva < f.1).then_some(f)
    }
}

pub struct Regs {
    pub rip: u64,
    pub rsp: u64,
    pub r: [u64; 16], // rax rcx rdx rbx rsp rbp rsi rdi r8..r15
}

/// A copy of the top of the stack, read once per sample.
pub struct StackCopy {
    lo: u64,
    data: Vec<u8>,
}

impl StackCopy {
    pub fn new(cap: usize) -> StackCopy {
        StackCopy { lo: 0, data: vec![0; cap] }
    }

    /// Reads up to `cap` bytes from rsp, shrinking at page boundaries
    /// when the full range is not readable.
    pub fn fill(&mut self, h: HANDLE, rsp: u64) {
        self.lo = rsp;
        let mut n = self.data.capacity();
        self.data.resize(n, 0);
        while n >= 8 {
            if read(h, rsp, &mut self.data[..n]) {
                self.data.truncate(n);
                return;
            }
            // Cut to the end of the page containing rsp + n/2.
            let half = rsp + (n / 2) as u64;
            n = ((half & !0xFFF) - rsp) as usize;
            if n == 0 {
                n = (((rsp & !0xFFF) + 0x1000) - rsp) as usize;
                if !read(h, rsp, &mut self.data[..n]) {
                    self.data.clear();
                    return;
                }
                self.data.truncate(n);
                return;
            }
        }
        self.data.clear();
    }

    fn q(&self, h: HANDLE, a: u64) -> Option<u64> {
        if a >= self.lo && a + 8 <= self.lo + self.data.len() as u64 {
            let o = (a - self.lo) as usize;
            return Some(u64::from_le_bytes(self.data[o..o + 8].try_into().unwrap()));
        }
        let mut b = [0u8; 8];
        read(h, a, &mut b).then(|| u64::from_le_bytes(b))
    }
}

pub struct Unwinder {
    pub tables: Vec<Table>,
    info: HashMap<u64, Vec<u8>>, // unwind info by absolute address
    code: HashMap<u64, [u8; 32]>, // instruction bytes at rip, for epilogues
}

impl Unwinder {
    pub fn new() -> Unwinder {
        Unwinder { tables: Vec::new(), info: HashMap::new(), code: HashMap::new() }
    }

    pub fn add_module(&mut self, h: HANDLE, base: u64, size: u64) {
        if self.tables.iter().any(|t| t.base == base) {
            return;
        }
        self.tables.push(Table::load(h, base, size));
    }

    fn unwind_info(&mut self, h: HANDLE, a: u64) -> Option<&Vec<u8>> {
        if !self.info.contains_key(&a) {
            let mut head = [0u8; 4];
            if !read(h, a, &mut head) {
                return None;
            }
            let count = head[2] as usize;
            // header + codes (padded to even) + chained entry or handler
            let len = 4 + ((count + 1) & !1) * 2 + 12;
            let mut b = vec![0u8; len];
            if !read(h, a, &mut b) {
                b.truncate(4 + ((count + 1) & !1) * 2);
                if !read(h, a, &mut b) {
                    return None;
                }
            }
            self.info.insert(a, b);
        }
        self.info.get(&a)
    }

    fn code_at(&mut self, h: HANDLE, rip: u64) -> [u8; 32] {
        if let Some(c) = self.code.get(&rip) {
            return *c;
        }
        let mut b = [0u8; 32];
        if !read(h, rip, &mut b) {
            b = [0xCC; 32];
        }
        self.code.insert(rip, b);
        b
    }

    /// Emulates an epilogue at rip: optional `add rsp, imm` / `lea rsp,
    /// [reg+disp]`, then pops, then `ret` or a jmp. Returns false if the
    /// bytes are not an epilogue.
    fn try_epilogue(&mut self, h: HANDLE, st: &StackCopy, g: &mut Regs) -> bool {
        let c = self.code_at(h, g.rip);
        let mut i = 0usize;
        let mut rsp = g.rsp;
        let mut regs = g.r;
        // add rsp, imm8 / imm32
        if c[0] == 0x48 && c[1] == 0x83 && c[2] == 0xC4 {
            rsp = rsp.wrapping_add(c[3] as i8 as i64 as u64);
            i = 4;
        } else if c[0] == 0x48 && c[1] == 0x81 && c[2] == 0xC4 {
            rsp = rsp.wrapping_add(u32_at(&c, 3) as i32 as i64 as u64);
            i = 7;
        } else if (c[0] == 0x48 || c[0] == 0x49) && c[1] == 0x8D && (c[2] & 0x38) == 0x20 {
            // lea rsp, [reg + disp8/disp32]
            let modrm = c[2];
            let base = ((modrm & 7) | if c[0] == 0x49 { 8 } else { 0 }) as usize;
            if modrm & 7 == 4 {
                return false; // SIB form: leave it
            }
            match modrm >> 6 {
                1 => {
                    rsp = regs[base].wrapping_add(c[3] as i8 as i64 as u64);
                    i = 4;
                }
                2 => {
                    rsp = regs[base].wrapping_add(u32_at(&c, 3) as i32 as i64 as u64);
                    i = 7;
                }
                _ => return false,
            }
        }
        loop {
            if i >= 28 {
                return false;
            }
            let b = c[i];
            if (0x58..=0x5F).contains(&b) {
                let Some(v) = st.q(h, rsp) else { return false };
                regs[(b - 0x58) as usize] = v;
                rsp += 8;
                i += 1;
            } else if b == 0x41 && (0x58..=0x5F).contains(&c[i + 1]) {
                let Some(v) = st.q(h, rsp) else { return false };
                regs[(c[i + 1] - 0x58 + 8) as usize] = v;
                rsp += 8;
                i += 2;
            } else if b == 0xC3 || b == 0xC2 || (b == 0xF3 && c[i + 1] == 0xC3) {
                break;
            } else if b == 0xE9 || (b == 0x48 && c[i + 1] == 0xFF && c[i + 2] == 0x25) || (b == 0xFF && c[i + 1] == 0x25)
            {
                // tail jump: only an epilogue if something was popped/added
                if i == 0 {
                    return false;
                }
                break;
            } else {
                return false;
            }
        }
        let Some(ret) = st.q(h, rsp) else { return false };
        g.r = regs;
        g.rip = ret;
        g.rsp = rsp + 8;
        true
    }

    /// One frame up. Returns false when the stack cannot be unwound further.
    pub fn step(&mut self, h: HANDLE, st: &StackCopy, g: &mut Regs) -> bool {
        let Some(ti) = self.tables.iter().position(|t| g.rip >= t.base && g.rip < t.base + t.size) else {
            return false;
        };
        let base = self.tables[ti].base;
        let rva = (g.rip - base) as u32;
        let Some((begin, _end, uw)) = self.tables[ti].find(rva) else {
            // Leaf function without a table entry.
            let Some(ret) = st.q(h, g.rsp) else { return false };
            g.rip = ret;
            g.rsp += 8;
            return ret != 0;
        };
        let off = rva - begin;
        if off > 0 && self.try_epilogue(h, st, g) {
            return g.rip != 0;
        }
        let mut uw_addr = base + (uw & !1) as u64; // bit 0 marks an indirect entry
        let mut prolog_off = off;
        let mut first = true;
        g.r[4] = g.rsp;
        for _ in 0..32 {
            let Some(info) = self.unwind_info(h, uw_addr).cloned() else { return false };
            let flags = info[0] >> 3;
            let size_of_prolog = info[1] as u32;
            let count = info[2] as usize;
            let frame_reg = (info[3] & 0xF) as usize;
            let frame_off = ((info[3] >> 4) as u64) * 16;
            let mut k = 0usize;
            let in_prolog = first && prolog_off < size_of_prolog;
            while k < count {
                let co = info[4 + 2 * k] as u32;
                let op = info[5 + 2 * k] & 0xF;
                let opi = (info[5 + 2 * k] >> 4) as usize;
                let slots = match op {
                    1 => {
                        if opi == 0 {
                            2
                        } else {
                            3
                        }
                    }
                    4 | 8 => 2,
                    5 | 9 => 3,
                    6 => 2, // UWOP_EPILOG (v2): 2 slots
                    _ => 1,
                };
                if in_prolog && co > prolog_off {
                    k += slots;
                    continue;
                }
                let rsp = g.r[4];
                match op {
                    0 => {
                        // PUSH_NONVOL
                        let Some(v) = st.q(h, rsp) else { return false };
                        g.r[opi] = v;
                        g.r[4] = rsp + 8;
                    }
                    1 => {
                        let n = if opi == 0 {
                            u16_at(&info, 4 + 2 * (k + 1)) as u64 * 8
                        } else {
                            u32_at(&info, 4 + 2 * (k + 1)) as u64
                        };
                        g.r[4] = rsp + n;
                    }
                    2 => g.r[4] = rsp + opi as u64 * 8 + 8,
                    3 => g.r[4] = g.r[frame_reg].wrapping_sub(frame_off),
                    4 => {
                        let o = u16_at(&info, 4 + 2 * (k + 1)) as u64 * 8;
                        let Some(v) = st.q(h, rsp + o) else { return false };
                        g.r[opi] = v;
                    }
                    5 => {
                        let o = u32_at(&info, 4 + 2 * (k + 1)) as u64;
                        let Some(v) = st.q(h, rsp + o) else { return false };
                        g.r[opi] = v;
                    }
                    10 => {
                        // PUSH_MACHFRAME: rip and rsp from the machine frame.
                        let o = if opi != 0 { 8 } else { 0 };
                        let (Some(ip), Some(sp)) = (st.q(h, rsp + o), st.q(h, rsp + o + 24)) else { return false };
                        g.rip = ip;
                        g.rsp = sp;
                        return ip != 0;
                    }
                    _ => {}
                }
                k += slots;
            }
            let _ = frame_reg;
            if flags & 4 != 0 {
                // UNW_FLAG_CHAININFO: RUNTIME_FUNCTION after the codes.
                let o = 4 + ((count + 1) & !1) * 2;
                if info.len() < o + 12 {
                    return false;
                }
                uw_addr = base + (u32_at(&info, o + 8) & !1) as u64;
                prolog_off = u32::MAX;
                first = false;
                continue;
            }
            break;
        }
        let rsp = g.r[4];
        let Some(ret) = st.q(h, rsp) else { return false };
        g.rip = ret;
        g.rsp = rsp + 8;
        g.r[4] = g.rsp;
        ret != 0
    }
}
