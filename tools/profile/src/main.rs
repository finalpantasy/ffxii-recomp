//! ffxii-profile: sampling profiler for ffxii_recomp on Windows.
//!
//! One command runs the whole loop: it starts a scripted, windowless run
//! through the lane's `run-win.sh` (hidden desktop, muted, BelowNormal),
//! samples every busy thread of the game over a window (SuspendThread,
//! GetThreadContext, StackWalk64), maps each address to a lifted function
//! (`f_XXXXXXXX`), a runtime symbol or a system DLL, and writes a ranked TSV
//! per thread (self and inclusive), a summary, and a diff against a previous
//! TSV.
//!
//!   ffxii-profile loop --tag T --exe EXE --preset fight7|loadonly|cutmark
//!                      [--baseline OLD.tsv] [--start S] [--dur D] [--secs N]
//!                      [--env K=V]... [--no-stacks] [--interval-ms MS]
//!   ffxii-profile sample --pid P --exe EXE --dur D --out PREFIX [--log LOG]
//!   ffxii-profile diff A.tsv B.tsv [--top N]
//!
//! Time accounting. Samples are taken at a fixed wall-clock rate, so a
//! waiting thread's samples land on the instruction after its `syscall`.
//! Those are counted as "kernel/wait" and left out; the thread's user-mode
//! CPU time over the window (GetThreadTimes) is spread over the remaining
//! samples. A function's ms per frame is therefore
//!   user CPU ms per frame x (its samples / non-syscall samples).
//! Frames per second come from the run log's `[speed] ticks A-B frames F`
//! lines (FFXII_SPEEDLOG=1), polled once a second during the window.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Media::timeBeginPeriod;
use windows_sys::Win32::System::Diagnostics::Debug::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::ProcessStatus::*;
use windows_sys::Win32::System::Threading::*;

mod unwind;

const GIT_BASH: &str = r"C:\Program Files\Git\bin\bash.exe";
const NM: &str = r"A:\msys64\ucrt64\bin\nm.exe";
const DEFAULT_RUN_DIR: &str = "A:/AI/ffxii-win/lanes/perf-run";
const CONTEXT_CONTROL_INTEGER: u32 = 0x0010_0003; // CONTEXT_AMD64 | CONTROL | INTEGER
const MAX_DEPTH: usize = 96;

// Known roots that name a thread by what its stacks contain.
const ROLES: &[(&str, &[&str])] = &[
    ("render", &["f_006106A0"]),
    ("game", &["f_0022A580", "f_0022A770", "f_002507C0", "f_00250540"]),
];

fn die(msg: &str) -> ! {
    eprintln!("ffxii-profile: {msg}");
    std::process::exit(2);
}

// ---------------------------------------------------------------- symbols --
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Kind {
    Lifted,
    Runtime,
    System,
    Kernel,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Lifted => "lifted",
            Kind::Runtime => "runtime",
            Kind::System => "system",
            Kind::Kernel => "kernel",
        }
    }
    fn parse(s: &str) -> Kind {
        match s {
            "lifted" => Kind::Lifted,
            "runtime" => Kind::Runtime,
            "kernel" => Kind::Kernel,
            _ => Kind::System,
        }
    }
}

struct Symbols {
    addrs: Vec<u64>, // RVA from the exe's image base
    names: Vec<u32>, // index into `strs`
    strs: Vec<String>,
}

/// Shortens a demangled C++ name: drops the parameter list and the
/// `recomp::gen::` namespace of lifted functions.
fn short_name(s: &str) -> String {
    let mut s = s.trim().to_string();
    if let Some(p) = s.find('(') {
        if !s.starts_with("(anonymous") {
            s.truncate(p);
        }
    }
    if let Some(rest) = s.strip_prefix("recomp::gen::") {
        return rest.to_string();
    }
    s
}

impl Symbols {
    /// Loads `nm -C --defined-only` text symbols of the exe, cached next to
    /// it as `<exe>.syms` (keyed by size and mtime).
    fn load(exe: &Path) -> Symbols {
        let meta = fs::metadata(exe).unwrap_or_else(|e| die(&format!("{}: {e}", exe.display())));
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let key = format!("# {} {}", meta.len(), mtime);
        let cache = PathBuf::from(format!("{}.syms", exe.display()));
        let text = match fs::read_to_string(&cache) {
            Ok(t) if t.lines().next() == Some(key.as_str()) => t,
            _ => {
                eprintln!("[profile] nm {} ...", exe.display());
                let out = Command::new(NM)
                    .args(["-C", "--defined-only"])
                    .arg(exe)
                    .output()
                    .unwrap_or_else(|e| die(&format!("nm: {e}")));
                let raw = String::from_utf8_lossy(&out.stdout);
                // Image base: the PE optional header's ImageBase.
                let base = pe_image_base(exe);
                let mut t = String::with_capacity(raw.len() / 2);
                t.push_str(&key);
                t.push('\n');
                for line in raw.lines() {
                    let mut it = line.splitn(3, ' ');
                    let (Some(a), Some(ty), Some(name)) = (it.next(), it.next(), it.next()) else {
                        continue;
                    };
                    if ty != "t" && ty != "T" {
                        continue;
                    }
                    let Ok(a) = u64::from_str_radix(a, 16) else { continue };
                    if a < base {
                        continue;
                    }
                    let _ = writeln!(t, "{:x}\t{}", a - base, short_name(name));
                }
                let _ = fs::write(&cache, &t);
                t
            }
        };
        let mut rows: Vec<(u64, &str)> = text
            .lines()
            .skip(1)
            .filter_map(|l| {
                let (a, n) = l.split_once('\t')?;
                Some((u64::from_str_radix(a, 16).ok()?, n))
            })
            .collect();
        rows.sort_by_key(|r| r.0);
        let mut strs = Vec::new();
        let mut idx: HashMap<&str, u32> = HashMap::new();
        let mut addrs = Vec::with_capacity(rows.len());
        let mut names = Vec::with_capacity(rows.len());
        for (a, n) in rows {
            let i = *idx.entry(n).or_insert_with(|| {
                strs.push(n.to_string());
                (strs.len() - 1) as u32
            });
            addrs.push(a);
            names.push(i);
        }
        Symbols { addrs, names, strs }
    }

