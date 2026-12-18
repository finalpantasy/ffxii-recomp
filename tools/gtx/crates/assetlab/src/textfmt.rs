// Copied from tools/ffxii-dev/src/textfmt.rs (no cross-crate dependency on the ffxii-dev binary).
// Rust port of the recomp's text/record container code (src/text_formats.cpp): EBP2, st2e, word tables and
// packs, with the unit view the patch format uses and the rebuild that applies replaced units.
use std::collections::{BTreeMap, HashMap};

pub type Bytes = Vec<u8>;
pub type RawUnits = BTreeMap<String, Bytes>;

pub fn u32at(d: &[u8], o: usize) -> u32 {
    match d.get(o..o + 4) {
        Some(s) => u32::from_le_bytes(s.try_into().unwrap()),
        None => 0,
    }
}
fn u16at(d: &[u8], o: usize) -> u16 {
    match d.get(o..o + 2) {
        Some(s) => u16::from_le_bytes(s.try_into().unwrap()),
        None => 0,
    }
}
fn add32(d: &mut Bytes, v: u32) {
    d.extend_from_slice(&v.to_le_bytes());
}
fn put32(d: &mut Bytes, at: usize, v: u32) {
    d[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
fn pad(d: &mut Bytes, align: usize) {
    while d.len() % align != 0 {
        d.push(0);
    }
}

// --- character table ----------------------------------------------------------------

pub struct Chars {
    pub fwd: HashMap<char, u8>,
    pub rev: [Option<char>; 256],
}

pub fn chars() -> &'static Chars {
    static C: std::sync::OnceLock<Chars> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        let mut t: HashMap<char, u8> = HashMap::new();
        t.insert(' ', 0x04);
        t.insert('\n', 0x02);
        for i in 0..26u8 {
            t.insert((b'A' + i) as char, 0x20 + i);
            t.insert((b'a' + i) as char, 0x3A + i);
        }
        for i in 0..10u8 {
            t.insert((b'0' + i) as char, 0x85 + i);
        }
        for (i, c) in "ùúûüß".chars().enumerate() {
            t.insert(c, 0x80 + i as u8);
        }
        for (c, b) in [
            ('Á', 0x55), ('É', 0x5B), ('à', 0x6C), ('á', 0x6D), ('ä', 0x6F), ('è', 0x72), ('é', 0x73), ('ê', 0x74),
            ('ì', 0x76), ('í', 0x77), ('î', 0x78), ('ñ', 0x7A), ('ó', 0x7C), ('ö', 0x7E),
        ] {
            t.insert(c, b);
        }
        // 0x8F-0xB3; '\0' marks a byte with no glyph.
        let run: Vec<char> = "–«»\0¡¿„\0~`!?@#$%^&*/_+-=,.;:\\'\"()[]<>".chars().collect();
        for i in 0..(0xB4 - 0x8F) {
            if let Some(&c) = run.get(i) {
                if c != '\0' {
                    t.insert(c, 0x8F + i as u8);
                }
            }
        }
        for (c, b) in [
            ('|', 0xB6), ('→', 0xBB), ('²', 0xBE), ('³', 0xBF), ('⁴', 0xC0), ('⁵', 0xC1), ('≤', 0xC3), ('≥', 0xC4),
            ('…', 0xC5), ('“', 0xD1), ('”', 0xD2), ('×', 0xD9), ('∞', 0xDA), ('•', 0xDB),
        ] {
            t.insert(c, b);
        }
        let mut rev = [None; 256];
        for (&c, &b) in &t {
            let slot: &mut Option<char> = &mut rev[b as usize];
            if slot.map_or(true, |o| c < o) {
                *slot = Some(c);
            }
        }
        Chars { fwd: t, rev }
    })
}

/// Game bytes to patch-line text (`{XX}` for bytes without a glyph, `\n` and `\\` escaped).
pub fn decode_text(b: &[u8]) -> String {
    let c = chars();
    let mut s = String::new();
    for (i, &x) in b.iter().enumerate() {
        match c.rev[x as usize] {
            Some('\n') => s.push_str("\\n"),
            Some('\\') => s.push_str("\\\\"),
            Some(' ') if i == 0 || i + 1 == b.len() => s.push_str("{04}"),
            Some(ch) => s.push(ch),
            None => s.push_str(&format!("{{{:02X}}}", x)),
        }
    }
    s
}

/// Undo the patch line's `\n` and `\\` escapes.
pub fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            _ => return Err("unknown escape (use \\n or \\\\)".into()),
        }
    }
    Ok(out)
}

pub fn encode(text: &str, allow_nul: bool) -> Result<Bytes, String> {
    let c = chars();
    let mut out = Bytes::new();
    let cs: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '{' {
            let j = cs[i..].iter().position(|&x| x == '}').ok_or("unclosed '{'")? + i;
            let inner: String = cs[i + 1..j].iter().collect();
            for h in inner.split_whitespace() {
                if h.len() != 2 || !h.chars().all(|x| x.is_ascii_hexdigit()) {
                    return Err(format!("bad byte '{h}' in {{}}"));
                }
                out.push(u8::from_str_radix(h, 16).unwrap());
            }
            i = j + 1;
            continue;
        }
        match c.fwd.get(&cs[i]) {
            Some(&b) => out.push(b),
            None => return Err(format!("no game byte for '{}'", cs[i])),
        }
        i += 1;
    }
    if !allow_nul && out.contains(&0) {
        return Err("text holds a 00 byte".into());
    }
    Ok(out)
}

// --- EBP2 ---------------------------------------------------------------------------------

const EBP_TEXT_SLOT: usize = 0x18;
const EBP_HEADER_END: usize = 0x80;

