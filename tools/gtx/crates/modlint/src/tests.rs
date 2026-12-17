use super::*;
use std::fs;

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("gtx-modlint-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn put(&self, rel: &str, text: &str) {
        let p = self.0.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn kinds(i: &[Issue]) -> Vec<&'static str> {
    i.iter().map(|x| x.kind).collect()
}
fn has(i: &[Issue], kind: &str, sev: Sev) -> bool {
    i.iter().any(|x| x.kind == kind && x.sev == sev)
}
fn cfg() -> Cfg {
    let mut c = Cfg::default();
    c.tables.insert("battle_pack.bin|p 13".into(), Table { records: 557, size: 52 });
    c.strings.insert("word.bin|".into(), 10);
    c
}
const PACK: &str = "patch/ps2data/battle_pack.bin.txt";

#[test]
fn clean_mod_passes() {
    let t = Tmp::new("clean");
    t.put("a/mod.ini", "id = a\nname = A\nversion = 1.0\nscripts = a.luau\nsetting = fast | Fast | toggle | on\n");
    t.put("a/a.luau", "");
    t.put(&format!("a/{PACK}"), "p 13 r 1 0x1A u8 *= 2\np 13 r 5 0x12 u16 = 500\n");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    assert!(i.is_empty(), "{:?}", i);
}

#[test]
fn ini_errors_match_engine_rules() {
    let t = Tmp::new("ini");
    t.put("m/mod.ini", "id = m\nname = M\nversion = 1\npriority = x\nenabled = maybe\nrequires = a>=\nbogus = 1\nnoeq\nsave = x\nkind = foo\nnative = ../x.dll\nsetting = k | L | slider 5 1 | 1\n");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    let n = i.iter().filter(|x| x.kind == "ini" && x.sev == Sev::Error).count();
    assert_eq!(n, 9, "{:?}", i);
}

#[test]
fn missing_declared_files_and_extension() {
    let t = Tmp::new("files");
    t.put("m/mod.ini", "id = m\nname = M\nversion = 1\nscripts = nope.luau\nwasm = w.txt\nnative = d.dll\n");
    t.put("m/w.txt", "");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    assert_eq!(i.iter().filter(|x| x.kind == "missing-file").count(), 2);
    assert!(has(&i, "file-extension", Sev::Warn));
}

#[test]
fn duplicate_ids_and_missing_relations() {
    let t = Tmp::new("rel");
    t.put("a/mod.ini", "id = same\nname = A\nversion = 1\nrequires = ghost, b>=2.0\nconflicts = ghost2\nload_after = same\n");
    t.put("b/mod.ini", "id = b\nname = B\nversion = 1.5\n");
    t.put("c/mod.ini", "id = SAME\nname = C\nversion = 1\npatches = nobody\n");
    let (i, x) = lint(&t.0, "ffxii", &cfg());
    assert!(has(&i, "duplicate-id", Sev::Error));
    assert!(has(&i, "missing-id", Sev::Error)); // requires ghost
    assert!(has(&i, "missing-id", Sev::Warn)); // conflicts ghost2
    assert!(has(&i, "requires-version", Sev::Error));
    assert!(has(&i, "patch-inactive", Sev::Warn));
    assert!(has(&i, "self-reference", Sev::Error));
    assert_eq!(x["cross_mod_checked"], true);
}

#[test]
fn cycles() {
    let t = Tmp::new("cyc");
    t.put("a/mod.ini", "id = a\nname = A\nversion = 1\nrequires = b\nload_after = b\n");
    t.put("b/mod.ini", "id = b\nname = B\nversion = 1\nrequires = a\nload_after = a\n");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    assert!(has(&i, "requires-cycle", Sev::Warn));
    assert!(has(&i, "order-cycle", Sev::Error));
    // load_before reverses the edge: a before b and b after a is consistent
    let t2 = Tmp::new("cyc2");
    t2.put("a/mod.ini", "id = a\nname = A\nversion = 1\nload_before = b\n");
    t2.put("b/mod.ini", "id = b\nname = B\nversion = 1\nload_after = a\n");
    let (i2, _) = lint(&t2.0, "ffxii", &cfg());
    assert!(!kinds(&i2).contains(&"order-cycle"), "{:?}", i2);
}

#[test]
fn requires_and_conflicts_same_mod() {
    let t = Tmp::new("rc");
    t.put("a/mod.ini", "id = a\nname = A\nversion = 1\nrequires = b\nconflicts = b\n");
    t.put("b/mod.ini", "id = b\nname = B\nversion = 1\n");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    assert!(has(&i, "requires-conflict", Sev::Error));
}

#[test]
fn settings_checks() {
    let t = Tmp::new("set");
    t.put("m/mod.ini", "id = m\nname = M\nversion = 1\nsetting = k | K | choice a, b | c\nsetting = k | K2 | toggle | on\nsetting = s | S | slider 1 5 | 9\n");
    t.put("m/settings.ini", "k = a\nzzz = 1\n");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    assert!(has(&i, "setting", Sev::Error)); // duplicate k
    assert_eq!(i.iter().filter(|x| x.kind == "setting" && x.sev == Sev::Warn).count(), 2);
    assert!(has(&i, "settings-ini", Sev::Warn));
}

