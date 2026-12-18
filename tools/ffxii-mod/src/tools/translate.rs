// Translation workflow: export text strings to a TSV (file, key, source, translation), import translated strings as
// text patch lines into a mod for the target language, and report coverage. Text is in patch form (`\n`, `{XX}`),
// checked with textfmt::unescape + encode, so a line either fits the game's character set or is reported.
use crate::ops::Ctx;
use crate::textfmt;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn catalog() -> Vec<(&'static str, &'static str, Value)> {
    let s = |props: Value, req: &[&str]| json!({"type": "object", "properties": props, "required": req});
    let t = |d: &str| json!({"type": "string", "description": d});
    vec![
        ("tr_export", "Export text strings to a TSV (file, key, source, translation). Either every string of the given language files from the archive, or (mod set) only the strings a mod changes, which needs no archive.", s(json!({"lang": t("source language folder, default us"), "files": json!({"type":"array","items":{"type":"string"},"description":"archive text files; {lang} is replaced; default battle_pack.bin"}), "mod": t("export only this mod's patched strings"), "out": t("output .tsv file (default <mods>/_translate/<name>.tsv)")}), &[])),
        ("tr_import", "Write translated strings from a TSV as text patch lines into a mod for the target language. Lines with characters the game cannot show are reported and skipped.", s(json!({"mod": t("mod id (created if missing)"), "lang": t("target language folder, like fr"), "in": t("TSV file from tr_export, translation column filled")}), &["mod", "lang", "in"])),
        ("tr_status", "Translation coverage of a TSV: strings translated, empty, invalid, and unchanged from the source, per file.", s(json!({"in": t("TSV file")}), &["in"])),
    ]
}

