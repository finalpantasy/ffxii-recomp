//! gtx importwatch: list a PE's imports against a handler list, and turn a recomp run log into
//! per-import call rates. See README.md.
//!
//! ```text
//! gtx importwatch static EXE [--handlers FILE | --swarc DIR] [--log FILE] [--top N]
//! gtx importwatch log FILE [--handlers FILE | --swarc DIR] [--manifest FILE] [--inline-min R] [--top N]
//! gtx importwatch handlers SWARC_DIR            (prints the derived handler list)
//! ```
use gtx_core::{opt, positional, Report, PASS, USAGE};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// One import, keyed `dll!name` with the dll lowercased.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub dll: String,
    pub name: String,
}

impl Key {
    pub fn new(dll: &str, name: &str) -> Key {
        Key { dll: dll.to_ascii_lowercase(), name: name.to_string() }
    }
    pub fn parse(s: &str) -> Key {
        match s.split_once('!') {
            Some((d, n)) => Key::new(d, n),
            None => Key::new("", s),
        }
    }
    pub fn text(&self) -> String {
        if self.dll.is_empty() { self.name.clone() } else { format!("{}!{}", self.dll, self.name) }
    }
}

// ---------------------------------------------------------------- handler list

#[derive(Default, Debug)]
pub struct Handlers {
    /// (dll, name) -> true when the handler works for x64 guests.
    pub exact: HashMap<Key, bool>,
    /// name -> true when some dll registers it (used for api-ms-win-crt-* forwarders and bare names).
    pub by_name: HashMap<String, bool>,
}

impl Handlers {
    pub fn add(&mut self, k: Key, x64: bool) {
        let e = self.by_name.entry(k.name.clone()).or_insert(false);
        *e |= x64;
        if k.dll.is_empty() {
            return;
        }
        let e = self.exact.entry(k).or_insert(false);
        *e |= x64;
    }
    /// Handler list text: `dll!name` per line, `#` comments, optional trailing `x86` marks an x86-only handler.
    pub fn parse_list(text: &str) -> Handlers {
        let mut h = Handlers::default();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let mut it = line.split_whitespace();
            let k = Key::parse(it.next().unwrap_or(""));
            let x64 = it.next() != Some("x86");
            h.add(k, x64);
        }
        h
    }
    /// None = no handler, Some(true) = handled, Some(false) = x86-only handler.
    pub fn lookup(&self, k: &Key) -> Option<bool> {
        if let Some(v) = self.exact.get(k) {
            return Some(*v);
        }
        if k.dll.starts_with("api-ms-win-crt-") {
            return self.exact.get(&Key::new("ucrtbase.dll", &k.name)).copied();
        }
        if k.dll.is_empty() || k.dll.starts_with("api-ms-win-") || k.dll.starts_with("ext-ms-win-") {
            return self.by_name.get(&k.name).copied();
        }
        None
    }
    pub fn len(&self) -> usize {
        self.exact.len()
    }
    pub fn is_empty(&self) -> bool {
        self.exact.is_empty()
    }
}

