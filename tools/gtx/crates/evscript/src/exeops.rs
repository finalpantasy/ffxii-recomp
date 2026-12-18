//! Stage 1: read the interpreter's own opcode table and dispatch table from the executable.
//!
//! Evidence (FFXII TZA 1.0.4.0, absolute VAs, image base 0x120000):
//! - the interpreter loop at 0x25E570 fetches `byte [pc]`, reads a u16 operand when op >= 0x47,
//!   dispatches `op <= 0x63` through the dword RVA table at 0x261DF8, then advances pc by the i16
//!   at `0x1EFEA60 + op*24`;
//! - that i16 is the `len` field of 24-byte records starting at 0x1EFEA50:
//!   `{char* name; u64 stack_info; i16 len; i16 operand_type; u32 pad}`.
use crate::exe::Pe;
use serde_json::{json, Value};

pub const TABLE_VA: u64 = 0x1EFEA50;
pub const JUMP_VA: u64 = 0x261DF8;
pub const COUNT: usize = 100;

#[derive(Debug, Clone)]
pub struct RawOp {
    pub op: u8,
    pub name: String,
    pub stack_info: u64,
    pub len: i16,
    pub operand_type: i16,
    pub handler: u64,
}

pub fn read(pe: &Pe) -> Result<Vec<RawOp>, String> {
    read_at(pe, TABLE_VA, JUMP_VA, COUNT)
}

/// Same, for an image whose tables sit elsewhere (tests, other builds of the game).
pub fn read_at(pe: &Pe, table_va: u64, jump_va: u64, count: usize) -> Result<Vec<RawOp>, String> {
    let mut v = Vec::new();
    for i in 0..count {
        let rec = table_va + 24 * i as u64;
        let nptr = pe.u64(rec).ok_or("table outside image")?;
        let name = pe.cstr(nptr).ok_or_else(|| format!("op {i:#x}: name pointer {nptr:#x} unreadable"))?;
        let rva = pe.u32(jump_va + 4 * i as u64).ok_or("jump table outside image")?;
        v.push(RawOp {
            op: i as u8,
            name,
            stack_info: pe.u64(rec + 8).ok_or("short")?,
            len: pe.u16(rec + 16).ok_or("short")? as i16,
            operand_type: pe.u16(rec + 18).ok_or("short")? as i16,
            handler: pe.base + rva as u64,
        });
    }
    Ok(v)
}

pub fn to_json(ops: &[RawOp]) -> Value {
    Value::Array(
        ops.iter()
            .map(|o| json!({"op": o.op, "name": o.name, "len": o.len, "operand_type": o.operand_type,
                "stack_info": format!("{:#x}", o.stack_info), "handler": format!("{:#x}", o.handler)}))
            .collect(),
    )
}