pub fn call(ctx: &mut Ctx, op: &str, a: &Value) -> Option<Result<Value, String>> {
    Some(match op {
        "tr_export" => export(ctx, a),
        "tr_import" => import(ctx, a),
        "tr_status" => status(a),
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub file: String, pub key: String, pub source: String, pub translation: String }

fn cell(s: &str) -> String { s.replace(['\t', '\r', '\n'], " ") }

pub fn tsv_write(rows: &[Row]) -> String {
    let mut s = String::from("file\tkey\tsource\ttranslation\n");
    for r in rows { s += &format!("{}\t{}\t{}\t{}\n", cell(&r.file), cell(&r.key), cell(&r.source), cell(&r.translation)); }
    s
}

pub fn tsv_read(t: &str) -> Result<Vec<Row>, String> {
    let mut it = t.lines();
    let h = it.next().ok_or("empty file")?;
    if !h.starts_with("file\tkey\tsource") { return Err("first line must be: file<TAB>key<TAB>source<TAB>translation".into()); }
    let mut v = vec![];
    for (i, l) in it.enumerate() {
        if l.trim().is_empty() { continue; }
        let p: Vec<&str> = l.splitn(4, '\t').collect();
        if p.len() < 3 { return Err(format!("line {}: expected 4 tab-separated columns", i + 2)); }
        v.push(Row { file: p[0].into(), key: p[1].into(), source: p[2].into(), translation: p.get(3).copied().unwrap_or("").into() });
    }
    Ok(v)
}

fn is_text_key(k: &str) -> bool {
    let t: Vec<&str> = k.split_whitespace().collect();
    !t.is_empty() && !k.starts_with("r ") && !k.contains(" r ") && matches!(t.iter().rev().nth(1).copied().or(Some(t[0])), Some(_)) && (t.contains(&"s") || t.contains(&"w"))
}

fn allow_nul(key: &str) -> bool { key.starts_with("w ") || key.contains(" w ") }

/// Err(reason) when the patch text cannot be written into the game.
pub fn check_text(key: &str, text: &str) -> Result<(), String> {
    let un = textfmt::unescape(text)?;
    textfmt::encode(&un, allow_nul(key)).map(|_| ())
}

/// Replaces the language folder in an archive path (`.../test_battle/us/binaryfile/x` -> `.../fr/...`).
pub fn with_lang(path: &str, lang: &str) -> String {
    let mut parts: Vec<String> = path.split('/').map(str::to_string).collect();
    if let Some(i) = parts.iter().position(|p| p == "test_battle") { if i + 1 < parts.len() - 1 { parts[i + 1] = lang.to_string(); } }
    parts.join("/")
}

fn out_path(ctx: &mut Ctx, a: &Value, name: &str) -> Result<PathBuf, String> {
    if let Some(p) = a["out"].as_str() { return Ok(PathBuf::from(p)); }
    Ok(ctx.mods()?.root.join("_translate").join(name))
}

fn export(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let lang = a["lang"].as_str().unwrap_or("us").to_string();
    let mut rows: Vec<Row> = vec![];
    let source;
    if let Some(id) = a["mod"].as_str() {
        let mods = ctx.mods()?;
        let d = mods.require(id)?;
        let base = d.join("patch");
        let mut stack = vec![base.clone()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { stack.push(p); continue; }
                let Ok(rel) = p.strip_prefix(&base) else { continue };
                let rel = rel.to_string_lossy().replace('\\', "/");
                let Some(arch) = rel.strip_suffix(".txt") else { continue };
                let Ok(t) = std::fs::read_to_string(&p) else { continue };
                for l in t.lines() {
                    let l = l.trim();
                    if l.is_empty() || l.starts_with('#') { continue; }
                    let key = crate::modfs::line_key(l);
                    if !is_text_key(&key) { continue; }
                    if let Some(i) = l.find(" = ") { rows.push(Row { file: arch.into(), key, source: l[i + 3..].to_string(), translation: String::new() }); }
                }
            }
        }
        rows.sort_by(|x, y| (&x.file, &x.key).cmp(&(&y.file, &y.key)));
        source = format!("mod {id}");
    } else {
        let files: Vec<String> = match a["files"].as_array() {
            Some(v) if !v.is_empty() => v.iter().filter_map(|x| x.as_str()).map(|f| f.replace("{lang}", &lang)).collect(),
            _ => vec![crate::game::Game::pack_path(&lang)],
        };
        let g = ctx.game_mut()?;
        for f in &files {
            let d = g.read(f)?;
            let kind = textfmt::detect(&d);
            let units = textfmt::units(&d).map_err(|e| format!("{f}: {e}"))?;
            for (key, raw) in &units {
                if !is_text_key(key) { continue; }
                let k = if key.contains(" w ") || key.starts_with("w ") { textfmt::Kind::Words } else if kind == textfmt::Kind::Ebp { textfmt::Kind::Ebp } else { textfmt::Kind::St2e };
                let text = textfmt::text_for(k, raw, raw).unwrap_or_else(|| textfmt::decode_text(raw));
                rows.push(Row { file: f.clone(), key: key.clone(), source: text, translation: String::new() });
            }
        }
        source = format!("archive, {} file(s)", files.len());
    }
    let p = out_path(ctx, a, &format!("export-{lang}.tsv"))?;
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(&p, tsv_write(&rows)).map_err(|e| format!("{}: {e}", p.display()))?;
    let back = tsv_read(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?)?;
    if back.len() != rows.len() { return Err("export failed its read-back count".into()); }
    Ok(json!({"out": p.display().to_string(), "strings": rows.len(), "from": source, "next": "fill the translation column, then tr_import"}))
}

fn import(ctx: &mut Ctx, a: &Value) -> Result<Value, String> {
    let id = a["mod"].as_str().ok_or("mod: mod id")?;
    let lang = a["lang"].as_str().ok_or("lang: target language")?;
    if lang.is_empty() || !lang.bytes().all(|b| b.is_ascii_alphanumeric()) { return Err("lang must be letters or digits, like fr".into()); }
    let inp = a["in"].as_str().ok_or("in: TSV file")?;
    let rows = tsv_read(&std::fs::read_to_string(inp).map_err(|e| format!("{inp}: {e}"))?)?;
    let mods = ctx.mods()?;
    let mut by_file: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut bad, mut skipped, mut same) = (vec![], 0usize, 0usize);
    for r in &rows {
        if r.translation.trim().is_empty() { skipped += 1; continue; }
        if r.translation == r.source { same += 1; continue; }
        if !is_text_key(&r.key) { bad.push(json!({"key": r.key, "reason": "not a text key"})); continue; }
        match check_text(&r.key, &r.translation) {
            Ok(()) => by_file.entry(with_lang(&r.file, lang)).or_default().push(format!("{} = {}", r.key, r.translation)),
            Err(e) => bad.push(json!({"file": r.file, "key": r.key, "reason": e, "text": r.translation})),
        }
    }
    let written: usize = by_file.values().map(|v| v.len()).sum();
    if written > 0 { mods.ensure(id, None, Some("content"), Some(&format!("{lang} translation")))?; }
    for (f, lines) in &by_file { mods.set_patch_lines(id, f, lines)?; }
    // read back
    for (f, lines) in &by_file {
        let have = mods.read_patch_lines(id, f);
        if !lines.iter().all(|l| have.contains(l)) { return Err(format!("read-back of {f} is missing lines")); }
    }
    Ok(json!({"mod": id, "lang": lang, "written": written, "files": by_file.keys().collect::<Vec<_>>(), "unchanged_from_source": same, "empty": skipped, "invalid": bad.len(), "bad": bad,
        "note": "keys are not checked against the target file without the archive; menu tables that must keep their size are not size-checked"}))
}

