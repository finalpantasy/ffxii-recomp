//! Patch-line grammar, ported from `ParsePatch` and helpers in src/text_merge.cpp.
//! Only structure is checked here; whether a record exists is checked in `ffxii.rs`.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct FieldOp {
    pub line: usize,
    pub record: String,
    pub offset: usize,
    pub ty: &'static str,
    pub width: usize,
    pub op: String,
    pub value: String,
}

#[derive(Debug, Default, Clone)]
pub struct Patch {
    pub errors: Vec<(usize, String)>,
    /// string key ("s 3", "p 61 w 4 1", "a 40" for `add s 40`) -> (line, text)
    pub strings: BTreeMap<String, (usize, String)>,
    /// (line, index) of `add s N` lines
    pub add_strings: Vec<(usize, u64)>,
    /// added record key ("p 13 r mysword") -> line
    pub add_records: BTreeMap<String, usize>,
    pub removes: Vec<(usize, String)>,
    pub string_removes: Vec<(usize, String)>,
    pub ops: Vec<FieldOp>,
    pub sections: Vec<(usize, u32)>,
    pub section_files: Vec<(usize, u32, String)>,
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

/// strtoll with base 0.
pub fn parse_int(s: &str) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    let (neg, r) = match s.as_bytes()[0] {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let v = if let Some(h) = r.strip_prefix("0x").or_else(|| r.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()?
    } else if r.len() > 1 && r.starts_with('0') {
        i64::from_str_radix(&r[1..], 8).ok()?
    } else {
        r.parse::<i64>().ok()?
    };
    Some(if neg { -v } else { v })
}

fn is_name(s: &str) -> bool {
    let mut c = s.chars();
    match c.next() {
        Some(f) if f.is_ascii_alphabetic() || f == '_' => {}
        _ => return false,
    }
    s.chars().all(|c| c.is_ascii_alphanumeric() || "_.-:".contains(c))
}

/// "r mysword" -> ("", "mysword"); "p 13 r 5" -> ("p 13 ", "5").
pub fn split_record_key(key: &str) -> Option<(String, String)> {
    let t: Vec<&str> = key.split_whitespace().collect();
    if t.len() == 2 && t[0] == "r" {
        Some((String::new(), t[1].to_string()))
    } else if t.len() == 4 && t[0] == "p" && is_number(t[1]) && t[2] == "r" {
        Some((format!("p {} ", t[1]), t[3].to_string()))
    } else {
        None
    }
}

fn is_string_key(w: &[&str], from: usize) -> bool {
    let mut i = from;
    if w.len() > i + 1 && w[i] == "p" && is_number(w[i + 1]) {
        i += 2;
    }
    if w.len() == i + 2 && w[i] == "s" {
        return is_number(w[i + 1]);
    }
    if w.len() == i + 3 && w[i] == "w" {
        return is_number(w[i + 1]) && is_number(w[i + 2]);
    }
    false
}

fn hex_bytes(w: &[&str]) -> bool {
    !w.is_empty() && w.iter().all(|h| !h.is_empty() && h.len() % 2 == 0 && h.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn is_record(joined: &str) -> bool {
    joined.starts_with("r ") || joined.contains(" r ")
}

fn ty_info(s: &str) -> Option<(&'static str, usize)> {
    Some(match s {
        "u8" => ("u8", 1),
        "u16" => ("u16", 2),
        "u32" => ("u32", 4),
        "i8" => ("i8", 1),
        "i16" => ("i16", 2),
        "i32" => ("i32", 4),
        "f32" => ("f32", 4),
        _ => return None,
    })
}

fn range(t: &str) -> (i64, i64) {
    match t {
        "u8" => (0, 0xFF),
        "u16" => (0, 0xFFFF),
        "u32" => (0, 0xFFFF_FFFF),
        "i8" => (-128, 127),
        "i16" => (-32768, 32767),
        _ => (i32::MIN as i64, i32::MAX as i64),
    }
}

fn parse_section(t: &str, line: usize, p: &mut Patch) -> Result<(), String> {
    let w: Vec<&str> = t.split_whitespace().collect();
    let usage = "a section line is 'e <section> <offset> = <hex bytes>' or 'e <section> file <path>'";
    let k = if w.len() >= 3 { parse_int(w[1]) } else { None };
    let Some(k) = k.filter(|k| (0..=255).contains(k)) else { return Err(usage.into()) };
    if k == 2 {
        return Err("section 2 is the text; patch its strings with 's <i>' lines".into());
    }
    if w[2] == "file" {
        let at = t.find("file").unwrap() + 4;
        let path = t[at..].trim().to_string();
        if path.is_empty() {
            return Err("'e <section> file' needs a path".into());
        }
        if p.section_files.iter().any(|f| f.1 == k as u32) {
            return Err(format!("section {} given a file twice", w[1]));
        }
        p.section_files.push((line, k as u32, path));
        return Ok(());
    }
    if w.len() < 5 || w[3] != "=" || parse_int(w[2]).map_or(true, |o| o < 0) {
        return Err(usage.into());
    }
    if !hex_bytes(&w[4..]) {
        return Err("bad hex bytes (pairs of hex digits)".into());
    }
    p.sections.push((line, k as u32));
    Ok(())
}

fn parse_field(line_text: &str, line: usize) -> Result<FieldOp, String> {
    let eq = line_text.find('=').unwrap();
    let mut left: Vec<&str> = line_text[..eq].split_whitespace().collect();
    let mut rest = line_text[eq + 1..].trim().to_string();
    let mut opname = "=".to_string();
    if let Some(l) = left.last().copied() {
        if ["+", "-", "*", "|", "&~"].contains(&l) {
            opname = format!("{l}=");
            left.pop();
        }
    }
    if opname == "=" && rest.starts_with('?') {
        opname = "=?".into();
        rest = rest[1..].trim().to_string();
    }
    if left.len() < 4 {
        return Err("a data line is '<record> <offset> <type> <op> <value>'".into());
    }
    let ty = left[left.len() - 1];
    let off = left[left.len() - 2];
    let record = left[..left.len() - 2].join(" ");
    let Some((tyn, width)) = ty_info(ty) else { return Err(format!("unknown type '{ty}' (u8 u16 u32 i8 i16 i32 f32)")) };
    let o = match parse_int(off) {
        Some(o) if o >= 0 => o as usize,
        _ => return Err(format!("bad offset '{off}'")),
    };
    let is_float = tyn == "f32";
    if (opname == "|=" || opname == "&~=") && is_float {
        return Err("bit operations need an integer type".into());
    }
    if is_float || opname == "*=" {
        match rest.parse::<f64>() {
            Ok(v) if v.is_finite() => {}
            _ => return Err(format!("bad number '{rest}'")),
        }
    } else {
        let Some(v) = parse_int(&rest) else { return Err(format!("bad integer '{rest}'")) };
        if opname == "=" || opname == "=?" {
            let (lo, hi) = range(tyn);
            if v < lo || v > hi {
                return Err(format!("{rest} does not fit {ty}"));
            }
        }
    }
    Ok(FieldOp { line, record, offset: o, ty: tyn, width, op: opname, value: rest })
}

pub fn parse_patch(src: &str) -> Patch {
    let mut out = Patch::default();
    let mut fields: BTreeSet<String> = BTreeSet::new();
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    for (i, line) in src.lines().enumerate() {
        let no = i + 1;
        macro_rules! err {
            ($m:expr) => {
                out.errors.push((no, $m))
            };
        }
        let t = line.trim_matches(|c| c == ' ' || c == '\t');
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let words: Vec<&str> = t.split_whitespace().collect();
        if words[0] == "remove" {
            let key = words[1..].join(" ");
            if is_string_key(&words, 1) {
                out.string_removes.push((no, key));
            } else {
                match split_record_key(&key) {
                    Some((_, id)) if is_number(&id) || is_name(&id) => out.removes.push((no, key)),
                    _ => err!("remove needs a record or string, like 'remove p 13 r 5' or 'remove s 40'".into()),
                }
            }
            continue;
        }
        if words[0] == "e" {
            let mut tmp = Patch { section_files: out.section_files.clone(), ..Default::default() };
            match parse_section(t, no, &mut tmp) {
                Err(m) => err!(m),
                Ok(()) => {
                    out.sections.extend(tmp.sections);
                    out.section_files = tmp.section_files;
                }
            }
            continue;
        }
        if words[0] == "add" && !(words.len() > 1 && words[1] == "s") {
            let Some(eq) = t.find('=') else {
                err!("an add line is 'add <record> = r <i>' or '= <hex bytes>'".into());
                continue;
            };
            let left: Vec<&str> = t[..eq].split_whitespace().collect();
            let right: Vec<&str> = t[eq + 1..].split_whitespace().collect();
            let key = left[1..].join(" ");
            let ok_name = split_record_key(&key).map_or(false, |(_, id)| is_name(&id));
            if !ok_name {
                err!("add needs a record name, like 'p 13 r mysword' (names start with a letter)".into());
                continue;
            }
            let from_ok = right.len() == 2 && right[0] == "r" && is_number(right[1]);
            if !from_ok {
                if let Some(h) = right.iter().find(|h| h.len() != 2 || !h.bytes().all(|c| c.is_ascii_hexdigit())) {
                    err!(format!("bad byte '{h}' (two hex digits, or 'r <i>')"));
                    continue;
                }
                if right.is_empty() {
                    err!("add needs 'r <i>' or the record's bytes".into());
                    continue;
                }
            }
            if out.add_records.insert(key.clone(), no).is_some() {
                err!(format!("record {key} added twice"));
            }
            continue;
        }
        let Some(eq) = line.find('=') else {
            err!("no '='".into());
            continue;
        };
        let left: Vec<&str> = line[..eq].split_whitespace().collect();
        if left.is_empty() {
            err!("empty key".into());
            continue;
        }
        if is_record(&left.join(" ")) {
            match parse_field(line, no) {
                Err(m) => err!(m),
                Ok(op) => {
                    let rel = !(op.op == "=" || op.op == "=?");
                    let name = format!("{} {:#X}", op.record, op.offset);
                    if !rel && !fields.insert(name.clone()) {
                        err!(format!("field {name} set twice"));
                        continue;
                    }
                    out.ops.push(op);
                }
            }
            continue;
        }
        let mut key = left.join(" ");
        if left[0] == "add" {
            if left.len() != 3 || !is_number(left[2]) {
                err!("add needs a string index, like 'add s 40 = text'".into());
                continue;
            }
            key = format!("a {}", left[2]);
        }
        let mut at = eq + 1;
        if line.as_bytes().get(at) == Some(&b' ') {
            at += 1;
        }
        let chars: Vec<char> = line[at..].chars().collect();
        let mut text = String::new();
        let mut bad = false;
        let mut j = 0;
        while j < chars.len() {
            if chars[j] != '\\' {
                text.push(chars[j]);
                j += 1;
                continue;
            }
            match chars.get(j + 1) {
                Some('n') => text.push('\n'),
                Some('\\') => text.push('\\'),
                _ => {
                    err!("unknown escape (use \\n or \\\\)".into());
                    bad = true;
                    break;
                }
            }
            j += 2;
        }
        if bad {
            continue;
        }
        if out.strings.contains_key(&key) {
            err!(format!("key '{key}' repeated"));
        } else {
            if left[0] == "add" {
                out.add_strings.push((no, left[2].parse().unwrap_or(0)));
            }
            out.strings.insert(key, (no, text));
        }
    }
    out
}