#[test]
fn patch_grammar_errors() {
    let t = Tmp::new("pg");
    t.put("m/mod.ini", "id = m\nname = M\nversion = 1\n");
    t.put(
        &format!("m/{PACK}"),
        "p 13 r 1 0x1A u8 = 300\np 13 r 1 0x1B z8 = 1\np 13 r 2 0x1A u8 = 1\np 13 r 2 0x1A u8 = 2\nnoequals\ns 3 = bad \\q\nadd s x = t\np 13 r 3 0x1 f32 |= 1\ne 2 0 = 00\ne 1 4 = zz\nremove 7\nadd p 13 r 9bad = r 1\n",
    );
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    let n = i.iter().filter(|x| x.kind == "patch-line").count();
    assert_eq!(n, 11, "{:?}", i);
}

#[test]
fn patch_targets_missing_records() {
    let t = Tmp::new("pt");
    t.put("m/mod.ini", "id = m\nname = M\nversion = 1\n");
    t.put(
        &format!("m/{PACK}"),
        "p 13 r 600 0x1A u8 = 1\np 13 r 1 0x32 u32 = 1\np 13 r ghost 0x0 u8 = 1\nremove p 13 r 557\nadd p 13 r sword = r 1\np 13 r sword 0x1A u8 = 3\n",
    );
    t.put("m/patch/x/word.bin.txt", "s 3 = ok\ns 10 = past end\nadd s 10 = fine\n");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    assert_eq!(i.iter().filter(|x| x.kind == "missing-record").count(), 3, "{:?}", i);
    assert_eq!(i.iter().filter(|x| x.kind == "field-range").count(), 1);
    assert_eq!(i.iter().filter(|x| x.kind == "missing-string").count(), 1);
}

#[test]
fn section_file_and_range() {
    let t = Tmp::new("sec");
    t.put("m/mod.ini", "id = m\nname = M\nversion = 1\n");
    t.put("m/patch/x/script.ebp.txt", "e 3 file there.bin\ne 4 file gone.bin\ne 40 0 = 00\n");
    t.put("m/patch/x/there.bin", "x");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    assert_eq!(i.iter().filter(|x| x.kind == "missing-file").count(), 1, "{:?}", i);
    assert_eq!(i.iter().filter(|x| x.kind == "section-range").count(), 1);
}

#[test]
fn add_s_collision_between_mods() {
    let t = Tmp::new("adds");
    t.put("a/mod.ini", "id = a\nname = A\nversion = 1\n");
    t.put("b/mod.ini", "id = b\nname = B\nversion = 1\n");
    t.put("a/patch/x/word.bin.txt", "add s 12 = one\ns 1 = same\n");
    t.put("b/patch/x/word.bin.txt", "add s 12 = two\ns 1 = other\n");
    let (i, _) = lint(&t.0, "ffxii", &Cfg::default());
    assert!(has(&i, "add-s-collision", Sev::Error));
    assert!(has(&i, "string-overlap", Sev::Warn));
    // different indexes do not collide
    t.put("b/patch/x/word.bin.txt", "add s 13 = two\ns 1 = same\n");
    let (i, _) = lint(&t.0, "ffxii", &Cfg::default());
    assert!(!kinds(&i).contains(&"add-s-collision") && !kinds(&i).contains(&"string-overlap"), "{:?}", i);
}

#[test]
fn archive_list_catches_wrong_target() {
    let t = Tmp::new("al");
    t.put("m/mod.ini", "id = m\nname = M\nversion = 1\n");
    t.put("m/patch/Real/A.bin.txt", "s 0 = x\n");
    t.put("m/patch/typo/b.bin.txt", "s 0 = x\n");
    t.put("m/patch/notes.md", "hi");
    let mut c = Cfg::default();
    c.archive_list = Some(["real/a.bin".to_string()].into_iter().collect());
    let (i, _) = lint(&t.0, "ffxii", &c);
    assert_eq!(i.iter().filter(|x| x.kind == "patch-target").count(), 1, "{:?}", i);
    assert!(has(&i, "patch-file", Sev::Warn));
}

#[test]
fn file_overlap_equal_priority() {
    let t = Tmp::new("fo");
    t.put("a/mod.ini", "id = a\nname = A\nversion = 1\n");
    t.put("b/mod.ini", "id = b\nname = B\nversion = 1\npriority = 5\n");
    t.put("c/mod.ini", "id = c\nname = C\nversion = 1\n");
    t.put("a/files/x/y.bin", "1");
    t.put("b/files/X/Y.bin", "2");
    t.put("c/files/x/y.bin", "3");
    let (i, _) = lint(&t.0, "ffxii", &Cfg::default());
    assert_eq!(i.iter().filter(|x| x.kind == "file-overlap").count(), 1);
}