fn status(a: &Value) -> Result<Value, String> {
    let inp = a["in"].as_str().ok_or("in: TSV file")?;
    let rows = tsv_read(&std::fs::read_to_string(inp).map_err(|e| format!("{inp}: {e}"))?)?;
    let mut per: BTreeMap<String, [usize; 5]> = BTreeMap::new();
    for r in &rows {
        let c = per.entry(r.file.clone()).or_default();
        c[0] += 1;
        if r.translation.trim().is_empty() { c[2] += 1; }
        else if check_text(&r.key, &r.translation).is_err() { c[3] += 1; }
        else if r.translation == r.source { c[4] += 1; }
        else { c[1] += 1; }
    }
    let tot = per.values().fold([0usize; 5], |mut t, c| { for i in 0..5 { t[i] += c[i]; } t });
    let pct = if tot[0] == 0 { 0.0 } else { (tot[1] as f64) * 100.0 / tot[0] as f64 };
    Ok(json!({"total": tot[0], "translated": tot[1], "empty": tot[2], "invalid": tot[3], "same_as_source": tot[4], "percent": (pct * 10.0).round() / 10.0,
        "files": per.iter().map(|(f, c)| json!({"file": f, "total": c[0], "translated": c[1], "empty": c[2], "invalid": c[3], "same_as_source": c[4]})).collect::<Vec<_>>()}))
}

#[allow(dead_code)]
fn _p(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::super::conflicts::tests::{mkmod, tmp};
    use super::*;
    fn ctx(root: &Path) -> Ctx { Ctx::new(Some("Z:/none/none.vbf"), Some(root.to_str().unwrap())) }
    const P: &str = "ps2data/image/ff12/test_battle/us/binaryfile/battle_pack.bin";

    #[test]
    fn tr_export_mod_mode_lists_changed_strings_only() {
        let r = tmp("trx");
        mkmod(&r, "m", "", &[(P, "# note\ns 1 = Hello\np 13 r 1 0x1A u8 *= 2\np 4 s 7 = Sword\nw 0 3 = Ann\n")], &[]);
        let out = r.join("e.tsv");
        let o = call(&mut ctx(&r), "tr_export", &json!({"mod":"m","out":out.to_str().unwrap()})).unwrap().unwrap();
        assert_eq!(o["strings"], 3);
        let rows = tsv_read(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert!(rows.iter().any(|x| x.key == "p 4 s 7" && x.source == "Sword" && x.file == P.strip_suffix(".txt").unwrap_or(P)));
        assert!(!rows.iter().any(|x| x.key.contains(" r ")));
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn tr_import_writes_target_language_lines_and_reports_unfit_text() {
        let r = tmp("tri");
        let tsv = format!("file\tkey\tsource\ttranslation\n{P}\ts 1\tHello\tBonjour\n{P}\ts 2\tYes\tOui\\nsi\n{P}\ts 3\tNo\t\n{P}\ts 4\tSame\tSame\n{P}\ts 5\tBad\tab\u{4e2d}cd\n");
        let f = r.join("t.tsv");
        std::fs::write(&f, tsv).unwrap();
        let mut c = ctx(&r);
        let o = call(&mut c, "tr_import", &json!({"mod":"fr","lang":"fr","in":f.to_str().unwrap()})).unwrap().unwrap();
        assert_eq!(o["written"], 2);
        assert_eq!(o["invalid"], 1);
        assert_eq!(o["bad"][0]["key"], "s 5");
        assert_eq!(o["empty"], 1);
        assert_eq!(o["unchanged_from_source"], 1);
        let fr = P.replace("/us/", "/fr/");
        let lines = ctx(&r).mods().unwrap().read_patch_lines("fr", &fr);
        assert_eq!(lines, vec!["s 1 = Bonjour".to_string(), "s 2 = Oui\\nsi".to_string()]);
        assert!(call(&mut c, "tr_import", &json!({"mod":"fr","lang":"../x","in":f.to_str().unwrap()})).unwrap().is_err());
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn tr_status_counts_coverage() {
        let r = tmp("trs");
        let tsv = format!("file\tkey\tsource\ttranslation\n{P}\ts 1\tHello\tBonjour\n{P}\ts 2\tYes\t\n{P}\ts 3\tSame\tSame\n{P}\ts 4\tBad\ta\u{4e2d}\n");
        let f = r.join("t.tsv");
        std::fs::write(&f, tsv).unwrap();
        let o = call(&mut ctx(&r), "tr_status", &json!({"in":f.to_str().unwrap()})).unwrap().unwrap();
        assert_eq!((o["total"].as_u64(), o["translated"].as_u64(), o["empty"].as_u64(), o["invalid"].as_u64(), o["same_as_source"].as_u64()), (Some(4), Some(1), Some(1), Some(1), Some(1)));
        assert_eq!(o["percent"], 25.0);
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn tr_export_archive_mode_round_trips_through_import_when_archive_present() {
        let vbf = crate::game::vbf_path(None);
        if !Path::new(&vbf).exists() { eprintln!("skip: no archive"); return; }
        let r = tmp("trarc");
        let out = r.join("e.tsv");
        let mut c = Ctx::new(Some(&vbf), Some(r.to_str().unwrap()));
        let o = call(&mut c, "tr_export", &json!({"out":out.to_str().unwrap()})).unwrap().unwrap();
        assert!(o["strings"].as_u64().unwrap() > 100);
        let rows = tsv_read(&std::fs::read_to_string(&out).unwrap()).unwrap();
        let bad = rows.iter().filter(|x| check_text(&x.key, &x.source).is_err()).count();
        assert_eq!(bad, 0, "every exported string re-encodes");
        let _ = std::fs::remove_dir_all(r);
    }
}
