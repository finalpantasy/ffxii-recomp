//! `textpack`: scaffold and check a retranslation (or any text) mod.
//!
//! `init` writes `<mod>/patch/<archive path>.txt` for every English text file, one commented
//! line per string holding the original text. A translator uncomments a line and replaces the
//! text; only uncommented lines change the game. The files hold the game's own text: keep a
//! scaffold on your machine and publish only the lines you wrote yourself.

use crate::datadiff::DEFAULT_VBF;
use crate::textfmt::{decode_text, encode, unescape, units, RawUnits};
use crate::vbf::{glob_match, Vbf};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub const HELP: &str = "textpack init <mod dir> [--filter GLOB] [--vbf FILE]   write commented patch files for the English text
textpack check <mod dir> [--vbf FILE]                  check the edited lines (keys, encoding, unchanged text)";

/// String units only: data records (`r <i>`) are not text.
fn strings(u: RawUnits) -> impl Iterator<Item = (String, Vec<u8>)> {
    u.into_iter().filter(|(k, v)| !v.is_empty() && !k.split(' ').any(|p| p == "r"))
}

fn is_candidate(name: &str) -> bool {
    name.contains("/us/") && (name.ends_with(".ebp") || name.ends_with(".bin"))
}

fn scaffold(name: &str, data: &[u8]) -> Option<(String, usize)> {
    let mut out = format!(
        "# {name}\n# Uncomment a line and replace the text after '='. {{XX}} is a raw byte, \\n a line break.\n"
    );
    let mut count = 0;
    for (key, raw) in strings(units(data).ok()?) {
        let _ = writeln!(out, "# {key} = {}", decode_text(&raw));
        count += 1;
    }
    (count > 0).then_some((out, count))
}

fn init(dir: &Path, filter: Option<&str>, vbf: &str) -> Result<String, String> {
    let mut v = Vbf::open(vbf)?;
    let (mut files, mut lines, mut kept) = (0, 0, 0);
    for name in v.names() {
        if !is_candidate(&name) || filter.is_some_and(|f| !glob_match(f, &name)) {
            continue;
        }
        let data = v.read(&name)?;
        let Some((text, n)) = scaffold(&name, &data) else { continue };
        let path = dir.join("patch").join(format!("{name}.txt"));
        // Never overwrite a file the translator may have edited.
        if path.exists() {
            kept += 1;
            continue;
        }
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        files += 1;
        lines += n;
    }
    let ini = dir.join("mod.ini");
    if !ini.exists() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let id = dir.file_name().and_then(|n| n.to_str()).unwrap_or("textpack");
        std::fs::write(&ini, format!("id = {id}\nname = {id}\nversion = 0.1\nkind = content\n"))
            .map_err(|e| e.to_string())?;
    }
    Ok(format!("wrote {files} files with {lines} strings; kept {kept} existing"))
}

fn patch_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            patch_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "txt") {
            out.push(p);
        }
    }
}

/// Problems with one patch file's active lines, and how many strings it changes.
pub fn check_lines(patch: &str, orig: &RawUnits) -> (usize, Vec<String>) {
    let (mut changed, mut problems) = (0, Vec::new());
    for (n, line) in patch.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let at = n + 1;
        let Some((key, text)) = line.split_once(" =") else {
            problems.push(format!("line {at}: expected '<key> = <text>'"));
            continue;
        };
        let text = text.strip_prefix(' ').unwrap_or(text);
        // Data operations (`p 13 r 1 0x1A u8 *= 2`) and other line kinds are not text.
        let Some(old) = orig.get(key) else {
            if key.starts_with("s ") || key.starts_with("w ") {
                problems.push(format!("line {at}: no string '{key}' in this file"));
            }
            continue;
        };
        match unescape(text).and_then(|t| encode(&t, true)) {
            Err(e) => problems.push(format!("line {at}: {e}")),
            Ok(new) if &new == old => problems.push(format!("line {at}: '{key}' is unchanged")),
            Ok(_) => changed += 1,
        }
    }
    (changed, problems)
}

fn check(dir: &Path, vbf: &str) -> Result<String, String> {
    let root = dir.join("patch");
    let mut files = Vec::new();
    patch_files(&root, &mut files);
    let mut v = Vbf::open(vbf)?;
    let (mut changed, mut report) = (0, String::new());
    for f in &files {
        let rel = f.strip_prefix(&root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        let name = rel.trim_end_matches(".txt");
        let text = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        if text.lines().all(|l| l.starts_with('#') || l.trim().is_empty()) {
            continue;
        }
        let orig = v.read(name).and_then(|d| units(&d));
        match orig {
            Err(e) => {
                let _ = writeln!(report, "{name}: {e}");
            }
            Ok(u) => {
                let (n, problems) = check_lines(&text, &u);
                changed += n;
                for p in problems {
                    let _ = writeln!(report, "{name}: {p}");
                }
            }
        }
    }
    Ok(format!("{report}{changed} strings changed in {} patch files", files.len()))
}

pub fn run(args: &[String]) -> Result<String, String> {
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str);
    let vbf = opt("--vbf").unwrap_or(DEFAULT_VBF);
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("init"), Some(dir)) => init(Path::new(dir), opt("--filter"), vbf),
        (Some("check"), Some(dir)) => check(Path::new(dir), vbf),
        _ => Err(HELP.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_active_lines_only() {
        let mut orig = RawUnits::new();
        orig.insert("s 0".into(), encode("Old", true).unwrap());
        orig.insert("s 1".into(), encode("Same", true).unwrap());
        let (n, p) = check_lines("# s 0 = Old\ns 0 = New\ns 1 = Same\ns 9 = X\ns 0 = {zz}\n", &orig);
        assert_eq!(n, 1);
        assert_eq!(p.len(), 3, "{p:?}");
    }
}
