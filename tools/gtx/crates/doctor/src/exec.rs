//! Running one step as a child process: BelowNormal, output captured to files, time capped.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// One child process of a check.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// `gtx <args>`
    Tool(Vec<String>),
    /// `cargo test --workspace` in `dir`, building into `target`.
    CargoTest { dir: PathBuf, target: PathBuf },
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// `canonicalize` returns `\\?\C:\..` on Windows; tools and cargo want the plain form.
pub fn plain(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) => PathBuf::from(s),
        None => p,
    }
}

pub fn run_step(gtx: &Path, step: &Step, scratch: &Path, timeout_s: u64) -> Outcome {
    let mut cmd = match step {
        Step::Tool(args) => {
            let mut c = Command::new(gtx);
            c.args(args);
            c
        }
        Step::CargoTest { dir, target } => {
            let mut c = Command::new("cargo");
            c.args(["test", "--workspace"]).current_dir(dir).env("CARGO_TARGET_DIR", target);
            c
        }
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_4000); // BELOW_NORMAL_PRIORITY_CLASS
    }
    let fail = |m: String| Outcome { code: gtx_core::USAGE, stdout: String::new(), stderr: m };
    let (op, ep) = (scratch.join("step.out"), scratch.join("step.err"));
    let (o, e) = match (File::create(&op), File::create(&ep)) {
        (Ok(o), Ok(e)) => (o, e),
        (Err(x), _) | (_, Err(x)) => return fail(format!("cannot capture output: {x}")),
    };
    let mut child = match cmd.stdin(Stdio::null()).stdout(o).stderr(e).spawn() {
        Ok(c) => c,
        Err(x) => return fail(format!("cannot start: {x}")),
    };
    let t0 = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.code().unwrap_or(-1),
            Ok(None) if t0.elapsed() > Duration::from_secs(timeout_s) => {
                // Only the process we started, by handle.
                let _ = child.kill();
                let _ = child.wait();
                return fail(format!("timed out after {timeout_s} s"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(x) => return fail(format!("wait: {x}")),
        }
    };
    let read = |p: &Path| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    Outcome { code, stdout: read(&op), stderr: read(&ep) }
}
