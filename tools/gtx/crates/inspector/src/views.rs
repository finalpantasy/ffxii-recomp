//! Decoding raw bytes through struct definitions: leaf rows for the struct viewer, table panels
//! (party, tasks, any array of structs), typed encoding for edits, the hook catalog join and the
//! map id table.
use crate::backend::{hex_decode, hex_encode, Backend, Hook};
use crate::cparse::{Defs, Prim, Ty};
use serde_json::{json, Value};
use std::collections::HashMap;

/// One scalar (or byte block) of a decoded struct.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    pub path: String,
    pub addr: u64,
    pub ty: String,
    pub size: usize,
    pub value: String,
}

impl Leaf {
    pub fn to_json(&self) -> Value {
        json!({"path": self.path, "addr": self.addr, "type": self.ty, "size": self.size, "value": self.value})
    }
}

pub fn decode_prim(p: Prim, b: &[u8]) -> String {
    macro_rules! rd {
        ($t:ty, $n:expr) => {{
            let mut a = [0u8; $n];
            a.copy_from_slice(&b[..$n]);
            <$t>::from_le_bytes(a)
        }};
    }
    match p {
        Prim::U8 => b[0].to_string(),
        Prim::I8 => (b[0] as i8).to_string(),
        Prim::U16 => rd!(u16, 2).to_string(),
        Prim::I16 => rd!(i16, 2).to_string(),
        Prim::U32 => rd!(u32, 4).to_string(),
        Prim::I32 => rd!(i32, 4).to_string(),
        Prim::U64 => rd!(u64, 8).to_string(),
        Prim::I64 => rd!(i64, 8).to_string(),
        Prim::F32 => rd!(f32, 4).to_string(),
        Prim::F64 => rd!(f64, 8).to_string(),
    }
}

pub fn prim_from_name(n: &str) -> Option<Prim> {
    Some(match n {
        "u8" => Prim::U8,
        "i8" => Prim::I8,
        "u16" => Prim::U16,
        "i16" => Prim::I16,
        "u32" => Prim::U32,
        "i32" => Prim::I32,
        "u64" => Prim::U64,
        "i64" => Prim::I64,
        "f32" => Prim::F32,
        "f64" => Prim::F64,
        _ => return None,
    })
}

fn parse_int(s: &str) -> Result<i128, String> {
    let t = s.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t),
    };
    let v = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i128::from_str_radix(h, 16).map_err(|_| format!("{s:?} is not a number"))?
    } else {
        t.parse::<i128>().map_err(|_| format!("{s:?} is not a number"))?
    };
    Ok(if neg { -v } else { v })
}

/// Encodes `text` as the bytes of type `ty` (`u8`..`f64`, or `bytes` of exactly `size`).
pub fn encode_value(ty: &str, size: usize, text: &str) -> Result<Vec<u8>, String> {
    if ty == "bytes" {
        let b = hex_decode(text)?;
        return if b.len() == size { Ok(b) } else { Err(format!("need {size} bytes, got {}", b.len())) };
    }
    let p = prim_from_name(ty).ok_or_else(|| format!("cannot edit type {ty}"))?;
    match p {
        Prim::F32 => text.trim().parse::<f32>().map(|v| v.to_le_bytes().to_vec()).map_err(|_| format!("{text:?} is not a float")),
        Prim::F64 => text.trim().parse::<f64>().map(|v| v.to_le_bytes().to_vec()).map_err(|_| format!("{text:?} is not a float")),
        _ => {
            let v = parse_int(text)?;
            let bits = p.size() * 8;
            let signed = matches!(p, Prim::I8 | Prim::I16 | Prim::I32 | Prim::I64);
            let (lo, hi) = if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) };
            // an unsigned field also accepts the hex of its own width written as a negative-free number
            if v < lo || v > hi {
                return Err(format!("{v} does not fit {ty} ({lo}..{hi})"));
            }
            Ok((v as u128).to_le_bytes()[..p.size()].to_vec())
        }
    }
}

const MAX_ELEMS: usize = 256;

