//! Event / cutscene timeline tool: list EBP2 event scripts, decode a script into its text
//! timeline (the subtitle and dialog syscalls in code order), and edit one text line as a mod.
//!
//! Decoded and proven: the EBP2 entry table, function and label tables, the 100-opcode
//! instruction set (sizes from the gtx evscript table), integer constants, and the two text
//! syscalls (CALL 0x82 cutscene subtitle, 5 args; CALL 0x14A dialog, 2 args; argument 1 &
//! 0xFFFFFF is the text index). Not decoded: waits, camera and timing arguments, so timing
//! edits are refused; only text lines can be edited.
use super::textures::{arg_s, arg_u, name_match, schema, snapshot};
use crate::ops::Ctx;
use crate::textfmt;
use serde_json::{json, Value};

/// (name, operand bytes, operand kind, flow, pops (-1 unknown), pushes); index = opcode.
pub const OPS: [(&str, u8, &str, &str, i8, i8); 100] = [
    ("NOP", 0, "none", "next", 0, 0),
    ("LABEL", 0, "none", "next", 0, 0),
    ("TAG", 0, "none", "next", 0, 0),
    ("SYSHALT", 0, "none", "halt", 0, 0),
    ("SYSTEM", 0, "none", "next", 1, 0),
    ("OPLOR", 0, "none", "next", 2, 1),
    ("OPLAND", 0, "none", "next", 2, 1),
    ("OPOR", 0, "none", "next", 2, 1),
    ("OPEOR", 0, "none", "next", 2, 1),
    ("OPAND", 0, "none", "next", 2, 1),
    ("OPEQ", 0, "none", "next", 2, 1),
    ("OPNE", 0, "none", "next", 2, 1),
    ("OPGT", 0, "none", "next", 2, 1),
    ("OPLS", 0, "none", "next", 2, 1),
    ("OPGTE", 0, "none", "next", 2, 1),
    ("OPLSE", 0, "none", "next", 2, 1),
    ("OPSLL", 0, "none", "next", 2, 1),
    ("OPSRL", 0, "none", "next", 2, 1),
    ("OPADD", 0, "none", "next", 2, 1),
    ("OPSUB", 0, "none", "next", 2, 1),
    ("OPMUL", 0, "none", "next", 2, 1),
    ("OPDIV", 0, "none", "next", 2, 1),
    ("OPMOD", 0, "none", "next", 2, 1),
    ("OPNOT", 0, "none", "next", 1, 1),
    ("OPBNOT", 0, "none", "next", 1, 1),
    ("OPUMINUS", 0, "none", "next", 1, 1),
    ("OPFIXADRS", 0, "none", "next", 1, 1),
    ("PUSHA", 0, "none", "next", 0, 1),
    ("POPA", 0, "none", "next", 1, 0),
    ("PUSHX", 0, "none", "next", 0, 1),
    ("PUSHY", 0, "none", "next", 0, 1),
    ("POPX", 0, "none", "next", 1, 0),
    ("POPY", 0, "none", "next", 1, 0),
    ("REQ", 0, "none", "next", -1, 0),
    ("FREQ", 0, "none", "next", -1, 0),
    ("TREQ", 0, "none", "next", -1, 0),
    ("REQSW", 0, "none", "next", -1, 0),
    ("FREQSW", 0, "none", "next", -1, 0),
    ("TREQSW", 0, "none", "next", -1, 0),
    ("REQEW", 0, "none", "next", -1, 0),
    ("FREQEW", 0, "none", "next", -1, 0),
    ("TREQEW", 0, "none", "next", -1, 0),
    ("PREQ", 0, "none", "next", -1, 0),
    ("PREQSW", 0, "none", "next", -1, 0),
    ("PREQEW", 0, "none", "next", -1, 0),
    ("RET", 0, "none", "ret", 0, 0),
    ("RETN", 0, "none", "ret", 0, 0),
    ("RETT", 0, "none", "ret", 0, 0),
    ("RETTN", 0, "none", "ret", 0, 0),
    ("DRET", 0, "none", "ret", 0, 0),
    ("REQWAIT", 0, "none", "next", 2, 0),
    ("PREQWAIT", 0, "none", "next", 1, 0),
    ("REQCHG", 0, "none", "next", -1, 0),
    ("REQCANCEL", 0, "none", "next", -1, 0),
    ("POPI0", 0, "none", "next", 1, 0),
    ("POPI1", 0, "none", "next", 1, 0),
    ("POPI2", 0, "none", "next", 1, 0),
    ("POPI3", 0, "none", "next", 1, 0),
    ("POPF0", 0, "none", "next", 1, 0),
    ("POPF1", 0, "none", "next", 1, 0),
    ("POPF2", 0, "none", "next", 1, 0),
    ("POPF3", 0, "none", "next", 1, 0),
    ("PUSHI0", 0, "none", "next", 0, 1),
    ("PUSHI1", 0, "none", "next", 0, 1),
    ("PUSHI2", 0, "none", "next", 0, 1),
    ("PUSHI3", 0, "none", "next", 0, 1),
    ("PUSHF0", 0, "none", "next", 0, 1),
    ("PUSHF1", 0, "none", "next", 0, 1),
    ("PUSHF2", 0, "none", "next", 0, 1),
    ("PUSHF3", 0, "none", "next", 0, 1),
    ("DVAR", 0, "none", "next", 1, 0),
    ("LONGCODESTART", 0, "none", "next", 0, 0),
    ("PUSHV", 2, "var", "next", 0, 1),
    ("POPV", 2, "var", "next", 1, 0),
    ("PUSHDBG", 2, "var", "next", 0, 1),
    ("PUSHP", 2, "var", "next", 0, 1),
    ("PUSHTAG", 2, "tag", "next", 0, 1),
    ("PUSHACT", 2, "tag", "next", 0, 1),
    ("PUSHI", 2, "intconst", "next", 0, 1),
    ("PUSHII", 2, "imm", "next", 0, 1),
    ("PUSHF", 2, "float", "next", 0, 1),
    ("JMP", 2, "label", "jump", 0, 0),
    ("POPCMPYEQJMP", 2, "label", "cond", 1, 0),
    ("POPCMPYLOWJMP", 2, "label", "cond", 1, 0),
    ("POPCMPYLOWEQJMP", 2, "label", "cond", 1, 0),
    ("POPCMPYHIGHJMP", 2, "label", "cond", 1, 0),
    ("POPCMPYHIGHEQJMP", 2, "label", "cond", 1, 0),
    ("POP2CMPYBTWNJMP", 2, "label", "cond", 2, 0),
    ("CALL", 2, "call", "next", -1, 0),
    ("CALLACT", 2, "call", "next", -1, 0),
    ("POPXJMP", 2, "label", "jump", 1, 0),
    ("POPXCJMP", 2, "label", "cond", 1, 0),
    ("POPXNCJMP", 2, "label", "cond", 1, 0),
    ("CALLPOPA", 2, "call", "next", -1, 0),
    ("CALLACTPOPA", 2, "call", "next", -1, 0),
    ("REQALL", 2, "req", "next", -1, 0),
    ("JMPINTERNAL", 2, "label", "jump", 0, 0),
    ("REQWAITALL", 2, "req", "next", -1, 0),
    ("INCINITTAG", 2, "raw", "next", 0, 0),
    ("REQIALL", 2, "req", "next", -1, 0),
];

