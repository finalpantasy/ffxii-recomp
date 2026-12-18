//! Judging under machine load, shared by `farm`, `perflab` and `scenario`.
//!
//! * [`Gate`]: before a run, wait (bounded) until the machine's CPU load is at or under a limit.
//! * [`Monitor`]: during a run, sample the load that is *not* the game's own, and the game's thread CPU
//!   time, so a run shared with other work is marked noisy and a CPU cost per frame is known.
//! * [`compare`]: a change counts only when it exceeds the spread of repeated runs.
use serde_json::{json, Value};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- operating system

#[cfg(windows)]
mod sys {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    pub struct FileTime {
        lo: u32,
        hi: u32,
    }
    impl FileTime {
        fn q(self) -> u64 {
            ((self.hi as u64) << 32) | self.lo as u64
        }
    }
    #[repr(C)]
    #[derive(Default)]
    pub struct ThreadEntry {
        pub size: u32,
        usage: u32,
        pub thread_id: u32,
        pub owner: u32,
        base_pri: i32,
        delta_pri: i32,
        flags: u32,
    }
    type Handle = *mut core::ffi::c_void;
    extern "system" {
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn GetProcessTimes(h: Handle, c: *mut FileTime, e: *mut FileTime, k: *mut FileTime, u: *mut FileTime) -> i32;
        fn OpenThread(access: u32, inherit: i32, tid: u32) -> Handle;
        fn QueryThreadCycleTime(h: Handle, cycles: *mut u64) -> i32;
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Thread32First(h: Handle, e: *mut ThreadEntry) -> i32;
        fn Thread32Next(h: Handle, e: *mut ThreadEntry) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn K32GetProcessMemoryInfo(h: Handle, c: *mut [usize; 9], cb: u32) -> i32;
    }
    const QUERY_LIMITED_PROCESS: u32 = 0x1000;
    const QUERY_LIMITED_THREAD: u32 = 0x0800;
    const SNAPTHREAD: u32 = 4;

    /// (idle, busy) cumulative 100 ns ticks over all processors; kernel time includes idle.
    pub fn system_times() -> Option<(u64, u64)> {
        let (mut i, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default());
        if unsafe { GetSystemTimes(&mut i, &mut k, &mut u) } == 0 {
            return None;
        }
        Some((i.q(), k.q() + u.q() - i.q()))
    }

    /// Kernel plus user time of a process, 100 ns ticks.
    pub fn process_time(pid: u32) -> Option<u64> {
        let h = unsafe { OpenProcess(QUERY_LIMITED_PROCESS, 0, pid) };
        if h.is_null() {
            return None;
        }
        let (mut c, mut e, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
        let ok = unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) };
        unsafe { CloseHandle(h) };
        (ok != 0).then(|| k.q() + u.q())
    }

    /// Working set of a process in bytes.
    pub fn working_set(pid: u32) -> Option<u64> {
        let h = unsafe { OpenProcess(QUERY_LIMITED_PROCESS, 0, pid) };
        if h.is_null() {
            return None;
        }
        // PROCESS_MEMORY_COUNTERS: cb and fault count (two u32), then eight sizes; the second is the working set.
        let mut c = [0usize; 9];
        let ok = unsafe { K32GetProcessMemoryInfo(h, &mut c, std::mem::size_of_val(&c) as u32) };
        unsafe { CloseHandle(h) };
        (ok != 0).then_some(c[2] as u64)
    }

    /// Cycle count of every thread of a process. The counter runs at the fixed TSC rate while the thread is
    /// on a core, so it is exact where `GetThreadTimes` only samples on the clock tick.
    pub fn thread_cycles(pid: u32) -> Vec<(u32, u64)> {
        let mut out = vec![];
        let snap = unsafe { CreateToolhelp32Snapshot(SNAPTHREAD, 0) };
        if snap as isize == -1 {
            return out;
        }
        let mut e = ThreadEntry { size: std::mem::size_of::<ThreadEntry>() as u32, ..Default::default() };
        let mut more = unsafe { Thread32First(snap, &mut e) };
        while more != 0 {
            if e.owner == pid {
                let h = unsafe { OpenThread(QUERY_LIMITED_THREAD, 0, e.thread_id) };
                if !h.is_null() {
                    let mut c = 0u64;
                    if unsafe { QueryThreadCycleTime(h, &mut c) } != 0 {
                        out.push((e.thread_id, c));
                    }
                    unsafe { CloseHandle(h) };
                }
            }
            more = unsafe { Thread32Next(snap, &mut e) };
        }
        unsafe { CloseHandle(snap) };
        out
    }

    /// TSC ticks per millisecond, measured once.
    pub fn cycles_per_ms() -> f64 {
        static F: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
        *F.get_or_init(|| {
            let (t, a) = (std::time::Instant::now(), unsafe { std::arch::x86_64::_rdtsc() });
            std::thread::sleep(std::time::Duration::from_millis(100));
            let b = unsafe { std::arch::x86_64::_rdtsc() };
            (b - a) as f64 / (t.elapsed().as_secs_f64() * 1000.0)
        })
    }
}
#[cfg(not(windows))]
mod sys {
    pub fn system_times() -> Option<(u64, u64)> {
        None
    }
    pub fn working_set(_: u32) -> Option<u64> {
        None
    }
    pub fn process_time(_: u32) -> Option<u64> {
        None
    }
    pub fn thread_cycles(_: u32) -> Vec<(u32, u64)> {
        vec![]
    }
    pub fn cycles_per_ms() -> f64 {
        1.0
    }
}