impl Defs {
    /// Flattens a value of type `ty` at `addr`, reading from `bytes` (which starts at `base`).
    pub fn leaves(&self, ty: &Ty, addr: u64, bytes: &[u8], base: u64, prefix: &str, out: &mut Vec<Leaf>) {
        match ty {
            Ty::Prim(p) => {
                let o = (addr - base) as usize;
                if o + p.size() <= bytes.len() {
                    out.push(Leaf { path: prefix.to_string(), addr, ty: p.name().into(), size: p.size(), value: decode_prim(*p, &bytes[o..]) });
                }
            }
            Ty::Struct(s) => {
                let Some(st) = self.structs.get(s) else { return };
                for f in &st.fields {
                    let fa = addr + f.offset as u64;
                    let path = if prefix.is_empty() { f.name.clone() } else { format!("{prefix}.{}", f.name) };
                    let esize = self.size_of(&f.ty);
                    if f.dims.is_empty() {
                        self.leaves(&f.ty, fa, bytes, base, &path, out);
                    } else if matches!(f.ty, Ty::Prim(Prim::U8)) && f.dims.len() == 1 {
                        let o = (fa - base) as usize;
                        let n = f.dims[0];
                        if o + n <= bytes.len() {
                            out.push(Leaf { path, addr: fa, ty: "bytes".into(), size: n, value: hex_encode(&bytes[o..o + n]) });
                        }
                    } else {
                        let total: usize = f.dims.iter().product();
                        for i in 0..total.min(MAX_ELEMS) {
                            let mut idx = Vec::new();
                            let mut r = i;
                            for d in f.dims.iter().rev() {
                                idx.push(r % d);
                                r /= d;
                            }
                            idx.reverse();
                            let sub: String = idx.iter().map(|k| format!("[{k}]")).collect();
                            self.leaves(&f.ty, fa + (i * esize) as u64, bytes, base, &format!("{path}{sub}"), out);
                        }
                    }
                }
            }
        }
    }

    pub fn decode_at(&self, ty: &Ty, addr: u64, bytes: &[u8]) -> Vec<Leaf> {
        let mut v = Vec::new();
        self.leaves(ty, addr, bytes, addr, "", &mut v);
        v
    }

    /// A type named by the user: a primitive (`u32`), a struct, or a global's name.
    pub fn resolve_type(&self, name: &str) -> Option<Ty> {
        if let Some(p) = prim_from_name(name) {
            return Some(Ty::Prim(p));
        }
        self.structs.get(name).map(|_| Ty::Struct(name.to_string()))
    }
    pub fn global(&self, name: &str) -> Option<&crate::cparse::Global> {
        self.globals.iter().find(|g| g.name == name)
    }
}

// ------------------------------------------------------------------ tables

#[derive(Debug, Clone)]
pub struct Cond {
    pub field: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mask: Option<u64>,
    pub nonzero: bool,
}

#[derive(Debug, Clone)]
pub struct Table {
    pub name: String,
    pub base: Option<u64>,
    pub base_ptr: Option<u64>,
    pub stride: usize,
    pub count: usize,
    pub strukt: String,
    pub columns: Vec<String>,
    pub all: Vec<Cond>,
    pub any: Vec<Cond>,
    pub index_names: HashMap<usize, String>,
    pub handler_field: Option<String>,
    pub hex_columns: Vec<String>,
}

fn cond_from(v: &Value) -> Option<Cond> {
    Some(Cond {
        field: v["field"].as_str()?.to_string(),
        min: v["min"].as_f64(),
        max: v["max"].as_f64(),
        mask: crate::backend::json_addr(&v["mask"]),
        nonzero: v["nonzero"].as_bool().unwrap_or(false),
    })
}

pub fn num_field(v: &Value) -> Option<u64> {
    crate::backend::json_addr(v)
}

