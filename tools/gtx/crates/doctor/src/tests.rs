use crate::exec::{Outcome, Step};
use crate::plan::{plan, Action, Options, Planned, CHECKS};
use crate::report::{execute, exit_code, parse_cargo, to_json, Status};
use gtx_core::Game;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct Tree(PathBuf);

impl Tree {
    fn new(tag: &str) -> Tree {
        let d = std::env::temp_dir().join(format!("gtx-doctor-test-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(d.join("mods")).unwrap();
        std::fs::write(d.join("hooks.txt"), "no hooks").unwrap();
        std::fs::write(d.join("game.exe"), "x").unwrap();
        Tree(d)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn game(checks: Value) -> Game {
    Game { name: "t".into(), root: None, raw: json!({"doctor": {"checks": checks}}) }
}

fn get<'a>(p: &'a [Planned], name: &str) -> &'a Planned {
    p.iter().find(|p| p.name == name).unwrap()
}

fn skipped(p: &[Planned], name: &str) -> String {
    match &get(p, name).action {
        Action::Skip(w) => w.clone(),
        a => panic!("{name} not skipped: {a:?}"),
    }
}

fn runs<'a>(p: &'a [Planned], name: &str) -> &'a [Step] {
    match &get(p, name).action {
        Action::Run(s) => s,
        a => panic!("{name} not run: {a:?}"),
    }
}

#[test]
fn skips_when_inputs_are_absent() {
    let t = Tree::new("skip");
    let g = game(json!({
        "hooks-audit": {"hooks": "nope.txt"},
        "modlint": {"paths": ["mods", "gone"]},
        "importwatch": {"exe": "game.exe"},
        "lifter-diff": {},
        "symbols": {"sources": [{"kind": "functions", "path": "gone.tsv"}]}
    }));
    let p = plan(&g, &t.0, &Options::default());
    assert_eq!(p.len(), CHECKS.len());
    assert!(skipped(&p, "hooks-audit").contains("hooks"));
    assert_eq!(get(&p, "hooks-audit").missing, ["nope.txt"]);
    assert_eq!(runs(&p, "modlint").len(), 1);
    assert_eq!(get(&p, "modlint").missing, ["gone"]);
    // An exe without a handler list would report nothing and look like a pass.
    assert!(skipped(&p, "importwatch").contains("handlers"));
    assert!(skipped(&p, "lifter-diff").contains("lift folders"));
    assert!(skipped(&p, "evscript").contains("doctor.checks"));
    assert!(skipped(&p, "symbols").contains("sources"));
    assert_eq!(skipped(&p, "tests"), "needs --with-tests");
}

#[test]
fn only_skip_tests_and_lift_flags() {
    let t = Tree::new("filter");
    let g = game(json!({"modlint": {"paths": ["mods"]}, "hooks-audit": {"hooks": "hooks.txt"}}));
    let o = Options { only: vec!["modlint".into(), "lifter-diff".into()], skip: vec!["modlint".into()], lift_old: Some("mods".into()), lift_new: Some("mods".into()), ..Options::default() };
    let p = plan(&g, &t.0, &o);
    assert_eq!(skipped(&p, "modlint"), "--skip");
    assert_eq!(skipped(&p, "hooks-audit"), "not in --only");
    assert_eq!(runs(&p, "lifter-diff").len(), 1);
    std::fs::write(t.0.join("Cargo.toml"), "").unwrap();
    let g = game(json!({"tests": {"workspace": "."}}));
    let p = plan(&g, &t.0, &Options { with_tests: true, ..Options::default() });
    assert!(matches!(runs(&p, "tests"), [Step::CargoTest { .. }]));
}

#[test]
fn symbols_imports_then_asks_for_conflicts() {
    let t = Tree::new("sym");
    let g = game(json!({"symbols": {"sources": [{"kind": "functions", "path": "hooks.txt", "offset": 16}]}}));
    let p = plan(&g, &t.0, &Options { scratch: PathBuf::from("s"), ..Options::default() });
    let steps = runs(&p, "symbols");
    assert_eq!(steps.len(), 2);
    let Step::Tool(a) = &steps[0] else { panic!() };
    assert_eq!(&a[..3], ["symbols", "import", "--source"]);
    assert!(a.contains(&"16".to_string()) && a.contains(&"s/symbols.json".to_string()));
    let Step::Tool(b) = &steps[1] else { panic!() };
    assert_eq!(b[1], "conflicts");
}

