use super::*;

fn put(b: &mut [u8], off: usize, v: &[u8]) {
    b[off..off + v.len()].copy_from_slice(v);
}
fn u32b(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}

/// A small PE32+ whose RVAs equal its file offsets. `text_name` names the code section, `text`
/// replaces its bytes, `extra` is written as ASCII text at 0x700.
fn build(text_name: &str, text: &[u8], extra: &str, with_import: bool) -> Vec<u8> {
    let mut b = vec![0u8; 0xC00];
    put(&mut b, 0, b"MZ");
    put(&mut b, 0x3C, &u32b(0x80));
    put(&mut b, 0x80, b"PE\0\0");
    let c = 0x84;
    put(&mut b, c, &0x8664u16.to_le_bytes());
    put(&mut b, c + 2, &3u16.to_le_bytes());
    put(&mut b, c + 4, &1573552087u32.to_le_bytes());
    put(&mut b, c + 16, &240u16.to_le_bytes());
    put(&mut b, c + 18, &0x0022u16.to_le_bytes());
    let o = c + 20;
    put(&mut b, o, &0x20Bu16.to_le_bytes());
    put(&mut b, o + 16, &u32b(0x400)); // entry
    put(&mut b, o + 24, &0x1_4000_0000u64.to_le_bytes());
    put(&mut b, o + 68, &2u16.to_le_bytes());
    put(&mut b, o + 70, &0x8160u16.to_le_bytes());
    put(&mut b, o + 108, &u32b(16));
    let d = o + 112;
    if with_import {
        put(&mut b, d + 8, &u32b(0x600));
        put(&mut b, d + 12, &u32b(40));
    }
    put(&mut b, d + 24, &u32b(0xA00));
    put(&mut b, d + 28, &u32b(36));
    let s = o + 240;
    let sec = |b: &mut Vec<u8>, i: usize, name: &str, va: u32, size: u32, flags: u32| {
        let p = s + i * 40;
        put(b, p, name.as_bytes());
        put(b, p + 8, &u32b(size));
        put(b, p + 12, &u32b(va));
        put(b, p + 16, &u32b(size));
        put(b, p + 20, &u32b(va));
        put(b, p + 36, &u32b(flags));
    };
    sec(&mut b, 0, text_name, 0x400, 0x200, 0x6000_0020);
    sec(&mut b, 1, ".rdata", 0x600, 0x400, 0x4000_0040);
    sec(&mut b, 2, ".pdata", 0xA00, 0x200, 0x4000_0040);
    put(&mut b, 0x400, &vec![0xCC; 0x200]);
    put(&mut b, 0x400, text);
    if with_import {
        put(&mut b, 0x600, &u32b(0x640)); // OriginalFirstThunk
        put(&mut b, 0x600 + 12, &u32b(0x680)); // name
        put(&mut b, 0x600 + 16, &u32b(0x640));
        put(&mut b, 0x640, &0x6A0u64.to_le_bytes());
        put(&mut b, 0x680, b"d3d11.dll\0");
        put(&mut b, 0x6A0 + 2, b"D3D11CreateDevice\0");
    }
    put(&mut b, 0x700, extra.as_bytes());
    // Unwind infos: plain, with exception handler, chained.
    put(&mut b, 0x800, &[0x01, 0, 0, 0]);
    put(&mut b, 0x808, &[0x09, 0, 0, 0]);
    put(&mut b, 0x80C, &u32b(0x410));
    put(&mut b, 0x814, &[0x21, 0, 0, 0]);
    for (i, (bg, en, ui)) in [(0x400u32, 0x410u32, 0x800u32), (0x410, 0x430, 0x808), (0x430, 0x440, 0x814)].iter().enumerate() {
        put(&mut b, 0xA00 + i * 12, &u32b(*bg));
        put(&mut b, 0xA00 + i * 12 + 4, &u32b(*en));
        put(&mut b, 0xA00 + i * 12 + 8, &u32b(*ui));
    }
    b
}

fn plain() -> Vec<u8> {
    build(".text", &[0x90; 0x40], "lua_pushcclosure PhyreEngine inflate 1.2.11 ", true)
}

#[test]
fn parses_headers_imports_and_unwind() {
    let (pe, an) = inspect(&plain(), "t.exe", None).unwrap();
    assert!(pe.is64);
    assert_eq!(pe.image_base, 0x1_4000_0000);
    assert_eq!(pe.sections.len(), 3);
    assert_eq!(pe.imports.len(), 1);
    assert_eq!(pe.imports[0].dll, "d3d11.dll");
    assert_eq!(pe.imports[0].functions, vec![Ok("D3D11CreateDevice".to_string())]);
    let u = &pe.unwind;
    assert_eq!((u.entries, u.chained, u.functions.len()), (3, 1, 2));
    assert_eq!(u.with_exception_handler, 1);
    assert_eq!(u.handlers.get(&0x410), Some(&1));
    assert_eq!(an.report["verdict"]["status"], "feasible");
    assert_eq!(an.report["anti_tamper"]["level"], "none-observed");
    assert!(an.findings.is_empty());
}

#[test]
fn detects_middleware_and_apis() {
    let (_, an) = inspect(&plain(), "t.exe", None).unwrap();
    let names: Vec<&str> = an.report["middleware"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"Lua") && names.contains(&"PhyreEngine") && names.contains(&"zlib"), "{names:?}");
    let zl = an.report["middleware"].as_array().unwrap().iter().find(|m| m["name"] == "zlib").unwrap();
    assert_eq!(zl["version"], "1.2.11");
    let apis: Vec<&str> = an.report["apis"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap()).collect();
    assert!(apis.contains(&"Direct3D 11"), "{apis:?}");
}

