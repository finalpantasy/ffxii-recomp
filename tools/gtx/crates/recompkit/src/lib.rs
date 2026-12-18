//! gtx new-recomp: inspect a Windows PE game exe and write a feasibility report plus the first lift
//! plan (the symbol maps and manifest SwARc's lifter reads, and the WSL commands to run it).
//! `--adapter-skeleton` scaffolds the `games/<name>*.json` adapter files. See README.md.
//!
//! ```text
//! gtx new-recomp EXE [--out DIR] [--name NAME] [--swarc DIR] [--handlers FILE] [--compare-pe REF.json]
//! gtx new-recomp --adapter-skeleton NAME [--exe EXE] [--out DIR] [--force]
//! ```
pub mod pe;
pub mod sigs;

use gtx_core::{flag, opt, positional, Report, USAGE};
use gtx_importwatch::{handlers_from_dir, Handlers, Key};
use pe::Pe;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const VALUED: &[&str] = &["--out", "--name", "--swarc", "--handlers", "--compare-pe", "--adapter-skeleton", "--exe"];
const DEFAULT_SWARC: &str = "F:/AI/Recomps/ref/SwARc";
const USAGE_TEXT: &str = "EXE [--out DIR] [--name NAME] [--swarc DIR] [--handlers FILE] [--compare-pe REF.json] | --adapter-skeleton NAME [--exe EXE] [--out DIR] [--force]";

pub fn run(args: &[String]) -> i32 {
    if flag(args, "--help") || flag(args, "-h") {
        return gtx_core::usage("new-recomp", USAGE_TEXT);
    }
    if let Some(name) = opt(args, "--adapter-skeleton") {
        return adapter_skeleton(&name, args);
    }
    let pos = positional(args, VALUED);
    let Some(exe) = pos.first() else {
        return gtx_core::usage("new-recomp", USAGE_TEXT);
    };
    match analyze(Path::new(exe), args) {
        Ok(r) => r.finish(),
        Err(e) => {
            eprintln!("gtx new-recomp: {e}");
            USAGE
        }
    }
}

fn stem_of(p: &Path) -> String {
    let s = p.file_stem().and_then(|s| s.to_str()).unwrap_or("game");
    let c: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    c.trim_matches('-').to_string()
}

fn hex8(v: u64) -> String {
    format!("{v:08X}")
}

pub struct Analysis {
    pub report: Value,
    pub findings: Vec<(String, String, Value)>,
}

