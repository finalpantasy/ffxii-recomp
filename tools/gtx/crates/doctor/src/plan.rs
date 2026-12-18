//! Turns the adapter's `doctor.checks` section into the steps to run, or the reason to skip.

use crate::exec::Step;
use gtx_core::Game;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const CHECKS: &[&str] = &["hooks-audit", "modlint", "importwatch", "lifter-diff", "evscript", "symbols", "tests"];

#[derive(Debug, Default, Clone)]
pub struct Options {
    pub only: Vec<String>,
    pub skip: Vec<String>,
    pub with_tests: bool,
    pub lift_old: Option<String>,
    pub lift_new: Option<String>,
    pub adapter: PathBuf,
    pub scratch: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Run(Vec<Step>),
    Skip(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub name: &'static str,
    pub action: Action,
    /// Configured inputs that do not exist and were left out.
    pub missing: Vec<String>,
}

fn s(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

struct Inputs<'a> {
    cfg: &'a Value,
    root: &'a Path,
    missing: Vec<String>,
}

impl Inputs<'_> {
    fn resolve(&mut self, p: &str) -> Option<String> {
        let full = if Path::new(p).is_absolute() { PathBuf::from(p) } else { self.root.join(p) };
        if full.exists() {
            Some(s(&full))
        } else {
            self.missing.push(p.to_string());
            None
        }
    }
    /// A string key naming an existing file or folder.
    fn path(&mut self, key: &str) -> Option<String> {
        let v = self.cfg[key].as_str()?.to_string();
        self.resolve(&v)
    }
    /// An array key; only the entries that exist.
    fn paths(&mut self, key: &str) -> Vec<String> {
        let a = self.cfg[key].as_array().cloned().unwrap_or_default();
        a.iter().filter_map(|v| v.as_str()).filter_map(|p| self.resolve(p)).collect()
    }
}

fn tool(args: &[&str]) -> Step {
    Step::Tool(args.iter().map(|a| a.to_string()).collect())
}

fn lacks(what: &str) -> Action {
    Action::Skip(format!("adapter has no usable {what}"))
}

