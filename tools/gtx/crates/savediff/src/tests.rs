use super::*;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::Write;

fn layout() -> Layout {
    Layout::parse(
        r#"{"name":"t","fields":[
        {"name":"hp","offset":"0x0","type":"u16"},
        {"name":"mode","offset":2,"type":"u8","enum":{"0":"Off","1":"On"}},
        {"name":"gil","offset":4,"type":"i32","fmt":"hex"},
        {"name":"name","offset":8,"type":"str","len":4},
        {"name":"party","offset":16,"count":2,"stride":8,"labels":["lead","second"],"fields":[
            {"name":"lvl","offset":0,"type":"u8"},{"name":"exp","offset":4,"type":"u32"}]},
        {"name":"flags","offset":32,"count":3,"type":"u8"}]}"#,
    )
    .unwrap()
}

fn block() -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[0] = 100;
    b[8..12].copy_from_slice(b"Abc\0");
    b
}

#[test]
fn expands_names() {
    let f = expand(&layout().fields);
    let n: Vec<&str> = f.iter().map(|x| x.name.as_str()).collect();
    assert!(n.contains(&"party[lead].exp") && n.contains(&"party[second].lvl") && n.contains(&"flags[2]"));
    assert_eq!(f.iter().find(|x| x.name == "party[second].exp").unwrap().offset, 28);
}

#[test]
fn diff_lists_changed_fields() {
    let (a, mut b) = (block(), block());
    b[0] = 120;
    b[2] = 1;
    b[4..8].copy_from_slice(&(-2i32).to_le_bytes());
    b[24] = 9; // party[second].lvl
    b[33] = 7; // flags[1]
    b[60] = 1; // unmapped
    let r = diff(&layout(), &a, &b, None, usize::MAX, true);
    let names: Vec<String> = r.findings.iter().map(|f| f["detail"]["field"].as_str().unwrap_or(f["kind"].as_str().unwrap()).to_string()).collect();
    assert_eq!(names, ["hp", "mode", "gil", "party[second].lvl", "flags[1]", "unmapped"]);
    assert_eq!(r.findings[0]["detail"]["delta"], 20);
    assert_eq!(r.findings[1]["detail"]["b_label"], "On");
    assert_eq!(r.findings[2]["detail"]["b"], "-0x2");
    assert_eq!(r.summary["unmapped_changed_bytes"], 1);
}

#[test]
fn identical_is_clean_and_only_filters() {
    let (a, mut b) = (block(), block());
    assert!(diff(&layout(), &a, &b, None, usize::MAX, true).findings.is_empty());
    b[0] = 1;
    b[33] = 1;
    let r = diff(&layout(), &a, &b, Some("flags"), usize::MAX, false);
    assert_eq!(r.findings.len(), 1);
    assert_eq!(r.summary["fields_changed"], 2);
}

#[test]
fn string_and_float_fields() {
    let l = Layout::parse(r#"{"fields":[{"name":"s","offset":0,"type":"str","len":4},{"name":"f","offset":4,"type":"f32"}]}"#).unwrap();
    let (mut a, mut b) = (vec![0u8; 8], vec![0u8; 8]);
    a[..2].copy_from_slice(b"hi");
    b[..3].copy_from_slice(b"hey");
    b[4..].copy_from_slice(&1.5f32.to_le_bytes());
    let r = diff(&l, &a, &b, None, usize::MAX, true);
    assert_eq!(r.findings[0]["detail"]["b"], "hey");
    assert_eq!(r.findings[1]["detail"]["b"], 1.5);
}

#[test]
fn bad_layouts_are_errors() {
    assert!(Layout::parse("{").is_err());
    assert!(Layout::parse(r#"{"fields":[{"name":"x","offset":0,"type":"q9"}]}"#).is_err());
    assert!(Layout::parse(r#"{"fields":[{"name":"x","offset":0,"count":2,"fields":[]}]}"#).is_err());
}

fn encode(image: &[u8], rotation: u32) -> Vec<u8> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(image).unwrap();
    let mut c = z.finish().unwrap();
    let text = b"HELLO WORLD KEY TEXT";
    let kb: Vec<u8> = (0..11).map(|i| text[(i + rotation as usize) % text.len()]).collect();
    use md5::{Digest, Md5};
    container::rc4(&Md5::digest(&kb), &mut c);
    let mut f = b"SAFH".to_vec();
    f.extend((image.len() as u32).to_le_bytes());
    f.extend(rotation.to_le_bytes());
    f.extend(c);
    f
}

fn container_steps() -> Vec<serde_json::Value> {
    serde_json::from_str(
        r#"[{"op":"magic","text":"SAFH"},
        {"op":"strip","bytes":12},
        {"op":"rc4","key":{"md5_rotating":{"text":"HELLO WORLD KEY TEXT","len":11,"rotation_at":8}}},
        {"op":"zlib"},{"op":"expect_len","bytes":64}]"#,
    )
    .unwrap()
}

#[test]
fn container_round_trip_with_rotation() {
    for rot in [0u32, 5, 19] {
        let img = block();
        assert_eq!(decode(&container_steps(), &encode(&img, rot)).unwrap(), img);
    }
}

#[test]
fn container_errors() {
    let mut f = encode(&block(), 3);
    f[8] = 4; // wrong rotation -> bad inflate
    assert!(decode(&container_steps(), &f).unwrap_err().contains("zlib"));
    f[0] = b'X';
    assert!(decode(&container_steps(), &f).unwrap_err().contains("magic"));
    let mut s = container_steps();
    s[4]["bytes"] = 65.into();
    assert!(decode(&s, &encode(&block(), 0)).unwrap_err().contains("length"));
}

#[test]
fn rc4_known_vector() {
    let mut d = b"Plaintext".to_vec();
    container::rc4(b"Key", &mut d);
    assert_eq!(d, [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
}

#[test]
fn size_mismatch_reported_and_ranges_merge() {
    let l = layout();
    let a = block();
    let mut b = block();
    b.push(0);
    b[50] = 1;
    b[52] = 1;
    let r = diff(&l, &a, &b, None, usize::MAX, true);
    assert_eq!(r.findings[0]["kind"], "size");
    assert_eq!(r.findings[1]["detail"]["ranges"], 1);
}

#[test]
fn run_raw_mode_and_exit_codes() {
    let dir = std::env::temp_dir().join(format!("gtx-savediff-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, l) = (dir.join("a.bin"), dir.join("b.bin"), dir.join("l.json"));
    let mut bb = block();
    std::fs::write(&a, block()).unwrap();
    std::fs::write(&l, r#"{"containers":[{"op":"magic","text":"SAFH"}],"fields":[{"name":"hp","offset":0,"type":"u16"}]}"#).unwrap();
    let s = |p: &std::path::Path| p.to_string_lossy().into_owned();
    let args = |extra: &[&str]| -> Vec<String> { [s(&a), s(&b), "--layout".into(), s(&l)].into_iter().chain(extra.iter().map(|x| x.to_string())).collect() };
    std::fs::write(&b, &bb).unwrap();
    assert_eq!(run(&args(&["--raw"])), 0);
    assert_eq!(run(&args(&[])), 2); // containers need the SAFH magic
    bb[0] = 1;
    std::fs::write(&b, &bb).unwrap();
    assert_eq!(run(&args(&["--raw"])), 1);
    assert_eq!(run(&[s(&a)]), 2);
    std::fs::remove_dir_all(&dir).ok();
}