    fn lookup(&self, rva: u64) -> Option<&str> {
        let i = self.addrs.partition_point(|&a| a <= rva);
        if i == 0 {
            return None;
        }
        Some(&self.strs[self.names[i - 1] as usize])
    }
}

fn pe_image_base(exe: &Path) -> u64 {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(exe).unwrap_or_else(|e| die(&format!("{}: {e}", exe.display())));
    let mut b = [0u8; 4];
    f.seek(SeekFrom::Start(0x3C)).unwrap();
    f.read_exact(&mut b).unwrap();
    let pe = u32::from_le_bytes(b) as u64;
    let mut q = [0u8; 8];
    f.seek(SeekFrom::Start(pe + 24 + 24)).unwrap(); // PE32+ ImageBase
    f.read_exact(&mut q).unwrap();
    u64::from_le_bytes(q)
}

// ---------------------------------------------------------------- process --
struct Module {
    base: u64,
    size: u64,
    name: String,
}

struct Proc {
    h: HANDLE,
    pid: u32,
    exe_base: u64,
    exe_size: u64,
    modules: Vec<Module>,
    after_syscall: HashMap<u64, bool>,
    unw: unwind::Unwinder,
}

impl Proc {
    fn open(pid: u32) -> Proc {
        let h = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
        if h.is_null() {
            die(&format!("OpenProcess {pid} failed"));
        }
        let mut p = Proc {
            h,
            pid,
            exe_base: 0,
            exe_size: 0,
            modules: Vec::new(),
            after_syscall: HashMap::new(),
            unw: unwind::Unwinder::new(),
        };
        p.refresh_modules();
        p
    }

    fn refresh_modules(&mut self) {
        let mut mods = vec![std::ptr::null_mut::<c_void>(); 1024];
        let mut need = 0u32;
        unsafe {
            if EnumProcessModulesEx(
                self.h,
                mods.as_mut_ptr() as _,
                (mods.len() * 8) as u32,
                &mut need,
                LIST_MODULES_ALL,
            ) == 0
            {
                return;
            }
        }
        let n = (need as usize / 8).min(mods.len());
        self.modules.clear();
        for (i, &m) in mods[..n].iter().enumerate() {
            let mut mi: MODULEINFO = unsafe { std::mem::zeroed() };
            let mut name = [0u16; 260];
            unsafe {
                GetModuleInformation(self.h, m as _, &mut mi, std::mem::size_of::<MODULEINFO>() as u32);
                let len = GetModuleBaseNameW(self.h, m as _, name.as_mut_ptr(), 260) as usize;
                let name = String::from_utf16_lossy(&name[..len]);
                if i == 0 {
                    self.exe_base = mi.lpBaseOfDll as u64;
                    self.exe_size = mi.SizeOfImage as u64;
                }
                self.modules.push(Module { base: mi.lpBaseOfDll as u64, size: mi.SizeOfImage as u64, name });
            }
        }
        for m in &self.modules {
            self.unw.add_module(self.h, m.base, m.size);
        }
    }

    fn module_of(&self, a: u64) -> Option<&Module> {
        self.modules.iter().find(|m| a >= m.base && a < m.base + m.size)
    }

    /// True when the two bytes before `rip` are `syscall` (0F 05): the
    /// thread sits in the kernel (a wait, a sleep or a system call).
    fn is_after_syscall(&mut self, rip: u64) -> bool {
        if let Some(&v) = self.after_syscall.get(&rip) {
            return v;
        }
        let mut b = [0u8; 2];
        let mut got = 0usize;
        let ok = unsafe {
            ReadProcessMemory(self.h, (rip - 2) as *const c_void, b.as_mut_ptr() as *mut c_void, 2, &mut got)
        } != 0;
        let v = ok && got == 2 && b == [0x0F, 0x05];
        self.after_syscall.insert(rip, v);
        v
    }
}