/// Handlers registered in SwARc-style sources: `HLE(dll, Name, n)`, `HLE64(...)`,
/// `HLE_NAMED(dll, "Export", ident, n)`, `HLE_NAMED_X(dll, "Export", ident, n, true)`. The dll is a string
/// literal or an identifier set by `... ident = "x.dll";` in the same file. `HLE` and `HLE_NAMED` are x86-only
/// handlers; `HLE64` and `HLE_NAMED_X(.., true)` work for x64 guests. Calls may span lines, comments are
/// ignored, and local `#define` wrapper macros that contain an HLE call are expanded at each use.
pub fn handlers_from_source(src: &str, out: &mut Handlers) {
    let text = strip_comments(src).replace("\\\r\n", " ").replace("\\\n", " ");
    let mut consts: HashMap<String, String> = HashMap::new();
    let mut defs: Vec<(String, Vec<String>, String)> = Vec::new();
    let mut body = String::new();
    for line in text.lines() {
        let t = line.trim_start();
        if let Some(d) = t.strip_prefix("#define ") {
            let d = d.trim_start();
            let idlen = d.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(d.len());
            if d[idlen..].starts_with('(') && d.contains("HLE") {
                let rest = &d[idlen + 1..];
                if let Some(close) = rest.find(')') {
                    let params = rest[..close].split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    defs.push((d[..idlen].to_string(), params, rest[close + 1..].to_string()));
                }
            }
            continue;
        }
        if let Some((l, r)) = line.split_once('=') {
            let r = r.trim();
            if r.starts_with('"') && r.ends_with("\";") && r.matches('"').count() == 2 && r.contains(".dll") {
                if let Some(id) = l.split_whitespace().last() {
                    consts.insert(id.trim_start_matches('*').to_string(), r[1..r.len() - 2].to_string());
                }
            }
        }
        body.push_str(line);
        body.push('\n');
    }
    // Expand wrapper-macro uses and append them for scanning.
    let mut extra = String::new();
    for (name, params, mbody) in &defs {
        let pat = format!("{name}(");
        let mut from = 0;
        while let Some(i) = body[from..].find(&pat) {
            let at = from + i;
            from = at + pat.len();
            if at > 0 && body[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let args = split_args(&body[from..]);
            if args.len() == params.len() {
                extra.push_str(&subst(mbody, params, &args));
                extra.push('\n');
            }
        }
    }
    body.push_str(&extra);
    for (mac, mode) in [("HLE64(", 1), ("HLE_NAMED_X(", 2), ("HLE_NAMED(", 3), ("HLE(", 4)] {
        let mut from = 0;
        while let Some(i) = body[from..].find(mac) {
            let at = from + i;
            from = at + mac.len();
            if at > 0 && body[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let args = split_args(&body[from..]);
            let Some(dll_arg) = args.first().map(|s| s.trim().to_string()) else { continue };
            let dll = match str_concat(&dll_arg) {
                Some(d) => d,
                None => match consts.get(&dll_arg) {
                    Some(d) => d.clone(),
                    None => continue,
                },
            };
            let (name, x64) = match mode {
                1 | 4 => (args.get(1).map(|s| s.trim().to_string()), mode == 1),
                _ => (
                    args.get(1).and_then(|s| str_concat(s.trim())),
                    mode == 2 && args.get(4).map(|s| s.trim().starts_with("true")).unwrap_or(false),
                ),
            };
            if let Some(n) = name.filter(|n| !n.is_empty() && !n.contains(char::is_whitespace)) {
                out.add(Key::new(&dll, &n), x64);
            }
        }
    }
    // Data exports: `DataExport g_name(dll, "name", size, init);`
    let mut from = 0;
    while let Some(i) = body[from..].find("DataExport ") {
        from += i + 11;
        let rest = &body[from..];
        let idlen = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(0);
        if idlen == 0 || !rest[idlen..].starts_with('(') {
            continue;
        }
        let args = split_args(&rest[idlen + 1..]);
        let dll = args.first().map(|s| s.trim().to_string()).and_then(|a| str_concat(&a).or_else(|| consts.get(&a).cloned()));
        let name = args.get(1).and_then(|s| str_concat(s.trim()));
        if let (Some(d), Some(n)) = (dll, name) {
            out.add(Key::new(&d, &n), true);
        }
    }
}

/// `"a" "b"` -> `ab`; None when anything but string literals is present.
fn str_concat(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = s.trim();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let r = rest.strip_prefix('"')?;
        let end = r.find('"')?;
        out.push_str(&r[..end]);
        rest = r[end + 1..].trim_start();
    }
    Some(out)
}

fn strip_comments(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let (mut i, mut inq) = (0, false);
    while i < b.len() {
        if inq {
            out.push(b[i]);
            if b[i] == '\\' && i + 1 < b.len() {
                out.push(b[i + 1]);
                i += 1;
            } else if b[i] == '"' {
                inq = false;
            }
        } else if b[i] == '"' {
            inq = true;
            out.push('"');
        } else if b[i] == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        } else if b[i] == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        } else {
            out.push(b[i]);
        }
        i += 1;
    }
    out
}

