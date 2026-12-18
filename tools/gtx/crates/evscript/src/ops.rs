//! Opcode tables. The FFXII table is built in (`builtin_ffxii`); another game's table is loaded
//! from JSON (`OpTable::from_json`), which is the adapter point for GAW's FF9 script work.
//!
//! Confidence per opcode: `exe` = name, length and operand type read from the game's own table and
//! the handler read in the disassembly; `exe-name` = only name, length and type come from the exe
//! (handler not read, or it is the interpreter's no-op default at 0x25E60A); `guess` = meaning
//! inferred from the name and use, not from the handler.
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    None,
    /// Signed 16-bit immediate pushed as an integer.
    Imm,
    /// Index into the script's 32-bit integer constant table.
    IntConst,
    /// Index into the script's variable descriptor table.
    Var,
    /// Script function index or syscall id.
    Call,
    /// Index into the float constant table.
    Float,
    /// Request target operand (entry/function request).
    Req,
    /// Tag index.
    Tag,
    /// Index into the entry's label table.
    Label,
    /// Absolute code offset (adapters only).
    Abs,
    /// Signed offset from the end of the instruction (adapters only).
    Rel,
    /// Plain number.
    Raw,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::None => "none",
            Kind::Imm => "imm",
            Kind::IntConst => "intconst",
            Kind::Var => "var",
            Kind::Call => "call",
            Kind::Float => "float",
            Kind::Req => "req",
            Kind::Tag => "tag",
            Kind::Label => "label",
            Kind::Abs => "abs",
            Kind::Rel => "rel",
            Kind::Raw => "raw",
        }
    }
    fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "none" => Kind::None,
            "imm" => Kind::Imm,
            "intconst" => Kind::IntConst,
            "var" => Kind::Var,
            "call" => Kind::Call,
            "float" => Kind::Float,
            "req" => Kind::Req,
            "tag" => Kind::Tag,
            "label" => Kind::Label,
            "abs" => Kind::Abs,
            "rel" => Kind::Rel,
            "raw" => Kind::Raw,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Falls through to the next instruction.
    Next,
    /// Unconditional jump to the operand target.
    Jump,
    /// Jumps to the operand target or falls through.
    Cond,
    /// Ends the function.
    Ret,
    /// Stops the thread (does not fall through).
    Halt,
}

