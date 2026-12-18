//! Syscall table and argument counts read from the game executable.
//!
//! The CALL opcodes resolve an id in 0x2621D0: the high bits pick one of 16 namespaces (pointer
//! table at 0x2B57EF0, filled by 0x3DC2D0), the low 12 bits index a table `{u32 count; u32 pad;
//! record[count]}` of 0x20-byte records `{start, poll, unused, result}`. `start` and `result` get the
//! operand stack in r9 and pop their own arguments, so the argument count is how far they lower the
//! stack's count (the dword at offset 0). A small abstract interpreter follows the stack pointer
//! through each handler and the callees that receive it.
use iced_x86::{Decoder, DecoderOptions, FlowControl, Instruction, InstructionInfoFactory, Mnemonic, OpAccess, OpKind, Register};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Table address per namespace (from 0x3DC2D0); every other namespace uses `DEFAULT_TABLE`.
pub const TABLES: &[(u32, u64)] = &[(0, 0x1EED700), (3, 0x1F281B0), (5, 0x1F29418), (7, 0x1F29440)];
pub const DEFAULT_TABLE: u64 = 0x1F26720;

/// Reads `n` bytes at a virtual address.
pub trait Image {
    fn read(&self, va: u64, n: usize) -> Option<&[u8]>;
}

impl Image for crate::exe::Pe {
    fn read(&self, va: u64, n: usize) -> Option<&[u8]> {
        self.bytes(va, n)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: u32,
    pub start: u64,
    pub poll: u64,
    pub result: u64,
}

fn u64_at(img: &dyn Image, va: u64) -> Option<u64> {
    img.read(va, 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()))
}

