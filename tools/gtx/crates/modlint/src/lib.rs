//! gtx modlint: static checks on a mod folder or a whole mods root.
//!
//! `gtx modlint PATH [--game FILE.json] [--ruleset ffxii|spira|gaw] [--archive-list FILE] [--strict]`
//!
//! PATH is one mod folder (it holds `mod.ini`, `plugin.json` or `mod.json`) or a root of them.
//! Errors give exit 1; warnings are listed in `summary.warnings` and give exit 1 only with `--strict`.
//! Rule sets: `ffxii` (mod.ini, files/, patch/; ported from src/mod_index.cpp and
//! src/text_merge.cpp), `spira` (editor plugin.json), `gaw` (provisional mod.json). With no
//! `--ruleset` and no `modlint.ruleset` in the adapter file, the manifest found picks the set.
use gtx_core::{flag, opt, positional, Game, Report};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

mod ffxii;
mod ini;
mod other;
mod patch;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sev {
    Error,
    Warn,
}

#[derive(Debug, Clone)]
pub struct Issue {
    pub sev: Sev,
    pub kind: &'static str,
    pub mod_id: String,
    pub file: String,
    pub line: usize,
    pub msg: String,
}

impl Issue {
    pub fn new(sev: Sev, kind: &'static str, mod_id: &str, file: &str, line: usize, msg: String) -> Issue {
        Issue { sev, kind, mod_id: mod_id.to_string(), file: file.to_string(), line, msg }
    }
    fn json(&self) -> Value {
        json!({"severity": if self.sev == Sev::Error { "error" } else { "warn" }, "mod": self.mod_id, "file": self.file, "line": self.line})
    }
}

pub struct Table {
    pub records: u64,
    pub size: usize,
}

/// Facts about the base game files the adapter can supply (none are required).
#[derive(Default)]
pub struct Cfg {
    /// "<file name>|<table key>" (`p 13` or empty) -> record count and size
    pub tables: HashMap<String, Table>,
    /// "<file name>|<table key>" -> string count
    pub strings: HashMap<String, u64>,
    /// lower-case archive paths
    pub archive_list: Option<HashSet<String>>,
}

pub fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

fn load_cfg(game: &Game, args: &[String]) -> Result<Cfg, String> {
    let mut cfg = Cfg::default();
    let m = &game.raw["modlint"];
    if let Some(o) = m["tables"].as_object() {
        for (k, v) in o {
            cfg.tables.insert(k.to_lowercase(), Table { records: v["records"].as_u64().unwrap_or(0), size: v["record_size"].as_u64().unwrap_or(0) as usize });
        }
    }
    if let Some(o) = m["strings"].as_object() {
        for (k, v) in o {
            if let Some(n) = v.as_u64() {
                cfg.strings.insert(k.to_lowercase(), n);
            }
        }
    }
    let list = opt(args, "--archive-list").or_else(|| m["archive_list"].as_str().map(String::from));
    if let Some(p) = list {
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?;
        cfg.archive_list = Some(t.lines().map(|l| l.trim().replace('\\', "/").to_lowercase()).filter(|l| !l.is_empty()).collect());
    }
    Ok(cfg)
}

pub fn lint(target: &Path, ruleset: &str, cfg: &Cfg) -> (Vec<Issue>, Value) {
    let mut issues = Vec::new();
    let mut sets = Vec::new();
    let auto = ruleset == "auto";
    let mut cross = true;
    let mut extra = json!({});
    if auto || ruleset == "ffxii" {
        let (n, single, st) = ffxii::check(target, cfg, &mut issues);
        if n > 0 || !auto {
            cross &= !single;
            sets.push(json!({"ruleset": "ffxii", "mods": n, "patch_files": st.patch_files}));
        }
    }
    if auto || ruleset == "spira" {
        let (n, single) = other::spira(target, &mut issues);
        if n > 0 || !auto {
            cross &= !single;
            sets.push(json!({"ruleset": "spira", "plugins": n}));
        }
    }
    if auto || ruleset == "gaw" {
        let (n, single) = other::gaw(target, &mut issues);
        if n > 0 || !auto {
            cross &= !single;
            sets.push(json!({"ruleset": "gaw", "mods": n}));
        }
    }
    extra["checked"] = json!(sets);
    extra["cross_mod_checked"] = json!(cross);
    (issues, extra)
}

pub fn run(args: &[String]) -> i32 {
    let usage = "PATH [--game FILE.json] [--ruleset ffxii|spira|gaw] [--archive-list FILE] [--strict]";
    let pos = positional(args, &["--game", "--ruleset", "--archive-list"]);
    let Some(target) = pos.first() else { return gtx_core::usage("modlint", usage) };
    let target = PathBuf::from(target);
    if !target.is_dir() {
        return gtx_core::usage("modlint", &format!("{}: not a folder", target.display()));
    }
    let game = match Game::load(args) {
        Ok(g) => g,
        Err(e) => return gtx_core::usage("modlint", &e),
    };
    let cfg = match load_cfg(&game, args) {
        Ok(c) => c,
        Err(e) => return gtx_core::usage("modlint", &e),
    };
    let ruleset = opt(args, "--ruleset").or_else(|| game.get("modlint.ruleset").map(String::from)).unwrap_or_else(|| "auto".into());
    if !["auto", "ffxii", "spira", "gaw"].contains(&ruleset.as_str()) {
        return gtx_core::usage("modlint", &format!("unknown ruleset '{ruleset}' (ffxii, spira, gaw)"));
    }
    let (issues, extra) = lint(&target, &ruleset, &cfg);
    if extra["checked"].as_array().map_or(true, |a| a.is_empty()) || extra["checked"].as_array().map_or(false, |a| a.iter().all(|s| s["mods"].as_u64().or(s["plugins"].as_u64()) == Some(0))) {
        return gtx_core::usage("modlint", &format!("no mod.ini, plugin.json or mod.json found under {}", target.display()));
    }
    let strict = flag(args, "--strict");
    let mut r = Report::new("modlint");
    let mut warnings = Vec::new();
    let (mut ne, mut nw) = (0, 0);
    for i in &issues {
        match i.sev {
            Sev::Error => {
                ne += 1;
                r.finding(i.kind, i.msg.clone(), i.json());
            }
            Sev::Warn => {
                nw += 1;
                if strict {
                    r.finding(i.kind, i.msg.clone(), i.json());
                } else {
                    warnings.push(json!({"kind": i.kind, "message": i.msg, "detail": i.json()}));
                }
            }
        }
    }
    r.summary = json!({"path": target.to_string_lossy(), "game": game.name, "errors": ne, "warning_count": nw, "strict": strict, "info": extra, "warnings": warnings});
    r.finish()
}

#[cfg(test)]
mod tests;