fn list_threads(pid: u32) -> Vec<u32> {
    let mut ids = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return ids;
        }
        let mut te: THREADENTRY32 = std::mem::zeroed();
        te.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut ok = Thread32First(snap, &mut te);
        while ok != 0 {
            if te.th32OwnerProcessID == pid {
                ids.push(te.th32ThreadID);
            }
            ok = Thread32Next(snap, &mut te);
        }
        CloseHandle(snap);
    }
    ids
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// (kernel, user) CPU time of a thread in 100 ns units.
fn thread_times(h: HANDLE) -> (u64, u64) {
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut a, mut b, mut k, mut u) = (z, z, z, z);
    unsafe {
        GetThreadTimes(h, &mut a, &mut b, &mut k, &mut u);
    }
    (ft(k), ft(u))
}

/// (idle, total) system CPU time, for the machine load over the window.
fn system_times() -> (u64, u64) {
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut i, mut k, mut u) = (z, z, z);
    unsafe {
        GetSystemTimes(&mut i, &mut k, &mut u);
    }
    (ft(i), ft(k) + ft(u))
}

#[repr(C, align(16))]
struct AlignedCtx(CONTEXT);

struct ThreadState {
    h: HANDLE,
    k0: u64,
    u0: u64,
    last_cpu: u64,
    active: bool,
    stacks: HashMap<Vec<u64>, u32>, // absolute addresses, leaf first
    syscall: u64,
    total: u64,
}

struct Sampled {
    threads: BTreeMap<u32, ThreadState>,
    rounds: u64,
    wall_s: f64,
    load_pct: f64,
    speed: SpeedWatch,
}

/// Samples the process for `dur` seconds. Threads that used at least
/// `min_busy` of a core over the previous second are sampled.
fn sample(proc_: &mut Proc, dur: f64, interval_ms: u64, stacks: bool, min_busy: f64, log: Option<&Path>) -> Sampled {
    let mut speed = SpeedWatch::default();
    if let Some(l) = log {
        speed.poll(l, -1.0); // lines from before the window carry no time
    }
    unsafe {
        timeBeginPeriod(1);
    }
    let mut threads: BTreeMap<u32, ThreadState> = BTreeMap::new();
    let add_new = |threads: &mut BTreeMap<u32, ThreadState>, pid: u32| {
        for tid in list_threads(pid) {
            if threads.contains_key(&tid) {
                continue;
            }
            let h = unsafe {
                OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, tid)
            };
            if h.is_null() {
                continue;
            }
            let (k, u) = thread_times(h);
            threads.insert(
                tid,
                ThreadState { h, k0: k, u0: u, last_cpu: k + u, active: true, stacks: HashMap::new(), syscall: 0, total: 0 },
            );
        }
    };
    add_new(&mut threads, proc_.pid);
    let (i0, t0) = system_times();
    let start = Instant::now();
    let mut next_census = start + Duration::from_secs(1);
    let mut rounds = 0u64;
    let mut ctx = Box::new(AlignedCtx(unsafe { std::mem::zeroed() }));
    let mut stack: Vec<u64> = Vec::with_capacity(MAX_DEPTH);
    let mut stc = unwind::StackCopy::new(32 * 1024);
    while start.elapsed().as_secs_f64() < dur {
        if Instant::now() >= next_census {
            // Once a second: pick up new threads, keep only busy ones.
            add_new(&mut threads, proc_.pid);
            for t in threads.values_mut() {
                let (k, u) = thread_times(t.h);
                let cpu = k + u;
                t.active = (cpu - t.last_cpu) as f64 / 1e7 >= min_busy;
                t.last_cpu = cpu;
            }
            next_census += Duration::from_secs(1);
            if let Some(l) = log {
                speed.poll(l, start.elapsed().as_secs_f64());
            }
        }
        for t in threads.values_mut() {
            if !t.active {
                continue;
            }
            unsafe {
                if SuspendThread(t.h) == u32::MAX {
                    continue;
                }
                ctx.0 = std::mem::zeroed();
                ctx.0.ContextFlags = CONTEXT_CONTROL_INTEGER;
                if GetThreadContext(t.h, &mut ctx.0) == 0 {
                    ResumeThread(t.h);
                    continue;
                }
                stack.clear();
                stack.push(ctx.0.Rip);
                let in_kernel = proc_.is_after_syscall(ctx.0.Rip);
                if stacks && !in_kernel {
                    stc.fill(proc_.h, ctx.0.Rsp);
                    let c = &ctx.0;
                    let mut g = unwind::Regs {
                        rip: c.Rip,
                        rsp: c.Rsp,
                        r: [c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10, c.R11, c.R12, c.R13, c.R14, c.R15],
                    };
                    while stack.len() < MAX_DEPTH {
                        if !proc_.unw.step(proc_.h, &stc, &mut g) {
                            break;
                        }
                        // Return addresses point after the call.
                        stack.push(g.rip - 1);
                    }
                }
                ResumeThread(t.h);
                t.total += 1;
                if in_kernel {
                    t.syscall += 1;
                } else {
                    *t.stacks.entry(stack.clone()).or_insert(0) += 1;
                }
            }
        }
        rounds += 1;
        std::thread::sleep(Duration::from_millis(interval_ms));
    }
    let wall_s = start.elapsed().as_secs_f64();
    let (i1, t1) = system_times();
    let load_pct = if t1 > t0 { 100.0 * (1.0 - (i1 - i0) as f64 / (t1 - t0) as f64) } else { 0.0 };
    if let Some(l) = log {
        speed.poll(l, wall_s);
    }
    Sampled { threads, rounds, wall_s, load_pct, speed }
}

