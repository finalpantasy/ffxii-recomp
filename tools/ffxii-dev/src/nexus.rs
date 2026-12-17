//! `nexus import`: turn a downloaded External File Loader style mod (archive or folder) into recomp mod folders.
//!
//! Game data (anything under a `ps2data/` or `gamedata/` folder) goes through datadiff (patch lines where
//! possible, `files/` otherwise). Scripts for the LUA Loader are copied under `legacy-lua/` with a list of the
//! addresses and hook calls they mention; they are never run. Loader DLLs, ReShade and Cheat Engine tables are
//! listed as not importable. Nothing from a mod or the game is stored in this repository.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const HELP: &str = "nexus import <mod archive (.zip) or folder> <mods dir> [--vbf FFXII_TZA.vbf] [--all] [--force]
  --all   the folder holds one mod per sub-folder (a whole download folder)";

const MARKER: &str = ".built-by-ffxii-dev-nexus";
const GENERIC: [&str; 7] = ["data", "mods", "deploy", "ff12data", "x64", "files", "ff12"];

fn slug(name: &str) -> String {
    // Cut the trailing Nexus id/version/time suffix: a separator followed by a run of 2+ digits.
    let b: Vec<char> = name.chars().collect();
    let mut cut = b.len();
    for i in 0..b.len() {
        if (b[i] == '-' || b[i] == ' ') && i + 2 < b.len() && b[i + 1].is_ascii_digit() && b[i + 2].is_ascii_digit() {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j == b.len() || b[j] == '-' || b[j] == ' ' {
                cut = i;
                break;
            }
        }
    }
    let base: String = b[..cut].iter().collect();
    let s: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let mut out = String::new();
    for c in s.chars() {
        if c == '-' && (out.ends_with('-') || out.is_empty()) {
            continue;
        }
        out.push(c);
    }
    out.trim_end_matches('-').to_string()
}

