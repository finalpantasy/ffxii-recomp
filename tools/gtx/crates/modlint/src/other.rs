//! Rule sets for Spira editor plugin folders (`plugin.json`) and GAW mod folders (`mod.json`).
//! The Spira rules come from the four real plugins under `spira/core/data/editor/plugins`;
//! the GAW rules are provisional (no real GAW mod folder existed to read).
use crate::{Issue, Sev};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const SPIRA_CAPS: &[&str] = &["settings", "prefabs", "actions", "theme_mod", "blender_templates"];
const SPIRA_OPS: &[&str] = &["apply_theme", "spawn_prefab", "apply_blend", "make_mark", "set_setting", "spawn_blender_asset"];

pub fn discover(target: &Path, manifest: &str) -> (Vec<PathBuf>, bool) {
    if target.join(manifest).is_file() {
        return (vec![target.to_path_buf()], true);
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(target).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.join(manifest).is_file()).collect()).unwrap_or_default();
    v.sort();
    (v, false)
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(|x| x.as_str())
}

pub fn spira(target: &Path, out: &mut Vec<Issue>) -> (usize, bool) {
    let (dirs, single) = discover(target, "plugin.json");
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for d in &dirs {
        let folder = d.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let text = std::fs::read_to_string(d.join("plugin.json")).unwrap_or_default();
        let v: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                out.push(Issue::new(Sev::Error, "json", &folder, "plugin.json", e.line(), format!("not valid JSON: {e}")));
                continue;
            }
        };
        let id = s(&v, "id").unwrap_or("").to_string();
        let who = if id.is_empty() { folder.clone() } else { id.clone() };
        let mut e = |sev: Sev, kind: &'static str, msg: String| out.push(Issue::new(sev, kind, &who, "plugin.json", 0, msg));
        for k in ["id", "name", "version"] {
            if s(&v, k).map_or(true, |x| x.is_empty()) {
                e(Sev::Error, "manifest-field", format!("'{k}' is missing or not a non-empty string"));
            }
        }
        if !id.is_empty() {
            if !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
                e(Sev::Warn, "plugin-id", format!("id '{id}' is not lowercase letters, digits, '-' or '_'"));
            }
            if !ids.insert(id.clone()) {
                e(Sev::Error, "duplicate-id", format!("id '{id}' is used by another plugin folder"));
            }
            if id != folder {
                e(Sev::Warn, "plugin-id", format!("id '{id}' differs from the folder name '{folder}'"));
            }
        }
        if let Some(ver) = s(&v, "version") {
            if ver.split('.').count() != 3 || !ver.split('.').all(|p| p.parse::<u32>().is_ok()) {
                e(Sev::Warn, "version", format!("version '{ver}' is not major.minor.patch"));
            }
        }
        if v.get("enabled_by_default").map_or(false, |x| !x.is_boolean()) {
            e(Sev::Error, "manifest-field", "enabled_by_default must be true or false".into());
        }
        let arr = |k: &str| v.get(k).and_then(|x| x.as_array()).cloned().unwrap_or_default();
        for k in ["capabilities", "settings", "prefabs", "actions", "blender_templates"] {
            if v.get(k).map_or(false, |x| !x.is_array()) {
                e(Sev::Error, "manifest-field", format!("'{k}' must be an array"));
            }
        }
        let caps: BTreeSet<String> = arr("capabilities").iter().filter_map(|c| c.as_str().map(String::from)).collect();
        for c in &caps {
            if !SPIRA_CAPS.contains(&c.as_str()) {
                e(Sev::Warn, "capability", format!("capability '{c}' is not one the editor knows ({})", SPIRA_CAPS.join(", ")));
            }
        }
        for sec in ["settings", "prefabs", "actions", "blender_templates"] {
            let has = !arr(sec).is_empty();
            if has && !caps.contains(sec) {
                e(Sev::Warn, "capability", format!("has '{sec}' entries but 'capabilities' does not list '{sec}'"));
            }
            if !has && caps.contains(sec) {
                e(Sev::Warn, "capability", format!("'capabilities' lists '{sec}' but there are no '{sec}' entries"));
            }
        }
        if v.get("theme_patch").is_some() && !caps.contains("theme_mod") {
            e(Sev::Warn, "capability", "has theme_patch but 'capabilities' does not list 'theme_mod'".into());
        }
        let key = id.replace('-', "_");
        let mut paths = BTreeSet::new();
        for (i, st) in arr("settings").iter().enumerate() {
            let p = s(st, "path").unwrap_or("");
            if p.is_empty() {
                e(Sev::Error, "setting", format!("settings[{i}] has no path"));
                continue;
            }
            if !paths.insert(p.to_string()) {
                e(Sev::Error, "setting", format!("setting path '{p}' declared twice"));
            }
            if !id.is_empty() && !p.starts_with(&format!("plugin.{key}.")) {
                e(Sev::Warn, "setting", format!("'{p}' should start with plugin.{key}."));
            }
            if !id.is_empty() && s(st, "owner").map_or(true, |o| o != format!("plugin:{id}")) {
                e(Sev::Warn, "setting", format!("'{p}' owner should be plugin:{id}"));
            }
            if s(st, "label").map_or(true, |x| x.is_empty()) {
                e(Sev::Error, "setting", format!("'{p}' has no label"));
            }
            let (mn, mx, df) = (st["min"].as_f64(), st["max"].as_f64(), st["default"].as_f64());
            match (mn, mx, df) {
                (Some(a), Some(b), Some(d)) => {
                    if a > b {
                        e(Sev::Error, "setting", format!("'{p}' min {a} is above max {b}"));
                    } else if d < a || d > b {
                        e(Sev::Error, "setting", format!("'{p}' default {d} is outside {a}..{b}"));
                    }
                }
                _ => e(Sev::Error, "setting", format!("'{p}' needs numeric min, max and default")),
            }
            if st["step"].as_f64().map_or(false, |x| x <= 0.0) {
                e(Sev::Error, "setting", format!("'{p}' step must be above 0"));
            }
        }
        let mut pids = BTreeSet::new();
        for (i, pf) in arr("prefabs").iter().enumerate() {
            let p = s(pf, "id").unwrap_or("");
            if p.is_empty() {
                e(Sev::Error, "prefab", format!("prefabs[{i}] has no id"));
            } else if !pids.insert(p.to_string()) {
                e(Sev::Error, "prefab", format!("prefab id '{p}' declared twice"));
            }
            if pf["default_scale"].as_array().map_or(true, |a| a.len() != 3 || a.iter().any(|x| !x.is_number())) {
                e(Sev::Error, "prefab", format!("prefab '{p}' default_scale must be three numbers"));
            }
            for k in ["shape", "material"] {
                if s(pf, k).map_or(true, |x| x.is_empty()) {
                    e(Sev::Error, "prefab", format!("prefab '{p}' has no {k}"));
                }
            }
        }
        let mut aids = BTreeSet::new();
        for (i, a) in arr("actions").iter().enumerate() {
            let aid = s(a, "id").unwrap_or("");
            if aid.is_empty() {
                e(Sev::Error, "action", format!("actions[{i}] has no id"));
            } else if !aids.insert(aid.to_string()) {
                e(Sev::Error, "action", format!("action id '{aid}' declared twice"));
            }
            let steps = a["steps"].as_array().cloned().unwrap_or_default();
            if steps.is_empty() {
                e(Sev::Error, "action", format!("action '{aid}' has no steps"));
            }
            for (j, st) in steps.iter().enumerate() {
                let op = s(st, "op").unwrap_or("");
                if !SPIRA_OPS.contains(&op) {
                    e(Sev::Error, "action-op", format!("action '{aid}' step {j}: unknown op '{op}' ({})", SPIRA_OPS.join(", ")));
                }
                if op == "spawn_prefab" {
                    if let Some(pid) = s(st, "prefab_id") {
                        if !pids.contains(pid) {
                            e(Sev::Error, "action-ref", format!("action '{aid}' step {j}: prefab_id '{pid}' is not a prefab of this plugin"));
                        }
                    } else {
                        e(Sev::Error, "action-ref", format!("action '{aid}' step {j}: spawn_prefab needs prefab_id"));
                    }
                }
            }
        }
        let mut tids = BTreeSet::new();
        for t in arr("blender_templates") {
            let tid = s(&t, "id").unwrap_or("");
            if tid.is_empty() || !tids.insert(tid.to_string()) {
                e(Sev::Error, "template", format!("blender template id '{tid}' is empty or repeated"));
            }
        }
        for a in arr("actions") {
            for st in a["steps"].as_array().cloned().unwrap_or_default() {
                if s(&st, "op") == Some("spawn_blender_asset") {
                    let g = s(&st, "glb_path").unwrap_or("");
                    if !arr("blender_templates").iter().any(|t| s(t, "output_glb") == Some(g)) && !d.join(g).is_file() {
                        e(Sev::Warn, "action-ref", format!("spawn_blender_asset glb_path '{g}' matches no blender template output and no file"));
                    }
                }
            }
        }
    }
    (dirs.len(), single)
}

