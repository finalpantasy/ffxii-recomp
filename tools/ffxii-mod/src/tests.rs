// Unit tests that need no game data, plus archive tests that run when FFXII_VBF (or the default path) exists.
use crate::chests::{self, Chest};
use crate::rando::{self, Logic, MapChests, Rng, Settings};
use crate::{game, items, modfs, shops};

fn chest(slot: u8, items: [u16; 2], spawn: u8, gil: u8) -> Chest {
    Chest { off: 0x200 + 0x18 * slot as usize, slot, x: 100 + slot as i16, z: 50, flags: 0x40, opened: 0xFF, spawn, gil_chance: gil, items, armlet: [0x3F, 0x19], gil: [100, 100] }
}

#[test]
fn shop_tree_round_trip() {
    use shops::Node::*;
    let t = Map(vec![
        (7, List(vec![1, 2, 3])),
        (9, Switch(vec![(2, 500, List(vec![0x1001])), (0, 0, List(vec![0x1002, 0x1003]))])),
    ]);
    let b = shops::build(&t);
    assert_eq!(shops::parse(&b).unwrap(), t);
    let st = shops::stocks(&t);
    assert_eq!(st.len(), 3);
    assert_eq!(st[1].path, "0");
    assert_eq!(st[1].when, vec![(2, 500)]);
    let mut t2 = t.clone();
    shops::list_mut(shops::shop_mut(&mut t2, 1).unwrap(), "1").unwrap().push(0x1004);
    assert_eq!(shops::stocks(&shops::parse(&shops::build(&t2)).unwrap())[2].items, vec![0x1002, 0x1003, 0x1004]);
    assert!(shops::list_mut(shops::shop_mut(&mut t2, 1).unwrap(), "").is_err());
}

#[test]
fn chest_encode_scan() {
    let mut sec = vec![0u8; 0x400];
    for i in 0..3u8 {
        let c = chest(i, [i as u16, 0x1001], 80, 30);
        sec[c.off..c.off + 0x18].copy_from_slice(&chests::encode(&c));
    }
    let mut f = vec![0u8; 0x80];
    f[..4].copy_from_slice(b"EBP2");
    f[0x10..0x14].copy_from_slice(&0x80u32.to_le_bytes());
    f.extend(sec);
    let found = chests::scan(&f);
    assert_eq!(found.len(), 3);
    assert_eq!(found[2].items, [2, 0x1001]);
}

#[test]
fn settings_and_rng() {
    let s = Settings::parse("pool=area,spawn=1").unwrap();
    assert_eq!(s.pool, "area");
    assert!(s.always_spawn && s.armlet);
    assert_eq!(Settings::parse(&s.to_string()).unwrap(), s);
    assert!(Settings::parse("pool=moon").is_err());
    let (mut a, mut b) = (Rng::new("seed", "x"), Rng::new("seed", "x"));
    assert_eq!((0..8).map(|_| a.next()).collect::<Vec<_>>(), (0..8).map(|_| b.next()).collect::<Vec<_>>());
    assert_ne!(Rng::new("seed", "x").next(), Rng::new("seed", "y").next());
}

fn world() -> (Vec<MapChests>, Logic) {
    let mut logic = Logic::default();
    logic.sphere.insert("aaa".into(), 100);
    logic.sphere.insert("bbb".into(), 500);
    logic.gates.insert(300, vec![0x8001]);
    logic.progression.insert(0x8001);
    let maps = vec![
        MapChests { map: "aaa_a01".into(), path: "x/in/aaa_a01.ebp".into(), chests: vec![chest(0, [1, 2], 80, 30), chest(1, [0x8001, 0x8001], 100, 0), chest(2, [5, 6], 100, 0)] },
        MapChests { map: "bbb_a01".into(), path: "x/in/bbb_a01.ebp".into(), chests: vec![chest(0, [3, 4], 100, 0), chest(1, [0x1001, 7], 50, 10)] },
    ];
    let mut maps = maps;
    maps[0].chests[1].armlet = [0x8001, 0x8001];
    (maps, logic)
}

#[test]
fn randomizer_keeps_gates_passable() {
    let (orig, logic) = world();
    for seed in 0..50 {
        let mut rng = Rng::new(&seed.to_string(), "");
        let out = rando::randomize(&orig, &Settings::default(), &logic, &mut rng).unwrap();
        assert!(rando::verify(&orig, &out.maps, &logic).is_empty(), "seed {seed}");
        // the key item must sit in an always-there chest of map aaa (sphere 100 < gate 300)
        let (_, l) = out.progression_placed[0];
        assert_eq!(out.maps[l.map].map, "aaa_a01");
    }
}