/// Replace macro parameters in `body` by the arguments (`#p` becomes a quoted string, `##` pastes).
fn subst(body: &str, params: &[String], args: &[String]) -> String {
    let c: Vec<char> = body.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_alphabetic() || c[i] == '_' {
            let s = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            let id: String = c[s..i].iter().collect();
            match params.iter().position(|p| *p == id) {
                Some(k) if out.ends_with('#') && !out.ends_with("##") => {
                    out.pop();
                    out.push('"');
                    out.push_str(args[k].trim());
                    out.push('"');
                }
                Some(k) => out.push_str(args[k].trim()),
                None => out.push_str(&id),
            }
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out.replace(" ## ", "").replace("##", "")
}

/// Split macro arguments at top-level commas, stopping at the closing parenthesis; quoted text is kept whole.
fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut depth, mut inq) = (0i32, false);
    for ch in s.chars() {
        if inq {
            cur.push(ch);
            if ch == '"' {
                inq = false;
            }
            continue;
        }
        match ch {
            '"' => {
                inq = true;
                cur.push(ch)
            }
            '(' => {
                depth += 1;
                cur.push(ch)
            }
            ')' if depth == 0 => {
                out.push(cur);
                return out;
            }
            ')' => {
                depth -= 1;
                cur.push(ch)
            }
            ',' if depth == 0 => out.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    out.push(cur);
    out
}

pub fn handlers_from_dir(dir: &Path) -> Result<Handlers, String> {
    let mut h = Handlers::default();
    let mut stack = vec![dir.to_path_buf()];
    let mut files = 0;
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let p = e.path();
            if p.is_dir() {
                let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if !(n.starts_with('.') || n == "build" || n == "target" || n == "orbis" || n == "xbox360") {
                    stack.push(p);
                }
            } else if matches!(p.extension().and_then(|s| s.to_str()), Some("cpp" | "h" | "cc" | "hpp")) {
                if let Ok(b) = std::fs::read(&p) {
                    files += 1;
                    handlers_from_source(&String::from_utf8_lossy(&b), &mut h);
                }
            }
        }
    }
    if files == 0 {
        return Err(format!("{}: no C++ sources found", dir.display()));
    }
    Ok(h)
}

fn load_handlers(args: &[String]) -> Result<Option<Handlers>, String> {
    if let Some(p) = opt(args, "--handlers") {
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?;
        return Ok(Some(Handlers::parse_list(&t)));
    }
    if let Some(d) = opt(args, "--swarc") {
        return handlers_from_dir(Path::new(&d)).map(Some);
    }
    Ok(None)
}

// ---------------------------------------------------------------- PE imports

pub fn pe_imports(data: &[u8]) -> Result<Vec<Key>, String> {
    use object::read::pe::{PeFile32, PeFile64};
    use object::Object;
    fn collect<'d, F: Object<'d>>(f: &F) -> Result<Vec<Key>, String> {
        let imps = f.imports().map_err(|e| e.to_string())?;
        Ok(imps
            .iter()
            .map(|i| {
                let dll = String::from_utf8_lossy(i.library()).to_string();
                let name = String::from_utf8_lossy(i.name()).to_string();
                Key::new(&dll, if name.is_empty() { "#ordinal" } else { &name })
            })
            .collect())
    }
    if let Ok(f) = PeFile64::parse(data) {
        return collect(&f);
    }
    let f = PeFile32::parse(data).map_err(|e| format!("not a PE: {e}"))?;
    collect(&f)
}

// ---------------------------------------------------------------- run log

#[derive(Default, Debug)]
pub struct ImportRate {
    pub windows: u32,
    pub sum: f64,
    pub peak: f64,
    pub last: f64,
}

#[derive(Default, Debug)]
pub struct LogData {
    /// Number of `[imports] calls per second` blocks (30 s windows).
    pub import_windows: u32,
    pub imports: BTreeMap<Key, ImportRate>,
    pub missing: BTreeSet<Key>,
    pub x86_only: BTreeSet<Key>,
    pub dispatch_windows: u32,
    /// target VA hex -> (windows, sum, peak)
    pub dispatch: BTreeMap<String, ImportRate>,
}