/// Everything except file output. Used by `analyze` and by the tests.
pub fn inspect(data: &[u8], file_name: &str, handlers: Option<&Handlers>) -> Result<(Pe, Analysis), String> {
    let pe = Pe::parse(data)?;
    let hay = sigs::Haystack::new(data);
    let mut findings: Vec<(String, String, Value)> = vec![];
    let middleware = sigs::middleware(&pe, data, &hay);
    let apis = sigs::apis(&pe, &hay);
    let tamper = sigs::anti_tamper(&pe, &hay);
    for i in tamper["indicators"].as_array().unwrap() {
        if i["severity"] == "warn" {
            findings.push(("anti-tamper".into(), i["detail"].as_str().unwrap_or("").to_string(), i.clone()));
        }
    }
    for w in &pe.warnings {
        findings.push(("parse-warning".into(), w.clone(), json!({})));
    }
    let (fb, vs) = pe.code_bytes();
    let code: Vec<Value> = sigs::exec_sections(&pe)
        .iter()
        .map(|s| json!({"name": s.name, "file_bytes": s.raw_size, "virtual_bytes": s.virtual_size, "entropy": s.entropy, "int3_ratio": s.int3_ratio}))
        .collect();
    let u = &pe.unwind;
    let top_handlers: Vec<Value> = {
        let mut v: Vec<(&u32, &u64)> = u.handlers.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1));
        v.iter().take(8).map(|(h, c)| json!({"handler_va": format!("0x{:X}", **h as u64 + pe.image_base), "functions": c})).collect()
    };
    let clr = pe.dir("14").0 != 0;
    let has = |n: &str| middleware.iter().any(|m| m["name"] == n);
    let engine_mw: Vec<&str> = middleware.iter().filter(|m| m["category"] == "engine").filter_map(|m| m["name"].as_str()).collect();

    let mut reasons: Vec<String> = vec![];
    let status = if !matches!(pe.machine, 0x8664 | 0x14c) {
        reasons.push(format!("machine 0x{:04x} is not x86 or x86-64; SwARc has separate lifters for other CPUs", pe.machine));
        "unsupported"
    } else if clr {
        reasons.push("managed .NET image: there is no native game code to lift; use managed tooling".into());
        "not-applicable"
    } else if has("Unity player") && (has("Mono runtime") || has("IL2CPP")) {
        reasons.push(format!(
            "Unity player ({}): game logic lives in {}, not in this exe; lifting the player is the wrong target, use the managed or IL2CPP tooling",
            if has("Mono runtime") { "Mono" } else { "IL2CPP" },
            if has("Mono runtime") { "managed assemblies" } else { "GameAssembly.dll" }
        ));
        "not-applicable"
    } else if tamper["level"] == "review" {
        reasons.push("protection indicators need the owner's decision before any lift (see anti_tamper)".into());
        "review"
    } else {
        reasons.push(format!("ordinary {} PE with no protection signature.", if pe.is64 { "x86-64" } else { "x86" }));
        "feasible"
    };
    if status == "feasible" || status == "review" {
        if pe.is64 && u.entries == 0 {
            reasons.push("No .pdata unwind table: function boundaries need Ghidra.".into());
        }
        if !pe.is64 {
            reasons.push("PE32 has no unwind table, so functions.tsv needs Ghidra.".into());
        }
    }
    let reloc = pe.dir("base_relocation").1;

    let mut missing: Vec<String> = vec![];
    let mut x86only: Vec<String> = vec![];
    let imports_json: Vec<Value> = pe
        .imports
        .iter()
        .map(|i| {
            let fns: Vec<Value> = i
                .functions
                .iter()
                .map(|f| {
                    let name = match f {
                        Ok(n) => n.clone(),
                        Err(o) => format!("#{o}"),
                    };
                    let mut v = json!({"name": name});
                    if let Some(h) = handlers {
                        let k = Key::new(&i.dll, &name);
                        let st = match h.lookup(&k) {
                            None => {
                                missing.push(k.text());
                                "no-handler"
                            }
                            Some(true) => "handled",
                            Some(false) => {
                                x86only.push(k.text());
                                "x86-only"
                            }
                        };
                        v["handler"] = json!(st);
                    }
                    v
                })
                .collect();
            json!({"dll": i.dll, "function_count": fns.len(), "functions": fns})
        })
        .collect();
    if handlers.is_some() && pe.is64 {
        let n = missing.len() + x86only.len();
        if n > 0 {
            findings.push((
                "import-handlers".into(),
                format!("{n} import(s) have no x64 handler in the runtime ({} missing, {} x86-only); gtx importwatch lists them", missing.len(), x86only.len()),
                json!({}),
            ));
        }
    }

    let tls: Vec<Value> = pe.tls_callbacks.iter().map(|v| json!(format!("0x{v:X}"))).collect();
    let report = json!({
        "tool": "new-recomp",
        "target": {
            "file_name": file_name, "file_size": pe.file_size, "sha256": pe.sha256,
            "format": if pe.is64 { "PE32+" } else { "PE32" }, "machine": format!("0x{:04x}", pe.machine),
            "timestamp_utc": pe::iso_utc(pe.timestamp), "image_base": format!("0x{:X}", pe.image_base),
            "entry_va": format!("0x{:X}", pe.image_base + pe.entry_rva as u64),
            "entry_section": pe.section_of(pe.entry_rva).map(|s| s.name.clone()),
            "subsystem": pe.subsystem, "dll_characteristics": format!("0x{:04x}", pe.dll_characteristics),
            "aslr_dynamic_base": pe.dll_characteristics & 0x40 != 0, "base_relocation_bytes": reloc,
            "pdb_reference": pe.codeview.as_ref().map(|c| json!({"file": c.pdb_file, "guid": c.guid, "age": c.age})),
        },
        "verdict": {"status": status, "reasons": reasons},
        "sections": pe.sections.iter().map(|s| json!({"name": s.name, "va": format!("0x{:X}", pe.image_base + s.virtual_address as u64),
            "virtual_size": s.virtual_size, "raw_size": s.raw_size, "flags": format!("0x{:08x}", s.characteristics),
            "executable": s.executable(), "entropy": s.entropy})).collect::<Vec<_>>(),
        "code": {"sections": code, "file_backed_bytes": fb, "virtual_bytes": vs},
        "unwind": {
            "entries": u.entries, "unchained_functions": u.functions.len(), "chained_entries": u.chained,
            "with_exception_handler": u.with_exception_handler, "with_termination_handler": u.with_termination_handler,
            "distinct_handlers": u.handlers.len(), "top_handlers": top_handlers,
            "unreadable": u.unreadable, "outside_code": u.outside_code, "covered_bytes": u.covered_bytes,
            "code_coverage": if fb > 0 { Some(u.covered_bytes as f64 / fb as f64) } else { None },
            "tls_callbacks": tls,
        },
        "imports": {"dll_count": pe.imports.len(), "function_count": pe.imported_function_count(),
            "delay_dll_count": pe.delay_imports.len(), "delay_function_count": pe.delay_imports.iter().map(|i| i.functions.len()).sum::<usize>(),
            "handler_check": handlers.map(|_| json!({"missing": missing.len(), "x86_only": x86only.len()})),
            "by_dll": imports_json},
        "exports": {"count": pe.exports.len(), "forwarders": pe.exports.iter().filter(|e| e.forwarder.is_some()).count()},
        "middleware": middleware, "apis": apis, "engine_hint": engine_mw,
        "runtime": sigs::runtime_hints(&pe),
        "anti_tamper": tamper,
        "parse_warnings": pe.warnings,
    });
    Ok((pe, Analysis { report, findings }))
}

