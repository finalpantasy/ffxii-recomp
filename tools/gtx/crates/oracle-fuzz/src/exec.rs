//! Running the harness: one child process at a time, BelowNormal, killed on the budget deadline.
//! Only the child this module started is ever killed.
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Outcome {
    pub stdout: String,
    pub timed_out: bool,
    pub code: Option<i32>,
}

pub fn run_harness(harness: &str, args: &[String], limit: Duration) -> Result<Outcome, String> {
    let mut cmd = Command::new(harness);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW
        cmd.creation_flags(0x0000_4000 | 0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{harness}: {e}"))?;
    let mut pipe = child.stdout.take().ok_or("no stdout")?;
    let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let b2 = buf.clone();
    let reader = std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        while let Ok(n) = pipe.read(&mut chunk) {
            if n == 0 {
                break;
            }
            b2.lock().unwrap().extend_from_slice(&chunk[..n]);
        }
    });
    let start = Instant::now();
    let mut timed_out = false;
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code(),
            Ok(None) => {
                if start.elapsed() >= limit {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("{harness}: {e}")),
        }
    };
    let _ = reader.join();
    let stdout = String::from_utf8_lossy(&buf.lock().unwrap()).into_owned();
    Ok(Outcome { stdout, timed_out, code })
}