#[test]
fn verify_catches_lockouts() {
    let (orig, logic) = world();
    // key item moved behind its own gate
    let mut bad = orig.clone();
    bad[0].chests[1].items = [5, 6];
    bad[0].chests[1].armlet = [5, 6];
    bad[1].chests[0].items = [0x8001; 2];
    bad[1].chests[0].armlet = [0x8001; 2];
    let p = rando::verify(&orig, &bad, &logic);
    assert!(p.iter().any(|s| s.contains("story gate 300")), "{p:?}");
    // key item in a chest that may not spawn
    let mut bad = orig.clone();
    bad[0].chests[1].spawn = 50;
    assert!(rando::verify(&orig, &bad, &logic).iter().any(|s| s.contains("not certain")));
    // key item removed
    let mut bad = orig.clone();
    bad[0].chests[1].items = [1, 1];
    bad[0].chests[1].armlet = [1, 1];
    assert!(rando::verify(&orig, &bad, &logic).iter().any(|s| s.contains("is gone")));
    // chest emptied
    let mut bad = orig.clone();
    bad[1].chests[1].items = [0xFFFF; 2];
    bad[1].chests[1].armlet = [0xFFFF; 2];
    bad[1].chests[1].gil_chance = 0;
    assert!(rando::verify(&orig, &bad, &logic).iter().any(|s| s.contains("gives nothing")));
}

#[test]
fn patch_lines() {
    assert_eq!(items::edit_line(0x1001, "attack=40").unwrap(), "p 13 r 1 0x1A u8 = 40");
    assert_eq!(items::edit_line(0x0000, "price*=2").unwrap(), "p 18 r 0 0x0A u16 *= 2");
    assert_eq!(items::edit_line(0x1001, "0x1C:u8=5").unwrap(), "p 13 r 1 0x1C u8 = 5");
    assert!(items::edit_line(0x1001, "attack=300").is_err());
    assert!(items::edit_line(0x2000, "price=1").is_err());
    assert_eq!(modfs::line_key("p 13 r 1 0x1A u8 = 40  # Broadsword"), "p 13 r 1 0x1A u8");
    assert_eq!(modfs::line_key("p 13 r 1 0x1A u8 *= 2"), "p 13 r 1 0x1A u8");
    assert!(modfs::valid_id("my-mod_1.0") && !modfs::valid_id("../x") && !modfs::valid_id("a b"));
}

#[test]
fn logic_file_parses() {
    let l = Logic::load(Some("gate 3000 8010 8011\nprogression 0x1100\nsphere zzz 42\n")).unwrap();
    assert_eq!(l.gates[&3000], vec![0x8010, 0x8011]);
    assert!(l.is_progression(0x1100) && l.is_progression(0x8010) && l.is_progression(0x8100));
    assert_eq!(l.map_sphere("zzz_a01"), Some(42));
    assert_eq!(l.map_sphere("rbn_a01").is_some(), true, "built-in spheres from mapstages.tsv");
    assert!(Logic::load(Some("gate x")).is_err());
}

// --- with the archive -------------------------------------------------------------------------------------------
fn archive() -> Option<game::Game> {
    let p = game::vbf_path(None);
    std::path::Path::new(&p).exists().then(|| game::Game::open(&p).unwrap())
}

#[test]
fn archive_shop_data_rebuilds_exactly() {
    let Some(mut g) = archive() else { return };
    let d = g.shop_data().unwrap();
    assert_eq!(d, g.read(game::SHOP_PATH).unwrap()[..], "section 39 should equal the test copy");
    assert_eq!(shops::build(&shops::parse(&d).unwrap()), d);
}

#[test]
fn archive_chests_scan_known_map() {
    let Some(mut g) = archive() else { return };
    let d = g.read("ps2data/plan_master/in/plan_map/sav_d/sav_d01/global/sav_d01.ebp").unwrap();
    let c = chests::scan(&d);
    // Giza Plains records live at file 0x280 (section 0 offset 0x200), 30% gil, 260 gil, armlet 0x3F/0x19 (chests.md)
    assert_eq!(c[0].off, 0x200);
    assert_eq!((c[0].gil_chance, c[0].gil[0], c[0].armlet), (30, 260, [0x3F, 0x19]));
    assert_eq!(g.resolve("Broadsword").unwrap(), 0x1001);
}