impl Table {
    pub fn from_json(v: &Value) -> Result<Table, String> {
        let name = v["name"].as_str().ok_or("table needs a name")?.to_string();
        let conds = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(cond_from).collect()).unwrap_or_default();
        let mut index_names = HashMap::new();
        if let Some(o) = v["index_names"].as_object() {
            for (k, n) in o {
                if let (Ok(i), Some(n)) = (k.parse::<usize>(), n.as_str()) {
                    index_names.insert(i, n.to_string());
                }
            }
        }
        Ok(Table {
            base: num_field(&v["base"]),
            base_ptr: num_field(&v["base_ptr"]),
            stride: num_field(&v["stride"]).ok_or_else(|| format!("table {name}: stride"))? as usize,
            count: num_field(&v["count"]).ok_or_else(|| format!("table {name}: count"))? as usize,
            strukt: v["struct"].as_str().ok_or_else(|| format!("table {name}: struct"))?.to_string(),
            columns: v["columns"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            all: conds("show_if_all"),
            any: conds("show_if_any"),
            index_names,
            handler_field: v["handler_field"].as_str().map(String::from),
            hex_columns: v["hex_columns"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            name,
        })
    }
}

fn cond_holds(c: &Cond, leaves: &[Leaf]) -> bool {
    let Some(l) = leaves.iter().find(|l| l.path == c.field) else { return false };
    let Ok(v) = l.value.parse::<f64>() else { return false };
    if c.nonzero && v == 0.0 {
        return false;
    }
    if let Some(m) = c.mask {
        if (v as u64) & m == 0 {
            return false;
        }
    }
    c.min.map_or(true, |m| v >= m) && c.max.map_or(true, |m| v <= m)
}

pub fn row_visible(t: &Table, leaves: &[Leaf]) -> bool {
    t.all.iter().all(|c| cond_holds(c, leaves)) && (t.any.is_empty() || t.any.iter().any(|c| cond_holds(c, leaves)))
}

/// Reads and decodes a table. Returns `{rows: [...], base, columns}`.
pub fn read_table(defs: &Defs, be: &mut dyn Backend, t: &Table, names: &dyn Fn(u64) -> Option<String>) -> Result<Value, String> {
    let base = match (t.base, t.base_ptr) {
        (Some(b), _) => b,
        (None, Some(p)) => {
            let b = be.read(p, 8)?;
            u64::from_le_bytes(b.try_into().map_err(|_| "short pointer read")?)
        }
        _ => return Err(format!("table {}: no base", t.name)),
    };
    if base == 0 {
        return Ok(json!({"base": 0, "rows": [], "columns": []}));
    }
    let ty = defs.resolve_type(&t.strukt).ok_or_else(|| format!("table {}: unknown struct {}", t.name, t.strukt))?;
    let bytes = be.read(base, t.stride * t.count)?;
    let mut rows = Vec::new();
    let mut columns: Vec<String> = t.columns.clone();
    for i in 0..t.count {
        let a = base + (i * t.stride) as u64;
        let chunk = &bytes[i * t.stride..(i + 1) * t.stride];
        let leaves = defs.decode_at(&ty, a, chunk);
        if !row_visible(t, &leaves) {
            continue;
        }
        if columns.is_empty() {
            columns = leaves.iter().filter(|l| l.ty != "bytes" && !l.path.starts_with("unk_")).map(|l| l.path.clone()).collect();
        }
        let mut cells = serde_json::Map::new();
        for c in &columns {
            if let Some(l) = leaves.iter().find(|l| &l.path == c) {
                let shown = match (t.hex_columns.contains(c), l.value.parse::<u64>()) {
                    (true, Ok(n)) => format!("0x{n:X}"),
                    _ => l.value.clone(),
                };
                cells.insert(c.clone(), json!(shown));
            }
        }
        let mut label = t.index_names.get(&i).cloned().unwrap_or_default();
        if let Some(hf) = &t.handler_field {
            if let Some(l) = leaves.iter().find(|l| &l.path == hf) {
                if let Ok(h) = l.value.parse::<u64>() {
                    if let Some(n) = names(h) {
                        label = n;
                    }
                }
            }
        }
        rows.push(json!({"index": i, "addr": a, "label": label, "cells": cells}));
    }
    Ok(json!({"base": base, "rows": rows, "columns": columns, "struct": t.strukt, "stride": t.stride}))
}

// ------------------------------------------------------------------ hook catalog

#[derive(Debug, Clone, Default)]
pub struct CatalogEntry {
    pub name: String,
    pub function: String,
    pub kinds: Vec<String>,
    pub xmm_clean: String,
}

/// `analysis/maps/hookpoints.tsv`: header row names the columns; one row per address.
pub fn parse_catalog(tsv: &str) -> HashMap<u64, CatalogEntry> {
    let mut lines = tsv.lines();
    let Some(h) = lines.next() else { return HashMap::new() };
    let cols: Vec<&str> = h.split('\t').collect();
    let ix = |n: &str| cols.iter().position(|c| *c == n);
    let (iva, ikind, iname, ifun, ixmm) = (ix("va"), ix("kind"), ix("name"), ix("function"), ix("xmm_clean"));
    let mut m: HashMap<u64, CatalogEntry> = HashMap::new();
    for l in lines {
        let f: Vec<&str> = l.split('\t').collect();
        let Some(va) = iva.and_then(|i| f.get(i)).and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()) else { continue };
        let get = |i: Option<usize>| i.and_then(|i| f.get(i)).map(|s| s.to_string()).unwrap_or_default();
        let e = m.entry(va).or_default();
        let (k, n, fu, x) = (get(ikind), get(iname), get(ifun), get(ixmm));
        for k in k.split(',').filter(|k| !k.is_empty()) {
            if !e.kinds.iter().any(|x| x == k) {
                e.kinds.push(k.to_string());
            }
        }
        if e.name.is_empty() {
            e.name = n;
        }
        if e.function.is_empty() {
            e.function = fu;
        }
        if e.xmm_clean.is_empty() {
            e.xmm_clean = x;
        }
    }
    m
}

