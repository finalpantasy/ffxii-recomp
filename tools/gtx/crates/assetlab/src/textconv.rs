//! Text converters: FFXII text containers (EBP2 scripts, st2e tables, word tables, packs such as
//! battle_pack) <-> JSON, and plain UTF-8/UTF-16 text files. The open form is rebuilt into the
//! original as template, encoding every string again from its JSON text.
use crate::textfmt::{self, Kind, RawUnits};
use serde_json::{json, Map, Value};
use std::path::Path;

pub struct TextBack {
    pub bytes: Vec<u8>,
    /// Strings written as readable text, and all strings (the rest stay as hex).
    pub decoded: (u64, u64),
}

/// Kind of the section a pack key (`p <k> ...`) belongs to; the file's kind otherwise.
fn unit_kind(file: Kind, key: &str, secs: Option<&[Vec<u8>]>) -> Kind {
    let mut p = key.split_whitespace();
    match (p.next(), p.next().and_then(|k| k.parse::<usize>().ok()), secs) {
        (Some("p"), Some(k), Some(s)) if k < s.len() => {
            if s[k].starts_with(b"st2e") {
                Kind::St2e
            } else {
                textfmt::section_kind(&s[k])
            }
        }
        _ => file,
    }
}

fn is_record(key: &str) -> bool {
    key.starts_with("r ") || key.starts_with("p ") && key.split_whitespace().nth(2) == Some("r")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return Err("bad hex".into());
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "bad hex".to_string())).collect()
}

/// Original -> JSON: `{"units": {key: "text" | {"hex": ".."}}}`. Records are data and stay hex.
pub fn to_json(d: &[u8]) -> Result<(Value, (u64, u64)), String> {
    let kind = textfmt::detect(d);
    if kind == Kind::None {
        return Err("not a text file (no EBP2 text, st2e, word table or text pack)".into());
    }
    let secs = if kind == Kind::Pack { textfmt::pack_sections(d) } else { None };
    let units = textfmt::units(d)?;
    let mut out = Map::new();
    let (mut readable, mut strings) = (0u64, 0u64);
    for (key, raw) in &units {
        let text = (!is_record(key)).then(|| textfmt::text_for(unit_kind(kind, key, secs.as_deref()), raw, raw)).flatten();
        if !is_record(key) {
            strings += 1;
            readable += text.is_some() as u64;
        }
        out.insert(key.clone(), text.map(Value::String).unwrap_or_else(|| json!({"hex": hex(raw)})));
    }
    if strings == 0 {
        return Err("data records only, no strings".into());
    }
    Ok((json!({"units": out}), (readable, strings)))
}

/// JSON + original as template -> bytes.
pub fn from_json(template: &[u8], v: &Value) -> Result<Vec<u8>, String> {
    let kind = textfmt::detect(template);
    let secs = if kind == Kind::Pack { textfmt::pack_sections(template) } else { None };
    let old = textfmt::units(template)?;
    let map = v["units"].as_object().ok_or("no units object")?;
    let mut rep = RawUnits::new();
    for (key, val) in map {
        let prev = old.get(key).ok_or(format!("unit {key} is not in the template"))?;
        let raw = match val {
            Value::String(s) => {
                let k = unit_kind(kind, key, secs.as_deref());
                textfmt::encode_unit(k, &textfmt::unescape(s).map_err(|e| format!("{key}: {e}"))?, prev).map_err(|e| format!("{key}: {e}"))?
            }
            _ => unhex(val["hex"].as_str().ok_or(format!("unit {key}: want text or hex"))?)?,
        };
        rep.insert(key.clone(), raw);
    }
    textfmt::rebuild(template, &rep, &Default::default())
}

pub fn round_trip(orig: &[u8], work: &Path) -> Result<TextBack, String> {
    let (v, decoded) = to_json(orig).map_err(|e| format!("unsupported: {e}"))?;
    let open = work.join("open.json");
    std::fs::write(&open, serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?).map_err(|e| format!("to-open: {e}"))?;
    let back: Value = serde_json::from_slice(&std::fs::read(&open).map_err(|e| format!("from-open: {e}"))?).map_err(|e| format!("from-open: {e}"))?;
    let bytes = from_json(orig, &back).map_err(|e| format!("from-open: {e}"))?;
    Ok(TextBack { bytes, decoded })
}

enum Enc {
    Utf8 { bom: bool },
    Utf16 { big: bool },
}

fn plain_decode(d: &[u8]) -> Result<(String, Enc), String> {
    let utf16 = |big: bool| -> Result<String, String> {
        let body = &d[2..];
        if body.len() % 2 != 0 {
            return Err("odd UTF-16 length".into());
        }
        let u: Vec<u16> = body.chunks_exact(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
        String::from_utf16(&u).map_err(|_| "bad UTF-16".into())
    };
    if d.starts_with(&[0xFF, 0xFE]) {
        return Ok((utf16(false)?, Enc::Utf16 { big: false }));
    }
    if d.starts_with(&[0xFE, 0xFF]) {
        return Ok((utf16(true)?, Enc::Utf16 { big: true }));
    }
    let bom = d.starts_with(&[0xEF, 0xBB, 0xBF]);
    let body = if bom { &d[3..] } else { d };
    let s = std::str::from_utf8(body).map_err(|_| "not UTF-8 or UTF-16 text")?;
    if s.contains('\0') {
        return Err("holds NUL bytes, not plain text".into());
    }
    Ok((s.to_string(), Enc::Utf8 { bom }))
}

fn plain_encode(s: &str, enc: &Enc) -> Vec<u8> {
    match enc {
        Enc::Utf8 { bom } => {
            let mut v = if *bom { vec![0xEF, 0xBB, 0xBF] } else { Vec::new() };
            v.extend_from_slice(s.as_bytes());
            v
        }
        Enc::Utf16 { big } => {
            let mut v = if *big { vec![0xFE, 0xFF] } else { vec![0xFF, 0xFE] };
            for u in s.encode_utf16() {
                v.extend_from_slice(&if *big { u.to_be_bytes() } else { u.to_le_bytes() });
            }
            v
        }
    }
}

/// Plain text files: the open form is UTF-8; BOM and UTF-16 byte order come from the original.
pub fn plain_round_trip(orig: &[u8], work: &Path) -> Result<Vec<u8>, String> {
    let (s, enc) = plain_decode(orig).map_err(|e| format!("unsupported: {e}"))?;
    let open = work.join("open.txt");
    std::fs::write(&open, s.as_bytes()).map_err(|e| format!("to-open: {e}"))?;
    let back = std::fs::read_to_string(&open).map_err(|e| format!("from-open: {e}"))?;
    Ok(plain_encode(&back, &enc))
}