/// `[speed] ticks A-B frames F` lines (FFXII_SPEEDLOG=1), one per 60 game
/// ticks, each stamped with the window time at which it first appeared.
#[derive(Default)]
struct SpeedWatch {
    seen: BTreeMap<u64, (u64, f64)>, // tick A -> (frames, seconds into the window or -1)
}

impl SpeedWatch {
    fn poll(&mut self, log: &Path, now: f64) {
        let Ok(bytes) = fs::read(log) else { return };
        let text = String::from_utf8_lossy(&bytes);
        let mut rest: &str = &text;
        while let Some(p) = rest.find("[speed] ticks ") {
            rest = &rest[p + 14..];
            let Some(dash) = rest.find('-') else { break };
            let Ok(a) = rest[..dash].parse::<u64>() else { continue };
            let Some(fp) = rest.find(" frames ") else { break };
            let f = &rest[fp + 8..];
            let end = f.find(|c: char| !c.is_ascii_digit()).unwrap_or(f.len());
            let Ok(frames) = f[..end].parse::<u64>() else { continue };
            self.seen.entry(a).or_insert((frames, now));
        }
    }

    /// Frames per second over the lines that appeared inside the window.
    fn fps(&self) -> Option<(f64, String)> {
        let lines: Vec<(u64, u64, f64)> =
            self.seen.iter().filter(|(_, v)| v.1 >= 0.0).map(|(a, v)| (*a, v.0, v.1)).collect();
        if lines.len() < 3 {
            return None;
        }
        let (first, last) = (lines[0], lines[lines.len() - 1]);
        if last.2 <= first.2 {
            return None;
        }
        let frames: u64 = lines[1..].iter().map(|l| l.1).sum();
        let fps = frames as f64 / (last.2 - first.2);
        let ticks = last.0 - first.0;
        Some((fps, format!("speed lines: {frames} frames, {ticks} ticks over {:.1} s", last.2 - first.2)))
    }
}

// ---------------------------------------------------------------- report --
struct FnRow {
    name: String,
    kind: Kind,
    self_n: u64,
    incl_n: u64,
}

struct ThreadReport {
    label: String,
    tid: u32,
    busy_pct: f64,  // user + kernel CPU, % of one core
    user_pct: f64,  // user CPU, % of one core
    samples: u64,   // non-syscall samples
    syscall: u64,
    rows: Vec<FnRow>,
}

fn classify(proc_: &Proc, syms: &Symbols, a: u64) -> (String, Kind) {
    if a >= proc_.exe_base && a < proc_.exe_base + proc_.exe_size {
        let rva = a - proc_.exe_base;
        match syms.lookup(rva) {
            Some(n) if n.starts_with("f_") => (n.to_string(), Kind::Lifted),
            Some(n) => (n.to_string(), Kind::Runtime),
            None => (format!("exe+{rva:x}"), Kind::Runtime),
        }
    } else if let Some(m) = proc_.module_of(a) {
        (format!("[{}]", m.name), Kind::System)
    } else {
        ("[unknown]".to_string(), Kind::System)
    }
}

fn build_reports(proc_: &Proc, syms: &Symbols, s: &Sampled) -> Vec<ThreadReport> {
    let mut out = Vec::new();
    for (&tid, t) in &s.threads {
        if t.total == 0 {
            continue;
        }
        let (k, u) = thread_times(t.h);
        let busy_pct = 100.0 * ((k - t.k0) + (u - t.u0)) as f64 / 1e7 / s.wall_s;
        let user_pct = 100.0 * (u - t.u0) as f64 / 1e7 / s.wall_s;
        let mut by: HashMap<String, FnRow> = HashMap::new();
        let mut cache: HashMap<u64, (String, Kind)> = HashMap::new();
        let mut samples = 0u64;
        let mut roles: HashSet<&str> = HashSet::new();
        for (stack, &n) in &t.stacks {
            samples += n as u64;
            let mut seen: HashSet<String> = HashSet::new();
            for (i, &a) in stack.iter().enumerate() {
                let (name, kind) = cache.entry(a).or_insert_with(|| classify(proc_, syms, a)).clone();
                if i == 0 {
                    by.entry(name.clone()).or_insert(FnRow { name: name.clone(), kind, self_n: 0, incl_n: 0 }).self_n +=
                        n as u64;
                }
                if seen.insert(name.clone()) {
                    by.entry(name.clone()).or_insert(FnRow { name: name.clone(), kind, self_n: 0, incl_n: 0 }).incl_n +=
                        n as u64;
                }
                for (role, roots) in ROLES {
                    if roots.contains(&name.as_str()) {
                        roles.insert(role);
                    }
                }
            }
        }
        let mut rows: Vec<FnRow> = by.into_values().collect();
        rows.sort_by(|a, b| b.self_n.cmp(&a.self_n).then(b.incl_n.cmp(&a.incl_n)));
        let label = ROLES.iter().find(|(r, _)| roles.contains(r)).map(|(r, _)| r.to_string()).unwrap_or_default();
        out.push(ThreadReport { label, tid, busy_pct, user_pct, samples, syscall: t.syscall, rows });
    }
    out.sort_by(|a, b| b.busy_pct.partial_cmp(&a.busy_pct).unwrap());
    // Unnamed threads get their busy rank; a second thread with a role gets a number.
    let mut used: HashMap<String, u32> = HashMap::new();
    for (i, r) in out.iter_mut().enumerate() {
        if r.label.is_empty() {
            r.label = format!("t{}", i + 1);
        }
        let c = used.entry(r.label.clone()).or_insert(0);
        *c += 1;
        if *c > 1 {
            r.label = format!("{}{}", r.label, c);
        }
    }
    out
}

