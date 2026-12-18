//! gtx evscript: decode event scripts (FFXII EBP2 bytecode) into readable control flow.
//!
//! ```text
//! gtx evscript optable [--exe FFXII_TZA.exe] [--json]   opcode table; with --exe, re-check it against the interpreter
//! gtx evscript dis FILE.ebp [--no-text] [--json]         listing with variables, jumps and inlined text
//! gtx evscript flags DIR_OR_FILES.. [--story-writes TSV] flag/variable map across scripts
//! gtx evscript cfg FILE.ebp --out FILE.html              control-flow graph page (inline, no network)
//! gtx evscript text-calls DIR                            find which syscalls display text
//! gtx evscript arity DIR [--out FILE.json]               learn syscall argument counts (the built-in file came from this)
//! gtx evscript verify DIR                                structural check of every script (boundaries, ranges)
//! gtx evscript syscalls --exe FFXII_TZA.exe [--jumptables TSV] [--out FILE] [--reaches LO:HI] [--depth N]   syscall table and argument counts from the exe
//! ```
//! `--ops FILE.json` replaces the built-in opcode table (adapter for another game's bytecode).
use gtx_core::{flag, opt, positional, usage, Report};
use serde_json::{json, Value};

pub mod cfg;
pub mod dis;
pub mod ebp;
pub mod exe;
pub mod exeops;
pub mod flags;
pub mod ops;
pub mod sym;
pub mod syscalls;
pub mod text;
#[cfg(test)]
mod tests;

const VALUED: &[&str] = &["--exe", "--ops", "--out", "--game", "--story-writes", "--entry", "--text-calls", "--limit", "--only", "--jumptables", "--arity"];

pub fn load_table(args: &[String]) -> Result<ops::OpTable, String> {
    let mut t = match opt(args, "--ops") {
        Some(p) => {
            let txt = std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?;
            let v: Value = serde_json::from_str(&txt).map_err(|e| format!("{p}: {e}"))?;
            ops::OpTable::from_json(&v).map_err(|e| format!("{p}: {e}"))?
        }
        None => ops::builtin_ffxii(),
    };
    if let Some(tc) = opt(args, "--text-calls") {
        t.text_calls = tc.split(',').filter_map(|s| s.trim().strip_prefix("0x").map(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| s.trim().parse().ok())).map(|id| ops::TextCall { id, arg: None }).collect();
    }
    Ok(t)
}

pub fn run(args: &[String]) -> i32 {
    let Some(cmd) = args.first().map(|s| s.as_str()) else { return help() };
    let rest = &args[1..];
    match cmd {
        "optable" => cmd_optable(rest),
        "dis" => cmd_dis(rest),
        "flags" => flags::cmd(rest),
        "cfg" => cfg::cmd(rest),
        "text-calls" => flags::cmd_text_calls(rest),
        "arity" => flags::cmd_arity(rest),
        "verify" => flags::cmd_verify(rest),
        "syscalls" => cmd_syscalls(rest),
        _ => help(),
    }
}

fn help() -> i32 {
    usage("evscript", "optable [--exe EXE] | dis FILE.ebp [--no-text] [--json] | flags DIR.. [--story-writes TSV] | cfg FILE.ebp --out F.html | text-calls DIR   (--ops FILE.json for another game's opcode table)")
}

fn cmd_optable(args: &[String]) -> i32 {
    let tab = match load_table(args) {
        Ok(t) => t,
        Err(e) => return usage("evscript", &e),
    };
    let mut rep = Report::new("evscript-optable");
    rep.summary["game"] = json!(tab.game);
    rep.summary["opcodes"] = json!(tab.ops.len());
    if flag(args, "--json") || opt(args, "--exe").is_none() {
        rep.summary["table"] = tab.to_json()["opcodes"].clone();
    }
    if let Some(p) = opt(args, "--exe") {
        let pe = match std::fs::read(&p).map_err(|e| format!("{p}: {e}")).and_then(exe::Pe::parse) {
            Ok(x) => x,
            Err(e) => return usage("evscript", &e),
        };
        let raw = match exeops::read(&pe) {
            Ok(r) => r,
            Err(e) => return usage("evscript", &e),
        };
        let mut checked = Vec::new();
        for r in &raw {
            let Some(def) = tab.get(r.op) else {
                rep.finding("missing", format!("exe has opcode {:#04x} {} but the table does not", r.op, r.name), json!({}));
                continue;
            };
            let want_len = 1 + def.size as i16;
            // The exe's VM length is 0 for NOP/LABEL/TAG, which are decoded as one byte.
            let vm_len_ok = r.len == want_len || (r.len == 0 && want_len == 1);
            if def.name != r.name || !vm_len_ok {
                rep.finding("mismatch", format!("op {:#04x}: table {} len {} / exe {} len {}", r.op, def.name, want_len, r.name, r.len), json!({}));
            }
            checked.push(json!({"op": r.op, "name": r.name, "vm_len": r.len, "operand_type": r.operand_type,
                "stack_info": format!("{:#x}", r.stack_info), "handler": format!("{:#x}", r.handler), "conf": def.conf, "note": def.note}));
        }
        rep.summary["exe"] = json!({"table_va": format!("{:#x}", exeops::TABLE_VA), "jump_table_va": format!("{:#x}", exeops::JUMP_VA), "records": raw.len(), "rows": checked});
    }
    rep.finish()
}

