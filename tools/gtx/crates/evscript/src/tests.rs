//! Tests on synthetic scripts only: nothing here is game data.
use crate::cfg::{function_graphs, svg, EdgeKind};
use crate::dis::{listing, Opts};
use crate::ebp::{self, VarDesc};
use crate::ops::{builtin_ffxii, OpTable};
use crate::sym::{walk, Arity, Event, Val};
use serde_json::json;

fn w16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn w32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn at32(v: &mut [u8], o: usize, x: u32) {
    v[o..o + 4].copy_from_slice(&x.to_le_bytes());
}

pub struct Func<'a> {
    pub name: &'a str,
    pub code: Vec<u8>,
}

/// Build a one-entry EBP2 with the given functions, label offsets (relative to the entry's code), integer
/// constants, variable descriptors and text strings.
pub fn synth(funcs: &[Func], labels: &[u32], ints: &[i32], vars: &[u32], texts: &[&[u8]]) -> Vec<u8> {
    let mut f = vec![0u8; 0x80];
    f[0..4].copy_from_slice(b"EBP2");
    f[0x10] = 0x80;
    let s = 0x80usize;
    let mut sec = vec![0u8; 0x24 * 4];
    let mut put = |sec: &mut Vec<u8>, b: &[u8]| {
        while sec.len() % 4 != 0 {
            sec.push(0);
        }
        let o = sec.len();
        sec.extend_from_slice(b);
        o
    };
    let author = put(&mut sec, b"synth\0");
    let src = put(&mut sec, b"synthetic.src\0");
    let mut names = Vec::new();
    let mut name_offs = Vec::new();
    for fu in funcs {
        name_offs.push(names.len() as u32);
        names.extend_from_slice(fu.name.as_bytes());
        names.push(0);
    }
    let strings = put(&mut sec, &names);
    let mut it = Vec::new();
    w32(&mut it, ints.len() as u32);
    ints.iter().for_each(|&x| w32(&mut it, x as u32));
    let int_tab = put(&mut sec, &it);
    let mut ft = Vec::new();
    w32(&mut ft, 0);
    let float_tab = put(&mut sec, &ft);
    let mut vt = Vec::new();
    // 8-byte entries; the descriptor is the second word (read at var_tab + idx*8 + 4) and the first word of
    // entry 0 holds the count
    for (i, &d) in vars.iter().enumerate() {
        w32(&mut vt, if i == 0 { vars.len() as u32 } else { 0 });
        w32(&mut vt, d);
    }
    let var_tab = put(&mut sec, &vt);
    // code: functions back to back
    let mut code = Vec::new();
    let mut fstarts = Vec::new();
    for fu in funcs {
        fstarts.push(code.len() as u32);
        code.extend_from_slice(&fu.code);
    }
    let mut ftab = Vec::new();
    w32(&mut ftab, funcs.len() as u32);
    for (i, st) in fstarts.iter().enumerate() {
        w32(&mut ftab, name_offs[i]);
        w32(&mut ftab, *st);
    }
    let ftab_off = put(&mut sec, &ftab);
    let mut ltab = Vec::new();
    w32(&mut ltab, labels.len() as u32);
    labels.iter().for_each(|&l| w32(&mut ltab, l));
    let ltab_off = put(&mut sec, &ltab);
    let code_off = put(&mut sec, &code);
    let mut et = Vec::new();
    w32(&mut et, 1);
    let mut rec = [0u32; 12];
    rec[0] = 0x57;
    rec[2] = code_off as u32;
    rec[4] = ftab_off as u32;
    rec[5] = ltab_off as u32;
    rec.iter().for_each(|&x| w32(&mut et, x));
    let et_off = put(&mut sec, &et);
    at32(&mut sec, 2 * 4, author as u32);
    at32(&mut sec, 3 * 4, src as u32);
    at32(&mut sec, 6 * 4, et_off as u32);
    at32(&mut sec, 8 * 4, int_tab as u32);
    at32(&mut sec, 9 * 4, float_tab as u32);
    at32(&mut sec, 10 * 4, var_tab as u32);
    at32(&mut sec, 19 * 4, strings as u32);
    f.extend_from_slice(&sec);
    if !texts.is_empty() {
        while f.len() % 0x40 != 0 {
            f.push(0);
        }
        let t = f.len();
        let mut table = Vec::new();
        let mut body = Vec::new();
        let tsize = texts.len() * 4;
        for x in texts {
            w16(&mut table, (tsize + body.len()) as u16);
            w16(&mut table, 0);
            body.extend_from_slice(x);
            body.push(0);
        }
        f.extend_from_slice(&table);
        f.extend_from_slice(&body);
        at32(&mut f, 0x18, t as u32);
    }
    let _ = s;
    f
}

