//! `classic build`: turn the player's own copy of The Insurgent's Past (Classic option) into a `classic` content mod.
use std::path::{Path, PathBuf};

const MARKER: &str = ".built-by-ffxii-dev-classic";

pub const HELP: &str = "classic build <Past archive (.zip) or extracted folder> <mods dir> [--vbf FFXII_TZA.vbf] [--force]";

fn find_classic(root: &Path, depth: usize) -> Option<PathBuf> {
    if root.file_name().map_or(false, |n| n.to_string_lossy().eq_ignore_ascii_case("classicgame")) {
        return Some(root.to_path_buf());
    }
    if depth == 0 {
        return None;
    }
    for e in std::fs::read_dir(root).ok()?.flatten() {
        if e.path().is_dir() {
            if let Some(p) = find_classic(&e.path(), depth - 1) {
                return Some(p);
            }
        }
    }
    None
}

fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut ent = z.by_index(i).map_err(|e| e.to_string())?;
        if ent.is_dir() {
            continue;
        }
        let name = ent.name().replace('\\', "/");
        if !name.to_lowercase().contains("classicgame/") || name.split('/').any(|c| c == "..") || name.starts_with('/') || name.contains(':') {
            continue;
        }
        let p = dest.join(&name);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut o = std::fs::File::create(&p).map_err(|e| e.to_string())?;
        std::io::copy(&mut ent, &mut o).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<String, String> {
    let mut pos = vec![];
    let (mut vbf, mut force) = (None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--vbf" => vbf = it.next().cloned(),
            "--force" => force = true,
            s => pos.push(s.to_string()),
        }
    }
    if pos.len() != 3 || pos[0] != "build" {
        return Err(HELP.into());
    }
    let (src, mods) = (PathBuf::from(&pos[1]), PathBuf::from(&pos[2]));
    let dest = mods.join("classic");
    if dest.exists() && !dest.join(MARKER).exists() && !force {
        return Err(format!("{} exists and was not built by this tool; use --force to replace it", dest.display()));
    }
    std::fs::create_dir_all(&mods).map_err(|e| e.to_string())?;
    let tmp = mods.join(".classic-extract-tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let root = if src.is_dir() {
        src.clone()
    } else {
        extract_zip(&src, &tmp)?;
        tmp.clone()
    };
    let result = (|| {
        let cg = find_classic(&root, 4).ok_or("no ClassicGame option folder found in the Past")?;
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        let rep = crate::datadiff::batch("", &cg.to_string_lossy(), Some(&dest.to_string_lossy()), vbf.as_deref(), true)?;
        std::fs::write(
            dest.join("mod.ini"),
            "id = classic\nname = Classic Rules (from The Insurgent's Past)\nversion = 1\nkind = content\nprofiles = classic\npriority = 10\ndescription = Built on this PC from the player's own copy of The Insurgent's Past (Classic option) and the player's own game data. Contains no files from either; delete this folder to remove it.\n",
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(dest.join(MARKER), "built by ffxii-dev classic build\n").map_err(|e| e.to_string())?;
        Ok::<String, String>(rep)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result.map(|r| format!("{r}\nmod: {}", dest.display()))
}