#[derive(Clone)]
pub struct Unit {
    pub offset: u32,
    pub raw: Bytes,
}

fn cstr(d: &[u8], at: usize) -> Option<Bytes> {
    if at >= d.len() {
        return None;
    }
    let p = d[at..].iter().position(|&b| b == 0)?;
    Some(d[at..at + p].to_vec())
}

pub struct Ebp {
    pub t: u32,
    pub units: Vec<Unit>,
    pub attrs: Vec<u16>,
}

pub fn ebp_read(d: &[u8]) -> Option<Ebp> {
    if d.len() < EBP_HEADER_END || &d[..4] != b"EBP2" {
        return None;
    }
    let t = u32at(d, EBP_TEXT_SLOT);
    let mut e = Ebp { t, units: vec![], attrs: vec![] };
    if t == 0 {
        return Some(e);
    }
    let tu = t as usize;
    if tu + 4 > d.len() {
        return None;
    }
    let n = u16at(d, tu) as usize / 4;
    if tu + 4 * n > d.len() {
        return None;
    }
    for i in 0..n {
        let off = u16at(d, tu + 4 * i) as u32;
        e.attrs.push(u16at(d, tu + 4 * i + 2));
        e.units.push(Unit { offset: off, raw: cstr(d, tu + off as usize)? });
    }
    Some(e)
}

pub fn ebp_section_end(d: &[u8], t: u32) -> usize {
    let mut end = d.len();
    let mut slot = 8;
    while slot < EBP_HEADER_END {
        let v = u32at(d, slot) as usize;
        if v > t as usize && v < end {
            end = v;
        }
        slot += 4;
    }
    end
}

fn lay_out(old: &[Unit], now: &[Bytes], table: usize, term: &[u8], body: &mut Bytes, offs: &mut Vec<u32>) {
    let mut order: Vec<usize> = (0..old.len()).collect();
    order.sort_by_key(|&i| old[i].offset); // stable
    let mut placed: HashMap<(u32, Bytes), u32> = HashMap::new();
    *offs = vec![0; old.len()];
    for i in order {
        let key = (old[i].offset, now[i].clone());
        let at = match placed.get(&key) {
            Some(&a) => a,
            None => {
                let a = (table + body.len()) as u32;
                body.extend_from_slice(&now[i]);
                body.extend_from_slice(term);
                placed.insert(key, a);
                a
            }
        };
        offs[i] = at;
    }
}

fn lay_out_compact(now: &[Bytes], own: &[bool], table: usize, body: &mut Bytes, offs: &mut Vec<u32>) {
    let wide = |b: &Bytes| b.len() >= 4 && &b[..4] == b"ex00";
    let mut order: Vec<usize> = (0..now.len()).collect();
    order.sort_by(|&a, &b| now[b].len().cmp(&now[a].len())); // stable, longest first
    let mut placed: HashMap<Bytes, u32> = HashMap::new();
    let mut hosts: Vec<(usize, u32)> = vec![];
    *offs = vec![0; now.len()];
    for i in order {
        let b = &now[i];
        if own[i] {
            offs[i] = (table + body.len()) as u32;
            body.extend_from_slice(b);
            continue;
        }
        if let Some(&a) = placed.get(b) {
            offs[i] = a;
            continue;
        }
        let mut found = None;
        if !wide(b) {
            for &(h, o) in &hosts {
                let hb = &now[h];
                if hb.len() >= b.len() && hb[hb.len() - b.len()..] == b[..] {
                    found = Some(o + (hb.len() - b.len()) as u32);
                    break;
                }
            }
        }
        let at = match found {
            Some(a) => a,
            None => {
                let a = (table + body.len()) as u32;
                body.extend_from_slice(b);
                if !wide(b) {
                    hosts.push((i, a));
                }
                a
            }
        };
        placed.insert(b.clone(), at);
        offs[i] = at;
    }
}

pub fn ebp_build(d: &[u8], rep: &BTreeMap<usize, Bytes>, rm: &std::collections::BTreeSet<usize>, adds: &BTreeMap<usize, Bytes>) -> Result<Bytes, String> {
    let mut e = ebp_read(d).filter(|e| e.t != 0).ok_or("not an EBP2 file with text")?;
    let mut now: Vec<Bytes> = e.units.iter().map(|u| u.raw.clone()).collect();
    for (&i, b) in rep {
        if i >= now.len() {
            return Err(format!("string {i} out of range"));
        }
        now[i] = b.clone();
    }
    for &i in rm.iter().rev() {
        if i >= now.len() {
            return Err(format!("string {i} out of range"));
        }
        e.units.remove(i);
        now.remove(i);
        e.attrs.remove(i);
    }
    // New strings take their final index, lowest first, beside their neighbor, with its attribute.
    for (&j, b) in adds {
        if j > now.len() {
            return Err(format!("added string {j} is past the end"));
        }
        let offset = if j > 0 { e.units[j - 1].offset } else { 0 };
        let attr = if j > 0 { e.attrs[j - 1] } else { e.attrs.first().copied().unwrap_or(0) };
        e.units.insert(j, Unit { offset, raw: b.clone() });
        now.insert(j, b.clone());
        e.attrs.insert(j, attr);
    }
    let (mut body, mut offs) = (Bytes::new(), vec![]);
    let table = 4 * e.units.len();
    lay_out(&e.units, &now, table, &[0], &mut body, &mut offs);
    if table + body.len() > 0xFFFF {
        return Err("text section over 64 KiB".into());
    }
    let mut sec = Bytes::new();
    for i in 0..e.units.len() {
        sec.extend_from_slice(&(offs[i] as u16).to_le_bytes());
        sec.extend_from_slice(&e.attrs[i].to_le_bytes());
    }
    sec.extend_from_slice(&body);
    let t = e.t as usize;
    let old_end = ebp_section_end(d, e.t);
    let old_size = old_end - t;
    let size = if sec.len() <= old_size { old_size } else { (sec.len() + 0x3F) & !0x3F };
    sec.resize(size, 0);
    let delta = size as i64 - old_size as i64;
    let mut out = d[..t].to_vec();
    out.extend_from_slice(&sec);
    out.extend_from_slice(&d[old_end..]);
    let mut slot = 8;
    while slot < EBP_HEADER_END {
        let v = u32at(&out, slot);
        if v > e.t {
            put32(&mut out, slot, (v as i64 + delta) as u32);
        }
        slot += 4;
    }
    Ok(out)
}