struct Frames {
    fps: f64,
    detail: String,
}

fn write_reports(
    prefix: &Path,
    exe: &Path,
    reps: &[ThreadReport],
    s: &Sampled,
    frames: &Frames,
    min_pct: f64,
) -> PathBuf {
    let tsv = PathBuf::from(format!("{}.tsv", prefix.display()));
    let mut o = String::new();
    let fps = frames.fps;
    let _ = writeln!(o, "# exe\t{}", exe.display());
    let _ = writeln!(
        o,
        "# window_s\t{:.1}\trounds\t{}\tmachine_load_pct\t{:.0}\tfps\t{:.2}\t{}",
        s.wall_s, s.rounds, s.load_pct, fps, frames.detail
    );
    let mut summary = String::new();
    let _ = writeln!(
        summary,
        "exe {}\nwindow {:.1} s, {} rounds, machine load {:.0}%, fps {:.2} ({})",
        exe.display(),
        s.wall_s,
        s.rounds,
        s.load_pct,
        fps,
        frames.detail
    );
    let _ = writeln!(
        summary,
        "{:<8} {:>7} {:>6} {:>6} {:>9} {:>9} {:>9} {:>9}  top self",
        "thread", "tid", "busy%", "user%", "user ms/f", "lifted", "runtime", "system"
    );
    for r in reps {
        if r.busy_pct < 1.0 {
            continue;
        }
        let user_ms = if fps > 0.0 { r.user_pct / 100.0 * 1000.0 / fps } else { 0.0 };
        let share = |k: Kind| {
            if r.samples == 0 {
                0.0
            } else {
                r.rows.iter().filter(|x| x.kind == k).map(|x| x.self_n).sum::<u64>() as f64 / r.samples as f64
            }
        };
        let (sl, sr, ss) = (share(Kind::Lifted), share(Kind::Runtime), share(Kind::System));
        let _ = writeln!(
            o,
            "# thread\t{}\t{}\tbusy_pct\t{:.1}\tuser_pct\t{:.1}\tuser_ms_per_frame\t{:.3}\tlifted_ms\t{:.3}\truntime_ms\t{:.3}\tsystem_ms\t{:.3}\tsamples\t{}\tsyscall_samples\t{}",
            r.label, r.tid, r.busy_pct, r.user_pct, user_ms, user_ms * sl, user_ms * sr, user_ms * ss, r.samples, r.syscall
        );
        let top: Vec<String> = r.rows.iter().take(3).map(|x| x.name.clone()).collect();
        let _ = writeln!(
            summary,
            "{:<8} {:>7} {:>6.1} {:>6.1} {:>9.3} {:>9.3} {:>9.3} {:>9.3}  {}",
            r.label,
            r.tid,
            r.busy_pct,
            r.user_pct,
            user_ms,
            user_ms * sl,
            user_ms * sr,
            user_ms * ss,
            top.join(", ")
        );
    }
    let _ = writeln!(o, "thread\tfunction\tkind\tself_n\tself_pct\tself_ms_per_frame\tincl_n\tincl_pct\tincl_ms_per_frame");
    for r in reps {
        if r.busy_pct < 1.0 || r.samples == 0 {
            continue;
        }
        let user_ms = if fps > 0.0 { r.user_pct / 100.0 * 1000.0 / fps } else { 0.0 };
        let n = r.samples as f64;
        let mut rows: Vec<&FnRow> = r.rows.iter().collect();
        rows.sort_by(|a, b| b.self_n.cmp(&a.self_n).then(b.incl_n.cmp(&a.incl_n)));
        for x in rows {
            let sp = 100.0 * x.self_n as f64 / n;
            let ip = 100.0 * x.incl_n as f64 / n;
            if sp < min_pct && ip < min_pct * 4.0 {
                continue;
            }
            let _ = writeln!(
                o,
                "{}\t{}\t{}\t{}\t{:.3}\t{:.4}\t{}\t{:.3}\t{:.4}",
                r.label,
                x.name,
                x.kind.name(),
                x.self_n,
                sp,
                user_ms * sp / 100.0,
                x.incl_n,
                ip,
                user_ms * ip / 100.0
            );
        }
    }
    fs::write(&tsv, o).unwrap_or_else(|e| die(&format!("{}: {e}", tsv.display())));
    let sum = PathBuf::from(format!("{}.summary.txt", prefix.display()));
    // Top 15 self per busy thread into the summary as well.
    for r in reps.iter().filter(|r| r.busy_pct >= 10.0 && r.samples > 0) {
        let user_ms = if fps > 0.0 { r.user_pct / 100.0 * 1000.0 / fps } else { 0.0 };
        let _ = writeln!(summary, "\n{} (tid {}): self%  ms/frame  incl%  function", r.label, r.tid);
        for x in r.rows.iter().take(15) {
            let sp = 100.0 * x.self_n as f64 / r.samples as f64;
            let ip = 100.0 * x.incl_n as f64 / r.samples as f64;
            let _ = writeln!(summary, "  {:5.1} {:8.4} {:6.1}  {} ({})", sp, user_ms * sp / 100.0, ip, x.name, x.kind.name());
        }
    }
    fs::write(&sum, &summary).unwrap();
    print!("{summary}");
    tsv
}

