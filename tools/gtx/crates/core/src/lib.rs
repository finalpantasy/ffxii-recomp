//! Shared pieces for every gtx tool: argument helpers, the report type and exit codes.
//!
//! Conventions (the same as the game-tools index): JSON on stdout, human notes on stderr,
//! exit 0 = pass, 1 = the tool ran and found problems, 2 = bad usage or unreadable input.
//! A game is described by an adapter file (`--game FILE.json`) so one tool serves the FFXII
//! recomp, Spira Engine and GAW; see `Game`.
pub mod load;
use serde_json::{json, Value};
use std::path::PathBuf;

pub const PASS: i32 = 0;
pub const FINDINGS: i32 = 1;
pub const USAGE: i32 = 2;

/// Value of `--name VALUE`, if present.
pub fn opt(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

pub fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

/// Arguments that are neither `--flags` nor their values (flags that take a value are listed in `valued`).
pub fn positional(args: &[String], valued: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
        } else if valued.contains(&a.as_str()) {
            skip = true;
        } else if !a.starts_with("--") {
            out.push(a.clone());
        }
    }
    out
}

/// What a tool needs to know about a game. Loaded from `--game FILE.json`; every field is optional
/// so a tool asks only for what it uses.
#[derive(Default, Debug, Clone)]
pub struct Game {
    pub name: String,
    pub root: Option<PathBuf>,
    pub raw: Value,
}

impl Game {
    pub fn load(args: &[String]) -> Result<Game, String> {
        let Some(p) = opt(args, "--game") else { return Ok(Game::default()) };
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?;
        let raw: Value = serde_json::from_str(&t).map_err(|e| format!("{p}: {e}"))?;
        Ok(Game {
            name: raw["name"].as_str().unwrap_or("").to_string(),
            root: raw["root"].as_str().map(|r| resolve(&p, r)),
            raw,
        })
    }
    /// A string field of the adapter file, `a.b` for nesting.
    pub fn get(&self, path: &str) -> Option<&str> {
        let mut v = &self.raw;
        for k in path.split('.') {
            v = &v[k];
        }
        v.as_str()
    }
}

/// A tool's result: findings plus a summary, printed as JSON; the exit code follows the findings.
pub struct Report {
    pub tool: &'static str,
    pub summary: Value,
    pub findings: Vec<Value>,
}

impl Report {
    pub fn new(tool: &'static str) -> Report {
        Report { tool, summary: json!({}), findings: Vec::new() }
    }
    pub fn finding(&mut self, kind: &str, msg: impl Into<String>, extra: Value) {
        self.findings.push(json!({"kind": kind, "message": msg.into(), "detail": extra}));
    }
    pub fn finish(self) -> i32 {
        let code = if self.findings.is_empty() { PASS } else { FINDINGS };
        let v = json!({"tool": self.tool, "ok": code == PASS, "summary": self.summary, "findings": self.findings});
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        code
    }
}

/// Entry shape every tool crate exports: `pub fn run(args: &[String]) -> i32`.
pub fn usage(tool: &str, text: &str) -> i32 {
    eprintln!("gtx {tool}: {text}");
    USAGE
}

/// A relative `root` is relative to the adapter file's folder, so adapters can be committed
/// without naming anyone's checkout. Absolute roots are kept.
fn resolve(adapter: &str, root: &str) -> PathBuf {
    let joined = std::path::Path::new(adapter).parent().unwrap_or(std::path::Path::new("")).join(root);
    std::path::absolute(&joined).unwrap_or(joined)
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn root_is_relative_to_the_adapter_file() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(resolve("games/x.json", ".."), std::path::absolute(here.join("games/..")).unwrap());
        let abs = here.join("elsewhere");
        assert_eq!(resolve("games/x.json", abs.to_str().unwrap()), abs);
    }
}