fn analyze(exe: &Path, args: &[String]) -> Result<Report, String> {
    let data = std::fs::read(exe).map_err(|e| format!("{}: {e}", exe.display()))?;
    let file_name = exe.file_name().and_then(|s| s.to_str()).unwrap_or("game.exe").to_string();
    let swarc = opt(args, "--swarc").unwrap_or_else(|| DEFAULT_SWARC.to_string());
    let handlers = if let Some(p) = opt(args, "--handlers") {
        Some(Handlers::parse_list(&std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?))
    } else if Path::new(&swarc).is_dir() {
        handlers_from_dir(Path::new(&swarc)).ok().filter(|h| !h.is_empty())
    } else {
        None
    };
    let (pe, mut an) = inspect(&data, &file_name, handlers.as_ref()).map_err(|e| format!("{}: {e}", exe.display()))?;
    let name = opt(args, "--name").unwrap_or_else(|| stem_of(exe));
    let out: PathBuf = opt(args, "--out").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("recompkit-{name}-{}", &pe.sha256[..8])));
    std::fs::create_dir_all(out.join("maps")).map_err(|e| format!("{}: {e}", out.display()))?;

    let ours = pe.inspect_json(&file_name);
    let mut compare = Value::Null;
    if let Some(p) = opt(args, "--compare-pe") {
        let refv: Value = serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?).map_err(|e| format!("{p}: {e}"))?;
        let diffs = diff_json("", &ours, &refv);
        compare = json!({"reference": Path::new(&p).file_name().and_then(|s| s.to_str()), "differences": diffs.len(), "first": diffs.iter().take(10).collect::<Vec<_>>()});
        for d in diffs.iter().take(20) {
            an.findings.push(("pe-mismatch".into(), d.clone(), json!({})));
        }
    }

    let functions = functions_tsv(&pe);
    let exports = exports_tsv(&pe);
    let manifest = manifest_skeleton(&pe, &name);
    let nfun = functions.lines().count() - 1;
    let wr = |rel: &str, text: &str| -> Result<(), String> { std::fs::write(out.join(rel), text).map_err(|e| format!("{rel}: {e}")) };
    wr("maps/functions.tsv", &functions)?;
    wr("maps/jumptables.tsv", "jmp\ttargets\n")?;
    wr("maps/exports.tsv", &exports)?;
    wr("maps/lifter.manifest", &manifest)?;
    wr("lift.sh", &lift_script(&name, &swarc))?;
    wr("target.json", &(serde_json::to_string_pretty(&ours).unwrap() + "\n"))?;
    wr("imports.json", &(serde_json::to_string_pretty(&an.report["imports"]).unwrap() + "\n"))?;
    let mut rep = an.report.clone();
    rep["lift_plan"] = json!({
        "seeded_function_rows": nfun, "source": if pe.is64 { ".pdata unwind table (unchained entries)" } else { "none (PE32: run Ghidra)" },
        "jumptables": "empty; SwARc recovers jump tables itself, Ghidra rows only add or correct (see LIFT-PLAN.md)",
        "files": ["maps/functions.tsv", "maps/jumptables.tsv", "maps/exports.tsv", "maps/lifter.manifest", "lift.sh", "LIFT-PLAN.md", "target.json", "imports.json", "report.md"],
        "swarc": swarc,
    });
    if !compare.is_null() {
        rep["compare_pe"] = compare;
    }
    wr("report.json", &(serde_json::to_string_pretty(&rep).unwrap() + "\n"))?;
    wr("report.md", &report_md(&rep))?;
    wr("LIFT-PLAN.md", &lift_plan_md(&rep, &name, &swarc))?;

    let mut r = Report::new("new-recomp");
    r.summary = json!({
        "out_dir": out.display().to_string(), "verdict": rep["verdict"], "target": rep["target"],
        "code_file_backed_bytes": rep["code"]["file_backed_bytes"], "unwind_entries": rep["unwind"]["entries"],
        "imported_dlls": pe.imports.len(), "imported_functions": pe.imported_function_count(),
        "middleware": rep["middleware"].as_array().map(|a| a.iter().map(|m| m["name"].clone()).collect::<Vec<_>>()),
        "apis": rep["apis"].as_array().map(|a| a.iter().map(|m| m["name"].clone()).collect::<Vec<_>>()),
        "anti_tamper": rep["anti_tamper"]["level"], "seeded_function_rows": nfun, "compare_pe": rep.get("compare_pe"),
    });
    let status = rep["verdict"]["status"].as_str().unwrap_or("");
    if status != "feasible" {
        r.finding("verdict", format!("{status}: {}", rep["verdict"]["reasons"][0].as_str().unwrap_or("")), json!({}));
    }
    for (k, m, d) in an.findings {
        r.finding(&k, m, d);
    }
    eprintln!("gtx new-recomp: wrote {}", out.display());
    Ok(r)
}