fn ins(op: u8, arg: Option<u16>) -> Vec<u8> {
    let mut v = vec![op];
    if let Some(a) = arg {
        w16(&mut v, a);
    }
    v
}
fn code(list: &[(u8, Option<u16>)]) -> Vec<u8> {
    list.iter().flat_map(|&(o, a)| ins(o, a)).collect()
}

const PUSHV: u8 = 0x48;
const POPV: u8 = 0x49;
const PUSHII: u8 = 0x4F;
const PUSHI: u8 = 0x4E;
const OPEQ: u8 = 0x0A;
const NOT_TAKEN: u8 = 0x5C; // POPXNCJMP
const JMP: u8 = 0x51;
const RET: u8 = 0x2D;
const CALLPOPA: u8 = 0x5D;
const POPY: u8 = 0x20;
const CASE_EQ: u8 = 0x52;

/// init: RET.  main: if (v0 == 1650) { v1 = 7; sys_20(5, 6) } ; loop back; RET.
/// v0 is the story variable (save block, offset 0, u16), v1 is a w4 s16 variable.
fn sample() -> Vec<u8> {
    let main = code(&[
        (PUSHV, Some(0)),        // 0
        (PUSHII, Some(1650)),    // 3
        (OPEQ, None),            // 6
        (NOT_TAKEN, Some(0)),    // 7  -> L0
        (PUSHII, Some(7)),       // 10
        (POPV, Some(1)),         // 13
        (PUSHII, Some(5)),       // 16
        (PUSHII, Some(6)),       // 19
        (CALLPOPA, Some(0x20)),  // 22
        (JMP, Some(1)),          // 25 -> L1 (backward)
        (RET, None),             // 28  <- L0
    ]);
    // functions: init at 0 (RET), main at 1
    let init = code(&[(RET, None)]);
    // labels relative to the code start: main starts at offset init.len() == 1
    let l0 = 1 + 28;
    let l1 = 1;
    synth(
        &[Func { name: "init", code: init }, Func { name: "main", code: main }],
        &[l0, l1],
        &[],
        &[0x2000_0000, 0x3400_0014],
        &[],
    )
}

fn arity() -> Arity {
    Arity::from([(0x20u32, 2u8)])
}

#[test]
fn builtin_table_is_complete_and_consistent() {
    let t = builtin_ffxii();
    assert_eq!(t.ops.len(), 100);
    for op in 0..100u8 {
        assert!(t.get(op).is_some(), "op {op:#x}");
    }
    assert_eq!(t.get(0x48).unwrap().name, "PUSHV");
    assert_eq!(t.get(0x5C).unwrap().name, "POPXNCJMP");
    // every opcode that jumps takes a label operand
    for d in t.ops.values() {
        if matches!(d.flow, crate::ops::Flow::Jump | crate::ops::Flow::Cond) {
            assert_eq!(d.kind, crate::ops::Kind::Label, "{}", d.name);
            assert_eq!(d.size, 2);
        }
        assert!(["exe", "exe-name", "guess"].contains(&d.conf.as_str()), "{} conf {}", d.name, d.conf);
    }
    // the conditional-guard and switch families
    assert_eq!(t.get(0x5C).unwrap().flow, crate::ops::Flow::Cond);
    assert_eq!(t.get(0x2D).unwrap().flow, crate::ops::Flow::Ret);
}

#[test]
fn parses_container() {
    let d = sample();
    let e = ebp::parse(&d).unwrap();
    assert_eq!(e.entries.len(), 1);
    let en = &e.entries[0];
    assert_eq!(en.funcs.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["init", "main"]);
    assert_eq!(en.labels.len(), 2);
    assert_eq!(en.funcs[1].start, en.code + 1);
    assert_eq!(e.author(&d), "synth");
    assert_eq!(e.source(&d), "synthetic.src");
    assert!(ebp::parse(b"nope").is_err());
    assert!(ebp::parse(&d[..0x60]).is_err());
}

#[test]
fn variable_descriptors() {
    let d = sample();
    let e = ebp::parse(&d).unwrap();
    let v0 = VarDesc(e.var_desc(&d, 0).unwrap());
    assert!(v0.is_story());
    assert_eq!(v0.text(), "save:u16+0x0");
    let v1 = VarDesc(e.var_desc(&d, 1).unwrap());
    assert!(!v1.is_story());
    assert_eq!(v1.text(), "w4:s16+0x14");
}

