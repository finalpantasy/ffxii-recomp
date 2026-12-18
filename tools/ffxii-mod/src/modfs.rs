// Mod folders: mod.ini, patch/<archive path>.txt, files/<archive path>, and ffxii-mod.json (the toolkit's own
// record of structured edits such as shop stock, so later edits compose). Never writes outside the mod's folder,
// and never into the game install except its `mods` folder.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub struct Mods {
    pub root: PathBuf,
}

pub const STATE: &str = "ffxii-mod.json";

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)) && !id.starts_with('.')
}

impl Mods {
    /// --mods, then FFXII_MODS_DIR, then ./mods.
    pub fn locate(arg: Option<&str>, vbf: &str) -> Result<Mods, String> {
        let root = PathBuf::from(arg.map(str::to_string).or_else(|| std::env::var("FFXII_MODS_DIR").ok()).unwrap_or_else(|| "mods".into()));
        // The game install is read-only to us, except its mods folder (the recomp's `<game dir>/mods`).
        if let Some(game_dir) = Path::new(vbf).parent() {
            let (r, g) = (abs(&root), abs(game_dir));
            if r.starts_with(&g) && r != g.join("mods") && !r.starts_with(g.join("mods")) {
                return Err(format!("refusing to write into the game install ({}); use its mods folder or another folder", g.display()));
            }
        }
        Ok(Mods { root })
    }

    pub fn dir(&self, id: &str) -> Result<PathBuf, String> {
        if !valid_id(id) {
            return Err(format!("bad mod id '{id}': use letters, digits, '-', '_' and '.'"));
        }
        Ok(self.root.join(id))
    }

    /// Create the mod if it is missing (mod.ini with id, name, version, kind); returns its folder.
    pub fn ensure(&self, id: &str, name: Option<&str>, kind: Option<&str>, description: Option<&str>) -> Result<PathBuf, String> {
        let d = self.dir(id)?;
        if !d.join("mod.ini").exists() {
            std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
            let mut ini = format!("# made with ffxii-mod\nid = {id}\nname = {}\nversion = 1.0\npriority = 0\n", name.unwrap_or(id));
            if let Some(k) = kind {
                if !["cosmetic", "qol", "gameplay", "content"].contains(&k) {
                    return Err(format!("kind must be cosmetic, qol, gameplay or content, not '{k}'"));
                }
                ini += &format!("kind = {k}\n");
            }
            if let Some(t) = description {
                ini += &format!("description = {}\n", t.replace('\n', " "));
            }
            std::fs::write(d.join("mod.ini"), ini).map_err(|e| e.to_string())?;
        }
        Ok(d)
    }

    pub fn require(&self, id: &str) -> Result<PathBuf, String> {
        let d = self.dir(id)?;
        if !d.join("mod.ini").exists() {
            return Err(format!("no mod '{id}' in {} (create it with `ffxii-mod new {id}`)", self.root.display()));
        }
        Ok(d)
    }