/// Differences between two JSON documents; floats compare within 1e-9.
pub fn diff_json(path: &str, a: &Value, b: &Value) -> Vec<String> {
    let mut out = vec![];
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                let p = format!("{path}/{k}");
                match (x.get(k), y.get(k)) {
                    (Some(l), Some(r)) => out.extend(diff_json(&p, l, r)),
                    _ => out.push(format!("{p}: present on one side only")),
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: length {} vs {}", x.len(), y.len()));
            }
            for (i, (l, r)) in x.iter().zip(y).enumerate() {
                out.extend(diff_json(&format!("{path}[{i}]"), l, r));
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            let (l, r) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));
            if (l - r).abs() > 1e-9 * l.abs().max(1.0) {
                out.push(format!("{path}: {x} vs {y}"));
            }
        }
        _ => {
            if a != b {
                out.push(format!("{path}: {a} vs {b}"));
            }
        }
    }
    out
}

pub fn functions_tsv(pe: &Pe) -> String {
    let mut s = String::from("entry\tmin\tmax\tchunks\tthunk\tnoreturn\tcallconv\tname\n");
    let mut rows: Vec<(u64, u64)> = pe
        .unwind
        .functions
        .iter()
        .filter(|(b, _)| *b != 0)
        .map(|&(b, e)| (pe.image_base + b as u64, pe.image_base + e.max(b + 1) as u64 - 1))
        .collect();
    let entry = pe.image_base + pe.entry_rva as u64;
    if pe.section_of(pe.entry_rva).map_or(false, |s| s.executable()) && !rows.iter().any(|r| r.0 == entry) {
        rows.push((entry, entry));
    }
    rows.sort();
    rows.dedup_by_key(|r| r.0);
    for (b, e) in rows {
        let _ = writeln!(s, "{}\t{}\t{}\t1\t0\t0\tunknown\tFUN_{}", hex8(b), hex8(b), hex8(e), hex8(b));
    }
    s
}

