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
    std::fs::write(dir.join("d.mot"), b"data").unwrap();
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
    assert!(md.contains("| mot |") && md.contains("none yet"));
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

// --- text converters (synthetic containers, no game data) ---

fn le(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}

fn s(text: &str) -> Vec<u8> {
    textfmt::encode(text, false).unwrap()
}

/// EBP2 with a text section at 0x80 holding two strings.
fn fake_ebp() -> Vec<u8> {
    let mut d = vec![0u8; 0x80];
    d[..4].copy_from_slice(b"EBP2");
    d[0x18..0x1C].copy_from_slice(&le(0x80));
    let (a, b) = (s("Hello\nthere"), s("Bye"));
    for (off, attr) in [(8u16, 1u16), (8 + a.len() as u16 + 1, 2)] {
        d.extend(off.to_le_bytes());
        d.extend(attr.to_le_bytes());
    }
    for x in [a, b] {
        d.extend(x);
        d.push(0);
    }
    d.resize(0xC0, 0);
    d
}

/// st2e: two 4-byte records and two strings.
fn fake_st2e() -> Vec<u8> {
    let strs = [s("Cure"), s("Potion")];
    let sec = 0x20 + 8;
    let mut body = Vec::new();
    let mut offs = vec![4 + 4 * 3];
    for x in &strs {
        body.extend_from_slice(x);
        body.push(0);
        offs.push(4 + 4 * 3 + body.len() as u32);
    }
    let mut d = b"st2e".to_vec();
    for v in [2, 4, 0x20, 0, sec, 0, 0] {
        d.extend(le(v));
    }
    d.extend([1, 2, 3, 4, 5, 6, 7, 8]);
    for v in [1, 12, 12 + 4 + 4 * 3 + body.len() as u32, 2] {
        d.extend(le(v));
    }
    for o in offs {
        d.extend(le(o));
    }
    d.extend(body);
    while d.len() % 4 != 0 {
        d.push(0);
    }
    d
}

fn fake_words() -> Vec<u8> {
    let entry = |t: &str| {
        let mut e = vec![0, 0];
        e.extend(s(t));
        e.push(0);
        while e.len() % 4 != 0 {
            e.push(0);
        }
        e
    };
    textfmt::words_build(&vec![vec![entry("Sword"), entry("Rod")]])
}

fn text_conv() -> Conv {
    load_converters(&json!({})).unwrap().into_iter().find(|c| c.ext == ".ebp").unwrap()
}

#[test]
fn text_containers_round_trip_through_json() {
    let pack = textfmt::pack_build(&[fake_st2e(), fake_words()]);
    for (name, d, strings) in [("ebp", fake_ebp(), 2), ("st2e", fake_st2e(), 2), ("words", fake_words(), 2), ("pack", pack, 4)] {
        let work = tmp(&format!("text-{name}"));
        let b = round_trip(&text_conv(), &d, &work, None, 10).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(b.bytes, d, "{name}");
        assert_eq!(b.decoded, Some((strings, strings)), "{name}");
        assert!(std::fs::read_to_string(work.join("open.json")).unwrap().contains("units"));
    }
}

#[test]
fn text_edit_in_json_reaches_the_bytes() {
    let d = fake_st2e();
    let (mut v, _) = textconv::to_json(&d).unwrap();
    assert_eq!(v["units"]["s 0"], "Cure");
    v["units"]["s 0"] = json!("Curaga");
    let out = textconv::from_json(&d, &v).unwrap();
    assert_eq!(textconv::to_json(&out).unwrap().0["units"]["s 0"], "Curaga");
    v["units"]["s 9"] = json!("x");
    assert!(textconv::from_json(&d, &v).is_err());
}

#[test]
fn non_text_bin_is_unsupported() {
    let e = round_trip(&text_conv(), b"\x07\x00\x00\x00garbage", &tmp("nontext"), None, 10).err().unwrap();
    assert!(e.starts_with("unsupported: "), "{e}");
}

#[test]
fn plain_text_keeps_bom_and_utf16() {
    let c = load_converters(&json!({})).unwrap().into_iter().find(|c| c.ext == ".txt").unwrap();
    let mut wide = vec![0xFF, 0xFE];
    wide.extend("a\r\nb".encode_utf16().flat_map(|u| u.to_le_bytes()));
    for d in [b"\xEF\xBB\xBFx=1\r\n".to_vec(), wide, b"plain".to_vec()] {
        assert_eq!(round_trip(&c, &d, &tmp("plain"), None, 10).unwrap().bytes, d);
    }
    assert!(round_trip(&c, &[0, 1, 2], &tmp("plain-bin"), None, 10).err().unwrap().starts_with("unsupported: "));
}

#[test]
fn dxt5_decodes_round_trips_and_edits() {
    // one 4x4 block: alpha 200 everywhere, color pure red (RGB565 0xF800)
    let mut t = fake_tex(0);
    let at = t.len() - 64 - 37 - 6;
    t.truncate(at);
    t.extend(b"DXT5\0");
    t.extend([0u8; 37]);
    t.extend([200, 200, 0, 0, 0, 0, 0, 0, 0x00, 0xF8, 0x00, 0xF8, 0, 0, 0, 0]);
    let m = phyre_tex::parse(&t).unwrap();
    assert_eq!(phyre_tex::decode0(&m, &t).unwrap()[..4], [255, 0, 0, 200]);
    let c = load_converters(&json!({})).unwrap();
    assert_eq!(round_trip(&c[0], &t, &tmp("dxt5"), None, 10).unwrap().bytes, t);
    let e = round_trip(&c[0], &t, &tmp("dxt5-inv"), Some("invert"), 10).unwrap().bytes;
    assert_eq!(e.len(), t.len());
    assert_eq!(phyre_tex::decode0(&phyre_tex::parse(&e).unwrap(), &e).unwrap()[..4], [0, 255, 255, 200]);
}

/// A 2x2, two-mip RGBA16F cube map in the PhyreEngine layout.
fn fake_cube() -> Vec<u8> {
    let mut d = vec![0u8; 8];
    for v in [1u32, 1, 0, 2] {
        d.extend(v.to_le_bytes()); // mips - 1 (twice), 0, size
    }
    d.extend(b"PTextureCubeMap\0RGBA16F\0");
    d.extend([0u8; 37]);
    d.extend((0..6 * cubemap::face_bytes(2, 2)).map(|i| i as u8));
    d
}

#[test]
fn cube_map_round_trips_through_dds() {
    let d = fake_cube();
    let c = load_converters(&json!({})).unwrap();
    let work = tmp("cube");
    assert_eq!(round_trip(&c[0], &d, &work, None, 10).unwrap().bytes, d);
    let dds = std::fs::read(work.join("open.dds")).unwrap();
    assert_eq!(&dds[..4], b"DDS ");
    assert_eq!(dds.len(), 148 + 6 * cubemap::face_bytes(2, 2));
    let cube = cubemap::parse(&d).unwrap();
    assert!(cubemap::from_dds(&cube, &d, &dds[..dds.len() - 1]).is_err());
}