fn load_between(a: (u64, u64), b: (u64, u64)) -> Option<f64> {
    let (di, db) = (b.0.saturating_sub(a.0) as f64, b.1.saturating_sub(a.1) as f64);
    (di + db > 0.0).then(|| db / (di + db) * 100.0)
}

/// Whole-machine CPU load in percent over `window`, None where it cannot be read.
pub fn cpu_load(window: Duration) -> Option<f64> {
    let a = sys::system_times()?;
    std::thread::sleep(window);
    load_between(a, sys::system_times()?)
}

// ---------------------------------------------------------------- gate

/// What the gate needs from the outside world; tests pass a fake.
pub trait LoadSource {
    fn load(&mut self) -> Option<f64>;
    fn sleep(&mut self, secs: f64);
}

/// The real machine: a three second window per reading.
pub struct Machine;
impl LoadSource for Machine {
    fn load(&mut self) -> Option<f64> {
        cpu_load(Duration::from_secs(3))
    }
    fn sleep(&mut self, secs: f64) {
        std::thread::sleep(Duration::from_secs_f64(secs));
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Gate {
    pub max_pct: f64,
    pub wait_secs: f64,
    pub poll_secs: f64,
}

impl Gate {
    pub fn new(max_pct: f64, wait_secs: f64) -> Gate {
        Gate { max_pct, wait_secs, poll_secs: 10.0 }
    }
    /// `Ok(load before)` to go (None when the load cannot be read), `Err(message)` when it stayed over the
    /// limit for `wait_secs`.
    pub fn wait(&self, src: &mut dyn LoadSource) -> Result<Option<f64>, String> {
        let mut waited = 0.0;
        loop {
            match src.load() {
                None => return Ok(None),
                Some(l) if l <= self.max_pct => return Ok(Some(l)),
                Some(l) if waited >= self.wait_secs => {
                    return Err(format!("timed out: machine load {l:.0}% stayed over {:.0}% for {:.0} s", self.max_pct, self.wait_secs))
                }
                Some(l) => {
                    eprintln!("load gate: {l:.0}% is over {:.0}%, waiting", self.max_pct);
                    src.sleep(self.poll_secs);
                    waited += self.poll_secs;
                }
            }
        }
    }
}

/// A run is noisy when other work averaged over the limit, or was over it in more than a fifth of the samples.
pub fn noisy(ext_load: &[f64], max_pct: f64) -> bool {
    if ext_load.is_empty() {
        return false;
    }
    let mean = ext_load.iter().sum::<f64>() / ext_load.len() as f64;
    let over = ext_load.iter().filter(|l| **l > max_pct).count() as f64 / ext_load.len() as f64;
    mean > max_pct || over > 0.2
}

// ---------------------------------------------------------------- monitor

struct Point {
    t: f64,
    system: Option<(u64, u64)>,
    process: Option<u64>,
    threads: Vec<(u32, u64)>,
    frames: Option<u64>,
    working_set: Option<u64>,
}

/// Samples of one run. Call [`Monitor::tick`] about once a second.
pub struct Monitor {
    pid: u32,
    t0: Instant,
    points: Vec<Point>,
}

impl Monitor {
    pub fn new(pid: u32) -> Monitor {
        sys::cycles_per_ms();
        Monitor { pid, t0: Instant::now(), points: vec![] }
    }
    pub fn tick(&mut self, frames: Option<u64>) {
        let t = self.t0.elapsed().as_secs_f64();
        let p = Point { t, system: sys::system_times(), process: sys::process_time(self.pid), threads: sys::thread_cycles(self.pid), frames, working_set: sys::working_set(self.pid) };
        // a process that is gone reads as nothing: keep the last good samples
        if p.process.is_some() {
            self.points.push(p);
        }
    }
    /// Largest working set seen, in MB.
    pub fn peak_mb(&self) -> Option<f64> {
        self.points.iter().filter_map(|p| p.working_set).max().map(|b| b as f64 / 1048576.0)
    }
    /// Load from other work per interval: machine load minus the game's own share.
    pub fn ext_load(&self) -> Vec<f64> {
        let ncpu = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        self.points
            .windows(2)
            .filter_map(|w| {
                let total = load_between(w[0].system?, w[1].system?)?;
                let dt = w[1].t - w[0].t;
                let own = w[1].process?.saturating_sub(w[0].process?) as f64 / 1e7 / dt / ncpu * 100.0;
                Some((total - own).max(0.0))
            })
            .collect()
    }
    /// CPU use over the last `window` seconds of the samples (all of them when `window` is 0).
    pub fn cpu(&self, window: f64) -> Option<CpuUse> {
        let last = self.points.last()?;
        let first = self.points.iter().find(|p| window <= 0.0 || p.t >= last.t - window)?;
        let secs = last.t - first.t;
        if secs < 3.0 {
            return None;
        }
        let per_ms = sys::cycles_per_ms();
        let mut busy: Vec<f64> = last
            .threads
            .iter()
            .filter_map(|(id, c)| first.threads.iter().find(|(i, _)| i == id).map(|(_, c0)| c.saturating_sub(*c0) as f64 / per_ms))
            .collect();
        busy.sort_by(|a, b| b.total_cmp(a));
        let frames = match (first.frames, last.frames) {
            (Some(a), Some(b)) if b > a => Some(b - a),
            _ => None,
        };
        Some(CpuUse { secs, threads_ms: busy, process_ms: last.process?.saturating_sub(first.process?) as f64 / 1e4, frames })
    }
    /// The record a scenario result carries.
    pub fn summary(&self, window: f64) -> Value {
        let ext: Vec<f64> = self.ext_load().iter().map(|l| (l * 10.0).round() / 10.0).collect();
        let mut v = json!({ "ext_load": ext });
        if let Some(c) = self.cpu(window) {
            v["window_s"] = json!(c.secs);
            v["frames"] = json!(c.frames);
            if let Some(f) = c.frames {
                v["main_ms_per_frame"] = json!(c.threads_ms.first().map(|t| t / f as f64));
                v["cpu_ms_per_frame"] = json!(c.process_ms / f as f64);
            }
        }
        v
    }
}

pub struct CpuUse {
    pub secs: f64,
    /// Busy milliseconds per thread over the window, busiest first.
    pub threads_ms: Vec<f64>,
    pub process_ms: f64,
    pub frames: Option<u64>,
}

// ---------------------------------------------------------------- repeats

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stat {
    pub n: usize,
    pub median: f64,
    /// Largest minus smallest of the repeats.
    pub spread: f64,
}

pub fn stat(v: &[f64]) -> Option<Stat> {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n == 0 {
        return None;
    }
    let median = if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 };
    Some(Stat { n, median, spread: s[n - 1] - s[0] })
}

#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub base: Stat,
    pub new: Stat,
    pub delta: f64,
    pub pct: f64,
    /// Both sides have at least two repeats, so the spread is known.
    pub measured: bool,
    /// The median moved by more than either side's spread.
    pub beyond: bool,
}