pub fn exports_tsv(pe: &Pe) -> String {
    let mut s = String::from("va\tkind\tmangled\tdemangled\n");
    for e in pe.exports.iter().filter(|e| e.forwarder.is_none()) {
        let kind = if pe.section_of(e.rva).map_or(false, |s| s.executable()) { "func" } else { "data" };
        let name = e.name.clone().unwrap_or_else(|| format!("ord{}", e.ordinal));
        let dem = if name.starts_with('?') { "" } else { name.as_str() };
        let _ = writeln!(s, "{}\t{kind}\t{name}\t{dem}", hex8(pe.image_base + e.rva as u64));
    }
    s
}

pub fn manifest_skeleton(pe: &Pe, name: &str) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {name} lifter manifest skeleton from gtx new-recomp (image base 0x{:X}).", pe.image_base);
    s.push_str("# Directives the lifter reads: entry, name, resume, setjmp, jumptable, crt, tailcall, probe, hook, replace,\n");
    s.push_str("# native, host, entry_hooks (SwARc tools/lifter_x86/program.cpp, Program::LoadManifest). Add lines as the\n");
    s.push_str("# first lift and boot show what is needed; every line should say why it is there.\n\n");
    s.push_str("# Uncomment so native-module hooks also catch direct calls between lifted functions (costs speed):\n# entry_hooks\n\n");
    if !pe.tls_callbacks.is_empty() {
        s.push_str("# TLS callbacks run from the loader, so nothing in lifted code calls them.\n");
        for v in &pe.tls_callbacks {
            let _ = writeln!(s, "entry {} TLS_callback_{}", hex8(*v), hex8(*v));
        }
        s.push('\n');
    }
    for f in ["__intrinsic_setjmp", "_setjmp3", "_setjmp"] {
        if pe.imports_any_name(f) {
            let _ = writeln!(s, "# The exe imports {f}: add `setjmp <import thunk VA> <DLL>::{f}` once the thunk is known (its callers resume after it).");
        }
    }
    for f in ["memcpy", "memmove", "memset", "memcmp", "strncmp", "sqrtf"] {
        if pe.imports_any_name(f) {
            let _ = writeln!(s, "# The exe imports {f}: after profiling, `crt <stub or slot VA> {f}` inlines the calls (see gtx importwatch log).");
        }
    }
    s
}

pub fn lift_script(name: &str, swarc: &str) -> String {
    let wsl = wsl_path(swarc);
    let t = r#"#!/usr/bin/env bash
# First-lift commands for @NAME@, generated by gtx new-recomp. Run inside WSL. Read-only on the SwARc checkout:
# the lifter is built in an out-of-tree build directory and nothing is written next to the game exe.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SWARC="${SWARC:-@WSL@}"
BUILD="${SWARC_BUILD:-$HOME/swarc-build}"
: "${GAME_EXE:?set GAME_EXE to the local game exe path (an /mnt/<drive>/... path in WSL)}"
OUT="${1:-$HERE/generated}"
shift || true

# 1. Build the lifter once (needs cmake, ninja and clang or gcc in WSL).
if [[ ! -x "$BUILD/tools/lifter_x86/recomp_lift" ]]; then
  cmake -S "$SWARC" -B "$BUILD" -G Ninja -DCMAKE_BUILD_TYPE=Release
  ninja -C "$BUILD" recomp_lift
fi
LIFTER="$BUILD/tools/lifter_x86/recomp_lift"

# 2. Smoke test: lift only the entry-point function and what it calls directly.
if [[ "${SMOKE:-0}" == 1 ]]; then
  ENTRY="$(awk 'NR==1{next} {print $1; exit}' "$HERE/maps/functions.tsv")"
  exec "$LIFTER" --exe "$GAME_EXE" --symbols "$HERE/maps" --manifest "$HERE/maps/lifter.manifest" --out "$OUT-smoke" --only "${ONLY:-$ENTRY}"
fi

# 3. Full lift (same invocation as tools/lift_ffxii.sh).
exec "$LIFTER" --exe "$GAME_EXE" --symbols "$HERE/maps" --manifest "$HERE/maps/lifter.manifest" --out "$OUT" "$@"
"#;
    t.replace("@NAME@", name).replace("@WSL@", &wsl)
}