pub fn hooks_json(hooks: &[Hook], cat: &HashMap<u64, CatalogEntry>) -> Value {
    let mut by: HashMap<u64, usize> = HashMap::new();
    for h in hooks {
        *by.entry(h.va).or_default() += 1;
    }
    Value::Array(
        hooks
            .iter()
            .map(|h| {
                let c = cat.get(&h.va);
                json!({"va": h.va, "order": h.order, "via": h.via, "owner": h.owner, "how": h.how,
                    "name": c.map(|c| c.name.as_str()).unwrap_or(""), "function": c.map(|c| c.function.as_str()).unwrap_or(""),
                    "kinds": c.map(|c| c.kinds.clone()).unwrap_or_default(), "xmm_clean": c.map(|c| c.xmm_clean.as_str()).unwrap_or(""),
                    "in_catalog": c.is_some(), "shared": by[&h.va] > 1})
            })
            .collect(),
    )
}

// ------------------------------------------------------------------ map id table

/// Reads the exe's map id table (24-byte entries whose first u64 is a pointer to the map's .ebp path)
/// from the running game. Returns `[ {id, region, map, path} ]`.
pub fn read_maps(be: &mut dyn Backend, table_va: u64, max: usize, entry: usize, needle: &str) -> Result<Vec<Value>, String> {
    let t = be.read(table_va, max * entry)?;
    let mut out = Vec::new();
    for i in 0..max {
        let p = u64::from_le_bytes(t[i * entry..i * entry + 8].try_into().unwrap());
        if p == 0 {
            continue;
        }
        let mut s = None;
        for n in [160usize, 96, 48] {
            if let Ok(b) = be.read(p, n) {
                let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
                s = Some(String::from_utf8_lossy(&b[..end]).into_owned());
                break;
            }
        }
        let Some(path) = s else { continue };
        if let Some((region, map)) = split_map_path(&path, needle) {
            out.push(json!({"id": i, "region": region, "map": map, "path": path}));
        }
    }
    Ok(out)
}