// --- st2e ---------------------------------------------------------------------------------

fn st2_raw(d: &[u8], at: usize) -> Option<Bytes> {
    if at + 4 <= d.len() && &d[at..at + 4] == b"ex00" {
        let mut i = at + 4;
        while i + 1 < d.len() {
            if d[i] == 0 && d[i + 1] == 0 {
                return Some(d[at..i + 2].to_vec());
            }
            i += 2;
        }
        return None;
    }
    let mut o = cstr(d, at)?;
    o.push(0);
    Some(o)
}

pub fn st2_header(d: &[u8]) -> Option<(usize, usize, usize)> {
    if d.len() < 0x20 || &d[..4] != b"st2e" {
        return None;
    }
    let sec = u32at(d, 0x14) as usize;
    if sec == 0 || sec + 12 > d.len() || u32at(d, sec) != 1 {
        return None;
    }
    let tab = sec + u32at(d, sec + 4) as usize;
    if tab + 4 > d.len() {
        return None;
    }
    let n = u32at(d, tab) as usize;
    if n == u32at(d, 4) as usize && tab + 4 + 4 * (n + 1) <= d.len() {
        Some((sec, tab, n))
    } else {
        None
    }
}

pub fn st2_records(d: &[u8]) -> Option<(usize, usize)> {
    if d.len() < 0x20 || &d[..4] != b"st2e" {
        return None;
    }
    let (count, size) = (u32at(d, 4) as usize, u32at(d, 8) as usize);
    if count == 0 || size == 0 || u32at(d, 0xC) != 0x20 {
        return None;
    }
    let sec = u32at(d, 0x14) as usize;
    let lim = if sec != 0 { sec } else { d.len() };
    if 0x20 + count.checked_mul(size)? <= lim {
        Some((count, size))
    } else {
        None
    }
}

fn record_units(d: &[u8], prefix: &str, out: &mut RawUnits) {
    if let Some((count, size)) = st2_records(d) {
        for i in 0..count {
            out.insert(format!("{prefix}r {i}"), d[0x20 + i * size..0x20 + (i + 1) * size].to_vec());
        }
    }
}

fn is_record_key(k: &str) -> bool {
    k.len() > 2 && k.starts_with("r ")
}

pub fn st2_read(d: &[u8]) -> Option<Vec<Unit>> {
    let (_, tab, n) = st2_header(d)?;
    let mut v = vec![];
    for i in 0..n {
        let off = u32at(d, tab + 4 + 4 * i);
        v.push(Unit { offset: off, raw: st2_raw(d, tab + off as usize)? });
    }
    Some(v)
}

fn drop_records(d: &[u8], count: usize, size: usize, rm: &std::collections::BTreeSet<usize>) -> Bytes {
    let end = 0x20 + count * size;
    let mut r = d[..0x20].to_vec();
    for i in 0..count {
        if !rm.contains(&i) {
            r.extend_from_slice(&d[0x20 + i * size..0x20 + (i + 1) * size]);
        }
    }
    while r.len().wrapping_sub(end) % 4 != 0 {
        r.push(0);
    }
    let delta = r.len().wrapping_sub(end);
    for slot in [0x10usize, 0x14, 0x18, 0x1C] {
        let v = u32at(d, slot) as usize;
        if v >= end {
            put32(&mut r, slot, v.wrapping_add(delta) as u32);
        }
    }
    r.extend_from_slice(&d[end..]);
    r
}

fn st2_build(d: &[u8], rep: &BTreeMap<usize, Bytes>, rm: &std::collections::BTreeSet<usize>) -> Result<Bytes, String> {
    let (sec, tab, n) = st2_header(d).ok_or("not an st2e text table")?;
    let mut old = st2_read(d).ok_or("not an st2e text table")?;
    let mut now: Vec<Bytes> = old.iter().map(|u| u.raw.clone()).collect();
    let mut own = vec![false; n];
    for (&i, b) in rep {
        if i >= n {
            return Err(format!("string {i} out of range"));
        }
        now[i] = b.clone();
        own[i] = true;
    }
    for &i in rm.iter().rev() {
        if i >= n {
            return Err(format!("string {i} out of range"));
        }
        old.remove(i);
        now.remove(i);
        own.remove(i);
    }
    let m = now.len();
    let table = 4 + 4 * (m + 1);
    let (mut body, mut offs) = (Bytes::new(), vec![]);
    lay_out(&old, &now, table, &[], &mut body, &mut offs);
    if tab + table + body.len() > d.len() {
        body.clear();
        lay_out_compact(&now, &own, table, &mut body, &mut offs);
    }
    let mut out = d[..tab].to_vec();
    add32(&mut out, m as u32);
    for o in &offs {
        add32(&mut out, *o);
    }
    add32(&mut out, (table + body.len()) as u32);
    out.extend_from_slice(&body);
    let l = out.len();
    put32(&mut out, sec + 8, (l - sec) as u32);
    pad(&mut out, 4);
    if !rm.is_empty() {
        put32(&mut out, 4, m as u32);
        if let Some((count, size)) = st2_records(d) {
            if count == n {
                out = drop_records(&out, count, size, rm);
            }
        }
    }
    Ok(out)
}