/// Parse one namespace's table at `va`. Ids are `ns << 12 | index`.
pub fn parse_table(img: &dyn Image, ns: u32, va: u64) -> Result<Vec<Record>, String> {
    let n = img.read(va, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| format!("syscall table {va:#x} is outside the image"))?;
    if n > 0x1000 {
        return Err(format!("syscall table {va:#x}: implausible count {n}"));
    }
    (0..n)
        .map(|i| {
            let r = va + 8 + 0x20 * i as u64;
            let q = |k: u64| u64_at(img, r + 8 * k).ok_or_else(|| format!("syscall table {va:#x}: record {i} is outside the image"));
            Ok(Record { id: ns << 12 | i, start: q(0)?, poll: q(1)?, result: q(3)? })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum V {
    Unk,
    /// The operand stack pointer.
    Stack,
    /// The stack's count, as read, plus a constant (the value is the depth delta it would store).
    Count(i32),
    /// Entry rsp plus an offset.
    Sp(i64),
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct State {
    regs: [V; 16],
    mem: BTreeMap<i64, V>,
    delta: i32,
    /// The last flag-setting instruction compared the count with zero (or 0x3f, the push limit).
    test: Test,
}

impl State {
    fn alive(&self) -> bool {
        self.regs.iter().chain(self.mem.values()).any(|v| matches!(v, V::Stack | V::Count(_)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Test {
    None,
    Empty,
    Full,
}

/// What a function does to the stack depth over all its paths.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Effect {
    pub deltas: BTreeSet<i32>,
    pub notes: BTreeSet<&'static str>,
}

pub struct Analyzer<'a> {
    img: &'a dyn Image,
    jumps: &'a HashMap<u64, Vec<u64>>,
    memo: HashMap<(u64, u8, u8), Effect>,
    active: HashSet<(u64, u8, u8)>,
    info: InstructionInfoFactory,
}

const ARG_REGS: [Register; 4] = [Register::RCX, Register::RDX, Register::R8, Register::R9];
const VOLATILE: [Register; 7] = [Register::RAX, Register::RCX, Register::RDX, Register::R8, Register::R9, Register::R10, Register::R11];
const STEP_LIMIT: usize = 40_000;

fn gpr(r: Register) -> Option<usize> {
    r.is_gpr().then(|| r.full_register().number())
}

impl<'a> Analyzer<'a> {
    pub fn new(img: &'a dyn Image, jumps: &'a HashMap<u64, Vec<u64>>) -> Self {
        Analyzer { img, jumps, memo: HashMap::new(), active: HashSet::new(), info: InstructionInfoFactory::new() }
    }

    fn decode(&self, va: u64) -> Option<Instruction> {
        let b = (1..=15).rev().find_map(|n| self.img.read(va, n))?;
        let mut d = Decoder::with_ip(64, b, va, DecoderOptions::NONE);
        let i = d.decode();
        (!i.is_invalid()).then_some(i)
    }

    /// Effect of the function at `va` when the registers in `reg_mask` (rcx, rdx, r8, r9) and the
    /// stack arguments in `stk_mask` (5th argument on) hold the operand stack pointer.
    pub fn effect(&mut self, va: u64, reg_mask: u8, stk_mask: u8) -> Effect {
        let key = (va, reg_mask, stk_mask);
        if let Some(e) = self.memo.get(&key) {
            return e.clone();
        }
        if !self.active.insert(key) {
            return Effect { deltas: [0].into(), notes: ["recursion"].into() };
        }
        let mut st = State { regs: [V::Unk; 16], mem: BTreeMap::new(), delta: 0, test: Test::None };
        st.regs[Register::RSP.number()] = V::Sp(0);
        for (k, r) in ARG_REGS.iter().enumerate() {
            if reg_mask >> k & 1 != 0 {
                st.regs[r.number()] = V::Stack;
            }
        }
        for k in 0..8 {
            if stk_mask >> k & 1 != 0 {
                st.mem.insert(0x28 + 8 * k as i64, V::Stack);
            }
        }
        let mut out = Effect::default();
        let mut work = vec![(va, st)];
        let mut seen = HashSet::new();
        let mut steps = 0;
        while let Some((mut ip, mut st)) = work.pop() {
            loop {
                if !st.alive() {
                    out.deltas.insert(st.delta);
                    break;
                }
                steps += 1;
                if steps > STEP_LIMIT || !(-32..=32).contains(&st.delta) {
                    out.notes.insert("unbounded");
                    work.clear();
                    break;
                }
                let Some(i) = self.decode(ip) else {
                    out.notes.insert("undecodable");
                    break;
                };
                let next = i.next_ip();
                match i.flow_control() {
                    FlowControl::Return => {
                        out.deltas.insert(st.delta);
                        break;
                    }
                    FlowControl::Interrupt | FlowControl::Exception => break,
                    FlowControl::Call | FlowControl::IndirectCall => {
                        let mut regs = 0u8;
                        for (k, r) in ARG_REGS.iter().enumerate() {
                            if st.regs[r.number()] == V::Stack {
                                regs |= 1 << k;
                            }
                        }
                        let mut stk = 0u8;
                        if let V::Sp(sp) = st.regs[Register::RSP.number()] {
                            for k in 0..8 {
                                if st.mem.get(&(sp + 0x20 + 8 * k)) == Some(&V::Stack) {
                                    stk |= 1 << k;
                                }
                            }
                        }
                        let mut callee = Effect { deltas: [0].into(), notes: BTreeSet::new() };
                        if regs != 0 || stk != 0 {
                            if i.flow_control() == FlowControl::Call {
                                callee = self.effect(i.near_branch_target(), regs, stk);
                            } else {
                                out.notes.insert("indirect-call");
                            }
                        }
                        for r in VOLATILE {
                            st.regs[r.number()] = V::Unk;
                        }
                        st.test = Test::None;
                        out.notes.extend(callee.notes.iter());
                        let mut ds: Vec<i32> = callee.deltas.into_iter().collect();
                        let Some(first) = ds.pop() else { break };
                        for d in ds {
                            let mut s = st.clone();
                            s.delta += d;
                            work.push((next, s));
                        }
                        st.delta += first;
                        ip = next;
                    }
                    FlowControl::UnconditionalBranch => ip = i.near_branch_target(),
                    FlowControl::IndirectBranch => {
                        match self.jumps.get(&ip) {
                            Some(t) => {
                                for &t in t {
                                    if seen.insert((t, st.clone())) {
                                        work.push((t, st.clone()));
                                    }
                                }
                            }
                            None => {
                                out.notes.insert("indirect-jump");
                                out.deltas.insert(st.delta);
                            }
                        }
                        break;
                    }
                    FlowControl::ConditionalBranch => {
                        let target = i.near_branch_target();
                        // The helpers skip a pop on an empty stack and a push on a full one (64); scripts do neither.
                        let only = match i.mnemonic() {
                            Mnemonic::Jle | Mnemonic::Je | Mnemonic::Js if st.test == Test::Empty => Some(next),
                            Mnemonic::Jge | Mnemonic::Jg if st.test == Test::Full => Some(next),
                            Mnemonic::Jg | Mnemonic::Jne | Mnemonic::Jns if st.test == Test::Empty => Some(target),
                            Mnemonic::Jl | Mnemonic::Jle if st.test == Test::Full => Some(target),
                            _ => None,
                        };
                        let to = only.unwrap_or(next);
                        if only.is_none() && seen.insert((target, st.clone())) {
                            work.push((target, st.clone()));
                        }
                        if !seen.insert((to, st.clone())) {
                            break;
                        }
                        ip = to;
                    }
                    _ => {
                        self.step(&i, &mut st, &mut out.notes);
                        ip = next;
                    }
                }
            }
        }
        self.active.remove(&key);
        self.memo.insert(key, out.clone());
        out
    }

    /// One instruction without control flow.
    fn step(&mut self, i: &Instruction, st: &mut State, notes: &mut BTreeSet<&'static str>) {
        enum Loc {
            Count,
            Slot(i64),
            Other,
        }
        let loc = |st: &State| -> Loc {
            let base = gpr(i.memory_base()).map(|r| st.regs[r]);
            match base {
                Some(V::Stack) if i.memory_displacement64() == 0 && i.memory_index() == Register::None => Loc::Count,
                Some(V::Sp(o)) if i.memory_index() == Register::None => Loc::Slot(o + i.memory_displacement64() as i64),
                _ => Loc::Other,
            }
        };
        let imm = |k: u32| -> Option<i64> {
            matches!(i.op_kind(k), OpKind::Immediate8 | OpKind::Immediate32 | OpKind::Immediate8to32 | OpKind::Immediate8to64 | OpKind::Immediate32to64).then(|| i.immediate(k) as i64)
        };
        let src = |st: &State, k: u32| -> V {
            match i.op_kind(k) {
                OpKind::Register => gpr(i.op_register(k)).map(|r| st.regs[r]).unwrap_or(V::Unk),
                OpKind::Memory => match loc(st) {
                    Loc::Count => V::Count(st.delta),
                    Loc::Slot(a) => st.mem.get(&a).copied().unwrap_or(V::Unk),
                    Loc::Other => V::Unk,
                },
                _ => V::Unk,
            }
        };
        let n = i.op_count();
        let dst_reg = (n > 0 && i.op0_kind() == OpKind::Register).then(|| gpr(i.op0_register())).flatten();
        let dst_mem = n > 0 && i.op0_kind() == OpKind::Memory;
        let was_test = st.test;
        st.test = Test::None;
        let rsp = Register::RSP.number();
        let mut new: Option<V> = None;
        match i.mnemonic() {
            Mnemonic::Test if n == 2 => {
                if matches!(src(st, 0), V::Count(_)) && i.op_kind(1) == OpKind::Register && i.op0_register() == i.op1_register() {
                    st.test = Test::Empty;
                }
            }
            Mnemonic::Cmp if matches!(src(st, 0), V::Count(_)) => match imm(1) {
                Some(0) => st.test = Test::Empty,
                Some(0x3f) => st.test = Test::Full,
                _ => {}
            },
            Mnemonic::Push => {
                let v = src(st, 0);
                if let V::Sp(o) = st.regs[rsp] {
                    st.regs[rsp] = V::Sp(o - 8);
                    st.mem.insert(o - 8, v);
                }
                return;
            }
            Mnemonic::Pop => {
                if let V::Sp(o) = st.regs[rsp] {
                    if let Some(r) = dst_reg {
                        st.regs[r] = st.mem.get(&o).copied().unwrap_or(V::Unk);
                    }
                    st.regs[rsp] = V::Sp(o + 8);
                }
                return;
            }
            Mnemonic::Mov | Mnemonic::Movsxd => {
                st.test = was_test; // mov keeps the flags
                let v = src(st, 1);
                if dst_mem {
                    match loc(st) {
                        Loc::Count => match v {
                            V::Count(d) => st.delta = d,
                            _ => {
                                notes.insert("count-overwritten");
                            }
                        },
                        Loc::Slot(a) => {
                            st.mem.insert(a, v);
                        }
                        Loc::Other => {
                            if v == V::Stack {
                                notes.insert("pointer-stored");
                            }
                        }
                    }
                    return;
                }
                new = Some(v);
            }
            Mnemonic::Lea => {
                st.test = was_test;
                new = Some(match (gpr(i.memory_base()).map(|r| st.regs[r]), i.memory_index()) {
                    (Some(V::Count(d)), Register::None) => V::Count(d.wrapping_add(i.memory_displacement64() as i32)),
                    (Some(V::Sp(o)), Register::None) => V::Sp(o + i.memory_displacement64() as i64),
                    (Some(V::Stack), Register::None) if i.memory_displacement64() == 0 => V::Stack,
                    _ => V::Unk,
                });
            }
            m @ (Mnemonic::Add | Mnemonic::Sub | Mnemonic::Inc | Mnemonic::Dec) => {
                let k = match m {
                    Mnemonic::Inc => Some(1),
                    Mnemonic::Dec => Some(-1),
                    Mnemonic::Add => imm(1),
                    _ => imm(1).map(|v| -v),
                };
                let cur = src(st, 0);
                let v = match (cur, k) {
                    (V::Count(d), Some(k)) => V::Count(d.wrapping_add(k as i32)),
                    (V::Sp(o), Some(k)) => V::Sp(o + k),
                    _ => V::Unk,
                };
                if dst_mem {
                    match (loc(st), v) {
                        (Loc::Count, V::Count(d)) => st.delta = d,
                        (Loc::Count, _) => {
                            notes.insert("count-overwritten");
                        }
                        (Loc::Slot(a), _) => {
                            st.mem.insert(a, v);
                        }
                        _ => {}
                    }
                    return;
                }
                new = Some(v);
            }
            _ => {}
        }
        if let (Some(r), Some(v)) = (dst_reg, new) {
            st.regs[r] = v;
            return;
        }
        // Anything else: forget every register and stack slot it writes.
        if dst_mem {
            if let Loc::Slot(a) = loc(st) {
                if matches!(i.mnemonic(), Mnemonic::Cmp | Mnemonic::Test) {
                } else {
                    st.mem.remove(&a);
                }
            }
        }
        for u in self.info.info(i).used_registers() {
            if matches!(u.access(), OpAccess::Write | OpAccess::CondWrite | OpAccess::ReadWrite | OpAccess::ReadCondWrite) {
                if let Some(r) = gpr(u.register()) {
                    if r != rsp {
                        st.regs[r] = V::Unk;
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Syscall {
    pub rec: Record,
    /// Address the arguments are popped at: `start` when present, else `result`.
    pub handler: u64,
    pub args: u8,
    /// Read from a single consistent stack effect (`exe`), or a best reading (`guess`).
    pub exact: bool,
    pub notes: Vec<String>,
}

impl Syscall {
    pub fn conf(&self) -> &'static str {
        if self.exact {
            "exe"
        } else {
            "guess"
        }
    }
}

/// Argument count of one record: what `start` and `result` pop together.
pub fn analyze(a: &mut Analyzer, rec: Record) -> Syscall {
    let mut total = 0i32;
    let mut exact = true;
    let mut notes = BTreeSet::new();
    for h in [rec.start, rec.result] {
        if h == 0 {
            continue;
        }
        let e = a.effect(h, 0b1000, 0);
        exact &= e.deltas.len() == 1 && e.notes.is_empty();
        if e.deltas.len() > 1 {
            notes.insert("paths-differ".to_string());
        }
        notes.extend(e.notes.iter().map(|s| s.to_string()));
        total += e.deltas.iter().next().copied().unwrap_or(0);
    }
    if total > 0 {
        exact = false;
        notes.insert("pushes".to_string());
    }
    let handler = if rec.start != 0 { rec.start } else { rec.result };
    Syscall { rec, handler, args: (-total).max(0) as u8, exact, notes: notes.into_iter().collect() }
}

/// Every syscall of every namespace the interpreter fills.
pub fn read_all(img: &dyn Image, jumps: &HashMap<u64, Vec<u64>>) -> Result<Vec<Syscall>, String> {
    let mut a = Analyzer::new(img, jumps);
    let mut out = Vec::new();
    let tables = TABLES.iter().copied().chain([(1u32, DEFAULT_TABLE)]);
    for (ns, va) in tables {
        for rec in parse_table(img, ns, va)? {
            if rec.start != 0 || rec.result != 0 {
                out.push(analyze(&mut a, rec));
            }
        }
    }
    out.sort_by_key(|s| s.rec.id);
    Ok(out)
}

/// `analysis/maps/jumptables.tsv`: jump instruction VA, comma-separated targets.
pub fn parse_jumptables(txt: &str) -> HashMap<u64, Vec<u64>> {
    let hex = |s: &str| u64::from_str_radix(s.trim(), 16).ok();
    txt.lines()
        .filter_map(|l| {
            let (j, t) = l.split_once('\t')?;
            let t: Vec<u64> = t.split(',').filter_map(hex).collect();
            (!t.is_empty()).then_some((hex(j)?, t))
        })
        .collect()
}

pub fn to_json(list: &[Syscall]) -> Value {
    let calls: Vec<Value> = list
        .iter()
        .map(|s| {
            let mut v = json!({"id": format!("{:#x}", s.rec.id), "handler": format!("{:#x}", s.handler), "args": s.args, "conf": s.conf()});
            if s.rec.start != 0 && s.rec.result != 0 {
                v["result"] = json!(format!("{:#x}", s.rec.result));
            }
            if !s.notes.is_empty() {
                v["notes"] = json!(s.notes);
            }
            v
        })
        .collect();
    json!({"about": "Syscalls and argument counts read from FFXII_TZA.exe (gtx evscript syscalls). conf exe = one consistent stack effect on every path.", "syscalls": calls})
}

/// Whether the code at `va` reaches `lo..hi` through direct calls and jumps, at most `depth` calls
/// deep. Used to find which syscalls end in a given module (the message window).
pub fn reaches(img: &dyn Image, va: u64, lo: u64, hi: u64, depth: u32) -> bool {
    let mut a = (vec![(va, depth)], HashMap::<u64, u32>::new());
    let mut steps = 0;
    while let Some((mut ip, d)) = a.0.pop() {
        loop {
            if (lo..hi).contains(&ip) {
                return true;
            }
            // revisit only with more depth left
            if a.1.get(&ip).is_some_and(|&seen| seen >= d) || steps > STEP_LIMIT {
                break;
            }
            a.1.insert(ip, d);
            steps += 1;
            let Some(i) = (1..=15).rev().find_map(|n| img.read(ip, n)).map(|b| Decoder::with_ip(64, b, ip, DecoderOptions::NONE).decode()) else { break };
            if i.is_invalid() {
                break;
            }
            match i.flow_control() {
                FlowControl::Return | FlowControl::Interrupt | FlowControl::Exception | FlowControl::IndirectBranch => break,
                FlowControl::UnconditionalBranch => ip = i.near_branch_target(),
                FlowControl::ConditionalBranch => {
                    a.0.push((i.near_branch_target(), d));
                    ip = i.next_ip();
                }
                FlowControl::Call => {
                    let t = i.near_branch_target();
                    if (lo..hi).contains(&t) {
                        return true;
                    }
                    if d > 0 {
                        a.0.push((t, d - 1));
                    }
                    ip = i.next_ip();
                }
                _ => ip = i.next_ip(),
            }
        }
    }
    false
}