#[test]
fn symbolic_walk_finds_gate_write_and_call() {
    let d = sample();
    let e = ebp::parse(&d).unwrap();
    let t = builtin_ffxii();
    let w = walk(&d, &t, &e, &e.entries[0], &arity());
    assert!(w.error.is_none());
    assert!(w.events.iter().any(|ev| matches!(ev, Event::Compare { var: 0, op: "==", k: 1650, .. })));
    assert!(w.events.iter().any(|ev| matches!(ev, Event::Write { var: 1, value: Val::Int(7), .. })));
    let call = w.events.iter().find_map(|ev| if let Event::Call { id, args, .. } = ev { Some((*id, args.clone())) } else { None }).unwrap();
    assert_eq!(call.0, 0x20);
    assert_eq!(call.1, vec![Val::Int(5), Val::Int(6)]);
    let n = w.notes.values().cloned().collect::<Vec<_>>().join("|");
    assert!(n.contains("if !(v0 == 1650) goto"), "{n}");
}

#[test]
fn unknown_arity_takes_the_whole_stack() {
    let d = sample();
    let e = ebp::parse(&d).unwrap();
    let w = walk(&d, &builtin_ffxii(), &e, &e.entries[0], &Arity::new());
    let args = w.events.iter().find_map(|ev| if let Event::Call { args, .. } = ev { Some(args.len()) } else { None }).unwrap();
    assert_eq!(args, 2);
}

#[test]
fn listing_shows_labels_functions_and_story() {
    let d = sample();
    let e = ebp::parse(&d).unwrap();
    let s = listing(&d, &builtin_ffxii(), &e, &Opts { text: true });
    assert!(s.contains("fn1 main:"));
    assert!(s.contains("L0:") && s.contains("L1:"));
    assert!(s.contains("PUSHV") && s.contains("STORY"));
    assert!(s.contains("POPXNCJMP"));
    assert!(s.contains("v1 = 7"));
}

#[test]
fn text_section_is_listed_and_decoded() {
    // "Hi" with a line break and a digit: H=0x27? A=0x20 so H=0x27, i=0x3A+8=0x42
    let d = synth(&[Func { name: "init", code: code(&[(RET, None)]) }], &[], &[], &[], &[&[0x27, 0x42, 0x02, 0x86], &[0x0F, 0x2F, 0x81, 0x80, 0x20]]);
    let e = ebp::parse(&d).unwrap();
    let strs = e.text_strings(&d);
    assert_eq!(strs.len(), 2);
    assert_eq!(crate::text::decode(&strs[0]), "Hi\\n1");
    assert_eq!(crate::text::decode(&strs[1]), "{0F 2F 81 80}A");
    let s = listing(&d, &builtin_ffxii(), &e, &Opts { text: true });
    assert!(s.contains("text[0] \"Hi\\n1\""));
    assert!(!listing(&d, &builtin_ffxii(), &e, &Opts { text: false }).contains("text[0] \""));
}

#[test]
fn switch_compares_are_attributed_to_the_variable() {
    // POPY (v0), then case 3 -> POPCMPYEQJMP
    let c = code(&[(PUSHV, Some(0)), (POPY, None), (PUSHII, Some(3)), (CASE_EQ, Some(0)), (RET, None)]);
    let d = synth(&[Func { name: "main", code: c }], &[10], &[], &[0x2000_0000], &[]);
    let e = ebp::parse(&d).unwrap();
    let w = walk(&d, &builtin_ffxii(), &e, &e.entries[0], &Arity::new());
    assert!(w.events.iter().any(|ev| matches!(ev, Event::Compare { var: 0, op: "==", k: 3, .. })));
}

#[test]
fn int_constants_and_calls_as_values() {
    let c = code(&[(PUSHI, Some(1)), (POPV, Some(0)), (RET, None)]);
    let d = synth(&[Func { name: "main", code: c }], &[], &[5, 123456], &[0x4000_0000], &[]);
    let e = ebp::parse(&d).unwrap();
    assert_eq!(e.int_const(&d, 1), Some(123456));
    let w = walk(&d, &builtin_ffxii(), &e, &e.entries[0], &Arity::new());
    assert!(w.events.iter().any(|ev| matches!(ev, Event::Write { var: 0, value: Val::Int(123456), .. })));
}