    pub fn state(&self, id: &str) -> Value {
        self.dir(id)
            .ok()
            .and_then(|d| std::fs::read_to_string(d.join(STATE)).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}))
    }

    pub fn save_state(&self, id: &str, v: &Value) -> Result<(), String> {
        let d = self.require(id)?;
        std::fs::write(d.join(STATE), serde_json::to_string_pretty(v).unwrap()).map_err(|e| e.to_string())
    }

    /// Set patch lines in <mod>/patch/<archive>.txt. A line replaces an existing one with the same key (the text
    /// before its operator), so repeating an edit updates it instead of stacking.
    pub fn set_patch_lines(&self, id: &str, archive: &str, lines: &[String]) -> Result<PathBuf, String> {
        let d = self.require(id)?;
        let p = d.join("patch").join(format!("{archive}.txt"));
        let mut cur: Vec<String> = std::fs::read_to_string(&p).map(|s| s.lines().map(str::to_string).collect()).unwrap_or_default();
        for l in lines {
            let k = line_key(l);
            match cur.iter().position(|c| line_key(c) == k && !c.trim_start().starts_with('#')) {
                Some(i) => cur[i] = l.clone(),
                None => cur.push(l.clone()),
            }
        }
        write_file(&p, (cur.join("\n") + "\n").as_bytes())?;
        Ok(p)
    }

    /// Remove patch lines by key (see `line_key`); the file goes when nothing is left.
    pub fn drop_patch_lines(&self, id: &str, archive: &str, keys: &[String]) -> Result<(), String> {
        let p = self.dir(id)?.join("patch").join(format!("{archive}.txt"));
        let Ok(t) = std::fs::read_to_string(&p) else { return Ok(()) };
        let keep: Vec<&str> = t.lines().filter(|l| l.trim_start().starts_with('#') || !keys.contains(&line_key(l))).collect();
        if keep.iter().all(|l| l.trim().is_empty()) {
            return std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()));
        }
        write_file(&p, (keep.join("\n") + "\n").as_bytes())
    }

    pub fn read_patch_lines(&self, id: &str, archive: &str) -> Vec<String> {
        self.dir(id)
            .ok()
            .and_then(|d| std::fs::read_to_string(d.join("patch").join(format!("{archive}.txt"))).ok())
            .map(|s| s.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }

    #[allow(dead_code)] // whole-file copies (textures and other binary files, next slices)
    pub fn write_game_file(&self, id: &str, archive: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let p = self.require(id)?.join("files").join(archive);
        write_file(&p, bytes)?;
        Ok(p)
    }

    /// A file beside an archive file's patch (`e <k> file <name>` reads it from there).
    pub fn write_patch_file(&self, id: &str, archive: &str, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let dir = Path::new(archive).parent().unwrap_or(Path::new(""));
        let p = self.require(id)?.join("patch").join(dir).join(name);
        write_file(&p, bytes)?;
        Ok(p)
    }

    pub fn write_text(&self, id: &str, rel: &str, text: &str) -> Result<PathBuf, String> {
        let p = self.require(id)?.join(rel);
        write_file(&p, text.as_bytes())?;
        Ok(p)
    }

    pub fn list(&self) -> Vec<Value> {
        let mut v = vec![];
        if let Ok(rd) = std::fs::read_dir(&self.root) {
            for e in rd.flatten() {
                let ini = e.path().join("mod.ini");
                if let Ok(s) = std::fs::read_to_string(&ini) {
                    let get = |k: &str| s.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k).map(|(_, b)| b.trim().to_string()));
                    v.push(json!({"id": get("id").unwrap_or_else(|| e.file_name().to_string_lossy().into()), "name": get("name"), "kind": get("kind"), "made_with_ffxii_mod": s.contains("made with ffxii-mod"), "dir": e.path().display().to_string()}));
                }
            }
        }
        v
    }
}

/// The part of a patch line before its operator ("p 13 r 1 0x1A u8 = 5" -> "p 13 r 1 0x1A u8").
pub fn line_key(l: &str) -> String {
    let t = l.trim();
    for op in [" =? ", " += ", " -= ", " *= ", " |= ", " &~= ", " = "] {
        if let Some(i) = t.find(op) {
            return t[..i].trim().to_string();
        }
    }
    t.to_string()
}

fn write_file(p: &Path, b: &[u8]) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = p.with_extension("tmp-ffxii-mod");
    std::fs::write(&tmp, b).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, p).map_err(|e| format!("{}: {e}", p.display()))
}

fn abs(p: &Path) -> PathBuf {
    let a = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(p) };
    // lexical normalize, lower case on Windows (paths compare case-insensitively there)
    let mut out = PathBuf::new();
    for c in a.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    if cfg!(windows) {
        PathBuf::from(out.to_string_lossy().replace('\\', "/").to_lowercase())
    } else {
        out
    }
}
