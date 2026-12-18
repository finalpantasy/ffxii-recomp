//! hotprof: sampling profiler for the FFXII recomp (Windows host build).
//!
//! Suspends each thread of a running ffxii_recomp.exe at a fixed rate,
//! walks its host stack with dbghelp (the exe's .pdata unwind tables) and
//! ranks, per thread:
//!   leaf   the function the thread was executing (exe symbol or dll!export)
//!   owner  the innermost lifted game function on the stack (f_XXXXXXXX),
//!          so runtime helpers and system calls count toward their caller
//!   incl   every distinct lifted function on the stack (inclusive time)
//! Wait samples (thread blocked in an Nt*Wait*/Delay/Remove call) count as
//! idle and are left out of the busy rankings.
//!
//! Usage:
//!   hotprof --exe <ffxii_recomp.exe> (--pid N | --pidfile F) [--delay S]
//!           [--secs N] [--hz H] [--depth D] [--top K] --out <prefix>
//! Writes <prefix>.txt (report) and <prefix>.tsv (thread kind name samples pct).

mod unwind;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use object::{Object, ObjectSymbol, SymbolKind};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HMODULE};
use windows_sys::Win32::Media::timeBeginPeriod;
use windows_sys::Win32::System::Diagnostics::Debug::{GetThreadContext, CONTEXT};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::ProcessStatus::{
    EnumProcessModulesEx, GetModuleBaseNameW, GetModuleInformation, LIST_MODULES_ALL, MODULEINFO,
};
use windows_sys::Win32::System::Threading::{
    GetThreadTimes, OpenProcess, OpenThread, ResumeThread, SuspendThread, PROCESS_QUERY_INFORMATION,
    PROCESS_VM_READ, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

const CONTEXT_FULL_AMD64: u32 = 0x0010_000B;

struct Args {
    exe: String,
    pid: Option<u32>,
    pidfile: Option<String>,
    delay: f64,
    secs: f64,
    hz: f64,
    depth: usize,
    top: usize,
    out: String,
    // --stacks: sample every thread, waiting ones too, and report each thread's
    // most common whole stack (where a hung process waits).
    stacks: bool,
    // --overlap: per tick, which sampled threads were busy; reports how the
    // busiest threads overlap and where each one waits.
    overlap: bool,
}

fn parse_args() -> Args {
    let mut a = Args {
        exe: String::new(),
        pid: None,
        pidfile: None,
        delay: 0.0,
        secs: 30.0,
        hz: 250.0,
        depth: 48,
        top: 30,
        out: "hotprof".into(),
        stacks: false,
        overlap: false,
    };
    let v: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < v.len() {
        let val = || v.get(i + 1).cloned().unwrap_or_else(|| die(&format!("{} needs a value", v[i])));
        match v[i].as_str() {
            "--stacks" => {
                a.stacks = true;
                i += 1;
                continue;
            }
            "--overlap" => {
                a.overlap = true;
                i += 1;
                continue;
            }
            "--exe" => a.exe = val(),
            "--pid" => a.pid = Some(val().parse().unwrap_or_else(|_| die("bad --pid"))),
            "--pidfile" => a.pidfile = Some(val()),
            "--delay" => a.delay = val().parse().unwrap_or_else(|_| die("bad --delay")),
            "--secs" => a.secs = val().parse().unwrap_or_else(|_| die("bad --secs")),
            "--hz" => a.hz = val().parse().unwrap_or_else(|_| die("bad --hz")),
            "--depth" => a.depth = val().parse().unwrap_or_else(|_| die("bad --depth")),
            "--top" => a.top = val().parse().unwrap_or_else(|_| die("bad --top")),
            "--out" => a.out = val(),
            "-h" | "--help" => {
                println!("hotprof --exe EXE (--pid N | --pidfile F) [--delay S] [--secs N] [--hz H] [--depth D] [--top K] [--stacks] [--overlap] --out PREFIX");
                std::process::exit(0);
            }
            o => die(&format!("unknown argument {o}")),
        }
        i += 2;
    }
    if a.exe.is_empty() {
        die("--exe is required");
    }
    a
}

fn die(msg: &str) -> ! {
    eprintln!("hotprof: {msg}");
    std::process::exit(2)
}

/// Text symbols of the exe, sorted by VA (preferred image base).
struct ExeSyms {
    image_base: u64,
    addrs: Vec<u64>,
    names: Vec<String>,
}

impl ExeSyms {
    fn load(path: &str) -> ExeSyms {
        let data = std::fs::read(path).unwrap_or_else(|e| die(&format!("read {path}: {e}")));
        let file = object::File::parse(&*data).unwrap_or_else(|e| die(&format!("parse {path}: {e}")));
        let image_base = file.relative_address_base();
        let mut v: Vec<(u64, String)> = file
            .symbols()
            .filter(|s| s.kind() == SymbolKind::Text && s.address() != 0)
            .filter_map(|s| s.name().ok().map(|n| (s.address(), short_name(n))))
            .collect();
        v.sort_by_key(|p| p.0);
        v.dedup_by_key(|p| p.0);
        ExeSyms {
            image_base,
            addrs: v.iter().map(|p| p.0).collect(),
            names: v.into_iter().map(|p| p.1).collect(),
        }
    }
    fn lookup(&self, va: u64) -> Option<usize> {
        match self.addrs.binary_search(&va) {
            Ok(i) => Some(i),
            Err(0) => None,
            Err(i) => Some(i - 1),
        }
    }
}

/// `_ZN6recomp3gen10f_00628B40ERNS_3CtxE` -> `f_00628B40`; other names stay
/// mangled (pipe the report through c++filt to read them).
fn short_name(n: &str) -> String {
    if let Some(p) = n.find("f_00") {
        let s = &n[p..];
        if s.len() >= 10 && s[2..10].bytes().all(|b| b.is_ascii_hexdigit()) && n.contains("recomp3gen") {
            return s[..10].to_string();
        }
    }
    n.to_string()
}

fn modules(h: HANDLE) -> Vec<unwind::Module> {
    let mut mods: Vec<HMODULE> = vec![std::ptr::null_mut(); 1024];
    let mut needed = 0u32;
    let mut out = Vec::new();
    unsafe {
        if EnumProcessModulesEx(h, mods.as_mut_ptr(), (mods.len() * 8) as u32, &mut needed, LIST_MODULES_ALL) == 0 {
            return out;
        }
        for &m in mods.iter().take((needed as usize / 8).min(mods.len())) {
            let mut mi: MODULEINFO = std::mem::zeroed();
            if GetModuleInformation(h, m, &mut mi, std::mem::size_of::<MODULEINFO>() as u32) == 0 {
                continue;
            }
            let mut buf = [0u16; 260];
            let n = GetModuleBaseNameW(h, m, buf.as_mut_ptr(), buf.len() as u32) as usize;
            let name = String::from_utf16_lossy(&buf[..n]);
            let exe = name.to_ascii_lowercase().ends_with(".exe");
            let base = mi.lpBaseOfDll as u64;
            out.push(unwind::Module::load(h, base, base + mi.SizeOfImage as u64, name, !exe));
        }
    }
    out
}

fn thread_ids(pid: u32) -> Vec<u32> {
    let mut v = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap.is_null() || snap as isize == -1 {
            return v;
        }
        let mut te: THREADENTRY32 = std::mem::zeroed();
        te.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        if Thread32First(snap, &mut te) != 0 {
            loop {
                if te.th32OwnerProcessID == pid {
                    v.push(te.th32ThreadID);
                }
                if Thread32Next(snap, &mut te) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    v
}

/// Kernel + user time of a thread, 100 ns units.
fn thread_cpu(ht: HANDLE) -> u64 {
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut c, mut e, mut k, mut u) = (z, z, z, z);
    unsafe {
        if GetThreadTimes(ht, &mut c, &mut e, &mut k, &mut u) == 0 {
            return 0;
        }
    }
    let f = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    f(k) + f(u)
}

#[repr(C, align(16))]
struct AlignedCtx(CONTEXT);

/// Suspends the thread, walks up to `depth` frames, resumes it.
fn sample(hp: HANDLE, ht: HANDLE, mods: &mut [unwind::Module], depth: usize, pcs: &mut Vec<u64>) -> bool {
    pcs.clear();
    unsafe {
        if SuspendThread(ht) == u32::MAX {
            return false;
        }
        let mut ctx: AlignedCtx = std::mem::zeroed();
        ctx.0.ContextFlags = CONTEXT_FULL_AMD64;
        let ok = GetThreadContext(ht, &mut ctx.0) != 0;
        if ok {
            let c = &ctx.0;
            let mut regs = unwind::Regs {
                r: [c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10, c.R11, c.R12, c.R13, c.R14, c.R15],
                rip: c.Rip,
            };
            pcs.push(regs.rip);
            while pcs.len() < depth && unwind::step(hp, mods, &mut regs) {
                pcs.push(regs.rip);
            }
        }
        ResumeThread(ht);
        ok
    }
}

/// dll!export name of an address outside the exe (cached by address).
fn dll_name(mods: &[unwind::Module], pc: u64, cache: &mut HashMap<u64, String>) -> String {
    if let Some(s) = cache.get(&pc) {
        return s.clone();
    }
    let s = match mods.iter().find(|m| pc >= m.base && pc < m.end) {
        Some(m) => m.export_name(pc),
        None => "?!?".to_string(),
    };
    cache.insert(pc, s.clone());
    s
}

fn is_wait(name: &str) -> bool {
    let f = name.rsplit('!').next().unwrap_or(name);
    (f.starts_with("Nt") || f.starts_with("Zw") || f.starts_with("NtUser") || f.starts_with("NtGdi"))
        && ["Wait", "Delay", "Remove", "ReplyWaitReceive", "Yield", "SignalAndWait", "AlertThread"]
            .iter()
            .any(|w| f.contains(w))
}

#[derive(Default)]
struct ThreadStats {
    total: u64,
    wait: u64,
    leaf: HashMap<String, u64>,
    owner: HashMap<String, u64>,
    incl: HashMap<String, u64>,
    stacks: HashMap<String, u64>,
    // Wait samples by "host caller <- lifted owner" (--overlap).
    wait_site: HashMap<String, u64>,
}

fn main() {
    let a = parse_args();
    let syms = ExeSyms::load(&a.exe);
    eprintln!("hotprof: {} text symbols, image base {:#x}", syms.addrs.len(), syms.image_base);

    let pid = match (a.pid, &a.pidfile) {
        (Some(p), _) => p,
        (None, Some(f)) => {
            let t0 = Instant::now();
            loop {
                if let Ok(s) = std::fs::read_to_string(f) {
                    if let Ok(p) = s.trim().parse() {
                        break p;
                    }
                }
                if t0.elapsed() > Duration::from_secs(60) {
                    die("pidfile did not appear within 60 s");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        _ => die("--pid or --pidfile is required"),
    };
    if a.delay > 0.0 {
        std::thread::sleep(Duration::from_secs_f64(a.delay));
    }

    let hp = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if hp.is_null() {
        die(&format!("cannot open process {pid}"));
    }
    unsafe { timeBeginPeriod(1) };
    let mut mods = modules(hp);
    let (exe_lo, exe_hi) = mods
        .iter()
        .find(|m| m.name.to_ascii_lowercase().ends_with(".exe"))
        .map(|m| (m.base, m.end))
        .unwrap_or_else(|| die("exe module not found"));
    let mut last_mods = Instant::now();
    let slide = exe_lo.wrapping_sub(syms.image_base);
    eprintln!("hotprof: pid {pid}, {} modules, exe at {exe_lo:#x} (slide {slide:#x})", mods.len());

    let mut threads: HashMap<u32, HANDLE> = HashMap::new();
    let mut stats: HashMap<u32, ThreadStats> = HashMap::new();
    let mut dll_cache: HashMap<u64, String> = HashMap::new();
    let mut pcs = Vec::with_capacity(a.depth);
    let mut names: Vec<String> = Vec::with_capacity(a.depth);
    let period = Duration::from_secs_f64(1.0 / a.hz);
    let start = Instant::now();
    let mut next = start;
    let mut last_enum = start - Duration::from_secs(10);
    // Threads that used CPU in the last second; only they are sampled
    // (suspending an idle BelowNormal thread on a loaded machine waits for
    // its next time slice). cpu: last kernel+user 100 ns, sum since start.
    let mut active: Vec<u32> = Vec::new();
    let mut cpu_last: HashMap<u32, u64> = HashMap::new();
    let mut cpu_sum: HashMap<u32, u64> = HashMap::new();
    let mut enum_at = start;
    let mut ticks = 0u64;
    let mut sample_time = Duration::ZERO;
    // --overlap: (thread, busy) of every sample, per tick.
    let mut tick_log: Vec<Vec<(u32, bool)>> = Vec::new();

    while start.elapsed().as_secs_f64() < a.secs {
        if last_enum.elapsed() > Duration::from_secs(1) {
            last_enum = Instant::now();
            let ids = thread_ids(pid);
            if ids.is_empty() {
                eprintln!("hotprof: process gone");
                break;
            }
            let dt = enum_at.elapsed().as_nanos() as u64 / 100;
            enum_at = Instant::now();
            active.clear();
            for tid in ids {
                let ht = *threads.entry(tid).or_insert_with(|| unsafe {
                    OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, tid)
                });
                if ht.is_null() {
                    continue;
                }
                let t = thread_cpu(ht);
                if let Some(&prev) = cpu_last.get(&tid) {
                    let d = t.saturating_sub(prev);
                    *cpu_sum.entry(tid).or_default() += d;
                    if dt > 0 && d * 50 > dt || a.stacks {
                        active.push(tid); // over 2% of a core
                    }
                }
                cpu_last.insert(tid, t);
            }
        }
        if last_mods.elapsed() > Duration::from_secs(10) {
            last_mods = Instant::now();
            let fresh = modules(hp);
            for m in fresh {
                if !mods.iter().any(|o| o.base == m.base) {
                    mods.push(m);
                }
            }
        }
        let t0 = Instant::now();
        let mut this_tick: Vec<(u32, bool)> = Vec::new();
        for &tid in active.iter() {
            let ht = threads[&tid];
            if ht.is_null() || !sample(hp, ht, &mut mods, a.depth, &mut pcs) {
                continue;
            }
            names.clear();
            let mut owner: Option<String> = None;
            for (k, &pc) in pcs.iter().enumerate() {
                // Return addresses point after the call; step back one byte.
                let q = if k == 0 { pc } else { pc - 1 };
                let n = if q >= exe_lo && q < exe_hi {
                    match syms.lookup(q.wrapping_sub(slide)) {
                        Some(i) => syms.names[i].clone(),
                        None => "exe!?".to_string(),
                    }
                } else {
                    dll_name(&mods, q, &mut dll_cache)
                };
                if owner.is_none() && n.starts_with("f_00") {
                    owner = Some(n.clone());
                }
                names.push(n);
            }
            let st = stats.entry(tid).or_default();
            st.total += 1;
            let Some(leaf) = names.first() else { continue };
            if a.stacks {
                *st.stacks.entry(names.join(" < ")).or_default() += 1;
            }
            if is_wait(leaf) {
                st.wait += 1;
                if a.overlap {
                    this_tick.push((tid, false));
                    let host = names
                        .iter()
                        .find(|n| {
                            let l = n.to_ascii_lowercase();
                            !(l.starts_with("ntdll") || l.starts_with("kernelbase") || l.starts_with("kernel32"))
                        })
                        .cloned()
                        .unwrap_or_else(|| "?".into());
                    // The lifted frames nearest the wait (up to three).
                    let lifted: Vec<&str> = names.iter().filter(|n| n.starts_with("f_00")).take(3).map(|n| n.as_str()).collect();
                    let o = if lifted.is_empty() { "-".to_string() } else { lifted.join(" < ") };
                    *st.wait_site.entry(format!("{host} <- {o}")).or_default() += 1;
                }
                continue;
            }
            if a.overlap {
                this_tick.push((tid, true));
            }
            *st.leaf.entry(leaf.clone()).or_default() += 1;
            *st.owner.entry(owner.unwrap_or_else(|| "(no lifted frame)".into())).or_default() += 1;
            let mut seen: Vec<&String> = Vec::new();
            for n in names.iter().filter(|n| n.starts_with("f_00")) {
                if !seen.contains(&n) {
                    seen.push(n);
                    *st.incl.entry(n.clone()).or_default() += 1;
                }
            }
        }
        sample_time += t0.elapsed();
        if a.overlap {
            tick_log.push(this_tick);
        }
        ticks += 1;
        next += period;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
    let wall = start.elapsed().as_secs_f64();

    // Report: threads by busy samples.
    let mut order: Vec<(&u32, &ThreadStats)> = stats.iter().collect();
    order.sort_by_key(|(_, s)| std::cmp::Reverse(s.total - s.wait));
    let mut txt = String::new();
    let mut tsv = String::from("thread\tkind\tname\tsamples\tpct_busy\n");
    let _ = writeln!(
        txt,
        "hotprof: pid {pid}, {wall:.1} s, {ticks} ticks ({:.0} Hz), {} threads, sampler {:.1}% of one core",
        ticks as f64 / wall,
        stats.len(),
        100.0 * sample_time.as_secs_f64() / wall
    );
    let _ = writeln!(txt, "busy = not in an Nt*Wait/Delay/Remove call; pct is of the thread's busy samples\n");
    for (tid, s) in order.iter() {
        let busy = s.total - s.wait;
        if busy == 0 {
            continue;
        }
        let cpu = *cpu_sum.get(tid).unwrap_or(&0) as f64 / 1e7 / wall * 100.0;
        let _ = writeln!(
            txt,
            "thread {tid}: CPU {cpu:.1}% of a core; samples {busy} busy of {} ({:.1}%)",
            s.total,
            100.0 * busy as f64 / s.total as f64
        );
    }
    for (tid, s) in order.iter().take(4) {
        let busy = (s.total - s.wait).max(1);
        if s.total == s.wait {
            continue;
        }
        for (kind, map) in [("owner", &s.owner), ("leaf", &s.leaf), ("incl", &s.incl)] {
            let mut v: Vec<(&String, &u64)> = map.iter().collect();
            v.sort_by(|x, y| y.1.cmp(x.1).then(x.0.cmp(y.0)));
            let _ = writeln!(txt, "\n== thread {tid}, {kind} (top {}) ==", a.top);
            for (n, c) in v.iter().take(a.top) {
                let _ = writeln!(txt, "{:6.2}%  {:6}  {n}", 100.0 * **c as f64 / busy as f64, c);
            }
            for (n, c) in v.iter() {
                let _ = writeln!(tsv, "{tid}\t{kind}\t{n}\t{c}\t{:.3}", 100.0 * **c as f64 / busy as f64);
            }
        }
    }
    if a.overlap {
        overlap_report(&mut txt, &order, &stats, &tick_log);
    }
    if a.stacks {
        let mut ids: Vec<&u32> = stats.keys().collect();
        ids.sort();
        for tid in ids {
            let s = &stats[tid];
            let mut v: Vec<(&String, &u64)> = s.stacks.iter().collect();
            v.sort_by(|x, y| y.1.cmp(x.1));
            let _ = writeln!(txt, "\n== thread {tid}: {} samples, {} waiting ==", s.total, s.wait);
            for (n, c) in v.iter().take(3) {
                let _ = writeln!(txt, "{c:6}  {n}");
            }
        }
    }
    std::fs::write(format!("{}.txt", a.out), &txt).unwrap_or_else(|e| die(&format!("write report: {e}")));
    std::fs::write(format!("{}.tsv", a.out), &tsv).unwrap_or_else(|e| die(&format!("write tsv: {e}")));
    print!("{}", txt.lines().take(12).collect::<Vec<_>>().join("\n"));
    println!();
    for h in threads.values() {
        unsafe { CloseHandle(*h) };
    }
    unsafe { CloseHandle(hp) };
}

/// --overlap report: joint busy/wait states of the three busiest threads over
/// the ticks that sampled all three, pairwise overlap, and each one's wait
/// sites (host function that waited, lifted function that called it).
fn overlap_report(txt: &mut String, order: &[(&u32, &ThreadStats)], stats: &HashMap<u32, ThreadStats>, ticks: &[Vec<(u32, bool)>]) {
    let top: Vec<u32> = order.iter().filter(|(_, s)| s.total > s.wait).take(3).map(|(t, _)| **t).collect();
    let state = |t: &Vec<(u32, bool)>, id: u32| t.iter().find(|(x, _)| *x == id).map(|(_, b)| *b);
    let mut joint: HashMap<String, u64> = HashMap::new();
    let mut n = 0u64;
    for t in ticks {
        let st: Vec<Option<bool>> = top.iter().map(|id| state(t, *id)).collect();
        if st.iter().any(|x| x.is_none()) {
            continue;
        }
        n += 1;
        let key: String = st.iter().map(|x| if x.unwrap_or(false) { 'B' } else { '-' }).collect();
        *joint.entry(key).or_default() += 1;
    }
    let _ = writeln!(txt, "\n== overlap of threads {top:?} (B busy, - waiting), {n} ticks ==");
    let mut v: Vec<(&String, &u64)> = joint.iter().collect();
    v.sort_by(|x, y| y.1.cmp(x.1));
    for (k, c) in v {
        let _ = writeln!(txt, "{:6.2}%  {:6}  {k}", 100.0 * *c as f64 / n.max(1) as f64, c);
    }
    for (i, j) in [(0usize, 1usize), (0, 2), (1, 2)] {
        if j >= top.len() {
            continue;
        }
        let mut c = [0u64; 4];
        for t in ticks {
            if let (Some(p), Some(q)) = (state(t, top[i]), state(t, top[j])) {
                c[(!p as usize) * 2 + (!q as usize)] += 1;
            }
        }
        let m = c.iter().sum::<u64>().max(1) as f64;
        let _ = writeln!(
            txt,
            "pair {} / {}: both busy {:.1}%, only first {:.1}%, only second {:.1}%, both waiting {:.1}% ({} ticks)",
            top[i], top[j], 100.0 * c[0] as f64 / m, 100.0 * c[1] as f64 / m, 100.0 * c[2] as f64 / m,
            100.0 * c[3] as f64 / m, m as u64
        );
    }
    for tid in top.iter() {
        let s = &stats[tid];
        let mut v: Vec<(&String, &u64)> = s.wait_site.iter().collect();
        v.sort_by(|x, y| y.1.cmp(x.1));
        let _ = writeln!(txt, "\n== thread {tid}: wait sites ({} wait samples) ==", s.wait);
        for (n, c) in v.iter().take(12) {
            let _ = writeln!(txt, "{:6.2}%  {:6}  {n}", 100.0 * **c as f64 / s.wait.max(1) as f64, c);
        }
    }
}