#[test]
fn single_mod_skips_cross_checks() {
    let t = Tmp::new("single");
    t.put("mod.ini", "id = m\nname = M\nversion = 1\nrequires = elsewhere\n");
    let (i, x) = lint(&t.0, "auto", &cfg());
    assert!(i.is_empty());
    assert_eq!(x["cross_mod_checked"], false);
}

#[test]
fn spira_plugin_rules() {
    let t = Tmp::new("spira");
    t.put(
        "good/plugin.json",
        r#"{"id":"good","name":"G","version":"1.0.0","capabilities":["settings","prefabs","actions"],
        "settings":[{"path":"plugin.good.x","label":"X","min":0,"max":2,"step":0.1,"default":1,"owner":"plugin:good"}],
        "prefabs":[{"id":"p1","shape":"s","material":"m","default_scale":[1,1,1]}],
        "actions":[{"id":"a1","steps":[{"op":"spawn_prefab","prefab_id":"p1"}]}]}"#,
    );
    let (i, _) = lint(&t.0, "spira", &cfg());
    assert!(i.is_empty(), "{:?}", i);
    t.put(
        "bad/plugin.json",
        r#"{"id":"Bad","name":"","capabilities":["settings","wat"],
        "settings":[{"path":"x.y","label":"X","min":3,"max":2,"default":1,"owner":"nope"}],
        "prefabs":[{"id":"p","shape":"s","material":"m","default_scale":[1,1]},{"id":"p","shape":"s","material":"m","default_scale":[1,1,1]}],
        "actions":[{"id":"a","steps":[{"op":"explode"},{"op":"spawn_prefab","prefab_id":"zz"}]},{"id":"b","steps":[]}]}"#,
    );
    t.put("broken/plugin.json", "{ nope");
    let (i, _) = lint(&t.0, "spira", &cfg());
    for k in ["json", "manifest-field", "setting", "prefab", "action-op", "action-ref", "action"] {
        assert!(has(&i, k, Sev::Error), "missing {k}: {:?}", kinds(&i));
    }
    assert!(has(&i, "capability", Sev::Warn));
    assert!(has(&i, "plugin-id", Sev::Warn));
}

#[test]
fn gaw_manifest_rules() {
    let t = Tmp::new("gaw");
    t.put("a/mod.json", r#"{"id":"a","name":"A","version":"1","files":["x.glb","../evil","gone.glb"],"requires":["a"]}"#);
    t.put("a/x.glb", "");
    let (i, _) = lint(&t.0, "gaw", &cfg());
    assert!(has(&i, "file-path", Sev::Error));
    assert!(has(&i, "missing-file", Sev::Error));
    assert!(has(&i, "self-reference", Sev::Error));
}

#[test]
fn auto_picks_by_manifest_and_run_exit_codes() {
    let t = Tmp::new("auto");
    t.put("m/mod.ini", "id = m\nname = M\nversion = 1\n");
    let (i, x) = lint(&t.0, "auto", &cfg());
    assert!(i.is_empty());
    assert_eq!(x["checked"].as_array().unwrap().len(), 1);
    let args = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(run(&args(&[t.0.to_str().unwrap()])), 0);
    t.put("m/mod.ini", "id = m\nfoo = 1\n");
    assert_eq!(run(&args(&[t.0.to_str().unwrap()])), 1);
    assert_eq!(run(&args(&[])), 2);
    let empty = Tmp::new("empty");
    assert_eq!(run(&args(&[empty.0.to_str().unwrap()])), 2);
}

#[test]
fn version_compare_matches_engine() {
    use crate::ini::compare_versions as c;
    assert_eq!(c("1.2", "1.10"), -1);
    assert_eq!(c("1.0", "1"), 0);
    assert_eq!(c("2", "1.9.9"), 1);
    assert_eq!(c("", "0"), 0);
}

#[test]
fn record_added_by_another_mod_and_referenced_section_files() {
    let t = Tmp::new("xadd");
    t.put("a/mod.ini", "id = a\nname = A\nversion = 1\n");
    t.put("b/mod.ini", "id = b\nname = B\nversion = 1\nrequires = a\n");
    t.put(&format!("a/{PACK}"), "add p 13 r sword = r 1\n");
    t.put(&format!("b/{PACK}"), "p 13 r sword 0x1A u8 = 3\n");
    t.put("b/patch/x/script.ebp.txt", "e 3 file sec3.bin\n");
    t.put("b/patch/x/sec3.bin", "x");
    t.put("b/patch/x/stray.bin", "x");
    let (i, _) = lint(&t.0, "ffxii", &cfg());
    assert!(!kinds(&i).contains(&"missing-record"), "{:?}", i);
    let pf: Vec<_> = i.iter().filter(|x| x.kind == "patch-file").collect();
    assert_eq!(pf.len(), 1, "{:?}", i);
    assert!(pf[0].file.ends_with("stray.bin"));
}