#[test]
fn truncated_code_is_reported_not_panicked() {
    let t = builtin_ffxii();
    let (v, err) = ebp::decode(&[0x4F, 0x01], &t, 0, 2);
    assert!(v.is_empty());
    assert!(err.unwrap().1.contains("past the end"));
    let (_, err) = ebp::decode(&[0xFE], &t, 0, 1);
    assert!(err.unwrap().1.contains("unknown opcode"));
}

#[test]
fn control_flow_graph_has_blocks_edges_and_a_back_edge() {
    let d = sample();
    let e = ebp::parse(&d).unwrap();
    let t = builtin_ffxii();
    let w = walk(&d, &t, &e, &e.entries[0], &arity());
    let gs = function_graphs(&d, &t, &e, &e.entries[0], &w);
    assert_eq!(gs.len(), 2);
    let g = &gs[1];
    assert_eq!(g.name, "main");
    // blocks: [0..10) guard, [10..28) body ending in the loop jump, [28..) ret
    assert_eq!(g.blocks.len(), 3, "{:?}", g.blocks);
    assert!(g.edges.iter().any(|&(a, b, k)| a == 0 && b == 2 && k == EdgeKind::Taken));
    assert!(g.edges.iter().any(|&(a, b, k)| a == 0 && b == 1 && k == EdgeKind::Fall));
    assert!(g.edges.iter().any(|&(a, b, k)| a == 1 && b == 0 && k == EdgeKind::Jump));
    let (_, back, _, _) = crate::cfg::layout(g);
    assert_eq!(back.iter().filter(|&&b| b).count(), 1);
    let s = svg(g);
    assert!(s.starts_with("<svg") && s.contains("stroke-dasharray"));
}

#[test]
fn html_page_is_self_contained() {
    let d = sample();
    let e = ebp::parse(&d).unwrap();
    let h = crate::cfg::page("t <x>", &d, &builtin_ffxii(), &e, &arity(), None);
    assert!(h.starts_with("<!doctype html>"));
    assert!(h.contains("t &lt;x&gt;"));
    for bad in ["<script", "src=", "href=", "@import", "url(http"] {
        assert!(!h.contains(bad), "{bad}");
    }
}

#[test]
fn adapter_table_decodes_another_encoding() {
    // A made-up game: 1-byte operands, absolute jumps; op 1 = PUSH n, op 2 = JNZ target, op 3 = END
    let v = json!({"game": "toy", "opcodes": [
        {"op": 1, "name": "PUSH", "size": 1, "kind": "raw"},
        {"op": "0x02", "name": "JNZ", "size": 1, "kind": "abs", "flow": "cond"},
        {"op": 3, "name": "END", "size": 0, "flow": "ret"}]});
    let t = OpTable::from_json(&v).unwrap();
    assert_eq!(t.game, "toy");
    let bytes = [1u8, 5, 2, 0, 3];
    let (ins, err) = ebp::decode(&bytes, &t, 0, bytes.len());
    assert!(err.is_none());
    assert_eq!(ins.iter().map(|i| t.get(i.op).unwrap().name.as_str()).collect::<Vec<_>>(), ["PUSH", "JNZ", "END"]);
    let en = ebp::Entry { idx: 0, raw: [0; 12], code: 0, end: 5, funcs: vec![], labels: vec![] };
    assert_eq!(ebp::target(&t, &en, &ins[1]), Some(0));
    assert!(OpTable::from_json(&json!({"opcodes": [{"op": 1, "size": 3}]})).is_err());
    assert!(OpTable::from_json(&json!({"opcodes": [{"op": 300}]})).is_err());
    assert!(OpTable::from_json(&json!({"nothing": 1})).is_err());
}

#[test]
fn arity_is_learned_from_statement_level_calls() {
    let main = code(&[(PUSHII, Some(1)), (PUSHII, Some(2)), (CALLPOPA, Some(0x30)), (PUSHII, Some(1)), (PUSHII, Some(2)), (CALLPOPA, Some(0x30)), (PUSHII, Some(3)), (PUSHII, Some(4)), (CALLPOPA, Some(0x30)), (RET, None)]);
    let d = synth(&[Func { name: "main", code: main }], &[], &[], &[], &[]);
    let e = ebp::parse(&d).unwrap();
    let s = crate::flags::Script { name: "x".into(), data: d, ebp: e };
    let m = crate::flags::learn_arity(&[s], &builtin_ffxii());
    assert_eq!(m[&0x30].0, 2);
    assert_eq!(m[&0x30].2, 3);
}

