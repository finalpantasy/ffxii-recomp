//! Sound bank tool: list sead banks (`.sab`, `.mab`, `.seb`, `.snd`), find the audio streams
//! inside them, export streams and replace an Ogg Vorbis stream in a mod.
//!
//! What is decoded: the container magic, the declared file size at 0x0C and the bank name at
//! 0x10 of sabf/mabf files; streams are found by scanning for Ogg pages ("OggS", walked page
//! by page per serial number) and HCA headers ("HCA\0" with the high bits masked). The sead
//! material table (codec, rate, loop points) is not parsed, so loop points and the declared
//! stream size are left unchanged by a replace.
//! What can be written: an Ogg Vorbis stream replaced by another Ogg stream of the same channel
//! count and sample rate that is no larger, padded with zeros to the old size, and an HCA stream
//! by a prepared HCA file of the same channels, rate and cipher type. No audio is
//! decoded or encoded here (no Vorbis or HCA codec, no WAV output); HCA is exported raw only.
use super::textures::{arg_s, arg_u, name_match, schema, snapshot, write_atomic};
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct Stream {
    pub codec: &'static str,
    pub offset: usize,
    pub size: usize,
    pub channels: u8,
    pub rate: u32,
}

fn is_bank(n: &str) -> bool {
    n.starts_with("ps2data/sound/") && (n.ends_with(".sab") || n.ends_with(".mab") || n.ends_with(".seb")) || n.ends_with(".snd")
}

/// Length of the Ogg logical stream starting with the BOS page at `o`, or None.
pub fn ogg_len(d: &[u8], o: usize) -> Option<usize> {
    let serial = d.get(o + 14..o + 18)?;
    let mut p = o;
    loop {
        if d.get(p..p + 4)? != b"OggS" || d.get(p + 14..p + 18)? != serial {
            return if p > o { Some(p - o) } else { None };
        }
        let ns = *d.get(p + 26)? as usize;
        let segs = d.get(p + 27..p + 27 + ns)?;
        let body: usize = segs.iter().map(|&b| b as usize).sum();
        let eos = d[p + 5] & 4 != 0;
        p += 27 + ns + body;
        if p > d.len() {
            return None;
        }
        if eos {
            return Some(p - o);
        }
    }
}

fn is_hca(d: &[u8], o: usize) -> bool {
    d.get(o..o + 4).map_or(false, |b| b[0] & 0x7f == b'H' && b[1] & 0x7f == b'C' && b[2] & 0x7f == b'A' && b[3] == 0)
}

/// All Ogg and HCA streams in a bank, in file order.
pub fn streams(d: &[u8]) -> Vec<Stream> {
    let mut v: Vec<Stream> = Vec::new();
    let mut o = 0;
    while o + 4 <= d.len() {
        if &d[o..o + 4] == b"OggS" && d.get(o + 5).map_or(false, |b| b & 2 != 0) {
            if let Some(n) = ogg_len(d, o) {
                // Vorbis id header: 0x01 "vorbis" version(4) channels(1) rate(4), after the 27+segs page header.
                let ns = d[o + 26] as usize;
                let h = o + 27 + ns;
                let (ch, rate) = if d.get(h..h + 7) == Some(b"\x01vorbis") {
                    (d[h + 11], u32::from_le_bytes([d[h + 12], d[h + 13], d[h + 14], d[h + 15]]))
                } else {
                    (0, 0)
                };
                v.push(Stream { codec: "ogg", offset: o, size: n, channels: ch, rate });
                o += n;
                continue;
            }
        }
        if is_hca(d, o) && d.get(o + 8..o + 12).map_or(false, |b| b[0] & 0x7f == b'f' && b[1] & 0x7f == b'm' && b[2] & 0x7f == b't') {
            let ch = d[o + 12];
            let rate = u32::from_be_bytes([0, d[o + 13], d[o + 14], d[o + 15]]);
            v.push(Stream { codec: "hca", offset: o, size: 0, channels: ch, rate });
        }
        o += 1;
    }
    // HCA size from its header (header size + blocks * block size), capped by the next stream.
    for i in 0..v.len() {
        if v[i].size == 0 {
            let end = v.get(i + 1).map_or(d.len(), |n| n.offset);
            v[i].size = hca_len(&d[v[i].offset..end]).unwrap_or(end - v[i].offset);
        }
    }
    v
}

