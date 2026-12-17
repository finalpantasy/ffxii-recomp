//! Container steps: turn a save file into the plain data block.
use flate2::read::{GzDecoder, ZlibDecoder};
use md5::{Digest, Md5};
use serde_json::Value;
use std::io::Read;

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

pub fn rc4(key: &[u8], data: &mut [u8]) {
    let mut s: Vec<u8> = (0..=255).collect();
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    for b in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(s[i as usize]);
        s.swap(i as usize, j as usize);
        *b ^= s[s[i as usize].wrapping_add(s[j as usize]) as usize];
    }
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if s.len() % 2 != 0 {
        return Err("hex key has an odd length".into());
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string())).collect()
}

/// Key spec: `{"hex": ".."}` raw key, `{"md5_text": ".."}`, or
/// `{"md5_rotating": {"text": "..", "len": 31, "rotation_at": 8}}` (`len` bytes of the text
/// repeated, starting at the u32 found at `rotation_at` of the original file).
fn key_bytes(spec: &Value, file: &[u8]) -> Result<Vec<u8>, String> {
    if let Some(h) = spec["hex"].as_str() {
        return unhex(h);
    }
    if let Some(t) = spec["md5_text"].as_str() {
        return Ok(Md5::digest(t.as_bytes()).to_vec());
    }
    let r = &spec["md5_rotating"];
    if let Some(text) = r["text"].as_str() {
        let t = text.as_bytes();
        let len = num(&r["len"]).unwrap_or(t.len() as u64) as usize;
        let at = num(&r["rotation_at"]).ok_or("md5_rotating needs rotation_at")? as usize;
        let rot = file.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or("file too short for the rotation")? as usize;
        if t.is_empty() {
            return Err("md5_rotating text is empty".into());
        }
        let buf: Vec<u8> = (0..len).map(|i| t[(i + rot) % t.len()]).collect();
        return Ok(Md5::digest(&buf).to_vec());
    }
    Err("unknown key spec (use hex, md5_text or md5_rotating)".into())
}

/// Apply the steps in order. Steps: `magic` (`text`, checked at `at`, default 0), `strip`
/// (`bytes` from the front), `rc4` (`key`), `xor` (`byte`), `zlib`, `gzip`, `expect_len`
/// (`bytes`, checks the current length), `take` (`offset`, `len`).
pub fn decode(steps: &[Value], file: &[u8]) -> Result<Vec<u8>, String> {
    let mut d = file.to_vec();
    for (i, s) in steps.iter().enumerate() {
        let op = s["op"].as_str().unwrap_or("");
        let ctx = |e: String| format!("container step {i} ({op}): {e}");
        match op {
            "magic" => {
                let t = s["text"].as_str().ok_or_else(|| ctx("needs text".into()))?.as_bytes();
                let at = num(&s["at"]).unwrap_or(0) as usize;
                if d.get(at..at + t.len()) != Some(t) {
                    return Err(ctx(format!("magic {:?} not found at {at:#x}", String::from_utf8_lossy(t))));
                }
            }
            "strip" => {
                let n = num(&s["bytes"]).ok_or_else(|| ctx("needs bytes".into()))? as usize;
                if n > d.len() {
                    return Err(ctx("file shorter than strip".into()));
                }
                d.drain(..n);
            }
            "take" => {
                let (o, l) = (num(&s["offset"]).unwrap_or(0) as usize, num(&s["len"]).ok_or_else(|| ctx("needs len".into()))? as usize);
                d = d.get(o..o + l).ok_or_else(|| ctx("out of range".into()))?.to_vec();
            }
            "rc4" => {
                let k = key_bytes(&s["key"], file).map_err(ctx)?;
                if k.is_empty() {
                    return Err(ctx("empty key".into()));
                }
                rc4(&k, &mut d);
            }
            "xor" => {
                let b = num(&s["byte"]).ok_or_else(|| ctx("needs byte".into()))? as u8;
                d.iter_mut().for_each(|x| *x ^= b);
            }
            "zlib" | "gzip" => {
                let mut out = Vec::new();
                let r = if op == "zlib" { ZlibDecoder::new(&d[..]).read_to_end(&mut out) } else { GzDecoder::new(&d[..]).read_to_end(&mut out) };
                r.map_err(|e| ctx(format!("{e} (wrong key or not compressed?)")))?;
                d = out;
            }
            "expect_len" => {
                let n = num(&s["bytes"]).ok_or_else(|| ctx("needs bytes".into()))? as usize;
                if d.len() != n {
                    return Err(ctx(format!("length is {} but the layout says {n}", d.len())));
                }
            }
            other => return Err(format!("container step {i}: unknown op {other:?}")),
        }
    }
    Ok(d)
}