fn cmd_dis(args: &[String]) -> i32 {
    let tab = match load_table(args) {
        Ok(t) => t,
        Err(e) => return usage("evscript", &e),
    };
    let pos = positional(args, VALUED);
    let Some(path) = pos.first() else { return help() };
    let d = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => return usage("evscript", &format!("{path}: {e}")),
    };
    let e = match ebp::parse(&d) {
        Ok(e) => e,
        Err(m) => return usage("evscript", &format!("{path}: {m}")),
    };
    if flag(args, "--json") {
        println!("{}", serde_json::to_string_pretty(&dis::summary_json(&d, &tab, &e)).unwrap_or_default());
        return gtx_core::PASS;
    }
    print!("{}", dis::listing(&d, &tab, &e, &dis::Opts { text: !flag(args, "--no-text") }));
    gtx_core::PASS
}

fn cmd_syscalls(args: &[String]) -> i32 {
    let Some(exe) = opt(args, "--exe") else { return usage("evscript", "syscalls --exe FFXII_TZA.exe [--jumptables TSV] [--out FILE.json]") };
    let jt = opt(args, "--jumptables").unwrap_or_else(|| "analysis/maps/jumptables.tsv".into());
    let jumps = match std::fs::read_to_string(&jt) {
        Ok(t) => syscalls::parse_jumptables(&t),
        Err(_) => Default::default(),
    };
    let pe = match std::fs::read(&exe).map_err(|e| format!("{exe}: {e}")).and_then(exe::Pe::parse) {
        Ok(p) => p,
        Err(e) => return usage("evscript", &e),
    };
    let list = match syscalls::read_all(&pe, &jumps) {
        Ok(l) => l,
        Err(e) => return usage("evscript", &e),
    };
    // Compare with the old statistical counts (learned from the corpus, `arity`).
    let old = flags::parse_arity(flags::STATISTICAL_ARITY).unwrap_or_default();
    let by_id: std::collections::BTreeMap<u32, &syscalls::Syscall> = list.iter().map(|s| (s.rec.id, s)).collect();
    let mut differ = Vec::new();
    let (mut same, mut missing) = (0usize, 0usize);
    for (id, n) in &old {
        match by_id.get(id) {
            Some(s) if s.args == *n => same += 1,
            Some(s) => differ.push(json!({"id": format!("{id:#x}"), "exe": s.args, "statistics": n, "conf": s.conf(), "notes": s.notes})),
            None => missing += 1,
        }
    }
    if let Some(out) = opt(args, "--out") {
        if let Err(e) = std::fs::write(&out, format!("{}\n", syscalls::to_json(&list))) {
            return usage("evscript", &format!("{out}: {e}"));
        }
    }
    let reaching = match opt(args, "--reaches") {
        Some(r) => {
            let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok();
            let Some((lo, hi)) = r.split_once(':').and_then(|(a, b)| Some((hex(a)?, hex(b)?))) else { return usage("evscript", "--reaches LO:HI (hex addresses)") };
            let depth = opt(args, "--depth").and_then(|d| d.parse().ok()).unwrap_or(2);
            let ids: Vec<String> = list.iter().filter(|s| [s.rec.start, s.rec.result].iter().any(|&h| h != 0 && syscalls::reaches(&pe, h, lo, hi, depth))).map(|s| format!("{:#x}", s.rec.id)).collect();
            Some(ids)
        }
        None => None,
    };
    let mut rep = Report::new("evscript-syscalls");
    let exact = list.iter().filter(|s| s.exact).count();
    rep.summary = json!({"syscalls": list.len(), "exe": exact, "guess": list.len() - exact, "jumptables": jumps.len(),
        "statistics": {"ids": old.len(), "agree": same, "disagree": differ.len(), "not_in_table": missing}, "disagreements": differ, "reaching": reaching});
    rep.finish()
}