impl Change {
    pub fn noise(&self) -> f64 {
        self.base.spread.max(self.new.spread)
    }
}

pub fn compare(base: &[f64], new: &[f64]) -> Option<Change> {
    let (b, n) = (stat(base)?, stat(new)?);
    let delta = n.median - b.median;
    let pct = if b.median != 0.0 { delta / b.median.abs() * 100.0 } else { 0.0 };
    let measured = b.n >= 2 && n.n >= 2;
    Some(Change { base: b, new: n, delta, pct, measured, beyond: measured && delta.abs() > b.spread.max(n.spread) })
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake(Vec<f64>, f64);
    impl LoadSource for Fake {
        fn load(&mut self) -> Option<f64> {
            Some(if self.0.len() > 1 { self.0.remove(0) } else { self.0[0] })
        }
        fn sleep(&mut self, s: f64) {
            self.1 += s;
        }
    }
    #[test]
    fn gate_waits_until_the_load_drops() {
        let mut f = Fake(vec![90.0, 70.0, 30.0], 0.0);
        assert_eq!(Gate::new(40.0, 60.0).wait(&mut f), Ok(Some(30.0)));
        assert_eq!(f.1, 20.0);
    }
    #[test]
    fn gate_times_out_with_the_load_in_the_message() {
        let mut f = Fake(vec![95.0], 0.0);
        let e = Gate::new(40.0, 30.0).wait(&mut f).unwrap_err();
        assert!(e.contains("95%") && e.contains("40%") && e.contains("30 s"), "{e}");
        assert_eq!(f.1, 30.0);
    }
    #[test]
    fn noisy_by_mean_or_by_share_over() {
        assert!(!noisy(&[10.0, 12.0, 11.0, 10.0, 90.0, 10.0], 40.0), "one spike in six");
        assert!(noisy(&[10.0, 10.0, 90.0, 90.0, 10.0], 40.0), "two of five over");
        assert!(noisy(&[55.0, 55.0], 40.0));
        assert!(!noisy(&[], 40.0));
    }
    #[test]
    fn stats_use_median_and_range() {
        let s = stat(&[3.0, 10.0, 4.0]).unwrap();
        assert_eq!((s.median, s.spread, s.n), (4.0, 7.0, 3));
        assert_eq!(stat(&[2.0, 4.0]).unwrap().median, 3.0);
        assert!(stat(&[]).is_none());
    }
    #[test]
    fn a_change_must_exceed_the_spread() {
        let c = compare(&[25.0, 26.0, 25.5], &[26.2, 26.8, 26.5]).unwrap();
        assert!(!c.beyond, "1.0 ms move inside 1.0 ms spread");
        let c = compare(&[25.0, 26.0, 25.5], &[30.0, 30.4, 30.2]).unwrap();
        assert!(c.beyond && c.pct > 15.0);
        // one run a side: the spread is unknown, so nothing is proven
        let c = compare(&[25.0], &[50.0]).unwrap();
        assert!(!c.measured && !c.beyond);
    }
    #[test]
    fn monitor_reads_this_process() {
        let mut m = Monitor::new(std::process::id());
        m.tick(Some(0));
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(3100) {
            std::hint::black_box(0u64);
        }
        m.tick(Some(31));
        if cfg!(windows) {
            let c = m.cpu(0.0).unwrap();
            assert!(c.threads_ms[0] > 100.0, "busy loop shows up: {:?}", c.threads_ms);
            assert_eq!(c.frames, Some(31));
            assert!(m.peak_mb().unwrap() > 0.5);
            assert!(m.summary(0.0)["main_ms_per_frame"].as_f64().unwrap() > 1.0);
        }
    }
}