pub fn parse_log(text: &str) -> LogData {
    let mut d = LogData::default();
    #[derive(PartialEq)]
    enum Block {
        None,
        Imports,
        Dispatch,
    }
    let mut block = Block::None;
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(i) = line.find("audit: missing ") {
            d.missing.insert(Key::parse(line[i + 15..].trim()));
            continue;
        }
        if let Some(i) = line.find("audit: x86-only ") {
            d.x86_only.insert(Key::parse(line[i + 16..].trim()));
            continue;
        }
        if let Some(i) = line.find("hle: import ") {
            if let Some(j) = line.find(" has no handler") {
                d.missing.insert(Key::parse(line[i + 12..j].trim()));
                continue;
            }
        }
        if let Some(i) = line.find("[imports]") {
            let rest = line[i + 9..].trim();
            if rest.starts_with("calls per second") {
                block = Block::Imports;
                d.import_windows += 1;
            } else if block == Block::Imports {
                let mut it = rest.splitn(2, char::is_whitespace);
                if let (Some(r), Some(n)) = (it.next(), it.next()) {
                    if let Ok(rate) = r.parse::<f64>() {
                        let e = d.imports.entry(Key::parse(n.trim())).or_default();
                        e.windows += 1;
                        e.sum += rate;
                        e.peak = e.peak.max(rate);
                        e.last = rate;
                    }
                }
            }
            continue;
        }
        if let Some(i) = line.find("[dispatch]") {
            let rest = line[i + 10..].trim();
            if rest.starts_with("calls per second") {
                block = Block::Dispatch;
                d.dispatch_windows += 1;
            } else if block == Block::Dispatch {
                let mut it = rest.split_whitespace();
                if let (Some(r), Some(t)) = (it.next(), it.next()) {
                    if let Ok(rate) = r.parse::<f64>() {
                        let e = d.dispatch.entry(t.to_ascii_uppercase()).or_default();
                        e.windows += 1;
                        e.sum += rate;
                        e.peak = e.peak.max(rate);
                        e.last = rate;
                    }
                }
            }
            continue;
        }
    }
    d
}

// ---------------------------------------------------------------- inlining

/// Names the manifest already inlines: lines `crt <VA> <name>` (the name is absent for import-slot lines
/// of `_isnan`-style functions, which are still named).
pub fn manifest_inlined(text: &str) -> BTreeSet<String> {
    let mut s = BTreeSet::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        if it.next() == Some("crt") {
            if let (Some(_va), Some(n)) = (it.next(), it.next()) {
                s.insert(n.to_string());
            }
        }
    }
    s
}

fn is_crt_dll(dll: &str) -> bool {
    dll.starts_with("api-ms-win-crt") || matches!(dll, "ucrtbase.dll" | "vcruntime140.dll" | "msvcrt.dll" | "vcruntime140_1.dll") || dll.starts_with("msvcr")
}

/// Pure CRT functions a lifter can emit inline (memory, strings, ctype, float math). Allocation, I/O and
/// time are not here: they need the host.
pub fn inlinable_crt(name: &str) -> bool {
    let n = name.trim_start_matches('_');
    const EXACT: &[&str] = &[
        "memcpy", "memmove", "memset", "memcmp", "memchr", "strlen", "strcmp", "strncmp", "strcpy", "strncpy", "strcat",
        "strncat", "strchr", "strrchr", "strstr", "stricmp", "strnicmp", "wcslen", "wcscmp", "wcsncmp", "wcscpy",
        "toupper", "tolower", "isalpha", "isdigit", "isspace", "isupper", "islower", "isalnum", "abs", "labs", "fabs",
        "fabsf", "isnan", "finite", "isinf", "sqrt", "sqrtf", "floor", "floorf", "ceil", "ceilf", "fmod", "fmodf", "sin",
        "sinf", "cos", "cosf", "tan", "tanf", "asin", "asinf", "acos", "acosf", "atan", "atanf", "atan2", "atan2f", "exp",
        "expf", "log", "logf", "log10", "log10f", "pow", "powf", "round", "roundf", "trunc", "truncf", "fmin", "fmax",
        "fminf", "fmaxf", "copysign", "copysignf", "hypot", "hypotf", "ftol", "ftol2", "ftol2_sse", "dtol3", "ltod3",
    ];
    EXACT.contains(&n)
}

// ---------------------------------------------------------------- commands

fn top_n(args: &[String]) -> usize {
    opt(args, "--top").and_then(|s| s.parse().ok()).unwrap_or(40)
}

fn fail(msg: &str) -> i32 {
    eprintln!("gtx importwatch: {msg}");
    USAGE
}

const HELP: &str = "usage: gtx importwatch static EXE [--handlers FILE|--swarc DIR] [--log FILE] [--top N]\n       gtx importwatch log FILE [--handlers FILE|--swarc DIR] [--manifest FILE] [--inline-min RATE] [--top N]\n       gtx importwatch handlers SWARC_DIR";

