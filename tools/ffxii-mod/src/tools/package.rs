// Mod packager: checks mod.ini and the folder, writes readme.txt, and zips the mod to <out>/<id>-<version>.zip with a
// small hand-written zip writer (stored header fields + flate2 deflate). Refuses whole game files unless told to.
use super::conflicts::{parse_ini, ModIni};
use crate::ops::Ctx;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let t = |d: &str| json!({"type": "string", "description": d});
    vec![
        ("mod_package_check", "Check a mod for release: mod.ini keys, version format, declared native/scripts/wasm files exist, no absolute paths or files outside the mod, and whole game files. Lists problems only.", s(json!({"mod": t("mod id")}), &["mod"])),
        ("mod_package", "Validate a mod, write readme.txt, and zip it to <out>/<id>-<version>.zip. Refuses mods with whole game files (files/) unless allow_files is true and acknowledge is set; patch-only mods always pass.", s(json!({"mod": t("mod id"), "out": t("output folder (default <mods>/_packages)"), "allow_files": json!({"type":"boolean","description":"allow whole game files in the package"}), "acknowledge": t("any text confirming you read the copyright warning")}), &["mod"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "mod_package_check" => (|| { let (m, _) = target(ctx, a)?; Ok(check(&m)) })(),
        "mod_package" => package(ctx, a),
        _ => return None,
    })
}

const WARNING: &str = "Whole archive files (files/ in a mod) are copyrighted game data. Do not publish them: Nexus and most sites reject them. Prefer patch lines (patch/*.txt), which carry only your changes. Pass allow_files=true and acknowledge=<text> only for private sharing.";

fn target(ctx: &mut Ctx, a: &Value) -> Result<(ModIni, PathBuf), String> {
    let id = a["mod"].as_str().ok_or("mod: mod id")?;
    let mods = ctx.mods()?;
    let d = mods.require(id)?;
    let t = std::fs::read_to_string(d.join("mod.ini")).map_err(|e| e.to_string())?;
    Ok((parse_ini(&t, &d), mods.root.clone()))
}

fn rel_ok(p: &str) -> Option<String> {
    let q = p.replace('\\', "/");
    if q.is_empty() { return Some("empty path".into()); }
    if q.starts_with('/') || q.as_bytes().get(1) == Some(&b':') { return Some(format!("'{p}' is an absolute path")); }
    if q.split('/').any(|s| s == "..") { return Some(format!("'{p}' leaves the mod folder")); }
    None
}

pub fn version_ok(v: &str) -> bool {
    !v.is_empty() && v.split('.').all(|p| !p.is_empty() && p.len() < 10 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn files_under(dir: &Path) -> Vec<String> {
    fn walk(d: &Path, base: &Path, out: &mut Vec<String>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, base, out); } else if let Ok(r) = p.strip_prefix(base) { out.push(r.to_string_lossy().replace('\\', "/")); }
            }
        }
    }
    let mut v = vec![];
    walk(dir, dir, &mut v);
    v.sort();
    v
}

pub fn check(m: &ModIni) -> Value {
    let mut errors: Vec<String> = vec![];
    let mut warnings: Vec<String> = vec![];
    for k in ["id", "name", "version"] {
        if m.get(k).map_or(true, |v| v.is_empty()) { errors.push(format!("mod.ini: missing required key '{k}'")); }
    }
    if let Some(id) = m.get("id") {
        if !crate::modfs::valid_id(id) { errors.push(format!("mod.ini: id '{id}' must use letters, digits, '-', '_' and '.'")); }
        if m.dir.file_name().map(|f| f.to_string_lossy() != id).unwrap_or(false) { warnings.push(format!("folder name differs from id '{id}'")); }
    }
    if let Some(v) = m.get("version") { if !v.is_empty() && !version_ok(v) { errors.push(format!("mod.ini: version '{v}' must be numbers separated by dots, like 1.2.0")); } }
    if m.get("description").map_or(true, |d| d.is_empty()) { warnings.push("mod.ini: no description (readme.txt will be thin)".into()); }
    if let Some(k) = m.get("kind") { if !["cosmetic", "qol", "gameplay", "content"].contains(&k) { errors.push(format!("mod.ini: kind '{k}' is not cosmetic, qol, gameplay or content")); } }
    for key in ["native", "scripts", "wasm"] {
        for (k, v) in &m.keys {
            if k != key { continue; }
            for f in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if let Some(e) = rel_ok(f) { errors.push(format!("{key}: {e}")); continue; }
                if !m.dir.join(f).is_file() { errors.push(format!("{key}: file '{f}' is declared but missing")); }
            }
        }
    }
    for dep in m.requires.iter().map(|r| &r.0).chain(m.patches.iter()) {
        if dep == &m.id { errors.push("mod.ini: a mod cannot require or patch itself".into()); }
    }
    // files inside the folder
    let all = files_under(&m.dir);
    for f in &all {
        let full = m.dir.join(f);
        if std::fs::symlink_metadata(&full).map(|x| x.file_type().is_symlink()).unwrap_or(false) { errors.push(format!("'{f}' is a link and could point outside the mod")); }
    }
    let whole: Vec<&String> = all.iter().filter(|f| f.starts_with("files/")).collect();
    let patch_only = whole.is_empty();
    if !patch_only { warnings.push(format!("{} whole game file(s) under files/. {WARNING}", whole.len())); }
    if all.iter().all(|f| f == "mod.ini" || f == "readme.txt") { warnings.push("the mod holds no content".into()); }
    json!({"mod": m.id, "ok": errors.is_empty(), "errors": errors, "warnings": warnings, "patch_only": patch_only, "whole_files": whole.len(), "files": all.len()})
}