fn tag(d: &[u8], o: usize, t: &[u8; 4]) -> bool {
    d.get(o..o + 4).map_or(false, |b| b.iter().zip(t).all(|(x, y)| x & 0x7f == *y))
}

/// HCA stream length: big-endian header size at +6, block count at fmt+8, block size in comp/dec.
pub fn hca_len(d: &[u8]) -> Option<usize> {
    if !is_hca(d, 0) || !tag(d, 8, b"fmt\0") {
        return None;
    }
    let hsize = u16::from_be_bytes([*d.get(6)?, *d.get(7)?]) as usize;
    let blocks = u32::from_be_bytes(d.get(0x10..0x14)?.try_into().ok()?) as usize;
    let o = 0x18;
    let bsize = if tag(d, o, b"comp") || tag(d, o, b"dec\0") { u16::from_be_bytes([*d.get(o + 4)?, *d.get(o + 5)?]) as usize } else { return None };
    let n = hsize + blocks * bsize;
    (n <= d.len() && bsize > 0).then_some(n)
}

/// HCA cipher type from the `ciph` chunk (0 none, 1 static key, 56 keyed), if present.
pub fn hca_cipher(d: &[u8]) -> Option<u16> {
    let hsize = u16::from_be_bytes([*d.get(6)?, *d.get(7)?]) as usize;
    (8..hsize.min(d.len()).saturating_sub(6)).find(|&o| tag(d, o, b"ciph")).map(|o| u16::from_be_bytes([d[o + 4], d[o + 5]]))
}

fn header(d: &[u8]) -> Value {
    let magic = String::from_utf8_lossy(&d[..d.len().min(4)]).into_owned();
    let mut h = json!({"magic": magic, "bytes": d.len()});
    if d.len() >= 0x20 && (&d[0..4] == b"sabf" || &d[0..4] == b"mabf") {
        let name = &d[0x10..0x20];
        let e = name.iter().position(|&b| b == 0).unwrap_or(16);
        h["declared_size"] = json!(u32::from_le_bytes([d[12], d[13], d[14], d[15]]));
        h["name"] = json!(String::from_utf8_lossy(&name[..e]));
    }
    h
}

fn sv(i: usize, s: &Stream) -> Value {
    json!({"entry": i, "codec": s.codec, "offset": s.offset, "size": s.size, "channels": s.channels, "rate": s.rate})
}

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("sound_list", "List sound banks (.sab/.mab/.seb/.snd) in the archive.", schema(json!({"find": {"type": "string"}, "limit": {"type": "integer"}, "offset": {"type": "integer"}}), &[])),
        ("sound_entries", "Show a bank's header and its Ogg Vorbis and HCA streams (offset, size, channels, rate).", schema(json!({"file": {"type": "string"}}), &["file"])),
        ("sound_export", "Export one stream: Ogg as a playable .ogg (page-checked), HCA as the raw .hca region. No WAV decode.", schema(json!({"file": {"type": "string"}, "entry": {"type": "integer"}, "out": {"type": "string"}}), &["file", "entry"])),
        ("sound_replace", "Replace an Ogg or HCA stream with a file of the same codec, channels, rate (and HCA cipher) that is no larger (zero padded), or the whole bank with a file of the same magic; writes <mod>/files/<path>.", schema(json!({"mod": {"type": "string"}, "file": {"type": "string"}, "entry": {"type": "integer"}, "input": {"type": "string"}, "whole": {"type": "boolean"}}), &["mod", "file", "input"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "sound_list" => sound_list(ctx, a),
        "sound_entries" => entries(ctx, a),
        "sound_export" => export(ctx, a),
        "sound_replace" => replace(ctx, a),
        _ => return None,
    })
}