fn wsl_path(p: &str) -> String {
    let b = p.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        format!("/mnt/{}{}", (b[0] as char).to_ascii_lowercase(), p[2..].replace('\\', "/"))
    } else {
        p.replace('\\', "/")
    }
}

fn kb(n: u64) -> String {
    format!("{:.1} MB", n as f64 / 1048576.0)
}

fn report_md(r: &Value) -> String {
    let t = &r["target"];
    let mut s = String::new();
    let _ = writeln!(s, "# {}: recomp feasibility\n", t["file_name"].as_str().unwrap_or(""));
    let reasons = r["verdict"]["reasons"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
    let _ = writeln!(s, "**Verdict: {}.** {reasons}\n", r["verdict"]["status"].as_str().unwrap_or(""));
    let _ = writeln!(s, "## Target\n\n- {} {}, {} bytes, SHA-256 `{}`", t["format"].as_str().unwrap_or(""), t["machine"].as_str().unwrap_or(""), t["file_size"], t["sha256"].as_str().unwrap_or(""));
    let _ = writeln!(s, "- Built {}, image base {}, entry {} in {}", t["timestamp_utc"].as_str().unwrap_or(""), t["image_base"].as_str().unwrap_or(""), t["entry_va"].as_str().unwrap_or(""), t["entry_section"].as_str().unwrap_or("?"));
    if !t["pdb_reference"].is_null() {
        let _ = writeln!(s, "- References PDB `{}` (not shipped)", t["pdb_reference"]["file"].as_str().unwrap_or(""));
    }
    let _ = writeln!(s, "\n## Code\n\n- Executable file-backed bytes: {} ({} in memory)", r["code"]["file_backed_bytes"], r["code"]["virtual_bytes"]);
    for c in r["code"]["sections"].as_array().into_iter().flatten() {
        let _ = writeln!(s, "  - `{}`: {} in file, entropy {:.2}", c["name"].as_str().unwrap_or(""), kb(c["file_bytes"].as_u64().unwrap_or(0)), c["entropy"].as_f64().unwrap_or(0.0));
    }
    let u = &r["unwind"];
    let _ = writeln!(
        s,
        "\n## Unwind and exception metadata\n\n- {} runtime-function entries ({} unchained functions, {} chained); {} with an exception handler, {} with a termination handler, {} distinct handlers",
        u["entries"], u["unchained_functions"], u["chained_entries"], u["with_exception_handler"], u["with_termination_handler"], u["distinct_handlers"]
    );
    if let Some(c) = u["code_coverage"].as_f64() {
        let _ = writeln!(s, "- Unwind entries cover {:.1}% of the executable file bytes", c * 100.0);
    }
    for h in u["top_handlers"].as_array().into_iter().flatten().take(3) {
        let _ = writeln!(s, "  - handler {} used by {} functions", h["handler_va"].as_str().unwrap_or(""), h["functions"]);
    }
    let i = &r["imports"];
    let _ = writeln!(s, "\n## Imports\n\n- {} functions from {} DLLs ({} delay-load functions)", i["function_count"], i["dll_count"], i["delay_function_count"]);
    if !i["handler_check"].is_null() {
        let _ = writeln!(s, "- Against the SwARc handlers: {} missing, {} x86-only", i["handler_check"]["missing"], i["handler_check"]["x86_only"]);
    }
    for d in i["by_dll"].as_array().into_iter().flatten() {
        let _ = writeln!(s, "  - `{}`: {}", d["dll"].as_str().unwrap_or(""), d["function_count"]);
    }
    let _ = writeln!(s, "\n## Middleware and APIs\n");
    for m in r["middleware"].as_array().into_iter().flatten() {
        let _ = writeln!(s, "- {} ({}, {}){}", m["name"].as_str().unwrap_or(""), m["category"].as_str().unwrap_or(""), m["confidence"].as_str().unwrap_or(""), m["version"].as_str().map(|v| format!(", version {v}")).unwrap_or_default());
    }
    for m in r["apis"].as_array().into_iter().flatten() {
        let _ = writeln!(s, "- {} ({}): {}", m["name"].as_str().unwrap_or(""), m["category"].as_str().unwrap_or(""), m["via"].as_str().unwrap_or(""));
    }
    let a = &r["anti_tamper"];
    let _ = writeln!(s, "\n## Anti-tamper indicators: {}\n", a["level"].as_str().unwrap_or(""));
    for x in a["indicators"].as_array().into_iter().flatten() {
        let _ = writeln!(s, "- [{}] {}: {}", x["severity"].as_str().unwrap_or(""), x["kind"].as_str().unwrap_or(""), x["detail"].as_str().unwrap_or(""));
    }
    if a["indicators"].as_array().map_or(true, |v| v.is_empty()) {
        let _ = writeln!(s, "- none observed");
    }
    let _ = writeln!(s, "\n{}", a["note"].as_str().unwrap_or(""));
    s
}

fn lift_plan_md(r: &Value, name: &str, swarc: &str) -> String {
    let wsl = wsl_path(swarc);
    let lp = &r["lift_plan"];
    let t = r#"# First lift plan: @NAME@

Verdict from the inspection: **@STATUS@**. Everything below is read-only on the SwARc checkout and the game
folder; game files never go into git.

## What was seeded

- `maps/functions.tsv`: @ROWS@ rows from @SRC@. Names are `FUN_<VA>`; thunk, noreturn and chunk columns are
  defaults (0, 0, 1). Ghidra output replaces this file when you have it.
- `maps/jumptables.tsv`: header only. The lifter recovers jump tables from the image; add Ghidra rows or
  `jumptable` manifest lines only where a boot shows a wrong or missing table.
- `maps/exports.tsv`: the PE export table (`func` or `data` rows).
- `maps/lifter.manifest`: skeleton with TLS-callback entries and hints about setjmp and CRT imports.

## Commands (WSL, lifter at `@WSL@`)

```bash
export GAME_EXE=/mnt/<drive>/path/to/the/game.exe     # the owner's own copy
SMOKE=1 bash lift.sh                                  # builds the lifter, lifts the entry function only
bash lift.sh generated                                # full lift into ./generated
```

`lift.sh` builds `recomp_lift` in `$SWARC_BUILD` (default `~/swarc-build`), never inside the checkout. The first
full FFXII lift (8 MB of `.text`) took about an hour; relifts after manifest edits take about a minute because
the lifter rewrites only files whose text changed.

## Optional: Ghidra maps (better boundaries, names, thunks, jump tables)

```bash
bash /usr/share/ghidra/support/analyzeHeadless <projdir> <project> -import "$GAME_EXE" -scriptPath @WSL@/tools/ghidra \
  -postScript ExportFunctions.java maps/functions.tsv -postScript ExportJumpTables.java maps/jumptables.tsv
```

## After the first lift

1. Compile the generated C++ against the SwARc runtime and run the SwARc fixture suite.
2. Run the import audit and write handlers for what is missing: `imports.json` lists each import with its
   handler state when the SwARc sources were found (`gtx importwatch static` gives the same view).
3. Establish a vanilla baseline before any optimization or replacement.
4. Scaffold the adapter files with `gtx new-recomp --adapter-skeleton @NAME@` and start recording scenarios.

Protection: anti-tamper level is **@TAMPER@**. This tool only reports indicators; it never removes or bypasses
a protection.
"#;
    t.replace("@NAME@", name)
        .replace("@STATUS@", r["verdict"]["status"].as_str().unwrap_or(""))
        .replace("@ROWS@", &lp["seeded_function_rows"].to_string())
        .replace("@SRC@", lp["source"].as_str().unwrap_or(""))
        .replace("@WSL@", &wsl)
        .replace("@TAMPER@", r["anti_tamper"]["level"].as_str().unwrap_or(""))
}

// ---------------------------------------------------------------- adapter skeleton

fn adapter_skeleton(name: &str, args: &[String]) -> i32 {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' }).collect();
    if clean.is_empty() {
        return gtx_core::usage("new-recomp", "--adapter-skeleton NAME needs a name");
    }
    let out = PathBuf::from(opt(args, "--out").unwrap_or_else(|| "games".into()));
    let (exe, game_dir) = match opt(args, "--exe") {
        Some(e) => {
            let p = PathBuf::from(&e);
            (e.replace('\\', "/"), p.parent().map(|d| d.display().to_string().replace('\\', "/")).unwrap_or_default())
        }
        None => ("<GAME_EXE>".to_string(), "<GAME_DIR>".to_string()),
    };
    let files = adapter_files(&clean, &exe, &game_dir);
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("gtx new-recomp: {}: {e}", out.display());
        return USAGE;
    }
    let mut written = vec![];
    let mut skipped = vec![];
    for (fname, body) in files {
        let p = out.join(&fname);
        if p.exists() && !flag(args, "--force") {
            skipped.push(fname);
            continue;
        }
        if let Err(e) = std::fs::write(&p, body) {
            eprintln!("gtx new-recomp: {}: {e}", p.display());
            return USAGE;
        }
        written.push(fname);
    }
    let mut r = Report::new("new-recomp");
    r.summary = json!({"mode": "adapter-skeleton", "name": clean, "out_dir": out.display().to_string(), "written": written, "skipped_existing": skipped,
        "note": if exe.starts_with('<') { "placeholders <GAME_EXE>/<GAME_DIR> are for you to fill in; keep real paths out of committed files" } else { "this file holds local paths from --exe; do not commit it to a public repo" }});
    for s in &skipped {
        r.finding("exists", format!("{s} already exists; pass --force to overwrite"), json!({}));
    }
    r.finish()
}

