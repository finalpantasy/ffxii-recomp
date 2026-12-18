// Mod rebase: check a mod's patch lines and whole files against the current archive, record base hashes in
// <mod>/base.txt, and carry over what still applies into a new version folder (or in place, with a backup).
//
// base.txt (tab separated, one record per line):
//   file <archive path> <sha256 of the archive file>
//   str  <archive path> <text key> <sha256 of the string's bytes>
//   fld  <archive path> <record key> <offset> <type> <hex bytes of the field>
use super::conflicts::parse_ini;
use crate::ops::Ctx;
use crate::textfmt;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let t = |d: &str| json!({"type": "string", "description": d});
    vec![
        ("mod_base_record", "Record what the archive holds under each file and patch line of a mod (hashes and original field values) in <mod>/base.txt. Run it while the mod still matches the game; mod_rebase uses it after a game update.", s(json!({"mod": t("mod id")}), &["mod"])),
        ("mod_rebase", "Check a mod against the current archive: text keys that vanished, =? and field ops whose original value changed, whole files whose base changed. Carries over what still applies into a new version folder (or in place with a backup), bumps the version, and reports kept / rebased / needs-attention.", s(json!({"mod": t("mod id"), "dry_run": json!({"type":"boolean","description":"report only, write nothing"}), "in_place": json!({"type":"boolean","description":"rewrite the mod itself after a backup copy (default: new folder <id>-v<version>)"})}), &["mod"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "mod_base_record" => base_record(ctx, a),
        "mod_rebase" => rebase(ctx, a),
        _ => return None,
    })
}

// ---- SHA-256 ----
pub fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut m = data.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 { m.push(0); }
    m.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for c in m.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 { w[i] = u32::from_be_bytes([c[4 * i], c[4 * i + 1], c[4 * i + 2], c[4 * i + 3]]); }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 { h[i] = h[i].wrapping_add(v[i]); }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

// ---- archive view (real or fake in tests) ----
pub trait Archive {
    fn hash(&mut self, path: &str) -> Option<String>;
    fn units(&mut self, path: &str) -> Option<BTreeMap<String, Vec<u8>>>;
}

struct Real<'a> { g: &'a mut crate::game::Game, cache: BTreeMap<String, Option<(String, BTreeMap<String, Vec<u8>>)>> }
impl Real<'_> {
    fn load(&mut self, p: &str) -> Option<&(String, BTreeMap<String, Vec<u8>>)> {
        if !self.cache.contains_key(p) {
            let v = self.g.read(p).ok().map(|d| (sha256(&d), textfmt::units(&d).unwrap_or_default().into_iter().collect()));
            self.cache.insert(p.to_string(), v);
        }
        self.cache[p].as_ref()
    }
}
impl Archive for Real<'_> {
    fn hash(&mut self, p: &str) -> Option<String> { self.load(p).map(|x| x.0.clone()) }
    fn units(&mut self, p: &str) -> Option<BTreeMap<String, Vec<u8>>> { self.load(p).map(|x| x.1.clone()) }
}

// ---- line parsing ----
#[derive(Debug, PartialEq)]
enum L {
    Text(String),                              // text key
    Field { rec: String, off: usize, ty: String, size: usize, op: String },
    Other,
}

fn ty_size(t: &str) -> Option<usize> { match t { "u8" | "i8" => Some(1), "u16" | "i16" => Some(2), "u32" | "i32" | "f32" => Some(4), _ => None } }

fn parse_line(l: &str) -> L {
    let t: Vec<&str> = l.split_whitespace().collect();
    if t.is_empty() { return L::Other; }
    let (pre, rest) = if t[0] == "p" && t.len() > 2 { (2, &t[2..]) } else { (0, &t[..]) };
    let _ = pre;
    let base = if t[0] == "p" && t.len() > 2 { 2 } else { 0 };
    match rest.first().copied() {
        Some("s") if rest.len() >= 2 && l.contains('=') => L::Text(t[..base + 2].join(" ")),
        Some("w") if rest.len() >= 3 && l.contains('=') => L::Text(t[..base + 3].join(" ")),
        Some("r") if rest.len() >= 6 => {
            let (Some(off), Some(sz)) = (num(rest[2]), ty_size(rest[3])) else { return L::Other };
            L::Field { rec: t[..base + 2].join(" "), off, ty: rest[3].to_string(), size: sz, op: rest[4].to_string() }
        }
        _ => L::Other,
    }
}