fn sound_list(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let find = arg_s(a, "find");
    let names: Vec<String> = ctx.game()?.vbf.names().into_iter().filter(|n| is_bank(n) && find.as_ref().map_or(true, |f| name_match(f, n))).collect();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for n in &names {
        *kinds.entry(n.rsplit('.').next().unwrap_or("").to_string()).or_insert(0) += 1;
    }
    let (off, lim) = (arg_u(a, "offset", 0), arg_u(a, "limit", 100));
    Ok(json!({"total": names.len(), "by_ext": kinds, "files": names.into_iter().skip(off).take(lim).collect::<Vec<_>>()}))
}

fn load(ctx: &mut Ctx, a: &Value) -> Result<(String, Vec<u8>, Vec<Stream>), String> {
    let f = arg_s(a, "file").ok_or("file is required")?.to_lowercase();
    let d = ctx.game()?.read(&f)?;
    let s = streams(&d);
    Ok((f, d, s))
}

fn entries(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (f, d, s) = load(ctx, a)?;
    Ok(json!({"file": f, "header": header(&d), "streams": s.iter().enumerate().map(|(i, x)| sv(i, x)).collect::<Vec<_>>()}))
}

fn pick<'a>(s: &'a [Stream], a: &Value) -> Result<(usize, &'a Stream), String> {
    let i = a.get("entry").and_then(Value::as_u64).ok_or("entry is required")? as usize;
    s.get(i).map(|x| (i, x)).ok_or_else(|| format!("entry {i} out of range (0..{})", s.len()))
}

fn export(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (f, d, s) = load(ctx, a)?;
    let (i, st) = pick(&s, a)?;
    let bytes = &d[st.offset..st.offset + st.size];
    if (st.codec == "ogg" && ogg_len(bytes, 0) != Some(bytes.len())) || (st.codec == "hca" && hca_len(bytes) != Some(bytes.len())) {
        return Err("exported stream does not re-parse to its own length".into());
    }
    let out = match arg_s(a, "out") {
        Some(o) => std::path::PathBuf::from(o),
        None => super::textures::studio_dir(ctx, "sound")?.join(format!("{}_{i}.{}", f.rsplit('/').next().unwrap_or("bank"), st.codec)),
    };
    write_atomic(&out, bytes)?;
    Ok(json!({"file": f, "stream": sv(i, st), "out": out.display().to_string(), "decoded": false}))
}