/// `.../plan_map/<region>/<map>/...` to (region, map).
pub fn split_map_path(path: &str, needle: &str) -> Option<(String, String)> {
    let p = path.replace('\\', "/");
    let parts: Vec<&str> = p.split('/').collect();
    let k = parts.iter().position(|x| *x == needle)?;
    Some((parts.get(k + 1)?.to_string(), parts.get(k + 2)?.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Mock;

    fn defs() -> Defs {
        let mut d = Defs::default();
        d.add_source("struct M { float m[2][2]; };\nstruct P { uint32_t hp; uint8_t pad[3]; int16_t s; M mat; uint8_t flag; };");
        d
    }

    #[test]
    fn decode_struct_leaves() {
        let d = defs();
        let mut b = vec![0u8; d.structs["P"].size];
        b[0] = 100;
        b[8] = 0xfe;
        b[9] = 0xff;
        let f = 1.5f32.to_le_bytes();
        b[12..16].copy_from_slice(&f);
        let l = d.decode_at(&Ty::Struct("P".into()), 0x1000, &b);
        let find = |p: &str| l.iter().find(|x| x.path == p).unwrap().clone();
        assert_eq!(find("hp").value, "100");
        assert_eq!(find("s").value, "-2");
        assert_eq!(find("s").addr, 0x1008);
        assert_eq!(find("mat.m[0][0]").value, "1.5");
        assert_eq!(find("pad").ty, "bytes");
        assert_eq!(find("mat.m[1][1]").addr, 0x1000 + 12 + 12);
    }

    #[test]
    fn encode_and_ranges() {
        assert_eq!(encode_value("u16", 2, "0x1234").unwrap(), vec![0x34, 0x12]);
        assert_eq!(encode_value("i8", 1, "-1").unwrap(), vec![0xff]);
        assert!(encode_value("u8", 1, "256").is_err());
        assert!(encode_value("u8", 1, "-1").is_err());
        assert_eq!(encode_value("f32", 4, "2.5").unwrap(), 2.5f32.to_le_bytes().to_vec());
        assert_eq!(encode_value("bytes", 2, "ab cd").unwrap(), vec![0xab, 0xcd]);
        assert!(encode_value("bytes", 2, "ab").is_err());
        assert!(encode_value("u32", 4, "zz").is_err());
    }

    #[test]
    fn table_filter_and_labels() {
        let d = defs();
        let mut m = Mock::new(0x100, 0x200);
        m.mem[0x10..0x14].copy_from_slice(&50u32.to_le_bytes()); // row 1 (stride 0x10)
        m.mem[0x30..0x34].copy_from_slice(&7u32.to_le_bytes()); // row 3
        let t = Table::from_json(&json!({"name":"T","base":"0x100","stride":16,"count":8,"struct":"P","columns":["hp"],
            "show_if_all":[{"field":"hp","min":10,"max":100}],"index_names":{"1":"One"}})).unwrap();
        let r = read_table(&d, &mut m, &t, &|_| None).unwrap();
        let rows = r["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["label"], "One");
        assert_eq!(rows[0]["cells"]["hp"], "50");
        assert_eq!(rows[0]["addr"], 0x110);
    }

    #[test]
    fn catalog_join_marks_shared_and_unknown() {
        let c = parse_catalog("va\tkind\tname\tfunction\tprobe\txmm_clean\n00248030\tentry\ttask run\t00248030\t\tno\n00248030\tprobe\t\t\t\t\n");
        let hs = vec![
            Hook { va: 0x248030, order: 1, via: "direct".into(), owner: "a".into(), how: "entry".into() },
            Hook { va: 0x248030, order: 2, via: "direct".into(), owner: "b".into(), how: "entry".into() },
            Hook { va: 0x999999, order: 3, via: "dispatch".into(), owner: "c".into(), how: "x".into() },
        ];
        let j = hooks_json(&hs, &c);
        assert_eq!(j[0]["name"], "task run");
        assert_eq!(j[0]["kinds"], json!(["entry", "probe"]));
        assert_eq!(j[0]["shared"], true);
        assert_eq!(j[2]["in_catalog"], false);
    }

    #[test]
    fn map_paths() {
        assert_eq!(split_map_path("a/b/plan_map/dor/dor_a01/x.ebp", "plan_map"), Some(("dor".into(), "dor_a01".into())));
        assert_eq!(split_map_path("nope", "plan_map"), None);
    }
}