fn num(s: &str) -> Option<usize> {
    if let Some(h) = s.strip_prefix("0x") { usize::from_str_radix(h, 16).ok() } else { s.parse().ok() }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut st = vec![dir.to_path_buf()];
    while let Some(d) = st.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { st.push(p); } else { out.push(p); }
        }
    }
    out.sort();
    out
}

fn rel(base: &Path, p: &Path) -> String { p.strip_prefix(base).unwrap_or(p).to_string_lossy().replace('\\', "/") }

// ---- base.txt ----
#[derive(Default, Debug)]
pub struct Base { files: BTreeMap<String, String>, strs: BTreeMap<(String, String), String>, flds: BTreeMap<(String, String, usize, String), String> }

fn parse_base(t: &str) -> Base {
    let mut b = Base::default();
    for l in t.lines() {
        let p: Vec<&str> = l.split('\t').collect();
        match p.as_slice() {
            ["file", a, h] => { b.files.insert(a.to_string(), h.to_string()); }
            ["str", a, k, h] => { b.strs.insert((a.to_string(), k.to_string()), h.to_string()); }
            ["fld", a, k, o, ty, hx] => { if let Ok(o) = o.parse() { b.flds.insert((a.to_string(), k.to_string(), o, ty.to_string()), hx.to_string()); } }
            _ => {}
        }
    }
    b
}

fn record_text(dir: &Path, arch: &mut dyn Archive) -> (String, usize, Vec<String>) {
    let mut out = String::from("# base.txt: what the archive held when this mod was made (ffxii-mod mod_base_record)\n");
    let (mut n, mut warn) = (0, vec![]);
    for p in walk(&dir.join("files")) {
        let a = rel(&dir.join("files"), &p);
        match arch.hash(&a) { Some(h) => { out += &format!("file\t{a}\t{h}\n"); n += 1; } None => warn.push(format!("{a}: not in the archive (new file), no base")) }
    }
    for p in walk(&dir.join("patch")) {
        let r = rel(&dir.join("patch"), &p);
        let Some(a) = r.strip_suffix(".txt") else { continue };
        let Some(units) = arch.units(a) else { warn.push(format!("{a}: not in the archive")); continue };
        if let Some(h) = arch.hash(a) { out += &format!("file\t{a}\t{h}\n"); n += 1; }
        for l in std::fs::read_to_string(&p).unwrap_or_default().lines() {
            let l = l.trim();
            if l.starts_with('#') { continue; }
            match parse_line(l) {
                L::Text(k) => if let Some(u) = units.get(&k) { out += &format!("str\t{a}\t{k}\t{}\n", sha256(u)); n += 1; },
                L::Field { rec, off, ty, size, .. } => if let Some(u) = units.get(&rec) { if off + size <= u.len() { out += &format!("fld\t{a}\t{rec}\t{off}\t{ty}\t{}\n", hex(&u[off..off + size])); n += 1; } },
                L::Other => {}
            }
        }
    }
    (out, n, warn)
}

fn base_record(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let id = a["mod"].as_str().ok_or("mod: mod id")?;
    let mods = ctx.mods()?;
    let dir = mods.require(id)?;
    let g = ctx.game_mut()?;
    let mut arch = Real { g, cache: BTreeMap::new() };
    let (text, n, warn) = record_text(&dir, &mut arch);
    std::fs::write(dir.join("base.txt"), &text).map_err(|e| e.to_string())?;
    let back = std::fs::read_to_string(dir.join("base.txt")).map_err(|e| e.to_string())?;
    if back != text { return Err("base.txt read-back differs".into()); }
    Ok(json!({"mod": id, "records": n, "file": dir.join("base.txt").display().to_string(), "warnings": warn}))
}

