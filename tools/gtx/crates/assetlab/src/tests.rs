use super::*;

fn tmp(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("gtx-assetlab-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// A minimal ARGB8 4x4 one-mip PhyreEngine texture in the layout phyre_tex::parse reads.
fn fake_tex(seed: u8) -> Vec<u8> {
    let mut d = vec![0u8; 12];
    d.extend(0u32.to_le_bytes()); // mips - 1, read at 20 bytes before the class name
    d.extend([0u8; 8]);
    d.extend(4u32.to_le_bytes());
    d.extend(4u32.to_le_bytes());
    d.extend(b"PTexture2D\0ARGB8\0");
    d.extend([0u8; 37]);
    for i in 0..64u32 {
        d.push((i as u8).wrapping_mul(7).wrapping_add(seed));
    }
    d
}

#[test]
fn fake_tex_parses() {
    let m = phyre_tex::parse(&fake_tex(1)).unwrap();
    assert_eq!((m.w, m.h, m.mips, m.fmt.as_str()), (4, 4, 1, "ARGB8"));
}

#[test]
fn type_and_glob() {
    assert_eq!(type_of("chara/c1001/tex/c1001.DDS.phyre"), "dds.phyre");
    assert_eq!(type_of("a/b/noext"), "(none)");
    let names: Vec<String> = ["a/x.dds.phyre", "a/y.dae.phyre", "b/z.ebp", "b/w.dds.phyre"].iter().map(|s| s.to_string()).collect();
    assert_eq!(select(&names, "*.dds.phyre", None).len(), 2);
    assert_eq!(select(&names, "*.{dds,dae}.phyre", None).len(), 3);
    assert_eq!(select(&names, "*", Some(2)).len(), 2);
}

#[test]
fn diff_reasons() {
    assert!(first_diff(b"abc", b"abd").contains("same size 3"));
    assert!(first_diff(b"abc", b"abcd").contains("prefix"));
    assert!(first_diff(b"abc", b"xbcd").contains("first byte diff at 0x0"));
}

#[test]
fn builtin_texture_round_trip_is_identical() {
    let c = load_converters(&json!({})).unwrap();
    let t = fake_tex(3);
    let b = round_trip(&c[0], &t, &tmp("tex"), None, 10).unwrap();
    assert_eq!(b.bytes, t);
    assert_eq!(b.regen, Some(true)); // one mip: regeneration equals mip 0
}

#[test]
fn invert_edit_changes_pixels_only() {
    let c = load_converters(&json!({})).unwrap();
    let t = fake_tex(9);
    let b = round_trip(&c[0], &t, &tmp("inv"), Some("invert"), 10).unwrap();
    assert_eq!(b.bytes.len(), t.len());
    assert_ne!(b.bytes, t);
    let m = phyre_tex::parse(&t).unwrap();
    assert_eq!(b.bytes[..m.off], t[..m.off]);
}

#[test]
fn bad_converter_spec_is_rejected() {
    assert!(load_converters(&json!({"assetlab": {"converters": [{"ext": ".x", "to": [], "from": ["a"]}]}})).is_err());
    assert!(load_converters(&json!({"assetlab": {"converters": [{"ext": ".x", "builtin": "nope"}]}})).is_err());
}

#[cfg(windows)]
fn copy_game(from_ok: bool) -> Value {
    let from = if from_ok { json!(["cmd", "/C", "copy", "/Y", "{in}", "{out}"]) } else { json!(["cmd", "/C", "exit", "3"]) };
    json!({"assetlab": {"converters": [{"ext": ".dat", "name": "copy", "to": ["cmd", "/C", "copy", "/Y", "{in}", "{out}"], "to_ext": ".txt", "from": from}]}})
}

#[cfg(windows)]
#[test]
fn external_converter_identical_and_failure() {
    let ok = load_converters(&copy_game(true)).unwrap();
    let b = round_trip(&ok[0], b"hello world", &tmp("ext"), None, 20).unwrap();
    assert_eq!(b.bytes, b"hello world");
    let bad = load_converters(&copy_game(false)).unwrap();
    let e = round_trip(&bad[0], b"x", &tmp("extbad"), None, 20).err().unwrap();
    assert!(e.starts_with("from-open: exit 3"), "{e}");
}

#[test]
fn coverage_table_over_a_folder() {
    let dir = tmp("cov-src");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/a.dds.phyre"), fake_tex(1)).unwrap();
    std::fs::write(dir.join("b.dds.phyre"), fake_tex(2)).unwrap();
    std::fs::write(dir.join("c.dds.phyre"), b"not a texture").unwrap();
    std::fs::write(dir.join("d.ebp"), b"data").unwrap();
    let out = tmp("cov-out");
    let args: Vec<String> = ["coverage", "--dir", dir.to_str().unwrap(), "--glob", "*", "--out", out.to_str().unwrap()].iter().map(|s| s.to_string()).collect();
    let code = run(&args);
    assert_eq!(code, PASS); // c.dds.phyre is outside the converter: reported as unsupported, not a failure
    let rep: Value = serde_json::from_str(&std::fs::read_to_string(out.join("report.json")).unwrap()).unwrap();
    assert_eq!(rep["files"], 4);
    assert_eq!(rep["identical"], 2);
    assert_eq!(rep["differs"], 0);
    assert_eq!(rep["unsupported"], 1);
    assert_eq!(rep["no_converter"], 1);
    let md = std::fs::read_to_string(out.join("coverage.md")).unwrap();
    assert!(md.contains("| ebp |") && md.contains("none yet"));
}

#[test]
fn replace_test_writes_mod_folder() {
    let dir = tmp("rt-src");
    std::fs::create_dir_all(dir.join("chara")).unwrap();
    let t = fake_tex(5);
    std::fs::write(dir.join("chara/a.dds.phyre"), &t).unwrap();
    let mods = tmp("rt-mods");
    let args: Vec<String> = ["replace-test", "--dir", dir.to_str().unwrap(), "--path", "chara/a.dds.phyre", "--mods-out", mods.to_str().unwrap(), "--id", "t1"].iter().map(|s| s.to_string()).collect();
    assert_eq!(run(&args), PASS);
    assert_eq!(std::fs::read(mods.join("t1/files/chara/a.dds.phyre")).unwrap(), t);
    assert!(std::fs::read_to_string(mods.join("t1/mod.ini")).unwrap().contains("id = t1"));
}

#[test]
fn usage_errors() {
    assert_eq!(run(&[]), USAGE);
    assert_eq!(run(&["coverage".into()]), USAGE);
}