// --- word tables ---------------------------------------------------------------------------

pub fn is_str_tab(d: &[u8], at: usize, size: usize) -> bool {
    if size < 8 || at + size > d.len() {
        return false;
    }
    let m = u32at(d, at) as usize;
    if 4 + 4 * (m + 1) > size {
        return false;
    }
    let mut prev = 0;
    for i in 0..=m {
        let o = u32at(d, at + 4 + 4 * i);
        if o < prev {
            return false;
        }
        prev = o;
    }
    u32at(d, at + 4) as usize == 4 + 4 * (m + 1) && u32at(d, at + 4 + 4 * m) as usize == size
}

pub fn is_words(d: &[u8]) -> bool {
    if d.len() < 8 {
        return false;
    }
    let n = u32at(d, 0) as usize;
    if n == 0 || 4 + 4 * (n + 1) > d.len() {
        return false;
    }
    if u32at(d, 4) as usize != 4 + 4 * (n + 1) || u32at(d, 4 + 4 * n) as usize != d.len() {
        return false;
    }
    for k in 0..n {
        let (a, b) = (u32at(d, 4 + 4 * k) as usize, u32at(d, 8 + 4 * k) as usize);
        if b < a || !is_str_tab(d, a, b - a) {
            return false;
        }
    }
    true
}

pub type WordTables = Vec<Vec<Bytes>>;

/// Entries of one string-table block that starts at `b`.
pub fn subtable_entries(d: &[u8], b: usize) -> Vec<Bytes> {
    let m = u32at(d, b) as usize;
    (0..m)
        .map(|i| {
            let (s, e) = (b + u32at(d, b + 4 + 4 * i) as usize, b + u32at(d, b + 8 + 4 * i) as usize);
            d[s..e].to_vec()
        })
        .collect()
}

pub fn words_read(d: &[u8]) -> WordTables {
    (0..u32at(d, 0) as usize).map(|k| subtable_entries(d, u32at(d, 4 + 4 * k) as usize)).collect()
}

pub fn subtable_build(ents: &[Bytes]) -> Bytes {
    let mut sub = Bytes::new();
    add32(&mut sub, ents.len() as u32);
    let mut pos = 4 + 4 * (ents.len() + 1);
    for e in ents {
        add32(&mut sub, pos as u32);
        pos += e.len();
    }
    add32(&mut sub, pos as u32);
    for e in ents {
        sub.extend_from_slice(e);
    }
    sub
}

pub fn words_build(t: &WordTables) -> Bytes {
    let subs: Vec<Bytes> = t.iter().map(|e| subtable_build(e)).collect();
    let mut out = Bytes::new();
    add32(&mut out, subs.len() as u32);
    let mut pos = 4 + 4 * (subs.len() + 1);
    for s in &subs {
        add32(&mut out, pos as u32);
        pos += s.len();
    }
    add32(&mut out, pos as u32);
    for s in &subs {
        out.extend_from_slice(s);
    }
    out
}

// --- packs ---------------------------------------------------------------------------------

const PACK_ALIGN: usize = 8;

pub fn pack_sections(d: &[u8]) -> Option<Vec<Bytes>> {
    if d.len() < 8 {
        return None;
    }
    let n = u32at(d, 0) as usize;
    if n == 0 || 4 + 4 * (n + 1) > d.len() {
        return None;
    }
    let o: Vec<usize> = (0..=n).map(|k| u32at(d, 4 + 4 * k) as usize).collect();
    if !(d.len() - PACK_ALIGN.min(d.len()) < o[n] && o[n] <= d.len()) {
        return None;
    }
    if o.windows(2).any(|w| w[0] > w[1]) || o[0] < 4 + 4 * (n + 1) {
        return None;
    }
    let mut any = false;
    let mut secs = vec![];
    for k in 0..n {
        let s = d[o[k]..o[k + 1]].to_vec();
        any |= s.len() >= 4 && &s[..4] == b"st2e";
        secs.push(s);
    }
    if any {
        Some(secs)
    } else {
        None
    }
}

