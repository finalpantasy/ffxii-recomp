//! Symbolic walk over one entry's code: tracks the operand stack so pushes, compares and calls can be
//! shown as expressions, and records variable reads, writes, compare sites and calls for the flag map.
use crate::ebp::{decode, Ebp, Entry, Ins};
use crate::ops::{Flow, Kind, OpTable};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Int(i32),
    Flt(f32),
    Var(u16),
    Addr(u16),
    Bin(&'static str, Box<Val>, Box<Val>),
    Un(&'static str, Box<Val>),
    A,
    X,
    Reg(&'static str),
    /// Result of a call that returns a value on the stack (CALL, CALLACT).
    Call(u32, Vec<Val>),
    Unk,
}

impl Val {
    pub fn text(&self) -> String {
        match self {
            Val::Int(i) => i.to_string(),
            Val::Flt(f) => format!("{f}f"),
            Val::Var(v) => format!("v{v}"),
            Val::Addr(v) => format!("&v{v}"),
            Val::Bin(o, a, b) => format!("({} {o} {})", a.text(), b.text()),
            Val::Un(o, a) => format!("{o}{}", a.text()),
            Val::A => "A".into(),
            Val::X => "X".into(),
            Val::Reg(r) => r.to_string(),
            Val::Call(id, a) => format!("sys_{id:x}({})", a.iter().map(|x| x.text()).collect::<Vec<_>>().join(", ")),
            Val::Unk => "?".into(),
        }
    }
    pub fn int(&self) -> Option<i32> {
        if let Val::Int(i) = self { Some(*i) } else { None }
    }
}

fn binop(name: &str) -> Option<&'static str> {
    Some(match name {
        "OPLOR" => "||",
        "OPLAND" => "&&",
        "OPOR" => "|",
        "OPEOR" => "^",
        "OPAND" => "&",
        "OPEQ" => "==",
        "OPNE" => "!=",
        "OPGT" => ">",
        "OPLS" => "<",
        "OPGTE" => ">=",
        "OPLSE" => "<=",
        "OPSLL" => "<<",
        "OPSRL" => ">>",
        "OPADD" => "+",
        "OPSUB" => "-",
        "OPMUL" => "*",
        "OPDIV" => "/",
        "OPMOD" => "%",
        _ => return None,
    })
}

#[derive(Debug, Clone)]
pub enum Event {
    Read { var: u16, off: usize, addr: bool },
    Write { var: u16, off: usize, value: Val },
    /// A comparison of a variable with a constant that feeds a branch or a logic op.
    Compare { var: u16, op: &'static str, k: i32, off: usize },
    Call { id: u32, off: usize, args: Vec<Val>, op: u8 },
    Branch { off: usize, cond: Val, target: Option<usize>, taken_when_true: bool },
}

pub struct Walk {
    pub ins: Vec<Ins>,
    pub notes: BTreeMap<usize, String>,
    pub events: Vec<Event>,
    pub error: Option<(usize, String)>,
}

/// Syscall id -> number of arguments it takes (learned from the corpus, see `flags::learn_arity`).
pub type Arity = BTreeMap<u32, u8>;

pub fn walk(d: &[u8], tab: &OpTable, e: &Ebp, en: &Entry, arity: &Arity) -> Walk {
    let (ins, error) = decode(d, tab, en.code, en.end);
    let mut targets: BTreeSet<usize> = en.labels.iter().copied().collect();
    targets.extend(en.funcs.iter().map(|f| f.start));
    let mut st: Vec<Val> = Vec::new();
    let mut y = Val::Unk;
    let mut notes = BTreeMap::new();
    let mut events = Vec::new();
    for i in &ins {
        if targets.contains(&i.off) {
            st.clear();
        }
        let Some(def) = tab.get(i.op) else { continue };
        let arg = i.arg.unwrap_or(0);
        let pop = |st: &mut Vec<Val>| st.pop().unwrap_or(Val::Unk);
        match def.name.as_str() {
            "PUSHII" => st.push(Val::Int(arg as u16 as i16 as i32)),
            "PUSHI" => st.push(e.int_const(d, arg as u16).map(Val::Int).unwrap_or(Val::Unk)),
            "PUSHF" => st.push(e.float_const(d, arg as u16).map(Val::Flt).unwrap_or(Val::Unk)),
            "PUSHV" | "PUSHDBG" => {
                events.push(Event::Read { var: arg as u16, off: i.off, addr: false });
                st.push(Val::Var(arg as u16));
            }
            "PUSHP" => {
                events.push(Event::Read { var: arg as u16, off: i.off, addr: true });
                st.push(Val::Addr(arg as u16));
            }
            "POPV" => {
                let v = pop(&mut st);
                notes.insert(i.off, format!("v{arg} = {}", v.text()));
                events.push(Event::Write { var: arg as u16, off: i.off, value: v });
            }
            "POPY" => y = pop(&mut st),
            "PUSHA" => st.push(Val::A),
            "PUSHX" => st.push(Val::X),
            "PUSHY" => st.push(Val::Reg("Y")),
            "PUSHI0" | "PUSHI1" | "PUSHI2" | "PUSHI3" | "PUSHF0" | "PUSHF1" | "PUSHF2" | "PUSHF3" => st.push(Val::Reg(match def.name.as_str() {
                "PUSHI0" => "I0",
                "PUSHI1" => "I1",
                "PUSHI2" => "I2",
                "PUSHI3" => "I3",
                "PUSHF0" => "F0",
                "PUSHF1" => "F1",
                "PUSHF2" => "F2",
                _ => "F3",
            })),
            n if binop(n).is_some() => {
                let b = pop(&mut st);
                let a = pop(&mut st);
                let o = binop(n).unwrap();
                if matches!(o, "==" | "!=" | ">" | "<" | ">=" | "<=") {
                    match (&a, &b) {
                        (Val::Var(v), Val::Int(k)) => events.push(Event::Compare { var: *v, op: o, k: *k, off: i.off }),
                        (Val::Int(k), Val::Var(v)) => events.push(Event::Compare { var: *v, op: flip(o), k: *k, off: i.off }),
                        _ => {}
                    }
                }
                st.push(Val::Bin(o, Box::new(a), Box::new(b)));
            }
            "OPNOT" => {
                let a = pop(&mut st);
                st.push(Val::Un("!", Box::new(a)));
            }
            "OPBNOT" | "OPUMINUS" | "OPFIXADRS" => {
                let a = pop(&mut st);
                st.push(Val::Un(if def.name == "OPUMINUS" { "-" } else { "~" }, Box::new(a)));
            }
            _ => match def.flow {
                Flow::Cond | Flow::Jump | Flow::Next | Flow::Ret | Flow::Halt => {
                    if def.kind == Kind::Call {
                        let n = arity.get(&arg).map(|&n| n as usize + usize::from(def.name.contains("ACT"))).unwrap_or(st.len()).min(st.len());
                        let args = st.split_off(st.len() - n);
                        if !arity.contains_key(&arg) {
                            st.clear();
                        }
                        let txt: Vec<String> = args.iter().map(|a| a.text()).collect();
                        notes.insert(i.off, format!("({})", txt.join(", ")));
                        if !def.name.ends_with("POPA") {
                            st.push(Val::Call(arg, args.clone()));
                        }
                        events.push(Event::Call { id: arg, off: i.off, args, op: i.op });
                    } else if def.pops < 0 {
                        st.clear();
                    } else {
                        let mut popped = Vec::new();
                        for _ in 0..def.pops {
                            popped.push(pop(&mut st));
                        }
                        for _ in 0..def.pushes {
                            st.push(Val::Unk);
                        }
                        if def.flow == Flow::Cond && !popped.is_empty() {
                            let c = popped[0].clone();
                            if let (true, Val::Var(v), Val::Int(k)) = (def.name.starts_with("POPCMPY"), &y, &c) {
                                let op = match def.name.as_str() { "POPCMPYEQJMP" => "==", "POPCMPYLOWJMP" => "<", "POPCMPYLOWEQJMP" => "<=", "POPCMPYHIGHJMP" => ">", _ => ">=" };
                                events.push(Event::Compare { var: *v, op, k: *k, off: i.off });
                            }
                            let tgt = crate::ebp::target(tab, en, i);
                            let (note, when_true) = match def.name.as_str() {
                                "POPXNCJMP" => (format!("if !{} goto {:#x}", c.text(), tgt.unwrap_or(0)), false),
                                "POPXCJMP" => (format!("if {} goto {:#x}", c.text(), tgt.unwrap_or(0)), true),
                                _ => (format!("Y vs {} -> {:#x}", c.text(), tgt.unwrap_or(0)), true),
                            };
                            notes.insert(i.off, note);
                            events.push(Event::Branch { off: i.off, cond: c, target: tgt, taken_when_true: when_true });
                        }
                    }
                }
            },
        }
        if matches!(def.flow, Flow::Ret | Flow::Jump | Flow::Halt) {
            st.clear();
        }
    }
    Walk { ins, notes, events, error }
}

fn flip(o: &'static str) -> &'static str {
    match o {
        ">" => "<",
        "<" => ">",
        ">=" => "<=",
        "<=" => ">=",
        x => x,
    }
}