fn magick_rows() -> Vec<crate::layers::Row> {
    let n = crate::layers::table("magicks").unwrap().4.len();
    let row = |rec: usize, name: &str, v: i64| crate::layers::Row {
        id: 0x3000 + rec as u16,
        rec,
        name: name.into(),
        cells: (0..n).map(|_| crate::layers::Cell { vanilla: v, value: v, by: vec![], over: vec![] }).collect(),
    };
    vec![row(0, "Cure", 8), row(1, "Big, \"Cure\"", 48)]
}

#[test]
fn formula_writes_only_matching_rows() {
    let rows = magick_rows();
    let f = crate::layers::parse_formula("mp *= 0.5 where mp > 10 and name ~ cure").unwrap();
    let l = crate::layers::formula_lines("magicks", &rows, &f, None).unwrap();
    assert_eq!(l, ["p 14 r 1 0xa u8 *= 0.5"]);
    let op = crate::layers::parse_line(&l[0]).unwrap();
    assert_eq!((op.sec, op.rec, op.off), (14, 1, 0xA));
    assert!(crate::layers::formula_lines("magicks", &rows, &f, Some(&[0])).unwrap().is_empty());
    assert!(crate::layers::parse_formula("make it cheap").is_err());
}

#[test]
fn csv_and_json_round_trip_then_import_only_edits() {
    let rows = magick_rows();
    let csv = crate::layers::csv("magicks", &rows);
    assert!(crate::layers::import_lines("magicks", &rows, &csv).unwrap().is_empty());
    let json = crate::layers::rows_json("magicks", &rows);
    assert!(crate::layers::import_lines("magicks", &rows, &json.to_string()).unwrap().is_empty());
    let l = crate::layers::import_lines("magicks", &rows, "id,mp\n3001,20\n").unwrap();
    assert_eq!(l, ["p 14 r 1 0xa u8 = 20"]);
}