pub fn words_end(s: &[u8]) -> usize {
    if s.len() < 8 {
        return 0;
    }
    let n = u32at(s, 0) as usize;
    if n == 0 || 4 + 4 * (n + 1) > s.len() {
        return 0;
    }
    let end = u32at(s, 4 + 4 * n) as usize;
    if end > s.len() {
        return 0;
    }
    if is_words(&s[..end]) {
        end
    } else {
        0
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    None,
    Ebp,
    St2e,
    Words,
    Pack,
}

pub fn section_kind(s: &[u8]) -> Kind {
    if s.len() >= 0x20 && &s[..4] == b"st2e" && u32at(s, 0x14) != 0 {
        return Kind::St2e;
    }
    if words_end(s) != 0 {
        return Kind::Words;
    }
    Kind::None
}

pub fn trim(s: &[u8]) -> Bytes {
    if section_kind(s) == Kind::St2e {
        let sec = u32at(s, 0x14) as usize;
        let mut end = sec + u32at(s, sec + 8) as usize;
        end += (4 - end % 4) % 4;
        return s[..end.min(s.len())].to_vec();
    }
    s[..words_end(s)].to_vec()
}

pub fn pack_build(secs: &[Bytes]) -> Bytes {
    let n = secs.len();
    let head = 4 + 4 * (n + 1);
    let pos = head + (PACK_ALIGN - head % PACK_ALIGN) % PACK_ALIGN;
    let mut body = Bytes::new();
    let mut offs = vec![];
    for k in 0..n {
        offs.push((pos + body.len()) as u32);
        body.extend_from_slice(&secs[k]);
        if k + 1 < n {
            pad(&mut body, PACK_ALIGN);
        }
    }
    let mut out = Bytes::new();
    add32(&mut out, n as u32);
    for o in offs {
        add32(&mut out, o);
    }
    add32(&mut out, (pos + body.len()) as u32);
    out.resize(pos, 0);
    out.extend_from_slice(&body);
    pad(&mut out, PACK_ALIGN);
    out
}

// --- units and rebuild -----------------------------------------------------------------------

pub fn detect(d: &[u8]) -> Kind {
    if d.len() >= 4 && &d[..4] == b"EBP2" {
        return if d.len() >= EBP_HEADER_END && u32at(d, EBP_TEXT_SLOT) != 0 { Kind::Ebp } else { Kind::None };
    }
    if d.len() >= 4 && &d[..4] == b"st2e" {
        return if st2_header(d).is_some() || st2_records(d).is_some() { Kind::St2e } else { Kind::None };
    }
    if is_words(d) {
        return Kind::Words;
    }
    if pack_sections(d).is_some() {
        return Kind::Pack;
    }
    Kind::None
}

pub fn units_kind(kind: Kind, d: &[u8], prefix: &str, out: &mut RawUnits) {
    match kind {
        Kind::St2e | Kind::Ebp => {
            if kind == Kind::St2e {
                record_units(d, prefix, out);
            }
            let u: Option<Vec<Unit>> = if kind == Kind::Ebp { ebp_read(d).map(|e| e.units) } else { st2_read(d) };
            if let Some(u) = u {
                for (i, x) in u.iter().enumerate() {
                    out.insert(format!("{prefix}s {i}"), x.raw.clone());
                }
            }
        }
        Kind::Words => {
            for (k, t) in words_read(d).iter().enumerate() {
                for (i, e) in t.iter().enumerate() {
                    out.insert(format!("{prefix}w {k} {i}"), e.clone());
                }
            }
        }
        Kind::Pack => {
            if let Some(secs) = pack_sections(d) {
                for (k, s) in secs.iter().enumerate() {
                    let pre = format!("{prefix}p {k} ");
                    if s.len() >= 4 && &s[..4] == b"st2e" {
                        units_kind(Kind::St2e, s, &pre, out);
                    } else if section_kind(s) == Kind::Words {
                        units_kind(Kind::Words, &trim(s), &pre, out);
                    }
                }
            }
        }
        Kind::None => {}
    }
}

pub fn units(d: &[u8]) -> Result<RawUnits, String> {
    let k = detect(d);
    if k == Kind::None {
        return Err("not a text file".into());
    }
    let mut o = RawUnits::new();
    units_kind(k, d, "", &mut o);
    Ok(o)
}

fn to_index(s: &str) -> Option<usize> {
    if s.is_empty() || s.len() > 9 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn put_records(d: &mut Bytes, rep: &RawUnits) -> Result<(), String> {
    let rec = st2_records(d);
    for (key, raw) in rep {
        let p: Vec<&str> = key.split_whitespace().collect();
        let i = (p.len() == 2 && p[0] == "r").then(|| to_index(p[1])).flatten().ok_or(format!("bad record key '{key}'"))?;
        let (count, size) = rec.filter(|&(c, _)| i < c).ok_or(format!("record {i} out of range"))?;
        let _ = count;
        if raw.len() != size {
            return Err(format!("record {i} must stay {size} bytes"));
        }
        d[0x20 + i * size..0x20 + (i + 1) * size].copy_from_slice(raw);
    }
    Ok(())
}

pub type KeySet = std::collections::BTreeSet<String>;

fn rebuild_strings(kind: Kind, d0: &[u8], rep0: &RawUnits, rm: &KeySet) -> Result<Bytes, String> {
    let (recs, rep): (RawUnits, RawUnits) = {
        let mut a = RawUnits::new();
        let mut b = RawUnits::new();
        for (k, v) in rep0 {
            if is_record_key(k) { a.insert(k.clone(), v.clone()); } else { b.insert(k.clone(), v.clone()); }
        }
        (a, b)
    };
    let mut d = d0.to_vec();
    if !recs.is_empty() {
        if kind != Kind::St2e {
            return Err("this file has no records".into());
        }
        put_records(&mut d, &recs)?;
    }
    if rep.is_empty() && rm.is_empty() && kind == Kind::St2e {
        return Ok(d);
    }
    let index = |key: &str| -> Result<usize, String> {
        let p: Vec<&str> = key.split_whitespace().collect();
        (p.len() == 2 && p[0] == "s").then(|| to_index(p[1])).flatten().ok_or(format!("bad string key '{key}'"))
    };
    let mut idx = BTreeMap::new();
    let mut adds = BTreeMap::new();
    for (key, raw) in &rep {
        if let Some(n) = key.strip_prefix("a ") {
            if kind != Kind::Ebp {
                return Err("added strings apply to EBP2 scripts".into());
            }
            adds.insert(to_index(n.trim()).ok_or(format!("bad add key '{key}'"))?, raw.clone());
            continue;
        }
        idx.insert(index(key)?, raw.clone());
    }
    let mut drop = std::collections::BTreeSet::new();
    for key in rm {
        drop.insert(index(key)?);
    }
    if kind == Kind::Ebp { ebp_build(&d, &idx, &drop, &adds) } else { st2_build(&d, &idx, &drop) }
}

fn rebuild_words(d: &[u8], rep: &RawUnits, rm: &KeySet) -> Result<Bytes, String> {
    let mut t = words_read(d);
    let parse = |key: &str| -> Result<(usize, usize), String> {
        let p: Vec<&str> = key.split_whitespace().collect();
        if p.len() != 3 || p[0] != "w" {
            return Err(format!("bad word key '{key}'"));
        }
        to_index(p[1]).zip(to_index(p[2])).ok_or(format!("bad word key '{key}'"))
    };
    for (key, raw) in rep {
        let (ti, ei) = parse(key)?;
        if ti >= t.len() || ei >= t[ti].len() {
            return Err(format!("word {key} out of range"));
        }
        if raw.len() % 4 != 0 {
            return Err(format!("word {key} is not padded to 4 bytes"));
        }
        t[ti][ei] = raw.clone();
    }
    let mut drop = std::collections::BTreeSet::new();
    for key in rm {
        let (ti, ei) = parse(key)?;
        if ti >= t.len() || ei >= t[ti].len() {
            return Err(format!("word {key} out of range"));
        }
        drop.insert((ti, ei));
    }
    for &(ti, ei) in drop.iter().rev() {
        t[ti].remove(ei);
    }
    Ok(words_build(&t))
}

fn rebuild_pack(d: &[u8], rep: &RawUnits, rm: &KeySet) -> Result<Bytes, String> {
    let mut secs = pack_sections(d).ok_or("not a pack")?;
    let mut per: BTreeMap<usize, RawUnits> = BTreeMap::new();
    let mut per_rm: BTreeMap<usize, KeySet> = BTreeMap::new();
    let split = |key: &str, secs: &Vec<Bytes>| -> Result<(usize, String), String> {
        let p: Vec<&str> = key.split_whitespace().collect();
        if p.len() < 3 || p[0] != "p" {
            return Err(format!("bad pack key '{key}'"));
        }
        let k = to_index(p[1]).ok_or(format!("bad pack key '{key}'"))?;
        if k >= secs.len() {
            return Err(format!("section {} out of range", p[1]));
        }
        Ok((k, p[2..].join(" ")))
    };
    for (key, raw) in rep {
        let (k, sub) = split(key, &secs)?;
        per.entry(k).or_default().insert(sub, raw.clone());
    }
    for key in rm {
        let (k, sub) = split(key, &secs)?;
        per.entry(k).or_default();
        per_rm.entry(k).or_default().insert(sub);
    }
    for (k, r) in per {
        let krm = per_rm.remove(&k).unwrap_or_default();
        let st2 = secs[k].len() >= 4 && &secs[k][..4] == b"st2e";
        let sk = if st2 { Kind::St2e } else { section_kind(&secs[k]) };
        if sk == Kind::None {
            return Err(format!("section {k} holds no text or records"));
        }
        let strings = !krm.is_empty() || r.keys().any(|key| !is_record_key(key));
        let src = if strings { trim(&secs[k]) } else { secs[k].clone() };
        secs[k] = rebuild_kind(sk, &src, &r, &krm).map_err(|e| format!("section {k}: {e}"))?;
    }
    Ok(pack_build(&secs))
}

pub fn rebuild_kind(kind: Kind, d: &[u8], rep: &RawUnits, rm: &KeySet) -> Result<Bytes, String> {
    match kind {
        Kind::Ebp | Kind::St2e => rebuild_strings(kind, d, rep, rm),
        Kind::Words => rebuild_words(d, rep, rm),
        Kind::Pack => rebuild_pack(d, rep, rm),
        Kind::None => Err("not a text file".into()),
    }
}

pub fn rebuild(d: &[u8], rep: &RawUnits, rm: &KeySet) -> Result<Bytes, String> {
    rebuild_kind(detect(d), d, rep, rm)
}

/// Replace EBP2 section k (header slot 0x10 + 4k) with `sec`; later sections move (`EbpReplaceSection`).
pub fn ebp_replace_section(d: &[u8], k: usize, sec: &[u8]) -> Result<Bytes, String> {
    let (t, end) = ebp_section_range(d, k).ok_or(format!("no EBP2 section {k}"))?;
    let mut align = 0x40usize;
    while align > 1 && end % align != 0 {
        align >>= 1;
    }
    let mut padded = sec.to_vec();
    while (t + padded.len()) % align != 0 {
        padded.push(0);
    }
    let delta = padded.len() as i64 - (end - t) as i64;
    let mut out = d[..t].to_vec();
    out.extend_from_slice(&padded);
    out.extend_from_slice(&d[end..]);
    let mut slot = 8;
    while slot < EBP_HEADER_END {
        let v = u32at(&out, slot);
        if v as usize > t && v != 0xFFFF_FFFF {
            put32(&mut out, slot, (v as i64 + delta) as u32);
        }
        slot += 4;
    }
    Ok(out)
}

/// Encode one patch text for its container, as the recomp does (`EncodeUnit`).
pub fn encode_unit(kind: Kind, text: &str, old: &[u8]) -> Result<Bytes, String> {
    if kind == Kind::St2e {
        if let Some(rest) = text.strip_prefix("{ex00}") {
            let mut out = b"ex00".to_vec();
            for u in rest.encode_utf16() {
                out.extend_from_slice(&u.to_le_bytes());
            }
            out.extend_from_slice(&[0, 0]);
            return Ok(out);
        }
    }
    let mut out = encode(text, kind == Kind::Words)?;
    if kind == Kind::St2e {
        out.push(0);
    }
    if kind == Kind::Words {
        if out.last().map_or(true, |&b| b != 0) {
            let padn = old.iter().rev().take_while(|&&b| b == 0).count();
            out.extend(std::iter::repeat(0).take(padn));
        }
        pad(&mut out, 4);
    }
    Ok(out)
}

/// Patch text that `encode_unit` turns back into `raw`, or None.
pub fn text_for(kind: Kind, raw: &[u8], old: &[u8]) -> Option<String> {
    let body: &[u8] = match kind {
        Kind::St2e => {
            if raw.len() >= 4 && &raw[..4] == b"ex00" {
                let u: Vec<u16> = raw[4..raw.len().saturating_sub(2).max(4)].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                let s = String::from_utf16(&u).ok()?;
                let mut t = String::from("{ex00}");
                for ch in s.chars() {
                    match ch {
                        '\\' => t.push_str("\\\\"),
                        '\n' => t.push_str("\\n"),
                        c => t.push(c),
                    }
                }
                return if encode_unit(kind, &unescape(&t).ok()?, old).ok()? == raw { Some(t) } else { None };
            }
            raw.strip_suffix(&[0])?
        }
        Kind::Words => {
            let n = raw.iter().rev().take_while(|&&b| b == 0).count();
            &raw[..raw.len() - n]
        }
        _ => raw,
    };
    let base = decode_text(body);
    let tries: &[usize] = if kind == Kind::Words { &[0, 1, 2, 3, 4, 5, 6, 7] } else { &[0] };
    for &k in tries {
        let mut t = base.clone();
        for _ in 0..k {
            t.push_str("{00}");
        }
        let un = unescape(&t).ok()?;
        if let Ok(e) = encode_unit(kind, &un, old) {
            if e == raw {
                return Some(t);
            }
        }
    }
    None
}

// --- record list edits (SetSt2Records / SetRecords) -----------------------------------------------

pub fn is_data_table(d: &[u8]) -> bool {
    st2_records(d).is_some() && u32at(d, 0x14) == 0
}

pub fn set_st2_records(d: &[u8], records: &[Bytes]) -> Result<Bytes, String> {
    let (count, size) = st2_records(d).filter(|_| is_data_table(d)).ok_or("not a data table")?;
    if records.is_empty() {
        return Err("a table needs at least one record".into());
    }
    let end = 0x20 + count * size;
    let mut extra = 0usize;
    for slot in [0x10, 0x18, 0x1C] {
        let v = u32at(d, slot) as usize;
        if v == 0 || v == 0xFFFF_FFFF {
            continue;
        }
        if v < end || v > d.len() {
            return Err("unknown table layout (header offset inside the records)".into());
        }
        if extra == 0 || v < extra {
            extra = v;
        }
    }
    if extra == 0 && d[end.min(d.len())..].iter().any(|&b| b != 0) {
        return Err("unknown table layout (data behind the records)".into());
    }
    let mut out = d[..0x20].to_vec();
    put32(&mut out, 4, records.len() as u32);
    for r in records {
        if r.len() != size {
            return Err(format!("a record must be {size} bytes"));
        }
        out.extend_from_slice(r);
    }
    if extra != 0 {
        out.resize(out.len() + (extra - end), 0);
        while (out.len() - extra) % 4 != 0 {
            out.push(0);
        }
        let delta = out.len().wrapping_sub(extra);
        for slot in [0x10, 0x18, 0x1C] {
            let v = u32at(d, slot) as usize;
            if v != 0 {
                put32(&mut out, slot, v.wrapping_add(delta) as u32);
            }
        }
        out.extend_from_slice(&d[extra..]);
    } else {
        out.resize(out.len() + (d.len() - end), 0);
    }
    pad(&mut out, if d.len() % 8 == 0 { 8 } else if d.len() % 4 == 0 { 4 } else { 1 }); // keep the original end alignment
    Ok(out)
}

/// Drop records (by original index) from the data table at `prefix` ("" or "p 13").
pub fn remove_records(d: &[u8], prefix: &str, drop: &[usize]) -> Result<Bytes, String> {
    let take = |sec: &[u8]| -> Result<Bytes, String> {
        let (count, size) = st2_records(sec).ok_or("no records")?;
        let recs: Vec<Bytes> = (0..count).filter(|i| !drop.contains(i)).map(|i| sec[0x20 + i * size..0x20 + (i + 1) * size].to_vec()).collect();
        set_st2_records(sec, &recs)
    };
    if prefix.is_empty() {
        return take(d);
    }
    let p: Vec<&str> = prefix.split_whitespace().collect();
    let k = (p.len() == 2 && p[0] == "p").then(|| to_index(p[1])).flatten().ok_or(format!("no table '{prefix}'"))?;
    let mut secs = pack_sections(d).ok_or("not a pack")?;
    if k >= secs.len() {
        return Err(format!("no table '{prefix}'"));
    }
    secs[k] = take(&secs[k])?;
    Ok(pack_build(&secs))
}

// --- EBP2 sections (External File Loader numbering) -------------------------------------------------

/// Section k of an EBP2 file is the header slot at 0x10 + 4k; it ends at the next larger slot value.
pub fn ebp_section_range(d: &[u8], k: usize) -> Option<(usize, usize)> {
    if d.len() < EBP_HEADER_END || &d[..4] != b"EBP2" || 0x10 + 4 * k >= EBP_HEADER_END {
        return None;
    }
    let start = u32at(d, 0x10 + 4 * k) as usize;
    if start == 0 || start > d.len() {
        return None;
    }
    let mut end = d.len();
    let mut slot = 8;
    while slot < EBP_HEADER_END {
        let v = u32at(d, slot) as usize;
        if v > start && v < end {
            end = v;
        }
        slot += 4;
    }
    Some((start, end))
}

/// Units of a bare EBP2 text section (table of (u16 offset, u16 attribute), then strings).
pub fn ebp_text_section_units(sec: &[u8]) -> Option<Vec<Unit>> {
    let n = u16at(sec, 0) as usize / 4;
    if n == 0 || 4 * n > sec.len() {
        return None;
    }
    (0..n).map(|i| {
        let off = u16at(sec, 4 * i) as u32;
        cstr(sec, off as usize).map(|raw| Unit { offset: off, raw })
    }).collect()
}

// --- plain section packs (no text; area data, mrp packs) --------------------------------------------

/// Section offsets of a `u32 n, n+1 offsets` pack with no text requirement.
pub fn plain_pack_offsets(d: &[u8]) -> Option<Vec<usize>> {
    if d.len() < 8 {
        return None;
    }
    let n = u32at(d, 0) as usize;
    if n == 0 || n > 4096 || 4 + 4 * (n + 1) > d.len() {
        return None;
    }
    let o: Vec<usize> = (0..=n).map(|k| u32at(d, 4 + 4 * k) as usize).collect();
    if o[n] > d.len() || d.len() - o[n] >= PACK_ALIGN * 2 || o.windows(2).any(|w| w[0] > w[1]) || o[0] < 4 + 4 * (n + 1) {
        return None;
    }
    Some(o)
}

/// The pack with whole sections replaced; later offsets move, other bytes stay as they are.
pub fn splice_pack(d: &[u8], repl: &BTreeMap<usize, Bytes>) -> Option<Bytes> {
    let o = plain_pack_offsets(d)?;
    let n = o.len() - 1;
    let mut out = d[..o[0]].to_vec();
    let mut offs = vec![];
    for k in 0..n {
        offs.push(out.len());
        match repl.get(&k) {
            Some(b) => out.extend_from_slice(b),
            None => out.extend_from_slice(&d[o[k]..o[k + 1]]),
        }
    }
    offs.push(out.len());
    out.extend_from_slice(&d[o[n]..]);
    for (k, v) in offs.iter().enumerate() {
        put32(&mut out, 4 + 4 * k, *v as u32);
    }
    Some(out)
}

/// Containers whose header is a table of u32 section start offsets (External File Loader `X.dir/section_NNN.*`).
/// Section n has its slot at `base + 4n` (slots below `first` are not sections), ends at the next larger slot
/// value or the file end, and is padded to `align` when replaced.
#[derive(Clone, Copy, Debug)]
pub struct SlotLayout {
    pub name: &'static str,
    pub base: usize,
    pub first: usize,
    pub hdr_end: usize,
    pub align: usize,
}

/// FF12AR03 (.ard): slots 0x08..0x30, section n at 0x08 + 4n; sections 0 and 1 are empty or a tail.
/// Packed pack (e.g. mrppack_ys.bin): no magic; u32 0 is the table size, section n at 4n.
pub fn slot_layout(d: &[u8]) -> Option<SlotLayout> {
    if d.len() >= 0x30 && &d[..8] == b"FF12AR03" {
        return Some(SlotLayout { name: "ard", base: 0x08, first: 0x08, hdr_end: 0x30, align: 0x10 });
    }
    if d.len() >= 16 {
        let h = u32at(d, 0) as usize;
        if h >= 0x20 && h <= 0x1000 && h % 4 == 0 && h <= d.len() {
            let mut prev = 0;
            for s in (0..h).step_by(4) {
                let v = u32at(d, s) as usize;
                if v == 0xFFFF_FFFF {
                    continue;
                }
                if v < prev || v > d.len() {
                    return None;
                }
                prev = v;
            }
            return Some(SlotLayout { name: "pack", base: 0, first: 0, hdr_end: h, align: 0x40 });
        }
    }
    None
}

pub fn slot_range(d: &[u8], lay: &SlotLayout, n: usize) -> Option<(usize, usize)> {
    let at = lay.base + 4 * n;
    if at + 4 > lay.hdr_end || at < lay.first {
        return None;
    }
    let start = u32at(d, at) as usize;
    if start == 0 || start > d.len() {
        return None;
    }
    let mut end = d.len();
    let mut s = lay.first;
    while s < lay.hdr_end {
        let v = u32at(d, s) as usize;
        if v > start && v < end {
            end = v;
        }
        s += 4;
    }
    Some((start, end))
}

pub fn slot_replace(d: &[u8], lay: &SlotLayout, n: usize, sec: &[u8]) -> Result<Bytes, String> {
    let (t, end) = slot_range(d, lay, n).ok_or(format!("no {} section {n} (empty or out of range)", lay.name))?;
    let mut padded = sec.to_vec();
    while (t + padded.len()) % lay.align != 0 {
        padded.push(0);
    }
    let delta = padded.len() as i64 - (end - t) as i64;
    let mut out = d[..t].to_vec();
    out.extend_from_slice(&padded);
    out.extend_from_slice(&d[end..]);
    let mut s = lay.first;
    while s < lay.hdr_end {
        let v = u32at(&out, s);
        if v as usize > t && v != 0xFFFF_FFFF {
            put32(&mut out, s, (v as i64 + delta) as u32);
        }
        s += 4;
    }
    Ok(out)
}

/// Structure check of a rebuilt slot container: all slots in range, nonzero slots in order.
pub fn slot_check(d: &[u8], lay: &SlotLayout) -> Result<(), String> {
    let mut prev = 0usize;
    let mut tail = 0usize;
    for s in (lay.first..lay.hdr_end).step_by(4) {
        let v = u32at(d, s) as usize;
        if v == 0 || v == 0xFFFF_FFFF {
            continue;
        }
        if v > d.len() {
            return Err(format!("slot at 0x{s:X} = 0x{v:X} beyond the file"));
        }
        // The ard's section 1 slot (0x0C) points at the tail and is the largest.
        if lay.name == "ard" && s == 0x0C {
            tail = v;
            continue;
        }
        if v < prev {
            return Err(format!("slot at 0x{s:X} = 0x{v:X} is out of order"));
        }
        prev = v;
    }
    if tail != 0 && tail < prev {
        return Err("tail slot is before the last section".into());
    }
    Ok(())
}
