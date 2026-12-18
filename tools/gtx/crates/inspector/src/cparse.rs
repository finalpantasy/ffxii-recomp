//! A small parser for the C++ struct and global declarations the project keeps in
//! `src/guest_types.h` and `src/guest_globals.h`: plain structs of fixed-width fields, arrays,
//! nested structs, `static_assert(offsetof(S, f) == N)` / `sizeof(S) == N` pins, and
//! `inline constexpr Global<T> kName{0xVA};` named globals. Offsets are computed with natural
//! alignment and checked against the pins, so a parse that disagrees with the header is reported.
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Prim {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    U64,
    I64,
    F32,
    F64,
}

impl Prim {
    pub fn size(self) -> usize {
        match self {
            Prim::U8 | Prim::I8 => 1,
            Prim::U16 | Prim::I16 => 2,
            Prim::U32 | Prim::I32 | Prim::F32 => 4,
            Prim::U64 | Prim::I64 | Prim::F64 => 8,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Prim::U8 => "u8",
            Prim::I8 => "i8",
            Prim::U16 => "u16",
            Prim::I16 => "i16",
            Prim::U32 => "u32",
            Prim::I32 => "i32",
            Prim::U64 => "u64",
            Prim::I64 => "i64",
            Prim::F32 => "f32",
            Prim::F64 => "f64",
        }
    }
}