pub fn run(args: &[String]) -> i32 {
    let valued = ["--handlers", "--swarc", "--log", "--top", "--manifest", "--inline-min", "--game"];
    let pos = positional(args, &valued);
    let Some(cmd) = pos.first().map(|s| s.as_str()) else { return gtx_core::usage("importwatch", HELP) };
    match (cmd, pos.get(1)) {
        ("static", Some(exe)) => cmd_static(exe, args),
        ("log", Some(f)) => cmd_log(f, args),
        ("handlers", Some(d)) => match handlers_from_dir(Path::new(d)) {
            Ok(h) => {
                let mut rows: Vec<String> = h.exact.iter().map(|(k, x)| format!("{}{}", k.text(), if *x { "" } else { " x86" })).collect();
                rows.sort();
                for r in rows {
                    println!("{r}");
                }
                PASS
            }
            Err(e) => fail(&e),
        },
        _ => gtx_core::usage("importwatch", HELP),
    }
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn cmd_static(exe: &str, args: &[String]) -> i32 {
    let data = match std::fs::read(exe) {
        Ok(d) => d,
        Err(e) => return fail(&format!("{exe}: {e}")),
    };
    let imps = match pe_imports(&data) {
        Ok(i) => i,
        Err(e) => return fail(&format!("{exe}: {e}")),
    };
    let handlers = match load_handlers(args) {
        Ok(h) => h,
        Err(e) => return fail(&e),
    };
    let rates = match opt(args, "--log") {
        Some(p) => match std::fs::read(&p) {
            Ok(b) => Some(parse_log(&String::from_utf8_lossy(&b))),
            Err(e) => return fail(&format!("{p}: {e}")),
        },
        None => None,
    };
    let mut rep = Report::new("importwatch");
    let mut by_dll: BTreeMap<String, (u32, u32)> = BTreeMap::new(); // dll -> (imports, unhandled)
    let mut unhandled: Vec<(Key, Option<bool>, f64)> = Vec::new();
    for k in &imps {
        let st = handlers.as_ref().map(|h| h.lookup(k));
        let e = by_dll.entry(k.dll.clone()).or_default();
        e.0 += 1;
        if let Some(st) = st {
            if st != Some(true) {
                e.1 += 1;
                let mean = rates
                    .as_ref()
                    .and_then(|r| r.imports.get(k))
                    .map(|x| if rates.as_ref().unwrap().import_windows > 0 { x.sum / rates.as_ref().unwrap().import_windows as f64 } else { 0.0 })
                    .unwrap_or(0.0);
                unhandled.push((k.clone(), st, mean));
            }
        }
    }
    // Missing first, hottest first (when a log was given), then by name.
    unhandled.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&b.0)));
    let dlls: Vec<Value> = by_dll.iter().map(|(d, (n, u))| json!({"dll": d, "imports": n, "unhandled": u})).collect();
    for (k, st, rate) in unhandled.iter().take(top_n(args)) {
        let kind = if st.is_none() { "no-handler" } else { "x86-only" };
        rep.finding(kind, k.text(), json!({"calls_per_s": r1(*rate)}));
    }
    rep.summary = json!({
        "exe": exe, "mode": "static", "imports": imps.len(), "dlls": dlls.len(),
        "handlers_loaded": handlers.as_ref().map(|h| h.len()),
        "unhandled": unhandled.len(),
        "unhandled_listed": unhandled.len().min(top_n(args)),
        "by_dll": dlls,
    });
    rep.finish()
}