fn build(name: &str, inp: &mut Inputs, o: &Options) -> Action {
    let adapter = s(&o.adapter);
    match name {
        "hooks-audit" => {
            let Some(hooks) = inp.path("hooks") else { return lacks("'hooks' list file") };
            let mut a = vec!["hooks-audit".into(), "--hooks".into(), hooks, "--root".into(), s(inp.root)];
            for (key, opt) in [("catalog", "--catalog"), ("parity", "--parity")] {
                if inp.cfg[key].is_string() {
                    let Some(p) = inp.path(key) else { return lacks(&format!("'{key}' file")) };
                    a.extend([opt.to_string(), p]);
                }
            }
            Action::Run(vec![Step::Tool(a)])
        }
        "modlint" => {
            let strict = inp.cfg["strict"].as_bool() == Some(true);
            let steps: Vec<Step> = inp
                .paths("paths")
                .iter()
                .map(|p| {
                    let mut a = vec!["modlint", p, "--game", &adapter];
                    if strict {
                        a.push("--strict");
                    }
                    tool(&a)
                })
                .collect();
            if steps.is_empty() {
                lacks("'paths' of mod folders")
            } else {
                Action::Run(steps)
            }
        }
        "importwatch" => {
            let exe = inp.path("exe");
            let log = inp.path("log");
            let handlers = inp.path("handlers").map(|p| ("--handlers", p)).or_else(|| inp.path("swarc").map(|p| ("--swarc", p)));
            let mut a: Vec<String> = vec!["importwatch".into()];
            match (&exe, &log) {
                (Some(e), _) => {
                    // Without handlers a static run reports nothing, which would read as a pass.
                    if handlers.is_none() {
                        return lacks("'handlers' file or 'swarc' folder");
                    }
                    a.extend(["static".into(), e.clone()]);
                    if let Some(l) = &log {
                        a.extend(["--log".into(), l.clone()]);
                    }
                }
                (None, Some(l)) => a.extend(["log".into(), l.clone()]),
                (None, None) => return lacks("'exe' or 'log'"),
            }
            if let Some((k, v)) = handlers {
                a.extend([k.to_string(), v]);
            }
            Action::Run(vec![Step::Tool(a)])
        }
        "lifter-diff" => {
            let old = o.lift_old.clone().and_then(|p| inp.resolve(&p)).or_else(|| inp.path("old"));
            let new = o.lift_new.clone().and_then(|p| inp.resolve(&p)).or_else(|| inp.path("new"));
            match (old, new) {
                (Some(old), Some(new)) => Action::Run(vec![tool(&["lifter-diff", &old, &new])]),
                _ => lacks("pair of lift folders ('old' and 'new', or --lift-old/--lift-new)"),
            }
        }
        "evscript" => {
            let dirs = inp.paths("dirs");
            if dirs.is_empty() {
                return lacks("'dirs' of extracted scripts");
            }
            let mut a = vec!["evscript".to_string(), "verify".to_string()];
            a.extend(dirs);
            if inp.cfg["ops"].is_string() {
                let Some(p) = inp.path("ops") else { return lacks("'ops' table") };
                a.extend(["--ops".into(), p]);
            }
            Action::Run(vec![Step::Tool(a)])
        }
        "symbols" => {
            // A fresh store each time: import every source, then ask for conflicts.
            let store = s(&o.scratch.join("symbols.json"));
            let mut steps = Vec::new();
            for src in inp.cfg["sources"].as_array().cloned().unwrap_or_default() {
                let (Some(kind), Some(path)) = (src["kind"].as_str(), src["path"].as_str()) else { continue };
                let Some(p) = inp.resolve(path) else { continue };
                let offset = src["offset"].as_i64().unwrap_or(0).to_string();
                steps.push(tool(&["symbols", "import", "--source", kind, &p, "--offset", &offset, "--store", &store]));
            }
            if steps.is_empty() {
                return lacks("'sources'");
            }
            steps.push(tool(&["symbols", "conflicts", "--store", &store]));
            Action::Run(steps)
        }
        "tests" => {
            let ws = inp.cfg["workspace"].as_str().unwrap_or("tools/gtx").to_string();
            let Some(dir) = inp.resolve(&ws).filter(|d| Path::new(d).join("Cargo.toml").is_file()) else { return lacks("cargo 'workspace'") };
            // Never the folder that holds the running gtx.exe: Windows cannot replace it.
            let target = inp.cfg["target_dir"].as_str().map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("gtx-doctor-tests"));
            Action::Run(vec![Step::CargoTest { dir: PathBuf::from(dir), target }])
        }
        _ => Action::Skip("unknown check".into()),
    }
}

pub fn plan(game: &Game, root: &Path, o: &Options) -> Vec<Planned> {
    let checks = &game.raw["doctor"]["checks"];
    CHECKS
        .iter()
        .map(|&name| {
            let asked = |l: &[String]| l.iter().any(|n| n == name);
            let cfg = &checks[name];
            let mut inp = Inputs { cfg, root, missing: Vec::new() };
            let action = if asked(&o.skip) {
                Action::Skip("--skip".into())
            } else if !o.only.is_empty() && !asked(&o.only) {
                Action::Skip("not in --only".into())
            } else if name == "tests" && !o.with_tests && !asked(&o.only) {
                Action::Skip("needs --with-tests".into())
            } else if !cfg.is_object() && !(name == "lifter-diff" && o.lift_old.is_some() && o.lift_new.is_some()) && name != "tests" {
                Action::Skip("not in the adapter's doctor.checks".into())
            } else {
                build(name, &mut inp, o)
            };
            Planned { name, action, missing: inp.missing }
        })
        .collect()
}
