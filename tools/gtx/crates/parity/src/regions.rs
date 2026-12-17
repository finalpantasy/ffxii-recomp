//! Named memory regions: from the adapter file and from `src/guest_globals.h`.
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Bytes,
    F32,
}

#[derive(Debug, Clone)]
pub struct Region {
    pub name: String,
    pub va: u64,
    pub len: usize,
    pub kind: Kind,
    /// Absolute tolerance for `F32` regions.
    pub tol: f64,
    /// (offset, length) ranges that are not compared (clocks, checksums).
    pub ignore: Vec<(usize, usize)>,
}

impl Region {
    pub fn new(name: &str, va: u64, len: usize) -> Region {
        Region { name: name.into(), va, len, kind: Kind::Bytes, tol: 0.0, ignore: vec![] }
    }
    pub fn to_json(&self) -> Value {
        serde_json::json!({"name": self.name, "va": format!("0x{:X}", self.va), "len": self.len,
            "kind": if self.kind == Kind::F32 {"f32"} else {"bytes"}, "tol": self.tol,
            "ignore": self.ignore.iter().map(|(o, l)| serde_json::json!([o, l])).collect::<Vec<_>>()})
    }
    pub fn from_json(v: &Value) -> Result<Region, String> {
        let name = v["name"].as_str().ok_or("region without name")?;
        let va = parse_num(&v["va"]).ok_or(format!("region {name}: bad va"))?;
        let len = parse_num(&v["len"]).ok_or(format!("region {name}: bad len"))? as usize;
        let mut r = Region::new(name, va, len);
        if v["kind"].as_str() == Some("f32") {
            r.kind = Kind::F32;
        }
        r.tol = v["tol"].as_f64().unwrap_or(0.0);
        if let Some(a) = v["ignore"].as_array() {
            for p in a {
                let o = parse_num(&p[0]).ok_or(format!("region {name}: bad ignore"))? as usize;
                let l = parse_num(&p[1]).ok_or(format!("region {name}: bad ignore"))? as usize;
                r.ignore.push((o, l));
            }
        }
        // {"start": "0x13C", "len": 4, "stride": "0x1C8", "count": 40}: the same field in every record.
        if let Some(s) = v["ignore_stride"].as_object() {
            let g = |k: &str| s.get(k).and_then(parse_num).ok_or(format!("region {name}: ignore_stride needs {k}"));
            let (start, len, stride, count) = (g("start")? as usize, g("len")? as usize, g("stride")? as usize, g("count")? as usize);
            for i in 0..count {
                r.ignore.push((start + i * stride, len));
            }
        }
        Ok(r)
    }
}

pub fn parse_num(v: &Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return Some(n);
    }
    let s = v.as_str()?.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).ok()
    } else {
        s.parse().ok()
    }
}

fn type_size(t: &str) -> Option<(usize, Kind)> {
    Some(match t {
        "uint8_t" | "int8_t" | "char" | "bool" => (1, Kind::Bytes),
        "uint16_t" | "int16_t" => (2, Kind::Bytes),
        "uint32_t" | "int32_t" => (4, Kind::Bytes),
        "uint64_t" | "int64_t" => (8, Kind::Bytes),
        "float" => (4, Kind::F32),
        "double" => (8, Kind::Bytes),
        "Mat4" => (64, Kind::F32),
        _ => return None,
    })
}

/// Reads `inline constexpr Global<T> kName{0xVA};` lines. `sizes` overrides a length by name
/// (a global that is the start of a larger block, such as the save block).
pub fn parse_header(text: &str, sizes: &[(String, usize)]) -> Vec<Region> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let Some(rest) = l.strip_prefix("inline constexpr Global<") else { continue };
        let Some((ty, rest)) = rest.split_once('>') else { continue };
        let rest = rest.trim();
        let Some((name, rest)) = rest.split_once('{') else { continue };
        let Some((addr, _)) = rest.split_once('}') else { continue };
        let Some(h) = addr.trim().strip_prefix("0x") else { continue };
        let Ok(va) = u64::from_str_radix(h, 16) else { continue };
        let Some((sz, kind)) = type_size(ty.trim()) else { continue };
        let name = name.trim();
        let len = sizes.iter().find(|(n, _)| n == name).map(|(_, s)| *s).unwrap_or(sz);
        let mut r = Region::new(name, va, len);
        r.kind = if len == sz { kind } else { Kind::Bytes };
        if r.kind == Kind::F32 {
            r.tol = 0.0;
        }
        out.push(r);
    }
    out
}

/// Regions for a game: `parity.header` (+ `include`, `exclude`, `sizes`) and explicit `parity.regions`.
pub fn from_adapter(raw: &Value, root: Option<&std::path::Path>) -> Result<Vec<Region>, String> {
    let p = &raw["parity"];
    let mut out: Vec<Region> = Vec::new();
    if let Some(h) = p["header"].as_str() {
        let path = match root {
            Some(r) if !std::path::Path::new(h).is_absolute() => r.join(h),
            _ => h.into(),
        };
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let sizes: Vec<(String, usize)> = p["sizes"]
            .as_object()
            .map(|m| m.iter().filter_map(|(k, v)| parse_num(v).map(|n| (k.clone(), n as usize))).collect())
            .unwrap_or_default();
        let strs = |k: &str| -> Vec<String> { p[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
        let (inc, exc) = (strs("include"), strs("exclude"));
        for r in parse_header(&text, &sizes) {
            if (inc.is_empty() || inc.contains(&r.name)) && !exc.contains(&r.name) {
                out.push(r);
            }
        }
    }
    if let Some(a) = p["regions"].as_array() {
        for v in a {
            let r = Region::from_json(v)?;
            out.retain(|x| x.name != r.name);
            out.push(r);
        }
    }
    // Per-name overrides (tolerance, ignore ranges) for header regions.
    if let Some(m) = p["override"].as_object() {
        for (name, v) in m {
            if let Some(r) = out.iter_mut().find(|r| &r.name == name) {
                if let Some(t) = v["tol"].as_f64() {
                    r.tol = t;
                }
                if let Some(a) = v["ignore"].as_array() {
                    r.ignore = a.iter().filter_map(|p| Some((parse_num(&p[0])? as usize, parse_num(&p[1])? as usize))).collect();
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn header_lines() {
        let t = "inline constexpr Global<uint32_t> kTicks{0x208F570};\ninline constexpr Global<Mat4> kView{0x2097560};\ninline constexpr Global<uint8_t> kSaveBlock{0x2164280};\ninline constexpr Global<Foo> kX{0x1};";
        let r = parse_header(t, &[("kSaveBlock".into(), 100)]);
        assert_eq!(r.len(), 3);
        assert_eq!((r[0].va, r[0].len), (0x208F570, 4));
        assert_eq!((r[1].kind.clone(), r[1].len), (Kind::F32, 64));
        assert_eq!((r[2].len, r[2].kind.clone()), (100, Kind::Bytes));
    }
}