fn extract_zip(zip_path: &Path, dest: &Path) -> Result<usize, String> {
    let f = std::fs::File::open(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("{}: {e} (only .zip archives are read; unpack .7z/.rar first)", zip_path.display()))?;
    let mut n = 0;
    for i in 0..z.len() {
        let mut ent = z.by_index(i).map_err(|e| e.to_string())?;
        if ent.is_dir() {
            continue;
        }
        let name = ent.name().replace('\\', "/");
        if name.split('/').any(|c| c == "..") || name.starts_with('/') || name.contains(':') {
            continue;
        }
        let p = dest.join(&name);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut o = std::fs::File::create(&p).map_err(|e| e.to_string())?;
        std::io::copy(&mut ent, &mut o).map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

fn is_data_dir(n: &str) -> bool {
    n.eq_ignore_ascii_case("ps2data") || n.eq_ignore_ascii_case("gamedata")
}

/// Directories that directly contain `ps2data`/`gamedata` (not nested in another root).
fn find_roots(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let ents: Vec<_> = rd.flatten().collect();
    if ents.iter().any(|e| e.path().is_dir() && is_data_dir(&e.file_name().to_string_lossy())) {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    for e in ents {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if e.path().is_dir() && n != "fomod" && n != "images" {
            find_roots(&e.path(), depth - 1, out);
        }
    }
}

/// FOMOD `<folder source= destination=>` entries whose source holds game data without its own `ps2data` folder
/// (for example `lang/packfiles/...`): copied into a staging tree at the destination, one staged root per source.
fn stage_fomod(root: &Path, stage: &Path, roots: &mut Vec<PathBuf>) {
    let Ok(xml) = std::fs::read_to_string(root.join("fomod").join("ModuleConfig.xml")).or_else(|_| std::fs::read_to_string(root.join("fomod").join("moduleconfig.xml"))) else { return };
    let attr = |tag: &str, name: &str| -> Option<String> {
        let k = format!("{name}=");
        let i = tag.find(&k)? + k.len();
        let q = tag[i..].chars().next()?;
        let rest = &tag[i + 1..];
        Some(rest[..rest.find(q)?].to_string())
    };
    let mut i = 0;
    while let Some(p) = xml[i..].find('<') {
        let s = i + p;
        let e = xml[s..].find('>').map_or(xml.len(), |x| s + x);
        let tag = &xml[s..e];
        i = e.max(s + 1);
        if !(tag.starts_with("<folder ") || tag.starts_with("<file ")) {
            continue;
        }
        let (Some(src), Some(dst)) = (attr(tag, "source"), attr(tag, "destination")) else { continue };
        let src = src.replace('\\', "/");
        let dst = dst.replace('\\', "/");
        let dl = dst.to_lowercase();
        let Some(k) = dl.find("ps2data").or_else(|| dl.find("gamedata")) else { continue };
        let sp = root.join(&src);
        if !sp.exists() {
            continue;
        }
        let mut files = vec![];
        if sp.is_dir() { walk(&sp, &mut files) } else { files.push(sp.clone()) }
        if files.iter().any(|f| f.strip_prefix(&sp).unwrap_or(f).to_string_lossy().to_lowercase().contains("ps2data")) {
            continue; // already a normal root
        }
        let label = slug(&src.replace('/', "-"));
        let base = stage.join(&label);
        for f in &files {
            let tail = if sp.is_dir() { f.strip_prefix(&sp).unwrap().to_string_lossy().replace('\\', "/") } else { f.file_name().unwrap().to_string_lossy().to_string() };
            let to = base.join(&dst[k..]).join(tail);
            if std::fs::create_dir_all(to.parent().unwrap()).is_ok() {
                let _ = std::fs::copy(f, &to);
            }
        }
        if !roots.contains(&base) {
            roots.push(base);
        }
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

fn option_label(modroot: &Path, root: &Path) -> String {
    let rel = root.strip_prefix(modroot).unwrap_or(root);
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .filter(|c| !GENERIC.contains(&c.to_lowercase().as_str()))
        .collect();
    slug(&parts.join("-")).to_string()
}

fn hex_vas(text: &str) -> BTreeSet<String> {
    let b = text.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i + 2 < b.len() {
        if b[i] == b'0' && (b[i + 1] == b'x' || b[i + 1] == b'X') && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            let mut j = i + 2;
            while j < b.len() && b[j].is_ascii_hexdigit() {
                j += 1;
            }
            let n = j - (i + 2);
            if (6..=8).contains(&n) && !(j < b.len() && b[j].is_ascii_alphanumeric()) {
                if let Ok(v) = u64::from_str_radix(&text[i + 2..j], 16) {
                    if (0x100000..0x2000000).contains(&v) {
                        out.insert(format!("0x{v:X}"));
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

fn hook_calls(text: &str) -> BTreeSet<String> {
    // LUA Loader API calls such as memory.assemble( or event.registerEventAsync(.
    const MODS: [&str; 13] = ["memory", "event", "modmenu", "engine", "config", "flags", "hooks", "input", "dialog", "message", "imgui", "filesystem", "vm"];
    let mut out = BTreeSet::new();
    let b = text.as_bytes();
    for m in MODS {
        let pat = format!("{m}.");
        let mut from = 0;
        while let Some(p) = text[from..].find(&pat) {
            let at = from + p;
            from = at + pat.len();
            if at > 0 && (b[at - 1].is_ascii_alphanumeric() || b[at - 1] == b'_' || b[at - 1] == b'.') {
                continue;
            }
            let mut e = from;
            while e < b.len() && (b[e].is_ascii_alphanumeric() || b[e] == b'_') {
                e += 1;
            }
            if e < b.len() && b[e] == b'(' && e > from {
                out.insert(text[at..e].to_string());
            }
        }
    }
    out
}

fn guess_kind(exts: &BTreeMap<String, usize>, paths: &BTreeSet<String>) -> &'static str {
    const COSMETIC: [&str; 10] = ["tm2", "dds", "cl2", "sab", "sbk", "png", "webm", "phyre", "mrp", "clt"];
    if exts.is_empty() {
        return "qol";
    }
    let sound_or_tex_only = exts.keys().all(|e| COSMETIC.contains(&e.as_str()));
    let sound_dir = paths.iter().all(|p| p.contains("/sound/") || p.starts_with("ps2data/sound") || p.contains("tex") || p.contains("clutpack") || p.contains("image/ff12/"));
    if sound_or_tex_only || (sound_dir && exts.keys().all(|e| COSMETIC.contains(&e.as_str()) || e == "bin") && paths.iter().all(|p| p.contains("tex") || p.contains("clutpack") || p.contains("/sound/"))) {
        "cosmetic"
    } else {
        "content"
    }
}

struct Outcome {
    id: String,
    lines: Vec<String>,
}

fn import_one(src: &Path, mods: &Path, vbf: Option<&str>, force: bool) -> Result<Vec<Outcome>, String> {
    let raw_name = src.file_stem().or(src.file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let id_base = slug(&raw_name);
    if id_base.is_empty() {
        return Err(format!("cannot name a mod from {}", src.display()));
    }
    let tmp = mods.join(format!(".nexus-tmp-{id_base}"));
    let _ = std::fs::remove_dir_all(&tmp);
    let root = if src.is_dir() {
        src.to_path_buf()
    } else {
        extract_zip(src, &tmp)?;
        tmp.clone()
    };
    let res = import_root(&root, &id_base, &raw_name, mods, vbf, force);
    let _ = std::fs::remove_dir_all(&tmp);
    res
}

fn import_root(root: &Path, id_base: &str, raw_name: &str, mods: &Path, vbf: Option<&str>, force: bool) -> Result<Vec<Outcome>, String> {
    let mut all = vec![];
    walk(root, &mut all);
    let rel = |p: &Path| p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");

    // Not importable.
    let mut skipped: Vec<String> = vec![];
    let mut lua_files: Vec<PathBuf> = vec![];
    let mut loader = false;
    for f in &all {
        let r = rel(f);
        let l = r.to_lowercase();
        let ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if l.contains("fomod/") || l.contains("/images/") || l.starts_with("images/") {
            continue;
        }
        if ext == "dll" || ext == "exe" {
            loader = true;
            skipped.push(format!("{r}: native loader/hook code, replaced by the recomp's own loaders"));
        } else if ext == "ct" {
            skipped.push(format!("{r}: Cheat Engine table, not importable"));
        } else if (ext == "fx" || ext == "fxh" || ext == "h") && !l.contains("ps2data") {
            skipped.push(format!("{r}: ReShade shader file, not importable"));
        } else if l.contains("x64/scripts/") || l.starts_with("x64/scripts") || ext == "lua" {
            lua_files.push(f.clone());
        }
    }

    let mut roots = vec![];
    find_roots(root, 8, &mut roots);
    let stage = mods.join(format!(".nexus-stage-{id_base}"));
    let _ = std::fs::remove_dir_all(&stage);
    stage_fomod(root, &stage, &mut roots);
    let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for r in roots {
        let lab = if r.starts_with(&stage) { option_label(&stage, &r) } else { option_label(root, &r) };
        groups.entry(lab).or_default().push(r);
    }
    let multi = groups.len() > 1;
    let mut outs = vec![];
    // Lua is copied once, into the first mod (or a lua-only mod).
    let mut lua_report = vec![];
    let mut lua_total_vas: BTreeSet<String> = BTreeSet::new();
    let mut lua_hooks: BTreeSet<String> = BTreeSet::new();
    let mut lua_count = 0;
    let lua_dest_id = if groups.is_empty() { id_base.to_string() } else {
        let (label, _) = groups.iter().next().unwrap();
        if multi && !label.is_empty() { format!("{id_base}-{label}") } else { id_base.to_string() }
    };

    let mut ids_written: Vec<String> = vec![];
    for (label, rootdirs) in &groups {
        let id = if multi && !label.is_empty() { format!("{id_base}-{label}") } else { id_base.to_string() };
        let dest = mods.join(&id);
        if dest.exists() && !dest.join(MARKER).exists() && !force {
            return Err(format!("{} exists and was not built by this tool; use --force to replace it", dest.display()));
        }
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        let mut lines = vec![];
        let mut exts: BTreeMap<String, usize> = BTreeMap::new();
        let mut paths: BTreeSet<String> = BTreeSet::new();
        crate::datadiff::STRICT_ROOT.store(true, std::sync::atomic::Ordering::SeqCst);
        for rd in rootdirs {
            let mut fs = vec![];
            walk(rd, &mut fs);
            for f in &fs {
                let r = f.strip_prefix(rd).unwrap().to_string_lossy().replace('\\', "/").to_lowercase();
                if r.starts_with("ps2data/") || r.starts_with("gamedata/") {
                    *exts.entry(f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()).or_default() += 1;
                    paths.insert(r);
                }
            }
            let r = crate::datadiff::batch("", &rd.to_string_lossy(), Some(&dest.to_string_lossy()), vbf, true);
            match r {
                Ok(s) => lines.push(format!("{}: {}", rel(rd), s.replace('\n', "\n    "))),
                Err(e) => lines.push(format!("{}: datadiff failed: {e}", rel(rd))),
            }
        }
        crate::datadiff::STRICT_ROOT.store(false, std::sync::atomic::Ordering::SeqCst);
        let kind = guess_kind(&exts, &paths);
        let has_output = dest.join("patch").exists() || dest.join("files").exists();
        let enabled = if multi { 0 } else if has_output { 1 } else { 0 };
        let mut ini = format!("id = {id}\nname = {}{}\nversion = 1\nkind = {kind}\npriority = 5\nenabled = {enabled}\n", raw_name.split(['-', ' ']).take_while(|w| !w.chars().all(|c| c.is_ascii_digit()) || w.is_empty()).collect::<Vec<_>>().join(" ").trim(), if label.is_empty() { String::new() } else { format!(" ({label})") });
        ini += &format!("description = Imported on this PC from the player's own download of '{}'. Contains no files from the game; delete this folder to remove it.{}\n", raw_name, if multi { " One of several options of the download: turn on only the one you want." } else { "" });
        std::fs::write(dest.join("mod.ini"), &ini).map_err(|e| e.to_string())?;
        std::fs::write(dest.join(MARKER), "built by ffxii-dev nexus import\n").map_err(|e| e.to_string())?;
        outs.push(Outcome { id: id.clone(), lines });
        ids_written.push(id);
    }

    // Lua scripts.
    if !lua_files.is_empty() {
        let dest = mods.join(&lua_dest_id);
        if groups.is_empty() {
            if dest.exists() && !dest.join(MARKER).exists() && !force {
                return Err(format!("{} exists and was not built by this tool; use --force to replace it", dest.display()));
            }
            let _ = std::fs::remove_dir_all(&dest);
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        }
        for f in &all {
            let r = rel(f);
            let l = r.to_lowercase();
            if !(l.contains("x64/scripts") || f.extension().map_or(false, |e| e.eq_ignore_ascii_case("lua"))) || l.contains("fomod/") {
                continue;
            }
            let to = dest.join("legacy-lua").join(&r);
            std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::copy(f, &to).map_err(|e| e.to_string())?;
            if f.extension().map_or(false, |e| e.eq_ignore_ascii_case("lua")) {
                lua_count += 1;
                if let Ok(t) = std::fs::read(f) {
                    let t = String::from_utf8_lossy(&t).to_string();
                    lua_total_vas.extend(hex_vas(&t));
                    lua_hooks.extend(hook_calls(&t));
                }
            }
        }
        lua_report.push(format!(
            "legacy-lua/: {} files copied ({} Lua), not run. Addresses mentioned ({}): {}. LUA Loader API calls: {}",
            lua_files.len(),
            lua_count,
            lua_total_vas.len(),
            lua_total_vas.iter().take(40).cloned().collect::<Vec<_>>().join(" "),
            if lua_hooks.is_empty() { "none seen".to_string() } else { lua_hooks.iter().take(40).cloned().collect::<Vec<_>>().join(", ") }
        ));
        if groups.is_empty() {
            let ini = format!("id = {lua_dest_id}\nname = {} (legacy Lua)\nversion = 1\nkind = qol\npriority = 5\nenabled = 0\ndescription = Imported from the player's own download of '{}'. Only legacy LUA Loader scripts: they are kept under legacy-lua/ and not run; they need porting to the recomp's Luau API.\n", raw_name.split(['-', ' ']).take_while(|w| !w.chars().all(|c| c.is_ascii_digit()) || w.is_empty()).collect::<Vec<_>>().join(" ").trim(), raw_name);
            std::fs::write(dest.join("mod.ini"), ini).map_err(|e| e.to_string())?;
            std::fs::write(dest.join(MARKER), "built by ffxii-dev nexus import\n").map_err(|e| e.to_string())?;
            outs.push(Outcome { id: lua_dest_id.clone(), lines: vec![] });
        }
    }
    let _ = std::fs::remove_dir_all(&stage);
    if outs.is_empty() {
        let why = if loader { "this is a loader/hook package, which the recomp replaces" } else { "no game data folder (ps2data/gamedata) and no Lua scripts found" };
        let mut l = vec![format!("nothing imported: {why}")];
        l.extend(skipped.iter().map(|s| format!("skipped {s}")));
        return Ok(vec![Outcome { id: id_base.to_string(), lines: l }]);
    }
    // Reports.
    for o in outs.iter_mut() {
        o.lines.extend(lua_report.iter().filter(|_| o.id == lua_dest_id).cloned());
        o.lines.extend(skipped.iter().map(|s| format!("skipped {s}")));
        if multi && o.id != lua_dest_id && groups.len() > 1 {
            o.lines.push("option of a multi-option download: left disabled".into());
        }
        let body = o.lines.join("\n") + "\n";
        std::fs::write(mods.join(&o.id).join("nexus-import-report.txt"), body).map_err(|e| e.to_string())?;
    }
    Ok(outs)
}

pub fn run(args: &[String]) -> Result<String, String> {
    let mut pos = vec![];
    let (mut vbf, mut force, mut all) = (None, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--vbf" => vbf = it.next().cloned(),
            "--force" => force = true,
            "--all" => all = true,
            s => pos.push(s.to_string()),
        }
    }
    if pos.len() != 3 || pos[0] != "import" {
        return Err(HELP.into());
    }
    let (src, mods) = (PathBuf::from(&pos[1]), PathBuf::from(&pos[2]));
    std::fs::create_dir_all(&mods).map_err(|e| e.to_string())?;
    let mut sources = vec![];
    if all {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&src).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
        v.sort();
        sources = v;
    } else {
        sources.push(src);
    }
    let mut out = String::new();
    for s in sources {
        let name = s.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out += &format!("== {name}\n");
        match import_one(&s, &mods, vbf.as_deref(), force) {
            Ok(v) => {
                for o in v {
                    out += &format!("  mod {}\n", o.id);
                    for l in o.lines {
                        for (i, ln) in l.lines().enumerate() {
                            out += &format!("    {}{ln}\n", if i == 0 { "" } else { "  " });
                        }
                    }
                }
            }
            Err(e) => out += &format!("  error: {e}\n"),
        }
    }
    Ok(out)
}