// ------------------------------------------------------------------ diff --
struct TsvThread {
    user_ms: f64,
    lifted_ms: f64,
    rows: HashMap<String, (Kind, f64, f64)>, // self ms, incl ms
}

struct Tsv {
    load: f64,
    fps: f64,
    threads: BTreeMap<String, TsvThread>,
}

fn read_tsv(p: &Path) -> Tsv {
    let text = fs::read_to_string(p).unwrap_or_else(|e| die(&format!("{}: {e}", p.display())));
    let mut t = Tsv { load: 0.0, fps: 0.0, threads: BTreeMap::new() };
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] == "# window_s" {
            t.load = f.get(5).and_then(|x| x.parse().ok()).unwrap_or(0.0);
            t.fps = f.get(7).and_then(|x| x.parse().ok()).unwrap_or(0.0);
        } else if f[0] == "# thread" {
            let get = |k: &str| f.iter().position(|x| *x == k).and_then(|i| f.get(i + 1)).and_then(|x| x.parse().ok()).unwrap_or(0.0);
            t.threads.insert(
                f[1].to_string(),
                TsvThread { user_ms: get("user_ms_per_frame"), lifted_ms: get("lifted_ms"), rows: HashMap::new() },
            );
        } else if !line.starts_with('#') && f.len() >= 9 && f[0] != "thread" {
            if let Some(th) = t.threads.get_mut(f[0]) {
                let s: f64 = f[5].parse().unwrap_or(0.0);
                let i: f64 = f[8].parse().unwrap_or(0.0);
                th.rows.insert(f[1].to_string(), (Kind::parse(f[2]), s, i));
            }
        }
    }
    t
}

fn diff(a: &Path, b: &Path, top: usize) -> String {
    let (ta, tb) = (read_tsv(a), read_tsv(b));
    let mut o = String::new();
    let _ = writeln!(o, "diff {} -> {}", a.display(), b.display());
    let _ = writeln!(o, "machine load {:.0}% -> {:.0}%, fps {:.2} -> {:.2}", ta.load, tb.load, ta.fps, tb.fps);
    for (label, x) in &ta.threads {
        let Some(y) = tb.threads.get(label) else { continue };
        let _ = writeln!(
            o,
            "\n{label}: user ms/frame {:.3} -> {:.3} ({:+.1}%), lifted ms/frame {:.3} -> {:.3} ({:+.1}%)",
            x.user_ms,
            y.user_ms,
            pct(x.user_ms, y.user_ms),
            x.lifted_ms,
            y.lifted_ms,
            pct(x.lifted_ms, y.lifted_ms)
        );
        let mut names: Vec<&String> = x.rows.keys().chain(y.rows.keys()).collect();
        names.sort();
        names.dedup();
        let mut rows: Vec<(f64, &String, f64, f64, f64, f64)> = names
            .into_iter()
            .map(|n| {
                let (_, sa, ia) = x.rows.get(n).copied().unwrap_or((Kind::System, 0.0, 0.0));
                let (_, sb, ib) = y.rows.get(n).copied().unwrap_or((Kind::System, 0.0, 0.0));
                ((sb - sa).abs().max((ib - ia).abs() * 0.25), n, sa, sb, ia, ib)
            })
            .collect();
        rows.sort_by(|p, q| q.0.partial_cmp(&p.0).unwrap());
        let _ = writeln!(o, "  {:>9} {:>9} {:>9}  {:>9} {:>9}  function", "self A", "self B", "delta", "incl A", "incl B");
        for (_, n, sa, sb, ia, ib) in rows.into_iter().take(top) {
            let _ = writeln!(o, "  {:9.4} {:9.4} {:+9.4}  {:9.4} {:9.4}  {}", sa, sb, sb - sa, ia, ib, n);
        }
    }
    o
}