// ---- analysis ----
#[derive(Default)]
struct Rep { kept: Vec<Value>, rebased: Vec<Value>, attention: Vec<Value> }

/// Returns the new text of each patch file (needs-attention lines commented out) plus the report.
fn analyze(dir: &Path, arch: &mut dyn Archive, base: Option<&Base>) -> (Rep, BTreeMap<String, String>, Vec<String>) {
    let mut rep = Rep::default();
    let mut texts = BTreeMap::new();
    let mut notes = vec![];
    if base.is_none() { notes.push("no base.txt: changes to a field or string value cannot be detected, only vanished keys and records; run mod_base_record on a matching game version first".to_string()); }
    for p in walk(&dir.join("files")) {
        let a = rel(&dir.join("files"), &p);
        let item = |why: &str| json!({"file": a, "line": "(whole file)", "why": why});
        match (arch.hash(&a), base.and_then(|b| b.files.get(&a))) {
            (None, _) => rep.kept.push(item("not in the archive: a new file, nothing to compare")),
            (Some(cur), Some(old)) if &cur != old => rep.attention.push(item("the archive's file changed since the mod was made; a whole copy cannot be merged automatically, redo it from the new file or convert it to patch lines")),
            (Some(_), Some(_)) => rep.kept.push(item("archive file unchanged")),
            (Some(_), None) => rep.kept.push(item("no recorded base; unchecked")),
        }
    }
    for p in walk(&dir.join("patch")) {
        let r = rel(&dir.join("patch"), &p);
        let Some(a) = r.strip_suffix(".txt").map(String::from) else { continue };
        let src = std::fs::read_to_string(&p).unwrap_or_default();
        let units = arch.units(&a);
        let mut out = String::new();
        for l in src.lines() {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') { out += l; out += "\n"; continue; }
            let item = |why: &str| json!({"file": a, "line": t, "why": why});
            let verdict: (u8, String) = match (parse_line(t), &units) {
                (L::Other, _) => (0, "not checked (add/remove/event line)".into()),
                (_, None) => (2, "the file is no longer in the archive".into()),
                (L::Text(k), Some(u)) => match u.get(&k) {
                    None => (2, format!("text key '{k}' no longer exists")),
                    Some(raw) => match base.and_then(|b| b.strs.get(&(a.clone(), k.clone()))) {
                        Some(h) if *h != sha256(raw) => (1, "the game's own string changed; your text is kept as written".into()),
                        _ => (0, "ok".into()),
                    },
                },
                (L::Field { rec, off, ty, size, op }, Some(u)) => match u.get(&rec) {
                    None => (2, format!("record '{rec}' no longer exists")),
                    Some(raw) if off + size > raw.len() => (2, format!("offset {off} is past the end of the record ({} bytes)", raw.len())),
                    Some(raw) => match base.and_then(|b| b.flds.get(&(a.clone(), rec.clone(), off, ty.clone()))) {
                        Some(old) if *old != hex(&raw[off..off + size]) => {
                            if op == "=?" { (2, format!("set-if-original: the original was {old}, now {}", hex(&raw[off..off + size]))) }
                            else if op == "=" { (1, format!("sets the field as before; the game's value changed {old} -> {}", hex(&raw[off..off + size]))) }
                            else { (1, format!("{op} now applies to a new base value ({old} -> {})", hex(&raw[off..off + size]))) }
                        }
                        _ => (0, "ok".into()),
                    },
                },
            };
            match verdict {
                (0, w) => { rep.kept.push(item(&w)); out += l; out += "\n"; }
                (1, w) => { rep.rebased.push(item(&w)); out += l; out += "\n"; }
                (_, w) => { rep.attention.push(item(&w)); out += &format!("# NEEDS ATTENTION ({w}): {t}\n"); }
            }
        }
        texts.insert(r, out);
    }
    (rep, texts, notes)
}