fn planned(name: &'static str, steps: usize) -> Planned {
    Planned { name, action: Action::Run(vec![Step::Tool(vec![name.into()]); steps]), missing: vec![] }
}

fn answer(code: i32, findings: usize) -> Outcome {
    let f: Vec<Value> = (0..findings).map(|i| json!({"kind": "k", "message": format!("m{i}")})).collect();
    Outcome { code, stdout: json!({"findings": f, "summary": {"n": 1, "big": "x".repeat(4000)}}).to_string(), stderr: "boom".into() }
}

fn status_of(outcomes: Vec<Outcome>) -> (Vec<Status>, i32) {
    let planned: Vec<Planned> = outcomes.iter().zip(CHECKS).map(|(_, n)| planned(n, 1)).collect();
    let mut it = outcomes.into_iter();
    let r = execute(planned, &mut |_| it.next().unwrap(), None, 5);
    (r.iter().map(|r| r.status).collect(), exit_code(&r))
}

#[test]
fn exit_code_roll_up() {
    assert_eq!(status_of(vec![answer(0, 0), answer(0, 0)]).1, 0);
    assert_eq!(status_of(vec![answer(0, 0), answer(1, 2)]).1, 1);
    let (s, c) = status_of(vec![answer(2, 0), answer(1, 1)]);
    assert_eq!((s, c), (vec![Status::Error, Status::Findings], 1));
    assert_eq!(status_of(vec![answer(0, 0), answer(2, 0)]).1, 2);
    // A crash or non-JSON output is an error, never a pass.
    assert_eq!(status_of(vec![Outcome { code: 101, ..Outcome::default() }]).0, [Status::Error]);
    assert_eq!(status_of(vec![Outcome { code: 0, stdout: "hi".into(), stderr: String::new() }]).0, [Status::Error]);
    // Nothing ran: not a pass.
    assert_eq!(status_of(vec![]).1, 2);
}

#[test]
fn report_shape() {
    let mut outs = vec![answer(1, 4), answer(0, 0)].into_iter();
    let skip = Planned { name: "evscript", action: Action::Skip("why".into()), missing: vec!["a".into()] };
    let r = execute(vec![planned("modlint", 2), skip], &mut |_| outs.next().unwrap(), None, 2);
    let v = to_json("t", Path::new("r"), &r, exit_code(&r));
    assert_eq!((v["tool"].as_str(), v["ok"].as_bool(), v["exit"].as_i64()), (Some("doctor"), Some(false), Some(1)));
    let c = &v["checks"][0];
    assert_eq!((c["check"].as_str(), c["status"].as_str(), c["findings"].as_u64()), (Some("modlint"), Some("findings"), Some(4)));
    assert_eq!(c["kinds"]["k"], 4);
    assert_eq!(c["examples"].as_array().unwrap().len(), 2);
    assert_eq!(c["summaries"].as_array().unwrap().len(), 2);
    assert!(c["summaries"][0]["big"].as_str().unwrap().contains("see --out"));
    assert_eq!(v["checks"][1]["status"], "skipped");
    assert_eq!(v["checks"][1]["notes"], json!(["why", "missing inputs: a"]));
    let md = v["markdown"].as_str().unwrap();
    assert!(md.contains("| modlint | findings | 4 |") && md.contains("1 skipped"), "{md}");
}

#[test]
fn cargo_output() {
    let t = "test a::b ... ok\ntest a::c ... FAILED\ntest result: FAILED. 3 passed; 1 failed; 0 ignored; 0 measured\ntest result: ok. 2 passed; 0 failed;\n";
    assert_eq!(parse_cargo(t), (5, 1, vec!["a::c".to_string()]));
    let step = Step::CargoTest { dir: "d".into(), target: "t".into() };
    let p = Planned { name: "tests", action: Action::Run(vec![step]), missing: vec![] };
    let r = execute(vec![p], &mut |_| Outcome { code: 101, stdout: String::new(), stderr: "error: nope".into() }, None, 3);
    assert_eq!((r[0].status, r[0].count), (Status::Findings, 1));
}

#[test]
fn bad_usage() {
    let run = |a: &[&str]| crate::run(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(run(&[]), 2);
    assert_eq!(run(&["--game", "none.json"]), 2);
    assert_eq!(run(&["--frobnicate"]), 2);
}