fn pct(a: f64, b: f64) -> f64 {
    if a == 0.0 {
        0.0
    } else {
        100.0 * (b - a) / a
    }
}

// ------------------------------------------------------------------- loop --
struct Preset {
    input: &'static str,
    data: &'static str,
    secs: u64,
    start: f64,
    dur: f64,
}

fn preset(name: &str) -> Preset {
    match name {
        // Inner Ward save, first fights at 120 fps; combat in 150-210 s.
        "fight7" => Preset { input: "fight7.txt", data: "data-iw", secs: 300, start: 150.0, dur: 60.0 },
        // Load the only save, then idle in the field from about 70 s.
        "loadonly" => Preset { input: "loadonly.txt", data: "data-iw", secs: 200, start: 110.0, dur: 60.0 },
        // Save 030 alone: the refinery cutscene after load.
        "cutmark" => Preset { input: "cutmark.txt", data: "data-030", secs: 200, start: 90.0, dur: 60.0 },
        _ => die(&format!("unknown preset {name} (fight7, loadonly, cutmark)")),
    }
}

struct Args {
    pos: Vec<String>,
    kv: HashMap<String, Vec<String>>,
    flags: HashSet<String>,
}

fn parse_args(args: &[String]) -> Args {
    let mut a = Args { pos: Vec::new(), kv: HashMap::new(), flags: HashSet::new() };
    let mut i = 0;
    while i < args.len() {
        let s = &args[i];
        if let Some(k) = s.strip_prefix("--") {
            if matches!(k, "no-stacks" | "keep") {
                a.flags.insert(k.to_string());
            } else {
                let v = args.get(i + 1).cloned().unwrap_or_else(|| die(&format!("--{k} needs a value")));
                a.kv.entry(k.to_string()).or_default().push(v);
                i += 1;
            }
        } else {
            a.pos.push(s.clone());
        }
        i += 1;
    }
    a
}

impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.kv.get(k).and_then(|v| v.last()).map(|s| s.as_str())
    }
    fn num(&self, k: &str, d: f64) -> f64 {
        self.get(k).map(|s| s.parse().unwrap_or_else(|_| die(&format!("--{k}: not a number")))).unwrap_or(d)
    }
}

fn to_posix(p: &str) -> String {
    // A:/x or A:\x -> /a/x for Git Bash.
    let p = p.replace('\\', "/");
    let b = p.as_bytes();
    if b.len() >= 2 && b[1] == b':' {
        format!("/{}{}", (b[0] as char).to_ascii_lowercase(), &p[2..])
    } else {
        p
    }
}