pub fn prim_from_c(t: &str) -> Option<Prim> {
    Some(match t {
        "uint8_t" | "unsigned char" | "bool" => Prim::U8,
        "int8_t" | "char" | "signed char" => Prim::I8,
        "uint16_t" | "unsigned short" => Prim::U16,
        "int16_t" | "short" => Prim::I16,
        "uint32_t" | "unsigned" | "unsigned int" => Prim::U32,
        "int32_t" | "int" => Prim::I32,
        "uint64_t" | "unsigned long long" => Prim::U64,
        "int64_t" | "long long" => Prim::I64,
        "float" => Prim::F32,
        "double" => Prim::F64,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Prim(Prim),
    Struct(String),
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub ty: Ty,
    pub dims: Vec<usize>,
    pub offset: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Struct {
    pub name: String,
    pub fields: Vec<Field>,
    pub size: usize,
    pub align: usize,
}

#[derive(Debug, Clone)]
pub struct Global {
    pub name: String,
    pub ty: Ty,
    pub va: u64,
}

#[derive(Default, Debug)]
pub struct Defs {
    pub structs: BTreeMap<String, Struct>,
    pub globals: Vec<Global>,
    /// Problems found while parsing, including pins (`static_assert`) that disagree with the layout.
    pub warnings: Vec<String>,
}

pub fn strip_comments(src: &str) -> String {
    let b: Vec<char> = src.chars().collect();
    let mut o = String::with_capacity(src.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == '/' && i + 1 < b.len() && b[i + 1] == '/' {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if b[i] == '/' && i + 1 < b.len() && b[i + 1] == '*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            o.push(' ');
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    o
}

pub fn parse_num(s: &str) -> Option<u64> {
    let s = s.trim().trim_end_matches(|c| c == 'u' || c == 'U' || c == 'l' || c == 'L');
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()
    } else {
        s.parse().ok()
    }
}

fn align_up(v: usize, a: usize) -> usize {
    if a <= 1 {
        v
    } else {
        v.div_ceil(a) * a
    }
}

impl Defs {
    /// Parses one source text and adds its structs, globals and checks its pins. Several files can
    /// be added in turn (later files may use structs of earlier ones).
    pub fn add_source(&mut self, src: &str) {
        let text = strip_comments(src);
        let mut pins_off: Vec<(String, String, u64)> = Vec::new();
        let mut pins_size: Vec<(String, u64)> = Vec::new();
        let mut added: Vec<String> = Vec::new();
        // static_assert pins
        for stmt in text.split(';') {
            let s = stmt.trim();
            if !s.starts_with("static_assert") {
                continue;
            }
            if let Some(i) = s.find("offsetof(") {
                let rest = &s[i + 9..];
                if let Some(e) = rest.find(')') {
                    let inner = &rest[..e];
                    let after = rest[e + 1..].trim_start();
                    if let (Some((st, f)), Some(v)) = (inner.split_once(','), after.strip_prefix("==").and_then(|a| parse_num(a.split(',').next().unwrap_or("").trim().trim_end_matches(')')))) {
                        pins_off.push((st.trim().into(), f.trim().into(), v));
                    }
                }
            } else if let Some(i) = s.find("sizeof(") {
                let rest = &s[i + 7..];
                if let Some(e) = rest.find(')') {
                    let st = rest[..e].trim().to_string();
                    let after = rest[e + 1..].trim_start();
                    if let Some(v) = after.strip_prefix("==").and_then(|a| parse_num(a.split(',').next().unwrap_or("").trim().trim_end_matches(')'))) {
                        pins_size.push((st, v));
                    }
                }
            }
        }
        // structs: `struct Name {` ... `}`
        let mut pos = 0;
        while let Some(rel) = find_word(&text[pos..], "struct") {
            let templ = text[..pos + rel].trim_end().ends_with('>');
            let at = pos + rel + 6;
            let rest = &text[at..];
            let name_end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c.is_whitespace())).unwrap_or(rest.len());
            let name = rest[..name_end].trim().to_string();
            let after = rest[name_end..].trim_start();
            pos = at + name_end;
            if templ && after.starts_with('{') {
                // a template struct (the Global<T> helper): skip its body
                let bs = at + name_end + (rest[name_end..].len() - after.len()) + 1;
                if let Some(c) = matching_brace(&text, bs) {
                    pos = c;
                }
                continue;
            }
            if name.is_empty() || name.contains(' ') || !after.starts_with('{') {
                continue;
            }
            let body_start = at + name_end + (rest[name_end..].len() - after.len()) + 1;
            let Some(close) = matching_brace(&text, body_start) else {
                self.warnings.push(format!("struct {name}: unbalanced braces"));
                break;
            };
            let body = &text[body_start..close];
            pos = close;
            let st = self.parse_struct(&name, body);
            added.push(name.clone());
            self.structs.insert(name, st);
        }
        for (s, f, v) in pins_off {
            match self.structs.get(&s).and_then(|st| st.fields.iter().find(|x| x.name == f)) {
                Some(fl) if fl.offset as u64 == v => {}
                Some(fl) => self.warnings.push(format!("pin offsetof({s}, {f}) == {v:#x} but parsed {:#x}", fl.offset)),
                None => {} // a pin on a struct from another file
            }
        }
        for (s, v) in pins_size {
            if let Some(st) = self.structs.get(&s) {
                if st.size as u64 != v {
                    self.warnings.push(format!("pin sizeof({s}) == {v:#x} but parsed {:#x}", st.size));
                }
            }
        }
        // globals: Global<T> kName{0x...};
        for stmt in text.split(';') {
            let s = stmt.trim();
            let Some(i) = s.find("Global<") else { continue };
            let after = &s[i + 7..];
            let Some(e) = after.find('>') else { continue };
            let ty = after[..e].trim();
            let rest = after[e + 1..].trim();
            let (name, init) = match rest.find(|c| c == '{' || c == '=') {
                Some(k) => (rest[..k].trim(), rest[k..].trim_matches(|c: char| c == '{' || c == '}' || c == '=' || c.is_whitespace())),
                None => continue,
            };
            let (Some(va), true) = (parse_num(init), !name.is_empty() && !name.contains(' ')) else { continue };
            let ty = match prim_from_c(ty) {
                Some(p) => Ty::Prim(p),
                None => Ty::Struct(ty.to_string()),
            };
            self.globals.push(Global { name: name.to_string(), ty, va });
        }
    }

    fn parse_struct(&mut self, name: &str, body: &str) -> Struct {
        let mut st = Struct { name: name.to_string(), align: 1, ..Default::default() };
        let mut off = 0usize;
        for decl in body.split(';') {
            let d = decl.trim();
            if d.is_empty() || d.contains('(') || d.starts_with("static") || d.starts_with("using") || d.starts_with("typedef") {
                continue;
            }
            // split "type name[a][b]" at the last identifier
            let (head, dims) = match d.find('[') {
                Some(k) => (d[..k].trim(), &d[k..]),
                None => (d, ""),
            };
            let Some(sp) = head.rfind(|c: char| c.is_whitespace() || c == '*') else { continue };
            let (ty_s, fname) = (head[..=sp].trim(), head[sp + 1..].trim());
            if fname.is_empty() {
                continue;
            }
            let mut dv = Vec::new();
            let mut ok = true;
            for part in dims.split('[').skip(1) {
                match part.trim_end_matches(']').trim().parse::<usize>().ok().or_else(|| parse_num(part.trim_end_matches(']')).map(|v| v as usize)) {
                    Some(n) => dv.push(n),
                    None => ok = false,
                }
            }
            if !ok {
                self.warnings.push(format!("{name}.{fname}: array size is not a literal"));
                continue;
            }
            // pointers are 64-bit guest addresses
            let (ty, size, align) = if ty_s.ends_with('*') {
                (Ty::Prim(Prim::U64), 8, 8)
            } else if let Some(p) = prim_from_c(ty_s) {
                (Ty::Prim(p), p.size(), p.size())
            } else if let Some(s) = self.structs.get(ty_s) {
                (Ty::Struct(ty_s.to_string()), s.size, s.align)
            } else {
                self.warnings.push(format!("{name}.{fname}: unknown type {ty_s:?}"));
                continue;
            };
            off = align_up(off, align);
            let count: usize = dv.iter().product::<usize>().max(1);
            st.fields.push(Field { name: fname.to_string(), ty, dims: dv, offset: off });
            off += size * count;
            st.align = st.align.max(align);
        }
        st.size = align_up(off, st.align);
        st
    }

    pub fn size_of(&self, t: &Ty) -> usize {
        match t {
            Ty::Prim(p) => p.size(),
            Ty::Struct(s) => self.structs.get(s).map(|s| s.size).unwrap_or(0),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "structs": self.structs.values().map(|s| json!({"name": s.name, "size": s.size,
                "fields": s.fields.iter().map(|f| json!({"name": f.name, "offset": f.offset, "type": ty_name(&f.ty), "dims": f.dims})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
            "globals": self.globals.iter().map(|g| json!({"name": g.name, "va": g.va, "type": ty_name(&g.ty), "size": self.size_of(&g.ty)})).collect::<Vec<_>>(),
            "warnings": self.warnings,
        })
    }
}

pub fn ty_name(t: &Ty) -> String {
    match t {
        Ty::Prim(p) => p.name().to_string(),
        Ty::Struct(s) => s.clone(),
    }
}

fn find_word(s: &str, w: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].find(w) {
        let at = from + i;
        let before_ok = at == 0 || !s[..at].chars().last().map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false);
        let after_ok = !s[at + w.len()..].chars().next().map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false);
        if before_ok && after_ok {
            return Some(at);
        }
        from = at + w.len();
    }
    None
}

fn matching_brace(s: &str, start: usize) -> Option<usize> {
    let mut depth = 1;
    for (i, c) in s[start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + i);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_and_pins() {
        let mut d = Defs::default();
        d.add_source(
            "struct A { uint8_t a; uint32_t b; uint8_t pad[3]; uint64_t c; };\n\
             static_assert(offsetof(A, b) == 4); static_assert(offsetof(A, c) == 0x10); static_assert(sizeof(A) == 0x18);\n\
             struct B { A x; float m[2][2]; uint16_t t; };\n\
             inline constexpr Global<A> kA{0x1000};\n inline constexpr Global<float> kF{0x2000};",
        );
        assert!(d.warnings.is_empty(), "{:?}", d.warnings);
        let a = &d.structs["A"];
        assert_eq!((a.fields[1].offset, a.fields[3].offset, a.size), (4, 16, 24));
        let b = &d.structs["B"];
        assert_eq!((b.fields[1].offset, b.fields[2].offset, b.size), (24, 40, 48));
        assert_eq!(d.globals.len(), 2);
        assert_eq!(d.globals[0].va, 0x1000);
    }

    #[test]
    fn wrong_pin_is_reported() {
        let mut d = Defs::default();
        d.add_source("struct A { uint8_t a; uint32_t b; };\nstatic_assert(offsetof(A, b) == 8);");
        assert_eq!(d.warnings.len(), 1);
    }

    #[test]
    fn comments_and_methods_are_ignored() {
        let mut d = Defs::default();
        d.add_source("struct A { // c\n uint32_t a; /* x; y */ int32_t b; };");
        assert_eq!(d.structs["A"].fields.len(), 2);
    }
}