#[test]
fn seeds_function_map_from_unwind_table() {
    let (pe, _) = inspect(&plain(), "t.exe", None).unwrap();
    let t = functions_tsv(&pe);
    let rows: Vec<&str> = t.lines().collect();
    assert_eq!(rows[0], "entry\tmin\tmax\tchunks\tthunk\tnoreturn\tcallconv\tname");
    assert_eq!(rows.len(), 3, "{t}");
    assert_eq!(rows[1], "140000400\t140000400\t14000040F\t1\t0\t0\tunknown\tFUN_140000400");
    assert_eq!(rows[2].split('\t').nth(2), Some("14000042F"));
    assert_eq!(exports_tsv(&pe), "va\tkind\tmangled\tdemangled\n");
}

#[test]
fn flags_packer_section_and_high_entropy_code() {
    let noise: Vec<u8> = (0..0x200u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    let (_, an) = inspect(&build(".vmp0", &noise, "", true), "p.exe", None).unwrap();
    assert_eq!(an.report["verdict"]["status"], "review");
    assert_eq!(an.report["anti_tamper"]["level"], "review");
    let kinds: Vec<&str> = an.report["anti_tamper"]["indicators"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"protector-section-name"), "{kinds:?}");
    assert!(kinds.contains(&"high-entropy-code"), "{kinds:?}");
    assert!(an.findings.iter().any(|f| f.0 == "anti-tamper"));
}

#[test]
fn unity_player_is_not_a_lift_target() {
    let (_, an) = inspect(&build(".text", &[0x90; 8], "UnityPlayer mono_jit_init", true), "u.exe", None).unwrap();
    assert_eq!(an.report["verdict"]["status"], "not-applicable");
}

#[test]
fn handlers_classify_imports() {
    let h = Handlers::parse_list("d3d11.dll!D3D11CreateDevice x86\n");
    let (_, an) = inspect(&plain(), "t.exe", Some(&h)).unwrap();
    assert_eq!(an.report["imports"]["by_dll"][0]["functions"][0]["handler"], "x86-only");
    assert!(an.findings.iter().any(|f| f.0 == "import-handlers"));
    let h2 = Handlers::parse_list("d3d11.dll!D3D11CreateDevice\n");
    let (_, an2) = inspect(&plain(), "t.exe", Some(&h2)).unwrap();
    assert_eq!(an2.report["imports"]["by_dll"][0]["functions"][0]["handler"], "handled");
}

#[test]
fn rejects_non_pe_and_truncated_input() {
    assert!(Pe::parse(b"hello").is_err());
    let mut b = plain();
    b.truncate(0x90);
    assert!(Pe::parse(&b).is_err());
}

#[test]
fn inspect_json_matches_reference_shape() {
    let (pe, _) = inspect(&plain(), "t.exe", None).unwrap();
    let j = pe.inspect_json("t.exe");
    assert_eq!(j["exception_entry_count"], 3);
    assert_eq!(j["imported_function_count"], 1);
    assert_eq!(j["directories"]["import"]["rva"], 0x600);
    assert_eq!(j["pe_timestamp_utc"], "2019-11-12T09:48:07+00:00");
    assert_eq!(diff_json("", &j, &j), Vec::<String>::new());
    let mut k = j.clone();
    k["file_size"] = json!(1);
    assert_eq!(diff_json("", &j, &k).len(), 1);
}

#[test]
fn adapter_skeleton_has_no_paths_without_exe() {
    let files = adapter_files("demo", "<GAME_EXE>", "<GAME_DIR>");
    assert_eq!(files.len(), 3);
    assert_eq!(files[0].0, "demo.json");
    for (_, body) in &files {
        assert!(serde_json::from_str::<Value>(body).is_ok());
        assert!(!body.contains("Users") && !body.contains("C:\\"), "{body}");
    }
}

#[test]
fn adapter_skeleton_writes_and_refuses_overwrite() {
    let dir = std::env::temp_dir().join(format!("gtx-recompkit-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let args: Vec<String> = ["--adapter-skeleton", "Demo Game", "--out", dir.to_str().unwrap()].iter().map(|s| s.to_string()).collect();
    assert_eq!(run(&args), 0);
    assert!(dir.join("demo-game.json").exists() && dir.join("demo-game-scenario.json").exists());
    assert_eq!(run(&args), 1);
    let mut forced = args.clone();
    forced.push("--force".into());
    assert_eq!(run(&forced), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wsl_paths() {
    assert_eq!(wsl_path("D:/work/SwARc"), ["", "mnt", "d", "work", "SwARc"].join("/"));
    assert_eq!(wsl_path("/opt/x"), "/opt/x");
}

#[test]
fn full_run_writes_the_plan_folder() {
    let dir = std::env::temp_dir().join(format!("gtx-recompkit-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let exe = dir.join("game.exe");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&exe, plain()).unwrap();
    let out = dir.join("out");
    let args: Vec<String> = [exe.to_str().unwrap(), "--out", out.to_str().unwrap(), "--swarc", "/nonexistent"].iter().map(|s| s.to_string()).collect();
    assert_eq!(run(&args), 0);
    for f in ["report.json", "report.md", "LIFT-PLAN.md", "lift.sh", "target.json", "imports.json", "maps/functions.tsv", "maps/jumptables.tsv", "maps/exports.tsv", "maps/lifter.manifest"] {
        assert!(out.join(f).exists(), "{f}");
    }
    let rep: Value = serde_json::from_str(&std::fs::read_to_string(out.join("report.json")).unwrap()).unwrap();
    assert_eq!(rep["lift_plan"]["seeded_function_rows"], 2);
    assert!(!std::fs::read_to_string(out.join("report.json")).unwrap().contains("game.exe\\"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(run(&["/no/such/file.exe".to_string()]), 2);
}