fn cmd_loop(a: &Args) {
    let tag = a.get("tag").unwrap_or_else(|| die("--tag required"));
    let exe = PathBuf::from(a.get("exe").unwrap_or_else(|| die("--exe required")));
    let pr = preset(a.get("preset").unwrap_or("fight7"));
    let run_dir = a.get("run-dir").unwrap_or(DEFAULT_RUN_DIR).replace('\\', "/");
    let input = a.get("input").unwrap_or(pr.input).to_string();
    let data = a.get("data").map(|s| s.to_string()).unwrap_or_else(|| format!("{run_dir}/{}", pr.data));
    let secs = a.num("secs", pr.secs as f64) as u64;
    let start = a.num("start", pr.start);
    let dur = a.num("dur", pr.dur);
    let interval = a.num("interval-ms", 2.0) as u64;
    let fps_arg = a.get("fps").unwrap_or("120");
    let out_dir = PathBuf::from(a.get("out-dir").map(|s| s.to_string()).unwrap_or_else(|| format!("{run_dir}/prof")));
    fs::create_dir_all(&out_dir).unwrap();
    let syms = Symbols::load(&exe);

    let pidfile = PathBuf::from(format!("{run_dir}/win-{tag}.pid"));
    let logfile = PathBuf::from(format!("{run_dir}/win-{tag}.log"));
    let _ = fs::remove_file(&pidfile);
    let mut envs: Vec<String> = vec![
        format!("FFXII_FPS={fps_arg}"),
        "FFXII_SPEEDLOG=1".into(),
    ];
    if let Some(v) = a.kv.get("env") {
        envs.extend(v.iter().cloned());
    }
    let mut cmd = Command::new(GIT_BASH);
    cmd.arg(format!("{}/run-win.sh", to_posix(&run_dir)))
        .arg(tag)
        .arg(&input)
        .arg(secs.to_string())
        .args(&envs)
        .env("FFXII_WIN_EXE", to_posix(&exe.to_string_lossy()))
        .env("FFXII_DATA", &data)
        .env("FFXII_RUN_DIR", to_posix(&run_dir))
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    eprintln!("[profile] {tag}: {} {input}, {secs} s, sampling {start}-{} s, {}", exe.display(), start + dur, envs.join(" "));
    let launched = Instant::now();
    let mut child = cmd.spawn().unwrap_or_else(|e| die(&format!("bash: {e}")));

    let pid = loop {
        if let Ok(s) = fs::read_to_string(&pidfile) {
            if let Ok(p) = s.trim().parse::<u32>() {
                break p;
            }
        }
        if let Ok(Some(st)) = child.try_wait() {
            die(&format!("run ended before a pid appeared ({st})"));
        }
        if launched.elapsed().as_secs() > 60 {
            die("no pid file after 60 s");
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let mut proc_ = Proc::open(pid);
    while launched.elapsed().as_secs_f64() < start {
        if let Ok(Some(st)) = child.try_wait() {
            die(&format!("run ended at {:.0} s, before the window ({st})", launched.elapsed().as_secs_f64()));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    proc_.refresh_modules();
    let s = sample(&mut proc_, dur, interval, !a.flags.contains("no-stacks"), 0.02, Some(&logfile));
    proc_.refresh_modules();
    let frames = match s.speed.fps() {
        Some((fps, detail)) => Frames { fps, detail },
        None => {
            eprintln!("[profile] fewer than 3 [speed] lines in the window; ms per frame use fps 0");
            Frames { fps: 0.0, detail: "no speed lines".into() }
        }
    };
    let reps = build_reports(&proc_, &syms, &s);
    let prefix = out_dir.join(tag);
    let tsv = write_reports(&prefix, &exe, &reps, &s, &frames, a.num("min-pct", 0.05));
    for t in s.threads.values() {
        unsafe {
            CloseHandle(t.h);
        }
    }
    unsafe {
        CloseHandle(proc_.h);
    }
    // Let the run finish (run-win.sh kills it at --secs) and keep its tail.
    let out = child.wait_with_output().unwrap();
    let tail = String::from_utf8_lossy(&out.stdout);
    let log = fs::read_to_string(&logfile).unwrap_or_default();
    let fatal = log.lines().filter(|l| l.contains("FATAL") || l.contains("fatal:")).take(3).collect::<Vec<_>>();
    let mut extra = format!("\nrun log {}\n{}", logfile.display(), tail.trim_end());
    if fatal.is_empty() {
        extra.push_str("\nno FATAL line in the log\n");
    } else {
        extra.push_str(&format!("\nFATAL in the log: {}\n", fatal.join(" | ")));
    }
    print!("{extra}");
    let sum = PathBuf::from(format!("{}.summary.txt", prefix.display()));
    let mut f = fs::OpenOptions::new().append(true).open(&sum).unwrap();
    let _ = f.write_all(extra.as_bytes());
    if let Some(base) = a.get("baseline") {
        let d = diff(Path::new(base), &tsv, a.num("top", 25.0) as usize);
        let dp = PathBuf::from(format!("{}.diff.txt", prefix.display()));
        fs::write(&dp, &d).unwrap();
        print!("\n{d}");
    }
    println!("\nwrote {}", tsv.display());
}

fn cmd_sample(a: &Args) {
    let pid: u32 = a.get("pid").unwrap_or_else(|| die("--pid required")).parse().unwrap_or_else(|_| die("bad --pid"));
    let exe = PathBuf::from(a.get("exe").unwrap_or_else(|| die("--exe required")));
    let prefix = PathBuf::from(a.get("out").unwrap_or_else(|| die("--out required")));
    let syms = Symbols::load(&exe);
    let mut proc_ = Proc::open(pid);
    let log = a.get("log").map(PathBuf::from);
    let s = sample(&mut proc_, a.num("dur", 30.0), a.num("interval-ms", 2.0) as u64, !a.flags.contains("no-stacks"), 0.02, log.as_deref());
    let frames = match (a.get("fps").and_then(|x| x.parse().ok()), s.speed.fps()) {
        (Some(f), _) => Frames { fps: f, detail: "fps given".into() },
        (None, Some((fps, detail))) => Frames { fps, detail },
        _ => Frames { fps: 0.0, detail: "no speed lines".into() },
    };
    proc_.refresh_modules();
    let reps = build_reports(&proc_, &syms, &s);
    write_reports(&prefix, &exe, &reps, &s, &frames, a.num("min-pct", 0.05));
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = argv.first() else {
        eprintln!(
            "usage:\n  ffxii-profile loop --tag T --exe EXE [--preset fight7|loadonly|cutmark] [--baseline OLD.tsv]\n\
             \x20                  [--start S] [--dur D] [--secs N] [--fps R] [--env K=V]... [--no-stacks]\n\
             \x20 ffxii-profile sample --pid P --exe EXE --out PREFIX [--dur D] [--log LOG] [--fps F]\n\
             \x20 ffxii-profile diff A.tsv B.tsv [--top N]"
        );
        std::process::exit(2);
    };
    let a = parse_args(&argv[1..]);
    match cmd.as_str() {
        "loop" => cmd_loop(&a),
        "sample" => cmd_sample(&a),
        "diff" => {
            if a.pos.len() != 2 {
                die("diff needs two TSV files");
            }
            print!("{}", diff(Path::new(&a.pos[0]), Path::new(&a.pos[1]), a.num("top", 25.0) as usize));
        }
        _ => die(&format!("unknown command {cmd}")),
    }
}