pub fn bump(v: &str) -> String {
    let mut p: Vec<String> = v.split('.').map(String::from).collect();
    if p.is_empty() || p.iter().any(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_digit())) { return format!("{v}.1"); }
    let l = p.len() - 1;
    p[l] = (p[l].parse::<u64>().unwrap_or(0) + 1).to_string();
    p.join(".")
}

fn set_ini(ini: &str, key: &str, val: &str) -> String {
    let mut done = false; let mut seen = false;
    let mut out: Vec<String> = ini.lines().map(|l| {
        let k = l.split('=').next().unwrap_or("").trim();
        if l.contains('=') && k == key && !l.trim_start().starts_with('#') { done = true; if seen { String::new() } else { seen = true; format!("{key} = {val}") } } else { l.to_string() }
    }).collect::<Vec<String>>().into_iter().filter(|l| !l.is_empty() || true).collect();
    if !done { out.push(format!("{key} = {val}")); }
    out.join("\n") + "\n"
}

fn copy_dir(from: &Path, to: &Path) -> Result<usize, String> {
    let mut n = 0;
    for p in walk(from) {
        let r = p.strip_prefix(from).map_err(|e| e.to_string())?;
        let t = to.join(r);
        if let Some(d) = t.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
        std::fs::copy(&p, &t).map_err(|e| format!("{}: {e}", p.display()))?;
        n += 1;
    }
    Ok(n)
}