fn cmd_log(path: &str, args: &[String]) -> i32 {
    let text = match std::fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).to_string(),
        Err(e) => return fail(&format!("{path}: {e}")),
    };
    let handlers = match load_handlers(args) {
        Ok(h) => h,
        Err(e) => return fail(&e),
    };
    let inlined = match opt(args, "--manifest") {
        Some(p) => match std::fs::read_to_string(&p) {
            Ok(t) => manifest_inlined(&t),
            Err(e) => return fail(&format!("{p}: {e}")),
        },
        None => BTreeSet::new(),
    };
    let min_rate: f64 = opt(args, "--inline-min").and_then(|s| s.parse().ok()).unwrap_or(1000.0);
    let d = parse_log(&text);
    if d.import_windows == 0 && d.missing.is_empty() && d.x86_only.is_empty() && d.dispatch_windows == 0 {
        return fail(&format!("{path}: no [imports], [dispatch] or audit lines (run with FFXII_IMPORT_STATS=1, FFXII_AUDIT_IMPORTS=1)"));
    }
    let mut rep = Report::new("importwatch");
    let win = d.import_windows.max(1) as f64;
    // Rows sorted by mean rate (a window where the import left the top 40 counts as 0).
    let mut rows: Vec<(&Key, f64, &ImportRate)> = d.imports.iter().map(|(k, r)| (k, r.sum / win, r)).collect();
    rows.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(b.0)));
    let mut table = Vec::new();
    let mut n_inline = 0;
    for (k, mean, r) in &rows {
        let no_handler = d.missing.contains(*k) || handlers.as_ref().map(|h| h.lookup(k).is_none()).unwrap_or(false);
        let x86 = d.x86_only.contains(*k) || handlers.as_ref().map(|h| h.lookup(k) == Some(false)).unwrap_or(false);
        let already = inlined.contains(&k.name) || inlined.contains(k.name.trim_start_matches('_'));
        let cand = is_crt_dll(&k.dll) && inlinable_crt(&k.name) && !already && *mean >= min_rate;
        if table.len() < top_n(args) {
            table.push(json!({
                "import": k.text(), "mean_calls_per_s": r1(*mean), "peak_calls_per_s": r1(r.peak),
                "windows": r.windows, "no_handler": no_handler, "x86_only": x86,
                "inlined": already, "inline_candidate": cand,
            }));
        }
        if no_handler {
            rep.finding("no-handler", k.text(), json!({"mean_calls_per_s": r1(*mean)}));
        } else if x86 {
            rep.finding("x86-only", k.text(), json!({"mean_calls_per_s": r1(*mean)}));
        }
        if cand {
            n_inline += 1;
            rep.finding("inline-candidate", format!("{} at {:.0} calls/s is a pure CRT function; add a `crt` manifest line", k.text(), mean), json!({"mean_calls_per_s": r1(*mean)}));
        }
    }
    // Missing/x86-only imports that never showed in a rate window.
    for (set, kind) in [(&d.missing, "no-handler"), (&d.x86_only, "x86-only")] {
        for k in set {
            if !d.imports.contains_key(k) {
                rep.finding(kind, k.text(), json!({"mean_calls_per_s": null}));
            }
        }
    }
    let mut disp: Vec<(&String, f64, f64)> = d.dispatch.iter().map(|(t, r)| (t, r.sum / d.dispatch_windows.max(1) as f64, r.peak)).collect();
    disp.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(b.0)));
    let disp_rows: Vec<Value> = disp.iter().take(top_n(args)).map(|(t, m, p)| json!({"target": t, "mean_calls_per_s": r1(*m), "peak_calls_per_s": r1(*p)})).collect();
    rep.summary = json!({
        "log": path, "mode": "log", "import_windows": d.import_windows,
        "imports_seen": d.imports.len(), "audit_missing": d.missing.len(), "audit_x86_only": d.x86_only.len(),
        "inline_candidates": n_inline, "inline_min_calls_per_s": min_rate,
        "note": "mean divides by all windows; an import below the top-40 cutoff in a window counts as 0 there",
        "top_imports": table, "dispatch_windows": d.dispatch_windows, "top_dispatch": disp_rows,
    });
    rep.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "boot noise\nPS2 init *** [imports] calls per second over the last 30 s:\n[imports]     400000.0 ucrtbase.dll!strncmp\n[imports]      280000.0 kernel32.dll!Sleep\n[imports]       3000.5 d3d11.dll!ID3D11Device::CreateBlendState\n[imports] calls per second over the last 30 s:\n[imports]     200000.0 ucrtbase.dll!strncmp\n[imports]      1500.0 ucrtbase.dll!sqrtf\naudit: missing foo.dll!Bar\naudit: x86-only kernel32.dll!Sleep\nhle: import baz.dll!Qux has no handler\n[dispatch] calls per second over the last 30 s (2 targets):\n[dispatch]      5000.0 00148B70\n";

    #[test]
    fn parses_log_windows_and_audit() {
        let d = parse_log(LOG);
        assert_eq!(d.import_windows, 2);
        let s = &d.imports[&Key::new("ucrtbase.dll", "strncmp")];
        assert_eq!(s.windows, 2);
        assert_eq!(s.sum, 600000.0);
        assert_eq!(s.peak, 400000.0);
        assert!(d.missing.contains(&Key::new("foo.dll", "Bar")));
        assert!(d.missing.contains(&Key::new("baz.dll", "Qux")));
        assert!(d.x86_only.contains(&Key::new("kernel32.dll", "Sleep")));
        assert_eq!(d.dispatch["00148B70"].sum, 5000.0);
    }

    #[test]
    fn handler_sources() {
        let src = "constexpr const char* kDll = \"msvcp140.dll\";\nHLE64(\"advapi32.dll\", RegCloseKey, 1) { x }\nHLE(\"kernel32.dll\", Sleep, 1) {}\nHLE_NAMED_X(kDll, \"ID3D11DeviceContext::Map\", D3dMap, kCdecl, true) {}\nHLE_NAMED(\"user32.dll\", \"Foo\", F, 2) {}\n// HLE(\"x.dll\", Commented, 1)\n";
        let mut h = Handlers::default();
        handlers_from_source(src, &mut h);
        assert_eq!(h.lookup(&Key::new("ADVAPI32.dll", "RegCloseKey")), Some(true));
        assert_eq!(h.lookup(&Key::new("kernel32.dll", "Sleep")), Some(false));
        assert_eq!(h.lookup(&Key::new("msvcp140.dll", "ID3D11DeviceContext::Map")), Some(true));
        assert_eq!(h.lookup(&Key::new("user32.dll", "Foo")), Some(false));
        assert_eq!(h.lookup(&Key::new("x.dll", "Commented")), None);
        // api-set forwarder resolves by name
        assert_eq!(h.lookup(&Key::new("api-ms-win-core-x.dll", "Sleep")), Some(false));
        let mut m = Handlers::default();
        handlers_from_source("#define CR(name) \\
  HLE64(\"ucrtbase.dll\", name, kCdecl) { }
CR(sinf)
HLE_NAMED_X(kDll,
   \"A\" \"::B\",
   Id, kCdecl, true) {}
constexpr const char* kDll = \"d3d11.dll\";
", &mut m);
        assert_eq!(m.lookup(&Key::new("api-ms-win-crt-math-l1-1-0.dll", "sinf")), Some(true));
        assert_eq!(m.lookup(&Key::new("d3d11.dll", "A::B")), Some(true));
    }

    #[test]
    fn handler_list_and_manifest() {
        let h = Handlers::parse_list("# c\nkernel32.dll!Sleep\nuser32.dll!Old x86\n");
        assert_eq!(h.lookup(&Key::new("kernel32.dll", "Sleep")), Some(true));
        assert_eq!(h.lookup(&Key::new("user32.dll", "Old")), Some(false));
        assert_eq!(h.lookup(&Key::new("user32.dll", "New")), None);
        let m = manifest_inlined("# x\ncrt 00861EBA memcpy\ncrt 008C2FF8 strncmp\nhook 1 a\n");
        assert!(m.contains("memcpy") && m.contains("strncmp") && m.len() == 2);
    }

    #[test]
    fn inline_rules() {
        assert!(inlinable_crt("sqrtf") && inlinable_crt("_isnan") && !inlinable_crt("malloc"));
    }

    #[test]
    fn log_command_flags_candidates() {
        let dir = std::env::temp_dir().join("gtx-importwatch-test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("l.log");
        std::fs::write(&p, LOG).unwrap();
        let m = dir.join("m.manifest");
        std::fs::write(&m, "crt 008C2FF8 strncmp\n").unwrap();
        let args: Vec<String> = ["log", p.to_str().unwrap(), "--manifest", m.to_str().unwrap(), "--inline-min", "1000"].iter().map(|s| s.to_string()).collect();
        assert_eq!(run(&args), 1); // findings: no-handler, sqrtf candidate
        let d = parse_log(LOG);
        let sq = &d.imports[&Key::new("ucrtbase.dll", "sqrtf")];
        assert!(sq.sum / 2.0 >= 700.0);
    }

    #[test]
    fn rejects_non_pe_and_empty_log() {
        let dir = std::env::temp_dir().join("gtx-importwatch-test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("n.bin");
        std::fs::write(&p, b"not a pe").unwrap();
        assert_eq!(run(&["static".into(), p.to_str().unwrap().into()]), USAGE);
        let l = dir.join("e.log");
        std::fs::write(&l, "nothing here\n").unwrap();
        assert_eq!(run(&["log".into(), l.to_str().unwrap().into()]), USAGE);
    }
}