const SUBTITLE: u32 = 0x82;
const DIALOG: u32 = 0x14A;

fn u32a(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub struct Entry {
    pub id: u32,
    pub code: usize,
    pub end: usize,
    pub funcs: usize,
}

pub struct Script {
    pub s: usize,
    pub int_tab: usize,
    pub entries: Vec<Entry>,
}

pub fn parse(d: &[u8]) -> Result<Script, String> {
    if d.len() < 0x100 || &d[0..4] != b"EBP2" {
        return Err("not an EBP2 file".into());
    }
    let bad = |w: &str| format!("EBP2 truncated: {w}");
    let s = u32a(d, 0x10).ok_or_else(|| bad("section slot"))? as usize;
    if s == 0 {
        return Ok(Script { s: 0, int_tab: 0, entries: vec![] });
    }
    let hdr: Vec<u32> = (0..0x24).map(|i| u32a(d, s + i * 4).ok_or_else(|| bad("header"))).collect::<Result<_, _>>()?;
    let et = s + hdr[6] as usize;
    let ne = u32a(d, et).ok_or_else(|| bad("entry table"))? as usize;
    if ne > 4096 {
        return Err(bad("entry count"));
    }
    let mut entries = Vec::new();
    for i in 0..ne {
        let b = et + 4 + i * 0x30;
        let id = u32a(d, b).ok_or_else(|| bad("entry"))?;
        let code = s + u32a(d, b + 8).ok_or_else(|| bad("entry"))? as usize;
        let ft = s + u32a(d, b + 16).ok_or_else(|| bad("entry"))? as usize;
        let funcs = u32a(d, ft).ok_or_else(|| bad("function table"))? as usize;
        entries.push(Entry { id, code, end: 0, funcs });
    }
    let mut starts: Vec<usize> = entries.iter().map(|e| e.code).collect();
    starts.push(et);
    starts.sort();
    for e in entries.iter_mut() {
        e.end = *starts.iter().find(|&&x| x > e.code).unwrap_or(&et);
    }
    Ok(Script { s, int_tab: s + hdr[8] as usize, entries })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextCall {
    pub entry: usize,
    pub pc: usize,
    pub syscall: u32,
    pub index: Option<u32>,
}

pub struct Decoded {
    pub calls: Vec<TextCall>,
    pub instructions: usize,
    pub syscalls: std::collections::BTreeMap<u32, usize>,
    pub errors: Vec<String>,
}

/// Linear decode of every entry with a constant-stack simulation for the text syscalls.
pub fn decode(d: &[u8], sc: &Script) -> Decoded {
    let mut out = Decoded { calls: vec![], instructions: 0, syscalls: Default::default(), errors: vec![] };
    for (ei, e) in sc.entries.iter().enumerate() {
        let mut stack: Vec<Option<i64>> = Vec::new();
        let mut p = e.code;
        let end = e.end.min(d.len());
        while p < end {
            let op = d[p] as usize;
            let Some(&(name, size, _kind, _flow, pops, pushes)) = OPS.get(op) else {
                out.errors.push(format!("entry {ei}: unknown opcode {op:#04x} at {p:#x}"));
                break;
            };
            if p + 1 + size as usize > end {
                out.errors.push(format!("entry {ei}: operand past end at {p:#x}"));
                break;
            }
            let arg = match size {
                0 => None,
                1 => Some(d[p + 1] as u32),
                _ => Some(u16::from_le_bytes([d[p + 1], d[p + 2]]) as u32),
            };
            out.instructions += 1;
            match name {
                "PUSHII" => stack.push(arg.map(|a| a as u16 as i16 as i64)),
                "PUSHI" => stack.push(arg.and_then(|a| u32a(d, sc.int_tab + 4 + a as usize * 4)).map(|x| x as i32 as i64)),
                "PUSHI0" | "PUSHI1" | "PUSHI2" | "PUSHI3" => stack.push(Some((name.as_bytes()[5] - b'0') as i64)),
                "CALL" if arg.is_some() => {
                    let id = arg.unwrap();
                    *out.syscalls.entry(id).or_default() += 1;
                    let n = match id {
                        SUBTITLE => Some(5),
                        DIALOG => Some(2),
                        _ => None,
                    };
                    if let Some(n) = n {
                        // Arguments in push order: arg0 pushed first.
                        let index = if stack.len() >= n { stack[stack.len() - n + 1].map(|v| (v as u32) & 0xFF_FFFF) } else { None };
                        out.calls.push(TextCall { entry: ei, pc: p - e.code, syscall: id, index });
                    }
                    stack.clear();
                }
                _ => {
                    if pops < 0 {
                        stack.clear();
                    } else {
                        for _ in 0..pops {
                            stack.pop();
                        }
                    }
                    for _ in 0..pushes.max(0) {
                        stack.push(None);
                    }
                }
            }
            p += 1 + size as usize;
        }
    }
    out
}

fn lines(d: &[u8]) -> Vec<(usize, String)> {
    textfmt::ebp_read(d).map(|e| e.units.iter().enumerate().map(|(i, u)| (i, textfmt::decode_text(&u.raw))).collect()).unwrap_or_default()
}

pub const DECODED: &str = "EBP2 entries and code ranges; all 100 opcodes by size; integer constants; text syscalls CALL 0x82 (subtitle, 5 args) and CALL 0x14A (dialog, 2 args) with text index = arg1 & 0xFFFFFF when arg1 is a constant. Not decoded: waits, camera, actor and timing arguments (no timing edits).";

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("events_list", "List event scripts (.ebp) by map folder or name (lang us, ch, ...).", schema(json!({"map": {"type": "string"}, "find": {"type": "string"}, "lang": {"type": "string"}, "limit": {"type": "integer"}, "offset": {"type": "integer"}}), &[])),
        ("event_show", "Decode one event script into its text timeline: subtitle/dialog calls in code order with text ids and text, all lines, syscall counts.", schema(json!({"script": {"type": "string"}}), &["script"])),
        ("event_set_line", "Change one text line of an event script in a mod (patch line by default, whole file with whole=true), verified by decoding again.", schema(json!({"mod": {"type": "string"}, "script": {"type": "string"}, "line": {"type": "integer"}, "text": {"type": "string"}, "whole": {"type": "boolean"}}), &["mod", "script", "line", "text"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "events_list" => events_list(ctx, a),
        "event_show" => event_show(ctx, a),
        "event_set_line" => event_set_line(ctx, a),
        _ => return None,
    })
}

fn events_list(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let lang = arg_s(a, "lang").unwrap_or_else(|| "us".into()).to_lowercase();
    let map = arg_s(a, "map").map(|m| m.to_lowercase());
    let find = arg_s(a, "find");
    let pre = format!("ps2data/plan_master/{lang}/event/");
    let g = ctx.game()?;
    let all: Vec<String> = g
        .vbf
        .names()
        .into_iter()
        .filter(|n| n.starts_with(&pre) && n.ends_with(".ebp"))
        .filter(|n| map.as_ref().map_or(true, |m| n[pre.len()..].starts_with(m.as_str())))
        .filter(|n| find.as_ref().map_or(true, |f| name_match(f, n)))
        .collect();
    let (off, lim) = (arg_u(a, "offset", 0), arg_u(a, "limit", 100));
    Ok(json!({"total": all.len(), "scripts": all.iter().skip(off).take(lim).collect::<Vec<_>>()}))
}

fn read_script(ctx: &mut Ctx, path: &str) -> Result<Vec<u8>, String> {
    let d = ctx.game()?.read(path)?;
    if d.len() < 4 || &d[..4] != b"EBP2" {
        return Err(format!("{path} is not an EBP2 event script"));
    }
    Ok(d)
}

pub fn show(d: &[u8]) -> Result<Value, String> {
    let sc = parse(d)?;
    let dec = decode(d, &sc);
    let ls = lines(d);
    let timeline: Vec<Value> = dec
        .calls
        .iter()
        .map(|c| {
            let text = c.index.and_then(|i| ls.get(i as usize)).map(|(_, t)| t.clone());
            json!({"entry": c.entry, "entry_id": sc.entries[c.entry].id, "pc": c.pc, "kind": if c.syscall == SUBTITLE {"subtitle"} else {"dialog"}, "line": c.index, "text": text})
        })
        .collect();
    let used: std::collections::BTreeSet<u32> = dec.calls.iter().filter_map(|c| c.index).collect();
    Ok(json!({
        "entries": sc.entries.iter().map(|e| json!({"id": e.id, "code": e.code, "bytes": e.end - e.code, "functions": e.funcs})).collect::<Vec<_>>(),
        "instructions": dec.instructions,
        "timeline": timeline,
        "lines": ls.iter().map(|(i, t)| json!({"key": format!("s {i}"), "line": i, "text": t, "in_timeline": used.contains(&(*i as u32))})).collect::<Vec<_>>(),
        "syscalls": dec.syscalls.iter().map(|(k, v)| json!({"id": format!("{k:#x}"), "count": v})).collect::<Vec<_>>(),
        "decode_errors": dec.errors,
        "decoded": DECODED,
    }))
}

fn event_show(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let path = arg_s(a, "script").ok_or("script is required")?.to_lowercase();
    let d = read_script(ctx, &path)?;
    let mut v = show(&d)?;
    v["script"] = json!(path);
    Ok(v)
}

fn event_set_line(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let id = arg_s(a, "mod").ok_or("mod is required")?;
    let path = arg_s(a, "script").ok_or("script is required")?.to_lowercase();
    let line = a.get("line").and_then(|v| v.as_u64()).ok_or("line is required")? as usize;
    let text = arg_s(a, "text").ok_or("text is required")?;
    if text.contains('\n') {
        return Err("use {nl}-style escapes, not raw newlines, in text".into());
    }
    let whole = a.get("whole").and_then(|v| v.as_bool()).unwrap_or(false);
    let d = read_script(ctx, &path)?;
    let units = textfmt::units(&d)?;
    let key = format!("s {line}");
    let old = units.get(&key).ok_or_else(|| format!("{path} has no text line {line} ({} lines)", units.len()))?;
    let raw = textfmt::encode_unit(textfmt::Kind::Ebp, &textfmt::unescape(&text)?, old)?;
    let mut rep = textfmt::RawUnits::new();
    rep.insert(key.clone(), raw.clone());
    let built = textfmt::rebuild(&d, &rep, &Default::default())?;
    // Verify: the edited line reads back, every other line and the code are unchanged.
    let after = textfmt::units(&built)?;
    if after.get(&key) != Some(&raw) {
        return Err("rebuilt script does not hold the new line".into());
    }
    for (k, v) in &units {
        if k != &key && after.get(k) != Some(v) {
            return Err(format!("rebuild changed another line ({k})"));
        }
    }
    let (s0, s1) = (parse(&d)?, parse(&built)?);
    let (c0, c1) = (decode(&d, &s0), decode(&built, &s1));
    if c0.calls != c1.calls || c0.instructions != c1.instructions {
        return Err("rebuilt script decodes differently".into());
    }
    let mods = ctx.mods()?;
    mods.ensure(&id, None, Some("cosmetic"), None)?;
    let snap = snapshot(ctx, &id)?;
    let written = if whole {
        mods.write_game_file(&id, &path, &built)?
    } else {
        let mut ls: Vec<String> = mods.read_patch_lines(&id, &path).into_iter().filter(|l| crate::modfs::line_key(l) != key).collect();
        ls.push(format!("{key} = {text}"));
        mods.set_patch_lines(&id, &path, &ls)?
    };
    Ok(json!({"mod": id, "script": path, "line": line, "old": textfmt::decode_text(old), "new": textfmt::decode_text(&raw), "written": written.display().to_string(), "mode": if whole {"whole file"} else {"patch line"}, "snapshot": snap, "verified": "line reads back, other lines and decoded code unchanged"}))
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::tools::textures::t::ctx_with_mods;

    fn first_with_text(ctx: &mut Ctx) -> (String, Value) {
        let l = events_list(ctx, &json!({"limit": 400})).unwrap();
        for s in l["scripts"].as_array().unwrap() {
            let p = s.as_str().unwrap();
            let v = event_show(ctx, &json!({"script": p})).unwrap();
            if v["timeline"].as_array().unwrap().iter().any(|c| !c["text"].is_null()) {
                return (p.to_string(), v);
            }
        }
        panic!("no event script with a text timeline in the first 400");
    }

    #[test]
    fn op_table_sizes() {
        assert_eq!(OPS.len(), 100);
        assert_eq!(OPS.iter().position(|o| o.0 == "CALL"), Some(0x58));
    }

    #[test]
    fn op_events_list() {
        let Some((mut ctx, dir)) = ctx_with_mods("evl") else { return };
        let v = events_list(&mut ctx, &json!({"limit": 5})).unwrap();
        assert!(v["total"].as_u64().unwrap() > 100, "{v}");
        let first = v["scripts"][0].as_str().unwrap().to_string();
        let map = first.split('/').nth(4).unwrap();
        let m = events_list(&mut ctx, &json!({"map": map})).unwrap();
        assert!(m["scripts"].as_array().unwrap().iter().all(|s| s.as_str().unwrap().contains(map)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn op_event_show() {
        let Some((mut ctx, dir)) = ctx_with_mods("evs") else { return };
        let (_p, v) = first_with_text(&mut ctx);
        assert!(v["decode_errors"].as_array().unwrap().is_empty(), "{}", v["decode_errors"]);
        assert!(v["instructions"].as_u64().unwrap() > 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn op_event_set_line() {
        let Some((mut ctx, dir)) = ctx_with_mods("evset") else { return };
        let (p, v) = first_with_text(&mut ctx);
        let line = v["timeline"].as_array().unwrap().iter().find(|c| !c["text"].is_null()).unwrap()["line"].as_u64().unwrap();
        for whole in [false, true] {
            let r = event_set_line(&mut ctx, &json!({"mod": "evtest", "script": p, "line": line, "text": "Edited line", "whole": whole})).unwrap();
            assert_eq!(r["new"], "Edited line", "{r}");
            assert!(std::path::Path::new(r["written"].as_str().unwrap()).exists());
        }
        // The whole-file copy decodes with the new line in the timeline.
        let f = std::fs::read(ctx.mods().unwrap().dir("evtest").unwrap().join("files").join(&p)).unwrap();
        let s = show(&f).unwrap();
        assert!(s["timeline"].as_array().unwrap().iter().any(|c| c["text"] == "Edited line"));
        assert!(event_set_line(&mut ctx, &json!({"mod": "evtest", "script": p, "line": 99999, "text": "x"})).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