pub fn readme(m: &ModIni) -> String {
    let name = if m.name.is_empty() { &m.id } else { &m.name };
    let mut s = format!("{name} {}\n{}\n\n", m.version, "=".repeat(name.len() + m.version.len() + 1));
    s += &format!("{}\n\n", m.get("description").unwrap_or("(no description)"));
    if let Some(k) = m.get("kind") { s += &format!("Kind: {k}\n"); }
    s += &format!("Mod id: {}\n\n", m.id);
    s += "Requirements\n";
    if m.requires.is_empty() { s += "  None besides the recomp.\n"; }
    for (r, v) in &m.requires { s += &match v { Some(v) => format!("  {r} version {v} or newer\n"), None => format!("  {r}\n") }; }
    for c in &m.conflicts { s += &format!("  Does not work with {c}\n"); }
    if !m.patches.is_empty() { s += &format!("  Compatibility patch for: {}\n", m.patches.join(", ")); }
    s += &format!("\nInstall\n  Drop the folder '{}' into the mods folder next to the game exe. Start the game.\n  To remove it, delete the folder.\n", m.id);
    s += "\n(readme generated by ffxii-mod)\n";
    s
}

// --- zip --------------------------------------------------------------------------------------------------------

pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for i in 0..256u32 { let mut c = i; for _ in 0..8 { c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 }; } t[i as usize] = c; }
        t
    });
    !data.iter().fold(!0u32, |c, &b| t[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8))
}