#[test]
fn a_custom_job_takes_a_slot_and_gives_it_back() {
    use crate::{board, jobs};
    use serde_json::json;
    let Some(mut g) = archive() else { return };
    let root = std::env::temp_dir().join(format!("ffxii-mod-jobs-{}", std::process::id()));
    let mods = modfs::Mods { root: root.clone() };
    let mut run = |op: &str, a: serde_json::Value| jobs::op(&mut g, &mods, op, &a);
    let file = |n: usize| root.join("m/files").join(board::path("in", n));
    let names = || std::fs::read_to_string(root.join("m/patch/ps2data/image/ff12/test_battle/us/binaryfile/menu_command.bin.txt")).unwrap_or_default();

    run("job_new", json!({"mod": "m", "name": "Spellblade", "from": "Red Battlemage", "replaces": "White Mage"})).unwrap();
    let copied = board::Board::parse(&std::fs::read(file(1)).unwrap()).unwrap();
    assert!(copied.cells == board::Board::parse(&archive().unwrap().read(&board::path("in", 4)).unwrap()).unwrap().cells);
    assert_eq!(names(), "s 5 = Spellblade\n");
    // With no description of its own it shows the start job's, in each language.
    let about = |l: &str| std::fs::read_to_string(root.join(format!("m/patch/ps2data/image/ff12/test_battle/{l}/binaryfile/menu_message.bin.txt"))).unwrap_or_default();
    assert!(about("us").starts_with("s 104 = Battlemages equally skilled") && about("fr").starts_with("s 104 = "));
    run("job_set", json!({"mod": "m", "job": "spellblade", "description": "Line one.\nLine two."})).unwrap();
    assert_eq!(about("us"), "s 104 = Line one.\\nLine two.\\n{0F 48 80} Preview License Board\n");
    assert!(run("job_set", json!({"mod": "m", "job": "spellblade", "description": "a\nb\nc"})).is_err());

    // A second job on the same slot moves the first one out, but keeps it.
    let v = run("job_new", json!({"mod": "m", "name": "Dark Knight", "from": "blank", "replaces": 1})).unwrap();
    assert_eq!(v["moved_out"], json!("spellblade"));
    // Moved out, it is added beside the 12 jobs as game job 12, with its own board file.
    let extra = |n: u8| root.join(format!("m/jobs/extra/{n}"));
    assert_eq!(std::fs::read_to_string(extra(12).with_extension("txt")).unwrap(), "Spellblade\nLine one.\nLine two.\n");
    assert_eq!(board::Board::parse(&std::fs::read(extra(12).with_extension("bin")).unwrap()).unwrap().cells, copied.cells);
    assert_eq!(names(), "s 5 = Dark Knight\n");
    run("job_set", json!({"mod": "m", "job": "spellblade", "replaces": "Shikari"})).unwrap();
    assert!(names().contains("s 16 = Spellblade"));
    assert!(!extra(12).with_extension("txt").exists() && !extra(12).with_extension("bin").exists());

    // Out of the game: the original's board and name come back; the job's own record stays.
    run("job_set", json!({"mod": "m", "job": "spellblade", "replaces": null})).unwrap();
    run("job_delete", json!({"mod": "m", "job": "Dark Knight"})).unwrap();
    assert!(!file(1).exists() && !file(12).exists() && names().is_empty() && about("us").is_empty());
    let l = run("jobs_list", json!({"mod": "m"})).unwrap();
    assert_eq!(l["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(l["jobs"][0]["licenses"], json!(143));
    assert_eq!(l["jobs"][0]["game_id"], json!(12));
    assert!(extra(12).with_extension("txt").exists());
    // Another mod's new job takes the next free id; deleting a job drops its files.
    let v = run("job_new", json!({"mod": "n", "name": "Ninja", "from": "Monk"})).unwrap();
    assert_eq!((v["game_id"].clone(), v["wheel_page"].clone()), (json!(13), json!(2)));
    assert!(std::fs::read_to_string(root.join("n/jobs/extra/13.txt")).unwrap().starts_with("Ninja\n"));
    run("job_delete", json!({"mod": "n", "job": "ninja"})).unwrap();
    assert!(!root.join("n/jobs/extra/13.txt").exists() && !root.join("n/jobs/extra/13.bin").exists());
    // An added job moves on the job wheel; another mod's spot is refused.
    run("job_set", json!({"mod": "m", "job": "spellblade", "game_id": 30})).unwrap();
    assert!(extra(30).with_extension("txt").exists() && !extra(12).with_extension("txt").exists());
    let w = run("jobs_list", json!({"mod": "m"})).unwrap()["wheel"].clone();
    assert_eq!(w, json!([{"game_id": 30, "name": "Spellblade", "mod": "m", "page": 3, "sign": 6}]));
    assert_eq!(run("job_new", json!({"mod": "n", "name": "Ninja", "from": "Monk"})).unwrap()["game_id"], json!(12));
    assert!(run("job_set", json!({"mod": "m", "job": "spellblade", "game_id": 12})).is_err());
    assert!(run("job_set", json!({"mod": "m", "job": "spellblade", "game_id": 120})).is_err());
    assert!(run("job_new", json!({"mod": "m", "name": "A name that is far too long"})).is_err());
    assert!(run("job_new", json!({"mod": "m", "name": "Spellblade"})).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn tools_drag_to_a_new_place_and_are_remembered() {
    use crate::{gui::Surface, toolbar};
    use eframe::egui::{self, Event, PointerButton, Pos2, RawInput, Rect, Vec2};
    let saved = std::env::temp_dir().join(format!("ffxii-mod-ui-{}.json", std::process::id()));
    std::env::set_var("FFXII_MOD_UI", &saved);
    let ctx = egui::Context::default();
    let mut p = toolbar::Prefs::parse(&serde_json::Value::Null);
    let first = p.order[0];
    let s = p.size;
    let mut clicked = None;
    let mut frame = |p: &mut toolbar::Prefs, events: Vec<Event>| {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(s, 900.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            if let Some(t) = toolbar::show(ui, p, &Surface::Shops) {
                clicked = Some(t.key);
            }
        });
        out.textures_delta.clear();
    };
    let cell = |i: usize| Pos2::new(s * 0.5, s * (i as f32 + 0.5));
    let button = |pos: Pos2, pressed: bool| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    frame(&mut p, vec![Event::PointerMoved(cell(0))]);
    frame(&mut p, vec![button(cell(0), true)]);
    for i in 1..=5 {
        frame(&mut p, vec![Event::PointerMoved(cell(i))]);
    }
    frame(&mut p, vec![button(cell(5), false)]);
    frame(&mut p, vec![]);
    assert_eq!(p.order[5], first);
    assert_eq!(toolbar::Prefs::load().order, p.order);
    // A plain click still opens the tool.
    frame(&mut p, vec![Event::PointerMoved(cell(0))]);
    frame(&mut p, vec![button(cell(0), true)]);
    frame(&mut p, vec![button(cell(0), false)]);
    frame(&mut p, vec![]);
    let top = p.order[0];
    assert_eq!(clicked, Some(top));
    let _ = std::fs::remove_file(saved);
}