impl Flow {
    pub fn name(self) -> &'static str {
        match self {
            Flow::Next => "next",
            Flow::Jump => "jump",
            Flow::Cond => "cond",
            Flow::Ret => "ret",
            Flow::Halt => "halt",
        }
    }
    fn parse(s: &str) -> Option<Flow> {
        Some(match s {
            "next" => Flow::Next,
            "jump" => Flow::Jump,
            "cond" => Flow::Cond,
            "ret" => Flow::Ret,
            "halt" => Flow::Halt,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct OpDef {
    pub op: u8,
    pub name: String,
    /// Operand bytes after the opcode byte (0, 1, 2 or 4), little-endian.
    pub size: u8,
    pub kind: Kind,
    pub flow: Flow,
    pub conf: String,
    pub note: String,
    /// Values popped from the operand stack (-1: the instruction consumes the whole stack, as calls do).
    pub pops: i8,
    /// Values pushed.
    pub pushes: i8,
    /// Interpreter handler VA (FFXII built-in table only).
    pub handler: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct OpTable {
    pub game: String,
    pub ops: BTreeMap<u8, OpDef>,
    /// Syscalls that show a string of the script's text section (inline it in listings).
    pub text_calls: Vec<TextCall>,
}

/// A text-showing syscall. With `arg` (push order, 0 first) only that argument is the string index:
/// its low 24 bits, the high byte being 0 or 1 (the game pushes `0x01000000 | index`). Without `arg`
/// every integer argument in range is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextCall {
    pub id: u32,
    pub arg: Option<usize>,
}

impl TextCall {
    pub fn index(&self, v: i32) -> Option<usize> {
        match self.arg {
            Some(_) => (v as u32 >> 24 <= 1).then_some((v as u32 & 0xFF_FFFF) as usize),
            None => usize::try_from(v).ok(),
        }
    }
}

/// FFXII, confirmed in the running game: 0x82 shows a cutscene subtitle, 0x14a a dialog window.
pub const FFXII_TEXT_CALLS: [TextCall; 2] = [TextCall { id: 0x82, arg: Some(1) }, TextCall { id: 0x14a, arg: Some(1) }];

impl OpTable {
    pub fn get(&self, op: u8) -> Option<&OpDef> {
        self.ops.get(&op)
    }

    pub fn to_json(&self) -> Value {
        let calls: Vec<Value> = self.text_calls.iter().map(|c| match c.arg { Some(a) => json!({"id": c.id, "arg": a}), None => json!(c.id) }).collect();
        json!({"game": self.game, "text_calls": calls,
            "opcodes": self.ops.values().map(|o| json!({"op": o.op, "name": o.name, "size": o.size, "kind": o.kind.name(),
                "flow": o.flow.name(), "conf": o.conf, "note": o.note,
                "pops": o.pops, "pushes": o.pushes, "handler": o.handler.map(|h| format!("{h:#x}"))})).collect::<Vec<_>>()})
    }

    /// Adapter format: `{"game": "...", "text_calls": [..], "opcodes": [{"op": 72, "name": "PUSHV", "size": 2,
    /// "kind": "var", "flow": "next", "note": "..."}]}`. `op` may be a number or a "0x.." string.
    pub fn from_json(v: &Value) -> Result<OpTable, String> {
        let list = v["opcodes"].as_array().ok_or("opcode table: missing `opcodes` array")?;
        let mut ops = BTreeMap::new();
        for (i, o) in list.iter().enumerate() {
            let op = num(&o["op"]).ok_or_else(|| format!("opcodes[{i}]: bad `op`"))?;
            if op > 255 {
                return Err(format!("opcodes[{i}]: op {op} > 255"));
            }
            let size = o["size"].as_u64().unwrap_or(0) as u8;
            if ![0, 1, 2, 4].contains(&size) {
                return Err(format!("opcodes[{i}]: size must be 0, 1, 2 or 4"));
            }
            let kind = o["kind"].as_str().map(|s| Kind::parse(s).ok_or_else(|| format!("opcodes[{i}]: unknown kind {s}"))).transpose()?.unwrap_or(if size == 0 { Kind::None } else { Kind::Raw });
            let flow = o["flow"].as_str().map(|s| Flow::parse(s).ok_or_else(|| format!("opcodes[{i}]: unknown flow {s}"))).transpose()?.unwrap_or(Flow::Next);
            ops.insert(
                op as u8,
                OpDef { op: op as u8, name: o["name"].as_str().unwrap_or("?").to_string(), size, kind, flow, conf: o["conf"].as_str().unwrap_or("adapter").to_string(), note: o["note"].as_str().unwrap_or("").to_string(), pops: o["pops"].as_i64().unwrap_or(0) as i8, pushes: o["pushes"].as_i64().unwrap_or(0) as i8, handler: None },
            );
        }
        let text_calls = v["text_calls"].as_array().map(|a| a.iter().filter_map(|x| if x.is_object() { Some(TextCall { id: num(&x["id"])? as u32, arg: Some(x["arg"].as_u64()? as usize) }) } else { num(x).map(|n| TextCall { id: n as u32, arg: None }) }).collect()).unwrap_or_default();
        Ok(OpTable { game: v["game"].as_str().unwrap_or("custom").to_string(), ops, text_calls })
    }
}

fn num(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.strip_prefix("0x").map(|h| u64::from_str_radix(h, 16).ok()).unwrap_or_else(|| s.parse().ok()),
        _ => None,
    }
}

type Row = (u8, &'static str, u8, Kind, Flow, &'static str, &'static str);
use Flow::*;
use Kind as K;

/// (op, name, operand bytes, kind, flow, confidence, note). Names, sizes and kinds come from the exe table
/// (`gtx evscript optable --exe` re-checks every row); notes come from reading the handler.
const FFXII: &[Row] = &[
    (0x00, "NOP", 0, K::None, Next, "exe-name", "VM length 0: spends one instruction of the budget and does not advance (spins); never emitted by the compiler"),
    (0x01, "LABEL", 0, K::None, Next, "exe-name", "VM length 0, handler is the no-op default; never emitted (labels live in the label table)"),
    (0x02, "TAG", 0, K::None, Next, "exe-name", "VM length 0, no-op default; never emitted"),
    (0x03, "SYSHALT", 0, K::None, Halt, "exe", "handler 0x25E5EA sets thread flag 0x40 and rewinds pc onto itself: the thread stops here"),
    (0x04, "SYSTEM", 0, K::None, Next, "exe", "handler 0x25E649 pops one argument (0x267E10) and runs an engine call [guess: system request]"),
    (0x05, "OPLOR", 0, K::None, Next, "exe", "pop b, pop a, push (a != 0 || b != 0); stack_info 1/1 = integer operands"),
    (0x06, "OPLAND", 0, K::None, Next, "exe", "pop b, pop a, push (a != 0 && b != 0)"),
    (0x07, "OPOR", 0, K::None, Next, "exe", "bitwise or"),
    (0x08, "OPEOR", 0, K::None, Next, "exe", "bitwise xor"),
    (0x09, "OPAND", 0, K::None, Next, "exe", "bitwise and"),
    (0x0A, "OPEQ", 0, K::None, Next, "exe", "pop b, pop a, push a == b (int or float); gate PUSHV story, PUSHII n, OPEQ, POPXNCJMP confirmed against a live map"),
    (0x0B, "OPNE", 0, K::None, Next, "exe", "push a != b"),
    (0x0C, "OPGT", 0, K::None, Next, "exe", "push a > b"),
    (0x0D, "OPLS", 0, K::None, Next, "exe", "push a < b"),
    (0x0E, "OPGTE", 0, K::None, Next, "exe", "push a >= b"),
    (0x0F, "OPLSE", 0, K::None, Next, "exe", "push a <= b"),
    (0x10, "OPSLL", 0, K::None, Next, "exe", "shift left"),
    (0x11, "OPSRL", 0, K::None, Next, "exe", "shift right"),
    (0x12, "OPADD", 0, K::None, Next, "exe", "push a + b (int or float; stack_info 2/2)"),
    (0x13, "OPSUB", 0, K::None, Next, "exe", "push a - b"),
    (0x14, "OPMUL", 0, K::None, Next, "exe", "push a * b"),
    (0x15, "OPDIV", 0, K::None, Next, "exe", "push a / b"),
    (0x16, "OPMOD", 0, K::None, Next, "exe", "push a % b"),
    (0x17, "OPNOT", 0, K::None, Next, "exe", "logical not (stack_info 1/1)"),
    (0x18, "OPBNOT", 0, K::None, Next, "exe", "bitwise not; never emitted"),
    (0x19, "OPUMINUS", 0, K::None, Next, "exe-name", "no-op default handler; never emitted"),
    (0x1A, "OPFIXADRS", 0, K::None, Next, "exe-name", "no-op default handler; never emitted"),
    (0x1B, "PUSHA", 0, K::None, Next, "exe", "push register A (VM state +0x10)"),
    (0x1C, "POPA", 0, K::None, Next, "exe", "pop into register A; a float is truncated (cvttss2si)"),
    (0x1D, "PUSHX", 0, K::None, Next, "exe", "push register X (VM state +0x08)"),
    (0x1E, "PUSHY", 0, K::None, Next, "exe", "push register Y (VM state +0x0C); never emitted"),
    (0x1F, "POPX", 0, K::None, Next, "exe", "pop into register X; never emitted"),
    (0x20, "POPY", 0, K::None, Next, "exe", "pop into register Y; the POPCMPY* jumps compare against Y (switch statements)"),
    (0x21, "REQ", 0, K::None, Next, "guess", "request: start another script function as its own thread; pops its arguments (handler 0x25F493 pops three typed values)"),
    (0x22, "FREQ", 0, K::None, Next, "exe-name", "request variant (full/forced [guess]); never emitted"),
    (0x23, "TREQ", 0, K::None, Next, "exe-name", "request variant (timed/tagged [guess]); never emitted"),
    (0x24, "REQSW", 0, K::None, Next, "guess", "request and start-wait [guess from the name]"),
    (0x25, "FREQSW", 0, K::None, Next, "exe-name", "variant; never emitted"),
    (0x26, "TREQSW", 0, K::None, Next, "exe-name", "variant; never emitted"),
    (0x27, "REQEW", 0, K::None, Next, "guess", "request and end-wait: start a function and wait until it ends [guess from the name]"),
    (0x28, "FREQEW", 0, K::None, Next, "exe-name", "variant; never emitted"),
    (0x29, "TREQEW", 0, K::None, Next, "exe-name", "variant; never emitted"),
    (0x2A, "PREQ", 0, K::None, Next, "exe-name", "shares handler 0x26121A with PREQSW/PREQEW; never emitted"),
    (0x2B, "PREQSW", 0, K::None, Next, "exe-name", "see PREQ"),
    (0x2C, "PREQEW", 0, K::None, Next, "exe-name", "see PREQ"),
    (0x2D, "RET", 0, K::None, Ret, "exe", "return from the function (handler 0x261239 ends the thread when the call stack is empty)"),
    (0x2E, "RETN", 0, K::None, Ret, "exe", "return variant, handler 0x26131C [guess: return without waking waiters]"),
    (0x2F, "RETT", 0, K::None, Ret, "exe", "return variant, handler 0x2613DD; never emitted"),
    (0x30, "RETTN", 0, K::None, Ret, "exe", "return variant, handler 0x26147B"),
    (0x31, "DRET", 0, K::None, Ret, "exe-name", "no-op default handler; never emitted"),
    (0x32, "REQWAIT", 0, K::None, Next, "exe", "handler 0x261539 pops two values, requests that function on another object and records the wait in the VM state"),
    (0x33, "PREQWAIT", 0, K::None, Next, "exe-name", "pops one value (0x2615A6); never emitted"),
    (0x34, "REQCHG", 0, K::None, Next, "exe-name", "request change [guess]; handler 0x2615BA"),
    (0x35, "REQCANCEL", 0, K::None, Next, "exe-name", "request cancel [guess]; never emitted"),
    (0x36, "POPI0", 0, K::None, Next, "exe", "pop into thread integer register 0 ([ctx+0x64])"),
    (0x37, "POPI1", 0, K::None, Next, "exe", "pop into thread integer register 1 ([ctx+0x68])"),
    (0x38, "POPI2", 0, K::None, Next, "exe", "pop into thread integer register 2 ([ctx+0x6C])"),
    (0x39, "POPI3", 0, K::None, Next, "exe", "pop into thread integer register 3 ([ctx+0x70])"),
    (0x3A, "POPF0", 0, K::None, Next, "exe", "pop into thread float register 0"),
    (0x3B, "POPF1", 0, K::None, Next, "exe", "pop into thread float register 1"),
    (0x3C, "POPF2", 0, K::None, Next, "exe", "pop into thread float register 2"),
    (0x3D, "POPF3", 0, K::None, Next, "exe", "pop into thread float register 3"),
    (0x3E, "PUSHI0", 0, K::None, Next, "exe", "push thread integer register 0 ([ctx+0x64])"),
    (0x3F, "PUSHI1", 0, K::None, Next, "exe", "push thread integer register 1"),
    (0x40, "PUSHI2", 0, K::None, Next, "exe", "push thread integer register 2"),
    (0x41, "PUSHI3", 0, K::None, Next, "exe", "push thread integer register 3"),
    (0x42, "PUSHF0", 0, K::None, Next, "exe", "push thread float register 0"),
    (0x43, "PUSHF1", 0, K::None, Next, "exe", "push thread float register 1"),
    (0x44, "PUSHF2", 0, K::None, Next, "exe", "push thread float register 2"),
    (0x45, "PUSHF3", 0, K::None, Next, "exe", "push thread float register 3"),
    (0x46, "DVAR", 0, K::None, Next, "exe", "pops one value and passes it to the debug stub 0x16D6A0 (returns 0): a no-op in retail"),
    (0x47, "LONGCODESTART", 0, K::None, Next, "exe-name", "the loop reads a 16-bit operand for op >= 0x47 but the table length is 1; no-op default handler; never emitted"),
    (0x48, "PUSHV", 2, K::Var, Next, "exe", "push variable (descriptor index); handler calls 0x267FC0"),
    (0x49, "POPV", 2, K::Var, Next, "exe", "pop into variable; handler calls 0x267E60"),
    (0x4A, "PUSHDBG", 2, K::Var, Next, "exe", "debug variant of PUSHV (0x262440), emitted next to DVAR"),
    (0x4B, "PUSHP", 2, K::Var, Next, "exe", "push the address of a variable (0x268100) [guess: reference for array and pointer arguments]"),
    (0x4C, "PUSHTAG", 2, K::Tag, Next, "exe", "push a tag-table entry of the current entry (default 0x8000); never emitted"),
    (0x4D, "PUSHACT", 2, K::Tag, Next, "exe", "push an actor reference built from a tag entry; never emitted"),
    (0x4E, "PUSHI", 2, K::IntConst, Next, "exe", "push int32 constant: [script + hdr 0x20] + 4 + idx*4 (handler 0x261855)"),
    (0x4F, "PUSHII", 2, K::Imm, Next, "exe", "push the sign-extended 16-bit immediate (handler 0x26186D)"),
    (0x50, "PUSHF", 2, K::Float, Next, "exe", "push float constant: [script + hdr 0x24] + 4 + idx*4 (handler 0x26187D)"),
    (0x51, "JMP", 2, K::Label, Jump, "exe", "jump to label (0x3589E0 resolves label index to code address)"),
    (0x52, "POPCMPYEQJMP", 2, K::Label, Cond, "exe", "pop k; jump if Y == k (switch case)"),
    (0x53, "POPCMPYLOWJMP", 2, K::Label, Cond, "exe", "pop k; jump if Y < k"),
    (0x54, "POPCMPYLOWEQJMP", 2, K::Label, Cond, "exe", "pop k; jump if Y <= k"),
    (0x55, "POPCMPYHIGHJMP", 2, K::Label, Cond, "exe", "pop k; jump if Y > k"),
    (0x56, "POPCMPYHIGHEQJMP", 2, K::Label, Cond, "exe", "pop k; jump if Y >= k"),
    (0x57, "POP2CMPYBTWNJMP", 2, K::Label, Cond, "exe", "pop two bounds, order them; jump if lo <= Y <= hi (handler 0x26192C)"),
    (0x58, "CALL", 2, K::Call, Next, "exe", "call a script function or syscall by id (shared resolver 0x2621D0); if the call is still pending the pc is held and retried"),
    (0x59, "CALLACT", 2, K::Call, Next, "exe", "call on an actor: pops the actor first (into X), then as CALL"),
    (0x5A, "POPXJMP", 2, K::Label, Jump, "exe", "pop into X, jump (handler 0x261A52); never emitted"),
    (0x5B, "POPXCJMP", 2, K::Label, Cond, "exe", "pop into X; jump if X != 0"),
    (0x5C, "POPXNCJMP", 2, K::Label, Cond, "exe", "pop into X; jump if X == 0 (the `if` guard of every conditional)"),
    (0x5D, "CALLPOPA", 2, K::Call, Next, "exe", "CALL, then pop the return value into A when the call completed (handler 0x261ABB); the main syscall opcode"),
    (0x5E, "CALLACTPOPA", 2, K::Call, Next, "exe", "CALLACT, then pop the return value into A"),
    (0x5F, "REQALL", 2, K::Req, Next, "guess", "request every entry matching an id (handler 0x261B15) [guess: broadcast request]"),
    (0x60, "JMPINTERNAL", 2, K::Label, Jump, "exe", "shares the JMP handler; never emitted"),
    (0x61, "REQWAITALL", 2, K::Req, Next, "guess", "REQALL then wait (handler 0x261CCD)"),
    (0x62, "INCINITTAG", 2, K::Raw, Next, "exe", "handler 0x261D36 touches the init-tag counter [guess: increments the init/tag counter]"),
    (0x63, "REQIALL", 2, K::Req, Next, "guess", "REQALL variant, handler 0x261C12"),
];

pub fn builtin_ffxii() -> OpTable {
    let mut ops = BTreeMap::new();
    for &(op, name, size, kind, flow, conf, note) in FFXII {
        let (pops, pushes) = effect(name);
        ops.insert(op, OpDef { op, name: name.into(), size, kind, flow, conf: conf.into(), note: note.into(), pops, pushes, handler: None });
    }
    OpTable { game: "ffxii".into(), ops, text_calls: FFXII_TEXT_CALLS.to_vec() }
}

/// Operand-stack effect (pops, pushes) of a built-in opcode. -1 pops means "everything pushed so far in
/// the statement" (calls and requests take a variable number of arguments).
fn effect(name: &str) -> (i8, i8) {
    match name {
        "OPLOR" | "OPLAND" | "OPOR" | "OPEOR" | "OPAND" | "OPEQ" | "OPNE" | "OPGT" | "OPLS" | "OPGTE" | "OPLSE" | "OPSLL" | "OPSRL" | "OPADD" | "OPSUB" | "OPMUL" | "OPDIV" | "OPMOD" => (2, 1),
        "OPNOT" | "OPBNOT" | "OPUMINUS" | "OPFIXADRS" => (1, 1),
        "PUSHA" | "PUSHX" | "PUSHY" | "PUSHV" | "PUSHDBG" | "PUSHP" | "PUSHTAG" | "PUSHACT" | "PUSHI" | "PUSHII" | "PUSHF" | "PUSHI0" | "PUSHI1" | "PUSHI2" | "PUSHI3" | "PUSHF0" | "PUSHF1" | "PUSHF2" | "PUSHF3" => (0, 1),
        "POPA" | "POPX" | "POPY" | "POPV" | "POPI0" | "POPI1" | "POPI2" | "POPI3" | "POPF0" | "POPF1" | "POPF2" | "POPF3" | "DVAR" | "SYSTEM" | "POPCMPYEQJMP" | "POPCMPYLOWJMP" | "POPCMPYLOWEQJMP" | "POPCMPYHIGHJMP" | "POPCMPYHIGHEQJMP" | "POPXJMP" | "POPXCJMP" | "POPXNCJMP" | "PREQWAIT" => (1, 0),
        "POP2CMPYBTWNJMP" | "REQWAIT" => (2, 0),
        "CALL" | "CALLACT" | "CALLPOPA" | "CALLACTPOPA" | "REQ" | "FREQ" | "TREQ" | "REQSW" | "FREQSW" | "TREQSW" | "REQEW" | "FREQEW" | "TREQEW" | "PREQ" | "PREQSW" | "PREQEW" | "REQALL" | "REQWAITALL" | "REQIALL" | "REQCHG" | "REQCANCEL" => (-1, 0),
        _ => (0, 0),
    }
}
