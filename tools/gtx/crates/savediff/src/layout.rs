//! Layout files: named fields at offsets in the decoded block.
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Layout {
    pub name: String,
    pub containers: Vec<Value>,
    pub fields: Vec<Value>,
}

impl Layout {
    pub fn parse(text: &str) -> Result<Layout, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("layout JSON: {e}"))?;
        let arr = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        let l = Layout { name: v["name"].as_str().unwrap_or("").into(), containers: arr("containers"), fields: arr("fields") };
        if l.fields.is_empty() {
            return Err("layout has no fields".into());
        }
        expand_checked(&l.fields)?;
        Ok(l)
    }
}

/// One concrete (already indexed) field.
#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub offset: usize,
    pub len: usize,
    pub ty: String,
    pub hex: bool,
    pub enums: Vec<(i128, String)>,
}

fn num(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => {
            let s = s.trim();
            if let Some(h) = s.strip_prefix("0x") { u64::from_str_radix(h, 16).ok() } else { s.parse().ok() }
        }
        _ => None,
    }
}

fn scalar_len(ty: &str, spec: &Value) -> Option<usize> {
    Some(match ty {
        "u8" | "i8" => 1,
        "u16" | "i16" => 2,
        "u32" | "i32" | "f32" => 4,
        "u64" | "i64" | "f64" => 8,
        "bytes" | "str" => num(&spec["len"])? as usize,
        _ => return None,
    })
}

pub fn expand(fields: &[Value]) -> Vec<Field> {
    expand_checked(fields).unwrap_or_default()
}

fn expand_checked(fields: &[Value]) -> Result<Vec<Field>, String> {
    let mut out = Vec::new();
    walk(fields, "", 0, &mut out)?;
    Ok(out)
}

fn walk(fields: &[Value], prefix: &str, base: usize, out: &mut Vec<Field>) -> Result<(), String> {
    for f in fields {
        let name = f["name"].as_str().ok_or("field without name")?;
        let off = base + num(&f["offset"]).ok_or_else(|| format!("{name}: missing offset"))? as usize;
        let full = if prefix.is_empty() { name.to_string() } else { format!("{prefix}.{name}") };
        let count = num(&f["count"]).unwrap_or(1) as usize;
        let is_array = f.get("count").is_some();
        let sub = f["fields"].as_array();
        let ty = f["type"].as_str().unwrap_or(if sub.is_some() { "struct" } else { "u8" });
        let stride = match (num(&f["stride"]), sub.is_some()) {
            (Some(s), _) => s as usize,
            (None, true) => return Err(format!("{full}: struct arrays need a stride")),
            (None, false) => scalar_len(ty, f).ok_or_else(|| format!("{full}: unknown type {ty:?}"))?,
        };
        let labels = f["labels"].as_array();
        for i in 0..count {
            let idx = labels.and_then(|l| l.get(i)).and_then(|v| v.as_str()).map(String::from).unwrap_or_else(|| i.to_string());
            let nm = if is_array { format!("{full}[{idx}]") } else { full.clone() };
            let at = off + i * stride;
            if let Some(sub) = sub {
                walk(sub, &nm, at, out)?;
            } else {
                let len = scalar_len(ty, f).ok_or_else(|| format!("{full}: unknown type {ty:?}"))?;
                let mut enums = Vec::new();
                if let Some(m) = f["enum"].as_object() {
                    for (k, v) in m {
                        let key = if let Some(h) = k.strip_prefix("0x") { i128::from_str_radix(h, 16) } else { k.parse() }.map_err(|_| format!("{full}: bad enum key {k:?}"))?;
                        enums.push((key, v.as_str().unwrap_or("").to_string()));
                    }
                }
                out.push(Field { name: nm, offset: at, len, ty: ty.into(), hex: f["fmt"].as_str() == Some("hex"), enums });
            }
        }
    }
    Ok(())
}

impl Field {
    fn int(&self, b: &[u8]) -> Option<i128> {
        let mut raw = [0u8; 8];
        raw[..b.len().min(8)].copy_from_slice(&b[..b.len().min(8)]);
        let u = u64::from_le_bytes(raw);
        Some(match self.ty.as_str() {
            "u8" | "u16" | "u32" | "u64" => u as i128,
            "i8" => u as u8 as i8 as i128,
            "i16" => u as u16 as i16 as i128,
            "i32" => u as u32 as i32 as i128,
            "i64" => u as i64 as i128,
            _ => return None,
        })
    }
    /// (JSON value, enum label, display text)
    pub fn value(&self, b: &[u8]) -> (Value, Option<String>, String) {
        match self.ty.as_str() {
            "f32" => {
                let v = f32::from_le_bytes(b.try_into().unwrap());
                (serde_json::json!(v), None, v.to_string())
            }
            "f64" => {
                let v = f64::from_le_bytes(b.try_into().unwrap());
                (serde_json::json!(v), None, v.to_string())
            }
            "str" => {
                let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
                let s = String::from_utf8_lossy(&b[..end]).into_owned();
                (serde_json::json!(s), None, format!("{s:?}"))
            }
            "bytes" => {
                let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
                (serde_json::json!(h), None, h.clone())
            }
            _ => {
                let v = self.int(b).unwrap_or(0);
                let label = self.enums.iter().find(|(k, _)| *k == v).map(|(_, l)| l.clone());
                let text = match (&label, self.hex) {
                    (Some(l), _) => format!("{l} ({v})"),
                    (None, true) => format!("{v:#x}"),
                    _ => v.to_string(),
                };
                let j = if self.hex { serde_json::json!(fmt_hex(v)) } else { serde_json::json!(v as i64) };
                (j, label, text)
            }
        }
    }
    pub fn delta(&self, a: &[u8], b: &[u8]) -> Option<i128> {
        Some(self.int(b)? - self.int(a)?)
    }
}

fn fmt_hex(v: i128) -> String {
    if v < 0 { format!("-{:#x}", -v) } else { format!("{v:#x}") }
}