pub fn adapter_files(name: &str, exe: &str, game_dir: &str) -> Vec<(String, String)> {
    let adapter = json!({
        "name": name,
        "root": "<REPO_ROOT>",
        "exe": exe,
        "game_dir": game_dir,
        "recomp": {"maps": "analysis/maps", "manifest": "analysis/maps/lifter.manifest", "swarc": DEFAULT_SWARC},
        "hookpoints": "analysis/maps/hookpoints.tsv",
        "save_layout": "analysis/formats/save.md",
        "modlint": {"ruleset": name, "tables": {}}
    });
    let scenario = json!({
        "name": name,
        "scenario": {"exe": "<RUNTIME_EXE>", "game_dir": game_dir, "data": "<RUN_DATA_DIR>", "dev_tool": "<DEV_TOOL_EXE>"}
    });
    let symbols = json!({
        "name": name, "root": "<REPO_ROOT>",
        "symbols": [
            {"kind": "functions", "path": "analysis/maps/functions.tsv"},
            {"kind": "hookpoints", "path": "analysis/maps/hookpoints.tsv"},
            {"kind": "docs", "path": "analysis"}
        ]
    });
    let p = |v: &Value| serde_json::to_string_pretty(v).unwrap() + "\n";
    vec![
        (format!("{name}.json"), p(&adapter)),
        (format!("{name}-scenario.json"), p(&scenario)),
        (format!("{name}-symbols.json"), p(&symbols)),
    ]
}

#[cfg(test)]
mod tests;