#[test]
fn exe_table_reader_on_a_synthetic_image() {
    use crate::{exe::Pe, exeops};
    // one section at rva 0x1000 holding: names, a 2-record op table and a 2-entry jump table
    let base = 0x40_0000u64;
    let mut sec = vec![0u8; 0x400];
    sec[0x200..0x205].copy_from_slice(b"ALPHA");
    sec[0x210..0x214].copy_from_slice(b"BETA");
    let rec = |sec: &mut Vec<u8>, i: usize, name_off: u64, len: i16, ty: i16| {
        let o = i * 24;
        sec[o..o + 8].copy_from_slice(&(base + 0x1000 + name_off).to_le_bytes());
        sec[o + 16..o + 18].copy_from_slice(&len.to_le_bytes());
        sec[o + 18..o + 20].copy_from_slice(&ty.to_le_bytes());
    };
    rec(&mut sec, 0, 0x200, 1, 0);
    rec(&mut sec, 1, 0x210, 3, 8);
    sec[0x100..0x104].copy_from_slice(&0x1300u32.to_le_bytes());
    sec[0x104..0x108].copy_from_slice(&0x1310u32.to_le_bytes());
    let mut pe = vec![0u8; 0x400];
    pe[0..2].copy_from_slice(b"MZ");
    pe[0x3C] = 0x40;
    pe[0x40..0x44].copy_from_slice(b"PE\0\0");
    pe[0x46..0x48].copy_from_slice(&1u16.to_le_bytes()); // sections
    pe[0x54..0x56].copy_from_slice(&0xF0u16.to_le_bytes()); // optional header size
    pe[0x58..0x5A].copy_from_slice(&0x20Bu16.to_le_bytes());
    pe[0x58 + 24..0x58 + 32].copy_from_slice(&base.to_le_bytes());
    let sh = 0x58 + 0xF0;
    pe.resize(sh + 40, 0);
    pe[sh + 8..sh + 12].copy_from_slice(&0x400u32.to_le_bytes()); // virtual size
    pe[sh + 12..sh + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // rva
    pe[sh + 16..sh + 20].copy_from_slice(&0x400u32.to_le_bytes()); // raw size
    pe[sh + 20..sh + 24].copy_from_slice(&0x400u32.to_le_bytes()); // raw ptr (after headers)
    pe.resize(0x400, 0);
    pe.extend_from_slice(&sec);
    let img = Pe::parse(pe).unwrap();
    assert_eq!(img.base, base);
    let ops = exeops::read_at(&img, base + 0x1000, base + 0x1100, 2).unwrap();
    assert_eq!(ops[0].name, "ALPHA");
    assert_eq!(ops[1].name, "BETA");
    assert_eq!(ops[1].len, 3);
    assert_eq!(ops[1].operand_type, 8);
    assert_eq!(ops[1].handler, base + 0x1310);
    assert!(exeops::read_at(&img, base + 0x9000, base + 0x1100, 2).is_err());
    assert!(Pe::parse(b"not a pe".to_vec()).is_err());
}

mod syscall_table {
    use crate::syscalls::{analyze, parse_table, Analyzer, Image, Record};
    use std::collections::{BTreeMap, HashMap};

    struct Mem(BTreeMap<u64, Vec<u8>>);
    impl Image for Mem {
        fn read(&self, va: u64, n: usize) -> Option<&[u8]> {
            let (&base, b) = self.0.range(..=va).next_back()?;
            b.get((va - base) as usize..(va - base) as usize + n)
        }
    }

    const POP: u64 = 0x2000;
    const PUSH: u64 = 0x2100;
    const TWO_POPS: u64 = 0x1000;
    const DEFAULTED: u64 = 0x1100;
    const MAYBE: u64 = 0x1200;

    fn rel(op: u8, at: u64, to: u64) -> Vec<u8> {
        let mut v = vec![op];
        v.extend_from_slice(&((to as i64 - at as i64 - 5) as i32).to_le_bytes());
        v
    }

    fn image() -> Mem {
        let mut m = BTreeMap::new();
        // mov eax,[rcx]; test eax,eax; jle ret; dec eax; mov [rcx],eax; ret
        m.insert(POP, vec![0x8B, 0x01, 0x85, 0xC0, 0x7E, 0x04, 0xFF, 0xC8, 0x89, 0x01, 0xC3]);
        // movsxd rax,[rcx]; cmp eax,0x3f; jge ret; inc dword [rcx]; ret
        m.insert(PUSH, vec![0x48, 0x63, 0x01, 0x83, 0xF8, 0x3F, 0x7D, 0x02, 0xFF, 0x01, 0xC3]);
        // push rbx; mov rbx,r9; (mov rcx,rbx; call pop) twice; pop rbx; ret
        let mut a = vec![0x53, 0x4C, 0x89, 0xCB];
        for _ in 0..2 {
            a.extend([0x48, 0x89, 0xD9]);
            let at = TWO_POPS + a.len() as u64;
            a.extend(rel(0xE8, at, POP));
        }
        a.extend([0x5B, 0xC3]);
        m.insert(TWO_POPS, a);
        // push rbx; mov rbx,r9; mov rcx,rbx; call push; mov r9,rbx; pop rbx; jmp two_pops
        let mut b = vec![0x53, 0x4C, 0x89, 0xCB, 0x48, 0x89, 0xD9];
        let at = DEFAULTED + b.len() as u64;
        b.extend(rel(0xE8, at, PUSH));
        b.extend([0x49, 0x89, 0xD9, 0x5B]);
        let at = DEFAULTED + b.len() as u64;
        b.extend(rel(0xE9, at, TWO_POPS));
        m.insert(DEFAULTED, b);
        // mov rcx,r9; test edx,edx; je ret; call pop; ret
        let mut c = vec![0x4C, 0x89, 0xC9, 0x85, 0xD2, 0x74, 0x05];
        let at = MAYBE + c.len() as u64;
        c.extend(rel(0xE8, at, POP));
        c.push(0xC3);
        m.insert(MAYBE, c);
        // table: count 3, then {start, poll, unused, result}
        let mut t = vec![3u8, 0, 0, 0, 0, 0, 0, 0];
        for rec in [[0, 0, 0, TWO_POPS], [DEFAULTED, 0, 0, 0], [0, 0, 0, MAYBE]] {
            for q in rec {
                t.extend_from_slice(&q.to_le_bytes());
            }
        }
        m.insert(0x3000, t);
        Mem(m)
    }

    #[test]
    fn table_records_and_ids() {
        let m = image();
        let t = parse_table(&m, 5, 0x3000).unwrap();
        assert_eq!(t.len(), 3);
        assert_eq!(t[0], Record { id: 0x5000, start: 0, poll: 0, result: TWO_POPS });
        assert_eq!(t[1].start, DEFAULTED);
        assert!(parse_table(&m, 0, 0x9999_0000).is_err());
    }

    #[test]
    fn argument_counts_and_confidence() {
        let m = image();
        let jumps = HashMap::new();
        let mut a = Analyzer::new(&m, &jumps);
        let got: Vec<_> = parse_table(&m, 0, 0x3000).unwrap().into_iter().map(|r| analyze(&mut a, r)).collect();
        assert_eq!((got[0].args, got[0].conf()), (2, "exe"));
        // one default pushed, two popped: the script supplies one
        assert_eq!((got[1].args, got[1].conf(), got[1].handler), (1, "exe", DEFAULTED));
        // a path that does not pop: the larger count, marked a guess
        assert_eq!((got[2].args, got[2].conf()), (1, "guess"));
        // the exported table is what `dis` reads
        let arity = crate::flags::parse_arity(&crate::syscalls::to_json(&got).to_string()).unwrap();
        assert_eq!(arity.get(&0), Some(&2));
        assert_eq!(arity.get(&1), Some(&1));
    }
}

mod text_refs {
    use crate::ops::{builtin_ffxii, OpTable, TextCall, FFXII_TEXT_CALLS};

    #[test]
    fn flagged_index_and_adapter_form() {
        let dialog = TextCall { id: 0x14a, arg: Some(1) };
        assert_eq!(dialog.index(0x0100_002C), Some(44));
        assert_eq!(dialog.index(7), Some(7));
        assert_eq!(dialog.index(0x0400_0001), None);
        assert_eq!(dialog.index(-1), None);
        let t = OpTable::from_json(&builtin_ffxii().to_json()).unwrap();
        assert_eq!(t.text_calls, FFXII_TEXT_CALLS.to_vec());
    }

    #[test]
    fn built_in_counts_come_from_the_exe_table() {
        let a = crate::flags::builtin_arity();
        assert_eq!(a.get(&0x82), Some(&5));
        assert_eq!(a.get(&0x14a), Some(&2));
    }
}
