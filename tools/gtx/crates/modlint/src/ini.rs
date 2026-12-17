//! mod.ini parsing, ported from `ParseModIni`, `ParseSetting` and `CompareVersions` in src/mod_index.cpp.

#[derive(Debug, Clone, PartialEq)]
pub enum SettingKind {
    Toggle,
    Choice(Vec<String>),
    Slider(f64, f64),
}

#[derive(Debug, Clone)]
pub struct Setting {
    pub key: String,
    pub kind: SettingKind,
    pub def: String,
    pub line: usize,
    /// Soft problems found while parsing (the engine accepts these but coerces the value).
    pub notes: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Ini {
    pub id: String,
    pub name: String,
    pub version: String,
    pub priority: i64,
    pub requires: Vec<(String, String)>,
    pub conflicts: Vec<String>,
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub patches: Vec<String>,
    pub native: Vec<String>,
    pub scripts: Vec<String>,
    pub wasm: Vec<String>,
    pub settings: Vec<Setting>,
    pub has_id: bool,
    pub has_name: bool,
    /// (line, message): what the engine reports as ini errors.
    pub errors: Vec<(usize, String)>,
    /// (line, message): things the engine accepts but that are almost surely mistakes.
    pub warnings: Vec<(usize, String)>,
}

pub fn split_list(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

fn parse_setting(v: &str, line: usize) -> Option<Setting> {
    let f: Vec<String> = v.split('|').map(|x| x.trim().to_string()).collect();
    if f.len() < 3 || f[0].is_empty() {
        return None;
    }
    let (kind_word, args) = match f[2].split_once(' ') {
        Some((k, a)) => (k.to_lowercase(), a.trim().to_string()),
        None => (f[2].to_lowercase(), String::new()),
    };
    let mut notes = Vec::new();
    let (kind, def) = match kind_word.as_str() {
        "toggle" => {
            let d = f.get(3).map(|x| x.to_lowercase()).unwrap_or_else(|| "off".into());
            if !["on", "off", "1", "0", "true", "false", "yes", "no"].contains(&d.as_str()) {
                notes.push(format!("toggle default '{d}' is not on/off; the engine reads it as off"));
            }
            let d = if ["1", "true", "yes", "on"].contains(&d.as_str()) { "on" } else { "off" };
            (SettingKind::Toggle, d.to_string())
        }
        "choice" => {
            let ch = split_list(&args);
            if ch.is_empty() {
                return None;
            }
            let d = match f.get(3) {
                Some(x) if !x.is_empty() => x.clone(),
                _ => ch[0].clone(),
            };
            if !ch.contains(&d) {
                notes.push(format!("choice default '{d}' is not one of {}", ch.join(", ")));
            }
            (SettingKind::Choice(ch), d)
        }
        "slider" => {
            let mut it = args.split_whitespace();
            let a: f64 = it.next()?.parse().ok()?;
            let b: f64 = it.next()?.parse().ok()?;
            if !(b > a) {
                return None;
            }
            let d = match f.get(3) {
                Some(x) if !x.is_empty() => x.clone(),
                _ => args.split_whitespace().next().unwrap_or("").to_string(),
            };
            match d.parse::<f64>() {
                Ok(x) if x >= a && x <= b => {}
                Ok(x) => notes.push(format!("slider default {x} is outside {a}..{b}")),
                Err(_) => notes.push(format!("slider default '{d}' is not a number")),
            }
            (SettingKind::Slider(a, b), d)
        }
        _ => return None,
    };
    Some(Setting { key: f[0].clone(), kind, def, line, notes })
}

pub fn parse(text: &str) -> Ini {
    let mut o = Ini::default();
    let mut seen: Vec<String> = Vec::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (i, raw) in text.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            o.errors.push((n, "expected key = value".into()));
            continue;
        };
        let key = k.trim().to_lowercase();
        let val = v.trim().to_string();
        const SCALAR: &[&str] = &["id", "name", "version", "priority", "enabled", "kind", "save", "save_version", "language", "description", "author", "url"];
        if SCALAR.contains(&key.as_str()) {
            if seen.contains(&key) {
                o.warnings.push((n, format!("'{key}' is given twice; the later line wins")));
            }
            seen.push(key.clone());
        }
        match key.as_str() {
            "id" => {
                o.id = val;
                o.has_id = true;
            }
            "name" => {
                o.name = val;
                o.has_name = true;
            }
            "version" => o.version = val,
            "priority" => match val.parse::<i32>() {
                Ok(p) => o.priority = p as i64,
                Err(_) => o.errors.push((n, "priority is not an integer".into())),
            },
            "enabled" => {
                if !["true", "1", "yes", "false", "0", "no"].contains(&val.to_lowercase().as_str()) {
                    o.errors.push((n, "enabled must be true or false".into()));
                }
            }
            "requires" => {
                for item in split_list(&val) {
                    let (id, min, has_ge) = match item.find(">=") {
                        Some(p) => (item[..p].trim().to_string(), item[p + 2..].trim().to_string(), true),
                        None => (item.trim().to_string(), String::new(), false),
                    };
                    if id.is_empty() || (has_ge && min.is_empty()) {
                        o.errors.push((n, format!("bad requirement '{item}'")));
                    } else {
                        o.requires.push((id, min));
                    }
                }
            }
            "save_version" => {
                if val.parse::<u32>().is_err() {
                    o.errors.push((n, "save_version is not a uint32".into()));
                }
            }
            "save" => {
                if !["required", "optional"].contains(&val.to_lowercase().as_str()) {
                    o.errors.push((n, "save must be required or optional".into()));
                }
            }
            "language" | "description" | "author" | "url" => {}
            "setting" => match parse_setting(&val, n) {
                Some(s) => o.settings.push(s),
                None => o.errors.push((n, "bad setting (key | Label | toggle|choice a, b|slider min max | default)".into())),
            },
            "kind" => {
                if !["cosmetic", "qol", "gameplay", "content"].contains(&val.to_lowercase().as_str()) {
                    o.errors.push((n, "kind must be cosmetic, qol, gameplay or content".into()));
                }
            }
            "profiles" => {}
            "conflicts" => o.conflicts.extend(split_list(&val)),
            "load_after" => o.load_after.extend(split_list(&val)),
            "load_before" => o.load_before.extend(split_list(&val)),
            "patches" => o.patches.extend(split_list(&val)),
            "native" | "scripts" | "wasm" => {
                for item in split_list(&val) {
                    if item.contains(':') || item.starts_with('/') || item.starts_with('\\') || item.contains("..") {
                        o.errors.push((n, format!("{key} path '{item}' must stay inside the mod folder")));
                        continue;
                    }
                    match key.as_str() {
                        "native" => o.native.push(item),
                        "scripts" => o.scripts.push(item),
                        _ => o.wasm.push(item),
                    }
                }
            }
            _ => o.errors.push((n, format!("unknown key '{key}'"))),
        }
    }
    o
}

/// Port of `CompareVersions`: dot-separated parts, numeric when both are numbers, else text.
pub fn compare_versions(a: &str, b: &str) -> i32 {
    let pa: Vec<&str> = a.split('.').collect();
    let pb: Vec<&str> = b.split('.').collect();
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let x = if a.is_empty() && i == 0 { "0" } else { pa.get(i).copied().unwrap_or("0") };
        let y = if b.is_empty() && i == 0 { "0" } else { pb.get(i).copied().unwrap_or("0") };
        let nx = !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
        let ny = !y.is_empty() && y.bytes().all(|c| c.is_ascii_digit());
        let c = if nx && ny {
            let vx: u64 = x.parse().unwrap_or(u64::MAX);
            let vy: u64 = y.parse().unwrap_or(u64::MAX);
            vx.cmp(&vy) as i32
        } else {
            x.cmp(y) as i32
        };
        if c != 0 {
            return c;
        }
    }
    0
}