/// Core of mod_rebase, with the archive passed in. Returns the report.
fn run(root: &Path, id: &str, arch: &mut dyn Archive, dry: bool, in_place: bool) -> Result<Value, String> {
    if !crate::modfs::valid_id(id) { return Err(format!("bad mod id '{id}'")); }
    let dir = root.join(id);
    let ini_path = dir.join("mod.ini");
    let ini_text = std::fs::read_to_string(&ini_path).map_err(|e| format!("{}: {e}", ini_path.display()))?;
    let m = parse_ini(&ini_text, &dir);
    let base = std::fs::read_to_string(dir.join("base.txt")).ok().map(|t| parse_base(&t));
    let (rep, texts, notes) = analyze(&dir, arch, base.as_ref());
    let old_v = if m.version.is_empty() { "1.0".to_string() } else { m.version.clone() };
    let new_v = bump(&old_v);
    let mut out = json!({"mod": id, "old_version": old_v, "new_version": new_v, "kept": rep.kept.len(), "rebased": rep.rebased.len(), "needs_attention": rep.attention.len(),
        "rebased_items": rep.rebased, "attention_items": rep.attention, "notes": notes, "dry_run": dry});
    if dry { out["written"] = Value::Null; return Ok(out); }
    let target: PathBuf;
    if in_place {
        let mut b = root.join("_backups").join(format!("{id}-v{old_v}"));
        let mut k = 1;
        while b.exists() { b = root.join("_backups").join(format!("{id}-v{old_v}-{k}")); k += 1; }
        copy_dir(&dir, &b)?;
        out["backup"] = json!(b.display().to_string());
        target = dir.clone();
    } else {
        let nid = format!("{id}-v{}", new_v.replace('.', "_"));
        if !crate::modfs::valid_id(&nid) { return Err(format!("new id '{nid}' is not valid")); }
        target = root.join(&nid);
        if target.exists() { return Err(format!("{} already exists; rebase with in_place or remove it", target.display())); }
        copy_dir(&dir, &target)?;
        let t = set_ini(&set_ini(&ini_text, "id", &nid), "version", &new_v);
        std::fs::write(target.join("mod.ini"), t).map_err(|e| e.to_string())?;
        out["new_mod"] = json!(nid);
    }
    if in_place { std::fs::write(target.join("mod.ini"), set_ini(&ini_text, "version", &new_v)).map_err(|e| e.to_string())?; }
    for (r, t) in &texts {
        let f = target.join("patch").join(r);
        std::fs::write(&f, t).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    // new base against the current archive
    let (bt, _, _) = record_text(&target, arch);
    std::fs::write(target.join("base.txt"), bt).map_err(|e| e.to_string())?;
    // verify: every patch file reads back, and the new ini holds the new version
    for (r, t) in &texts {
        let back = std::fs::read_to_string(target.join("patch").join(r)).map_err(|e| e.to_string())?;
        if &back != t { return Err(format!("read-back of {r} differs")); }
    }
    let v = parse_ini(&std::fs::read_to_string(target.join("mod.ini")).map_err(|e| e.to_string())?, &target);
    if v.version != new_v { return Err("mod.ini version read-back differs".into()); }
    out["written"] = json!(target.display().to_string());
    Ok(out)
}

fn rebase(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let id = a["mod"].as_str().ok_or("mod: mod id")?.to_string();
    let root = ctx.mods()?.root.clone();
    let g = ctx.game_mut()?;
    let mut arch = Real { g, cache: BTreeMap::new() };
    run(&root, &id, &mut arch, a["dry_run"].as_bool().unwrap_or(false), a["in_place"].as_bool().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::super::conflicts::tests::{mkmod, tmp};
    use super::*;

    struct Fake(BTreeMap<String, (String, BTreeMap<String, Vec<u8>>)>);
    impl Archive for Fake {
        fn hash(&mut self, p: &str) -> Option<String> { self.0.get(p).map(|x| x.0.clone()) }
        fn units(&mut self, p: &str) -> Option<BTreeMap<String, Vec<u8>>> { self.0.get(p).map(|x| x.1.clone()) }
    }
    const A: &str = "ps2data/image/ff12/test_battle/us/binaryfile/battle_pack.bin";
    fn fake(h: &str, rec1: &[u8], strs: &[(&str, &str)]) -> Fake {
        let mut u: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        u.insert("p 13 r 1".into(), rec1.to_vec());
        for (k, v) in strs { u.insert(k.to_string(), v.as_bytes().to_vec()); }
        let mut m = BTreeMap::new();
        m.insert(A.to_string(), (h.to_string(), u));
        Fake(m)
    }
    fn rec(v: u8) -> Vec<u8> { let mut r = vec![0u8; 52]; r[0x1A] = v; r }
    const PATCH: &str = "s 1 = Hi\np 4 s 7 = Sword\np 13 r 1 0x1A u8 =? 9\np 13 r 1 0x1A u8 *= 2\np 13 r 2 0x1A u8 = 5\nadd something\n";

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256(&vec![b'a'; 1000]), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
    }

    #[test]
    fn mod_base_record_writes_and_parses_base_txt() {
        let r = tmp("rbr");
        mkmod(&r, "m", "", &[(A, PATCH)], &[]);
        let mut f = fake("h1", &rec(3), &[("s 1", "x"), ("p 4 s 7", "y")]);
        let (t, n, warn) = record_text(&r.join("m"), &mut f);
        assert_eq!(n, 5); // file, two strings, one field (the =? and *= lines share it; r 2 is absent)
        let b = parse_base(&t);
        assert_eq!(b.files[A], "h1");
        assert_eq!(b.flds.values().next().unwrap(), "03");
        assert!(warn.is_empty());
        assert!(base_record(&mut Ctx::new(Some("Z:/none.vbf"), Some(r.to_str().unwrap())), &json!({})).is_err());
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn mod_rebase_unchanged_archive_keeps_everything() {
        let r = tmp("rbk");
        mkmod(&r, "m", "version = 1.0", &[(A, PATCH)], &[]);
        let mut f = fake("h1", &rec(3), &[("s 1", "x"), ("p 4 s 7", "y")]);
        let (t, _, _) = record_text(&r.join("m"), &mut f);
        std::fs::write(r.join("m/base.txt"), t).unwrap();
        let o = run(&r, "m", &mut f, true, false).unwrap();
        assert_eq!((o["rebased"].as_u64(), o["needs_attention"].as_u64()), (Some(0), Some(1))); // only r 2 is gone
        assert_eq!(o["attention_items"][0]["line"], "p 13 r 2 0x1A u8 = 5");
        assert!(o["written"].is_null());
        assert!(!r.join("m-v1_1").exists());
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn mod_rebase_classifies_changes_and_writes_a_new_version_folder() {
        let r = tmp("rbn");
        mkmod(&r, "m", "version = 1.0", &[(A, PATCH)], &[]);
        let mut old = fake("h1", &rec(3), &[("s 1", "x"), ("p 4 s 7", "y")]);
        let (t, _, _) = record_text(&r.join("m"), &mut old);
        std::fs::write(r.join("m/base.txt"), t).unwrap();
        // new game: field changed 3 -> 4, string s 1 changed, key p 4 s 7 gone
        let mut new = fake("h2", &rec(4), &[("s 1", "changed")]);
        let o = run(&r, "m", &mut new, false, false).unwrap();
        assert_eq!(o["new_version"], "1.1");
        assert_eq!(o["new_mod"], "m-v1_1");
        let att: Vec<String> = o["attention_items"].as_array().unwrap().iter().map(|x| x["line"].as_str().unwrap().to_string()).collect();
        assert!(att.contains(&"p 4 s 7 = Sword".to_string()) && att.contains(&"p 13 r 1 0x1A u8 =? 9".to_string()) && att.contains(&"p 13 r 2 0x1A u8 = 5".to_string()));
        assert_eq!(o["rebased"], 2); // s 1 and the *= line
        let nd = r.join("m-v1_1");
        let ini = std::fs::read_to_string(nd.join("mod.ini")).unwrap();
        assert!(ini.contains("id = m-v1_1") && ini.contains("version = 1.1"));
        let p = std::fs::read_to_string(nd.join("patch").join(format!("{A}.txt"))).unwrap();
        assert!(p.contains("# NEEDS ATTENTION") && p.starts_with("s 1 = Hi\n"));
        assert!(std::fs::read_to_string(nd.join("base.txt")).unwrap().contains("h2"));
        // original untouched
        assert!(std::fs::read_to_string(r.join("m").join("patch").join(format!("{A}.txt"))).unwrap().starts_with("s 1 = Hi"));
        assert!(run(&r, "m", &mut new, false, false).is_err(), "second run must not overwrite");
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn mod_rebase_whole_file_base_change_and_in_place_backup() {
        let r = tmp("rbw");
        mkmod(&r, "w", "version = 2", &[], &[(A, b"bytes")]);
        let mut old = fake("h1", &rec(3), &[]);
        let (t, _, _) = record_text(&r.join("w"), &mut old);
        std::fs::write(r.join("w/base.txt"), t).unwrap();
        let mut new = fake("h2", &rec(3), &[]);
        let o = run(&r, "w", &mut new, false, true).unwrap();
        assert_eq!(o["needs_attention"], 1);
        assert_eq!(o["new_version"], "3");
        let b = o["backup"].as_str().unwrap();
        assert!(Path::new(b).join("mod.ini").exists());
        assert!(std::fs::read_to_string(r.join("w/mod.ini")).unwrap().contains("version = 3"));
        assert_eq!(bump("1.2.9"), "1.2.10");
        assert_eq!(bump("beta"), "beta.1");
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn mod_rebase_without_base_txt_says_so() {
        let r = tmp("rbz");
        mkmod(&r, "m", "", &[(A, "s 1 = Hi\n")], &[]);
        let mut f = fake("h1", &rec(3), &[("s 1", "x")]);
        let o = run(&r, "m", &mut f, true, false).unwrap();
        assert!(o["notes"][0].as_str().unwrap().contains("no base.txt"));
        assert_eq!(o["needs_attention"], 0);
        let _ = std::fs::remove_dir_all(r);
    }
}