fn replace(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let id = arg_s(a, "mod").ok_or("mod is required")?;
    let (f, d, s) = load(ctx, a)?;
    let input = arg_s(a, "input").ok_or("input is required")?;
    let new = std::fs::read(&input).map_err(|e| format!("{input}: {e}"))?;
    let whole = a.get("whole").and_then(Value::as_bool).unwrap_or(false);
    let (out, detail) = if whole {
        if new.get(..4) != d.get(..4) {
            return Err("whole-file replace needs the same container magic".into());
        }
        (new.clone(), json!({"whole": true, "old_streams": s.len(), "new_streams": streams(&new).len()}))
    } else {
        let (i, st) = pick(&s, a)?;
        let ns = streams(&new);
        let n = ns.first().filter(|n| n.codec == st.codec && n.offset == 0 && n.size == new.len()).ok_or_else(|| format!("input is not a single {} stream (the codec must match the slot)", st.codec))?;
        if st.codec == "hca" && hca_cipher(&new) != hca_cipher(&d[st.offset..]) {
            return Err(format!("input HCA cipher {:?} differs from the slot's {:?}", hca_cipher(&new), hca_cipher(&d[st.offset..])));
        }
        if (n.channels, n.rate) != (st.channels, st.rate) {
            return Err(format!("input is {} ch {} Hz; slot is {} ch {} Hz", n.channels, n.rate, st.channels, st.rate));
        }
        if new.len() > st.size {
            return Err(format!("input is {} bytes; slot holds {} (banks are not resized)", new.len(), st.size));
        }
        let mut out = d.clone();
        out[st.offset..st.offset + new.len()].copy_from_slice(&new);
        out[st.offset + new.len()..st.offset + st.size].fill(0);
        let back = streams(&out);
        if back.len() != s.len() || back[i].size != new.len() || back[i].offset != st.offset {
            return Err("rebuilt bank does not re-parse to the same stream list".into());
        }
        (out, json!({"entry": i, "old_size": st.size, "new_size": new.len(), "padding": st.size - new.len()}))
    };
    let mods = ctx.mods()?;
    mods.ensure(&id, None, Some("cosmetic"), None)?;
    let snap = snapshot(ctx, &id)?;
    let p = mods.write_game_file(&id, &f, &out)?;
    if std::fs::read(&p).map_err(|e| e.to_string())? != out {
        return Err(format!("{} did not read back", p.display()));
    }
    Ok(json!({"mod": id, "file": f, "path": p.display().to_string(), "replace": detail, "snapshot": snap,
        "unchanged": "sead material fields (declared stream size, loop points) are not updated"}))
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::tools::textures::t::ctx_with_mods;

    fn first_hca(ctx: &mut Ctx) -> Option<(String, Vec<Stream>)> {
        let l = sound_list(ctx, &json!({"find": "*.win.sab", "limit": 200})).unwrap();
        for f in l["files"].as_array().unwrap() {
            let f = f.as_str().unwrap().to_string();
            let d = ctx.game().unwrap().read(&f).unwrap();
            let s = streams(&d);
            if s.iter().any(|x| x.codec == "hca" && hca_len(&d[x.offset..x.offset + x.size]) == Some(x.size)) {
                return Some((f, s));
            }
        }
        None
    }

    #[test]
    fn op_sound_list_entries() {
        let Some((mut ctx, dir)) = ctx_with_mods("snd1") else { return };
        let l = sound_list(&mut ctx, &json!({"limit": 5})).unwrap();
        assert!(l["total"].as_u64().unwrap() > 1000, "{l}");
        let (f, _) = first_hca(&mut ctx).expect("no HCA stream in the first 200 .win.sab banks");
        let e = entries(&mut ctx, &json!({"file": f})).unwrap();
        eprintln!("ENTRIES {}", e);
        assert!(e["streams"][0]["rate"].as_u64().unwrap() > 0, "{e}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn op_sound_export_replace() {
        let Some((mut ctx, dir)) = ctx_with_mods("snd2") else { return };
        let (f, s) = first_hca(&mut ctx).unwrap();
        let i = s.iter().position(|x| x.codec == "hca").unwrap();
        let out = dir.join("x.hca");
        export(&mut ctx, &json!({"file": f, "entry": i, "out": out.display().to_string()})).unwrap();
        let o = std::fs::read(&out).unwrap();
        assert_eq!(hca_len(&o), Some(o.len()));
        // Same stream back in: identical bank, then a too-large input must fail.
        let r = replace(&mut ctx, &json!({"mod": "sndtest", "file": f, "entry": i, "input": out.display().to_string()})).unwrap();
        let p = r["path"].as_str().unwrap();
        assert_eq!(std::fs::read(p).unwrap(), ctx.game().unwrap().read(&f).unwrap());
        let mut big = o.clone();
        big.extend_from_slice(&o);
        let bp = dir.join("big.hca");
        std::fs::write(&bp, &big).unwrap();
        assert!(replace(&mut ctx, &json!({"mod": "sndtest", "file": f, "entry": i, "input": bp.display().to_string()})).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