pub fn gaw(target: &Path, out: &mut Vec<Issue>) -> (usize, bool) {
    let (dirs, single) = discover(target, "mod.json");
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for d in &dirs {
        let folder = d.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let text = std::fs::read_to_string(d.join("mod.json")).unwrap_or_default();
        let v: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                out.push(Issue::new(Sev::Error, "json", &folder, "mod.json", e.line(), format!("not valid JSON: {e}")));
                continue;
            }
        };
        let id = s(&v, "id").unwrap_or(&folder).to_string();
        let mut e = |sev: Sev, kind: &'static str, msg: String| out.push(Issue::new(sev, kind, &id, "mod.json", 0, msg));
        for k in ["id", "name", "version"] {
            if s(&v, k).map_or(true, |x| x.is_empty()) {
                e(Sev::Error, "manifest-field", format!("'{k}' is missing or not a non-empty string"));
            }
        }
        if !ids.insert(id.to_lowercase()) {
            e(Sev::Error, "duplicate-id", format!("id '{id}' is used twice"));
        }
        for k in ["requires", "conflicts"] {
            for r in v.get(k).and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                if r.as_str() == Some(id.as_str()) {
                    e(Sev::Error, "self-reference", format!("{k} names the mod itself"));
                }
            }
        }
        for f in v.get("files").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
            match f.as_str() {
                Some(p) if p.contains("..") || p.contains(':') || p.starts_with('/') || p.starts_with('\\') => e(Sev::Error, "file-path", format!("file '{p}' must stay inside the mod folder")),
                Some(p) if !d.join(p).exists() => e(Sev::Error, "missing-file", format!("declared file '{p}' does not exist")),
                Some(_) => {}
                None => e(Sev::Error, "manifest-field", "files entries must be strings".into()),
            }
        }
    }
    (dirs.len(), single)
}