pub fn zip_write(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = vec![];
    let mut central: Vec<u8> = vec![];
    for (name, data) in entries {
        let crc = crc32(data);
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(data).map_err(|e| e.to_string())?;
        let mut comp = enc.finish().map_err(|e| e.to_string())?;
        let method: u16 = if comp.len() >= data.len() { comp = data.clone(); 0 } else { 8 };
        let off = out.len() as u32;
        let n = name.as_bytes();
        let (dtime, ddate): (u16, u16) = (0, 0x0021); // 1980-01-01, so the zip is reproducible
        let hdr = |sig: u32, central: bool| -> Vec<u8> {
            let mut h = vec![];
            h.extend(sig.to_le_bytes());
            if central { h.extend(20u16.to_le_bytes()); }
            h.extend(20u16.to_le_bytes());
            h.extend(0x0800u16.to_le_bytes()); // names are UTF-8
            h.extend(method.to_le_bytes());
            h.extend(dtime.to_le_bytes());
            h.extend(ddate.to_le_bytes());
            h.extend(crc.to_le_bytes());
            h.extend((comp.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((n.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes()); // extra
            if central { h.extend([0u8; 2 + 2 + 2 + 4]); h.extend(off.to_le_bytes()); } // comment, disk, int attr, ext attr, offset
            h
        };
        if data.len() >= u32::MAX as usize { return Err("file too large for a plain zip".into()); }
        out.extend(hdr(0x04034b50, false));
        out.extend(n);
        out.extend(&comp);
        central.extend(hdr(0x02014b50, true));
        central.extend(n);
    }
    let cd_off = out.len() as u32;
    out.extend(&central);
    out.extend(0x06054b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(cd_off.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    Ok(out)
}

/// Reads our own zips (central directory, stored or deflate) and checks every CRC.
pub fn zip_read(z: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let u16at = |o: usize| z.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32at = |o: usize| z.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let eocd = (0..z.len().saturating_sub(21)).rev().find(|&i| u32at(i) == Some(0x06054b50)).ok_or("no end-of-directory record")?;
    let n = u16at(eocd + 10).ok_or("short")?;
    let mut p = u32at(eocd + 16).ok_or("short")?;
    let mut v = vec![];
    for _ in 0..n {
        if u32at(p) != Some(0x02014b50) { return Err("bad central entry".into()); }
        let (method, crc, csz, usz, nl, el, cl, lo) = (u16at(p + 10).ok_or("short")?, u32at(p + 16).ok_or("short")?, u32at(p + 20).ok_or("short")?, u32at(p + 24).ok_or("short")?, u16at(p + 28).ok_or("short")?, u16at(p + 30).ok_or("short")?, u16at(p + 32).ok_or("short")?, u32at(p + 42).ok_or("short")?);
        let name = String::from_utf8_lossy(z.get(p + 46..p + 46 + nl).ok_or("short")?).to_string();
        if u32at(lo) != Some(0x04034b50) { return Err("bad local header".into()); }
        let ds = lo + 30 + u16at(lo + 26).ok_or("short")? + u16at(lo + 28).ok_or("short")?;
        let comp = z.get(ds..ds + csz).ok_or("short data")?;
        let data = match method {
            0 => comp.to_vec(),
            8 => { let mut d = vec![]; flate2::read::DeflateDecoder::new(comp).read_to_end(&mut d).map_err(|e| e.to_string())?; d }
            m => return Err(format!("method {m} unsupported")),
        };
        if data.len() != usz || crc32(&data) as usize != crc { return Err(format!("'{name}' fails its size or CRC check")); }
        v.push((name, data));
        p += 46 + nl + el + cl;
    }
    Ok(v)
}

fn package(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let (m, root) = target(ctx, a)?;
    let c = check(&m);
    if c["ok"] != true { return Err(format!("mod has problems, nothing written: {}", c["errors"])); }
    let whole = c["whole_files"].as_u64().unwrap_or(0);
    if whole > 0 {
        if a["allow_files"] != true || a["acknowledge"].as_str().map_or(true, |s| s.trim().is_empty()) {
            return Err(format!("refused: the mod holds {whole} whole game file(s). {WARNING}"));
        }
    }
    let rd = m.dir.join("readme.txt");
    let mut readme_note = "written";
    if let Ok(t) = std::fs::read_to_string(&rd) { if !t.contains("(readme generated by ffxii-mod)") { readme_note = "kept your own readme.txt"; } }
    if readme_note == "written" { std::fs::write(&rd, readme(&m)).map_err(|e| e.to_string())?; }
    let id = m.get("id").unwrap_or(&m.id).to_string();
    let ver = m.get("version").unwrap_or("0").to_string();
    let out_dir = a["out"].as_str().map(PathBuf::from).unwrap_or_else(|| root.join("_packages"));
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let mut entries = vec![];
    for f in files_under(&m.dir) {
        if f == "settings.ini" || f.ends_with(".bak") || f.starts_with(".") { continue; } // local settings and backups stay home
        let data = std::fs::read(m.dir.join(&f)).map_err(|e| format!("{f}: {e}"))?;
        entries.push((format!("{id}/{f}"), data));
    }
    let z = zip_write(&entries)?;
    let zp = out_dir.join(format!("{id}-{ver}.zip"));
    let tmp = out_dir.join(format!("{id}-{ver}.zip.part"));
    std::fs::write(&tmp, &z).map_err(|e| e.to_string())?;
    let back = zip_read(&std::fs::read(&tmp).map_err(|e| e.to_string())?)?;
    if back.len() != entries.len() || back.iter().zip(&entries).any(|(x, y)| x != y) { let _ = std::fs::remove_file(&tmp); return Err("zip failed its read-back check; nothing kept".into()); }
    std::fs::rename(&tmp, &zp).map_err(|e| e.to_string())?;
    Ok(json!({"zip": zp.display().to_string(), "files": entries.len(), "bytes": z.len(), "readme": readme_note, "warnings": c["warnings"], "verified": "read back, sizes and CRC-32 match"}))
}


#[cfg(test)]
mod tests {
    use super::super::conflicts::tests::{mkmod, tmp};
    use super::*;
    fn ctx(root: &Path) -> Ctx { Ctx::new(Some("Z:/none/none.vbf"), Some(root.to_str().unwrap())) }
    const P: &str = "ps2data/image/ff12/test_battle/us/binaryfile/battle_pack.bin";

    #[test]
    fn crc32_matches_known_value() { assert_eq!(crc32(b"123456789"), 0xCBF43926); }

    #[test]
    fn zip_round_trips_text_and_binary() {
        let big: Vec<u8> = (0..5000u32).map(|i| (i % 7) as u8).collect();
        let e = vec![("a/x.txt".to_string(), b"hello hello hello hello".to_vec()), ("a/b.bin".to_string(), big), ("a/empty".to_string(), vec![])];
        let z = zip_write(&e).unwrap();
        assert_eq!(zip_read(&z).unwrap(), e);
    }

    #[test]
    fn mod_package_check_finds_each_kind_of_problem() {
        let r = tmp("pkgchk");
        mkmod(&r, "bad", "native = /abs/x.dll, ..\\up.dll, gone.dll\nscripts = ok.luau\nkind = weird\n", &[(P, "s 1 = x\n")], &[("ps2data/x.bin", b"1")]);
        std::fs::write(r.join("bad/ok.luau"), "-- ok").unwrap();
        std::fs::write(r.join("bad/mod.ini"), std::fs::read_to_string(r.join("bad/mod.ini")).unwrap().replace("version = 1.0", "version = one")).unwrap();
        let o = call(&mut ctx(&r), "mod_package_check", &json!({"mod":"bad"})).unwrap().unwrap();
        let e = o["errors"].to_string();
        for want in ["absolute", "leaves the mod folder", "gone.dll", "version 'one'", "kind 'weird'"] { assert!(e.contains(want), "missing {want}: {e}"); }
        assert!(!e.contains("ok.luau"));
        assert_eq!(o["ok"], false);
        assert_eq!(o["whole_files"], 1);
        assert!(o["warnings"].to_string().contains("copyrighted"));
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn mod_package_zips_patch_only_and_refuses_whole_files() {
        let r = tmp("pkg");
        mkmod(&r, "nice", "description = Makes swords better\nrequires = base>=1.0\n", &[(P, "s 1 = Hi\n")], &[]);
        mkmod(&r, "heavy", "", &[], &[("ps2data/x.bin", b"gamedata")]);
        std::fs::write(r.join("nice/settings.ini"), "k=1").unwrap();
        let out = r.join("out");
        let mut c = ctx(&r);
        let o = call(&mut c, "mod_package", &json!({"mod":"nice","out":out.to_str().unwrap()})).unwrap().unwrap();
        let zp = out.join("nice-1.0.zip");
        assert_eq!(o["zip"].as_str().unwrap().replace('\\', "/"), zp.to_str().unwrap().replace('\\', "/"));
        let names: Vec<String> = zip_read(&std::fs::read(&zp).unwrap()).unwrap().into_iter().map(|x| x.0).collect();
        assert!(names.contains(&"nice/mod.ini".to_string()) && names.contains(&"nice/readme.txt".to_string()));
        assert!(names.iter().any(|n| n.ends_with("battle_pack.bin.txt")));
        assert!(!names.iter().any(|n| n.contains("settings.ini")), "local settings are not shipped");
        let rm = std::fs::read_to_string(r.join("nice/readme.txt")).unwrap();
        assert!(rm.contains("Makes swords better") && rm.contains("base version 1.0 or newer") && rm.contains("Drop the folder"));
        let e = call(&mut c, "mod_package", &json!({"mod":"heavy","out":out.to_str().unwrap()})).unwrap().unwrap_err();
        assert!(e.contains("copyrighted") && e.contains("patch lines"), "{e}");
        assert!(!out.join("heavy-1.0.zip").exists());
        let e = call(&mut c, "mod_package", &json!({"mod":"heavy","out":out.to_str().unwrap(),"allow_files":true})).unwrap().unwrap_err();
        assert!(e.contains("refused"), "needs the acknowledgement too");
        call(&mut c, "mod_package", &json!({"mod":"heavy","out":out.to_str().unwrap(),"allow_files":true,"acknowledge":"private use"})).unwrap().unwrap();
        assert!(out.join("heavy-1.0.zip").exists());
        let _ = std::fs::remove_dir_all(r);
    }
}
