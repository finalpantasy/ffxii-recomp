//! Listing output: every entry, function, label and instruction, with variables, constants,
//! jump targets and (optionally) game text inlined.
use crate::ebp::{self, Ebp, Entry, Ins, VarDesc};
use crate::ops::{Kind, OpTable};
use crate::sym::{walk, Event, Val};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub struct Opts {
    pub text: bool,
}

/// Operand rendered for a listing line.
pub fn operand(d: &[u8], tab: &OpTable, e: &Ebp, en: &Entry, i: &Ins) -> String {
    let Some(def) = tab.get(i.op) else { return String::new() };
    let Some(a) = i.arg else { return String::new() };
    match def.kind {
        Kind::Label => format!("L{a} (@{:#x})", en.labels.get(a as usize).copied().unwrap_or(0)),
        Kind::Var => match e.var_desc(d, a as u16) {
            Some(v) => format!("v{a} [{}]{}", VarDesc(v).text(), if VarDesc(v).is_story() { " STORY" } else { "" }),
            None => format!("v{a} [?]"),
        },
        Kind::IntConst => format!("#{a} = {}", e.int_const(d, a as u16).map(|k| k.to_string()).unwrap_or("?".into())),
        Kind::Float => format!("#{a} = {}", e.float_const(d, a as u16).map(|k| k.to_string()).unwrap_or("?".into())),
        Kind::Imm => format!("{}", a as u16 as i16),
        Kind::Call => format!("{a:#x}"),
        Kind::Abs | Kind::Rel => ebp::target(tab, en, i).map(|t| format!("@{t:#x}")).unwrap_or_default(),
        _ => format!("{a:#x}"),
    }
}

pub fn listing(d: &[u8], tab: &OpTable, e: &Ebp, o: &Opts) -> String {
    let strings = e.text_strings(d);
    let mut out = String::new();
    out += &format!("; script section @{:#x}  author {:?}  source {:?}\n", e.s, e.author(d), e.source(d));
    out += &format!("; {} entries, {} text strings, var table @{:#x}, int table @{:#x}, float table @{:#x}\n", e.entries.len(), e.text_strings(d).len(), e.var_tab, e.int_tab, e.float_tab);
    for en in &e.entries {
        out += &format!("\n; ===== entry {} id {:#x} flags {:#x} code {:#x}..{:#x} funcs {} labels {}\n", en.idx, en.raw[0], en.raw[1], en.code, en.end, en.funcs.len(), en.labels.len());
        let w = walk(d, tab, e, en, crate::flags::builtin_arity());
        let mut fstart: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (k, f) in en.funcs.iter().enumerate() {
            fstart.entry(f.start).or_default().push(format!("fn{k} {}", f.name));
        }
        let mut lab: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (k, &l) in en.labels.iter().enumerate() {
            lab.entry(l).or_default().push(k);
        }
        let calls: BTreeMap<usize, (u32, &Vec<Val>)> = w.events.iter().filter_map(|ev| if let Event::Call { id, off, args, .. } = ev { Some((*off, (*id, args))) } else { None }).collect();
        for i in &w.ins {
            if let Some(n) = fstart.get(&i.off) {
                for n in n {
                    out += &format!("\n{n}:   ; @{:#x}\n", i.off);
                }
            }
            if let Some(ls) = lab.get(&i.off) {
                for l in ls {
                    out += &format!("L{l}:\n");
                }
            }
            let def = tab.get(i.op).unwrap();
            let raw = match i.arg {
                Some(a) => format!("{:02x} {:04x}", i.op, a),
                None => format!("{:02x}     ", i.op),
            };
            let mut line = format!("  {:06x}  {raw}  {:<16} {}", i.off, def.name, operand(d, tab, e, en, i));
            if let Some(n) = w.notes.get(&i.off) {
                line += &format!("   ; {n}");
            }
            if let Some((id, args)) = calls.get(&i.off) {
                if let Some(tc) = tab.text_calls.iter().find(|t| t.id == *id) {
                    for (p, a) in args.iter().enumerate() {
                        let Val::Int(v) = a else { continue };
                        if tc.arg.is_some_and(|x| x != p) {
                            continue;
                        }
                        let Some((k, s)) = tc.index(*v).and_then(|k| Some((k, strings.get(k)?))) else { continue };
                        // without text, a reference only: index and length, nothing of the story
                        if o.text {
                            line += &format!("   ; text[{k}] \"{}\"", crate::text::decode(s));
                        } else {
                            line += &format!("   ; text[{k}] len={}", s.len());
                        }
                    }
                }
            }
            out += &line;
            out.push('\n');
        }
        if let Some((at, why)) = &w.error {
            out += &format!("  ; DECODE STOPPED at {at:#x}: {why}\n");
        }
    }
    if o.text {
        let all = e.text_strings(d);
        if !all.is_empty() {
            out += "\n; ===== text section (index: string; attributes are in the section table)\n";
            for (k, s) in all.iter().enumerate() {
                out += &format!(";   text[{k}] \"{}\"\n", crate::text::decode(s));
            }
        }
    }
    out
}

pub fn summary_json(d: &[u8], tab: &OpTable, e: &Ebp) -> Value {
    let mut ents = Vec::new();
    for en in &e.entries {
        let w = walk(d, tab, e, en, crate::flags::builtin_arity());
        ents.push(json!({"idx": en.idx, "id": en.raw[0], "flags": en.raw[1], "code": en.code, "end": en.end,
            "functions": en.funcs.iter().map(|f| json!({"name": f.name, "start": f.start})).collect::<Vec<_>>(),
            "labels": en.labels.len(), "instructions": w.ins.len(), "error": w.error.as_ref().map(|(a, m)| format!("{a:#x}: {m}"))}));
    }
    json!({"script_section": e.s, "author": e.author(d), "source": e.source(d), "strings": e.text_strings(d).len(), "entries": ents})
}
