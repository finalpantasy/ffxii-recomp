// FFXII Mod Studio: the desktop face of ffxii-mod, laid out like Spira Studio. Top bar (Play/Edit/Review,
// Simple/Pro, tools, Undo/Compare/Save), icon rail and outliner on the left, the work surface in the center,
// inspector and layer stack on the right, and the deck (ask, history, diff, actions) at the bottom.
// Every button runs an operation from ops.rs, the same ones the CLI, MCP and HTTP API call, on a worker thread.
// Mutating operations snapshot their mod folder or save first, which gives unlimited undo and redo.
use crate::ops::{self, Ctx};
use crate::theme::{self as th, Icon};
use eframe::egui::{self, Color32, RichText, Vec2};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rail {
    Data,
    Saves,
    Board,
    World,
    Mods,
    Ai,
}

pub const RAILS: &[(Rail, Icon, &str)] = &[
    (Rail::Data, Icon::Data, "Data: items, gear, licenses, shops (Ctrl+1)"),
    (Rail::Saves, Icon::Saves, "Saves: characters, gambits, equipment (Ctrl+2)"),
    (Rail::Board, Icon::Board, "License boards (Ctrl+3)"),
    (Rail::World, Icon::World, "World: treasure, chests per map, enemies (Ctrl+4)"),
    (Rail::Mods, Icon::Mods, "Mods as layers, diff and conflicts (Ctrl+5)"),
    (Rail::Ai, Icon::Ai, "Actions, presets and the command palette (Ctrl+6)"),
];

#[derive(Clone, PartialEq, Debug)]
pub enum Surface {
    Table(String),
    Shops,
    Find,
    Randomizer,
    Gambits,
    Equipment,
    Board,
    Balancer,
    Placement,
    Diff,
    Viewport,
    Actions,
    Tools,
}

impl Surface {
    pub fn label(&self) -> String {
        match self {
            Surface::Table(k) => crate::layers::table(k).map(|t| t.1.to_string()).unwrap_or_else(|_| k.clone()),
            Surface::Shops => "Shops".into(),
            Surface::Find => "Find and replace".into(),
            Surface::Randomizer => "Treasure randomizer".into(),
            Surface::Gambits => "Gambits".into(),
            Surface::Equipment => "Equipment".into(),
            Surface::Board => "Jobs".into(),
            Surface::Balancer => "Enemies and rewards".into(),
            Surface::Placement => "Chests".into(),
            Surface::Diff => "Changes and conflicts".into(),
            Surface::Viewport => "Live game".into(),
            Surface::Actions => "Actions and presets".into(),
            Surface::Tools => "Modding tools".into(),
        }
    }
    pub fn rail(&self) -> Rail {
        match self {
            Surface::Table(k) if k == "licenses" => Rail::Board,
            Surface::Table(_) | Surface::Shops | Surface::Find => Rail::Data,
            Surface::Gambits | Surface::Equipment => Rail::Saves,
            Surface::Board => Rail::Board,
            Surface::Randomizer | Surface::Balancer | Surface::Placement | Surface::Viewport => Rail::World,
            Surface::Diff => Rail::Mods,
            Surface::Actions => Rail::Ai,
            Surface::Tools => Rail::Ai,
        }
    }
    /// The op behind the surface, for tooltips.
    pub fn op(&self) -> &'static str {
        match self {
            Surface::Table(_) => "table / formula",
            Surface::Shops => "shops_list / shop_edit",
            Surface::Find => "formula",
            Surface::Randomizer => "randomize",
            Surface::Gambits => "save_show / gambit_set / gambit_auto",
            Surface::Equipment => "equip_optimize / equip_set",
            Surface::Board => "board_show / board_edit / license_cost",
            Surface::Balancer => "balance",
            Surface::Placement => "map_chests / chest_place",
            Surface::Diff => "diff",
            Surface::Viewport => "ffxii-dev shot",
            Surface::Actions => "(replays ops)",
            Surface::Tools => "(every tool op)",
        }
    }
}

/// One undoable change: the op, its args, and the snapshot taken just before it.
pub struct Hist {
    pub label: String,
    pub op: String,
    pub args: Value,
    pub before: String,
    pub redo: Option<String>,
    pub target: String,
}

/// A recorded or built-in action: ops replayed in order on the current mod.
#[derive(Clone)]
pub struct Action {
    pub name: String,
    pub steps: Vec<(String, Value)>,
    pub builtin: bool,
    pub help: String,
}

type Done = (String, Result<Value, String>);

pub struct Studio {
    ctx: Arc<Mutex<Ctx>>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    pub busy: Vec<String>,
    pub status: String,
    pub status_bad: bool,
    pub mods: Vec<Value>,
    pub mods_root: String,
    /// Requests to run one after another at start (FFXII_MOD_ASK, separated by ";;"), for tests and shots.
    ask_queue: Vec<String>,
    pub(crate) mod_id: String,
    pub new_mod: String,
    // Shell
    pub mode: usize, // 0 Play, 1 Edit, 2 Review
    pub pro: bool,
    pub rail: Rail,
    pub surface: Surface,
    pub compare: bool,
    pub outline_find: String,
    pub open: HashSet<String>,
    pub focus_find: bool,
    pub tables: Vec<Value>,
    pub all: BTreeMap<String, Value>,
    pub grid: crate::gui_grid::Grid,
    pub layers: Vec<Value>,
    pub hidden: BTreeSet<String>,
    pub diff: Option<Value>,
    pub hist: Vec<Hist>,
    pub hist_pos: usize,
    pub hist_goal: Option<usize>,
    pub recording: Option<Vec<(String, Value)>>,
    pub actions: Vec<Action>,
    pub deck: crate::gui_deck::Deck,
    pub boards: Vec<Value>,
    pub prefs: crate::toolbar::Prefs,
    // Items (all fields of one item, in the inspector)
    pub item_sel: Option<Value>,
    pub item_edit: Vec<(String, String)>,
    // Shops
    shop_list: Vec<Value>,
    shop_sel: Option<Value>,
    shop_add: String,
    // Randomizer
    pub seed: String,
    rando_pool: usize,
    rando_armlet: bool,
    rando_kind: bool,
    rando_spawn: bool,
    pub rando_result: Option<Value>,
    pub(crate) gam: crate::gui_save::SaveUi,
    pub(crate) eq: crate::gui_equip::EquipUi,
    pub(crate) lb: crate::gui_board::BoardUi,
    pub(crate) bal: crate::gui_balance::BalanceUi,
    pub(crate) pl: crate::gui_place::PlaceUi,
    shot: Option<(String, u32)>,
    shot_img: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    started: bool,
}

pub fn run(vbf: Option<String>, mods: Option<String>) -> Result<(), String> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf()));
    // Installed next to the game: prefer the game's own archive and mods folder.
    let vbf = vbf.or_else(|| {
        let p = exe_dir.as_ref()?.join("FFXII_TZA.vbf");
        p.exists().then(|| p.display().to_string())
    });
    let mods = mods.or_else(|| std::env::var("FFXII_MODS_DIR").ok()).or_else(|| {
        let d = exe_dir.as_ref()?;
        (d.join("FFXII_TZA.vbf").exists() || d.join("ffxii_recomp.exe").exists()).then(|| d.join("mods").display().to_string())
    });
    let ctx = Ctx::new(vbf.as_deref(), mods.as_deref());
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FFXII Mod Studio")
            .with_inner_size([1480.0, 900.0])
            .with_min_inner_size([1100.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native("FFXII Mod Studio", opts, Box::new(move |cc| Ok(Box::new(Studio::new(cc, ctx)))))
        .map_err(|e| format!("window: {e}"))
}

// Older surfaces call these; they now draw in the Studio style.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    th::block(ui, add)
}

pub fn heading(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(title).size(15.0).strong().color(th::TEXT));
        if !sub.is_empty() {
            ui.label(RichText::new(sub).color(th::TEXT_FAINT));
        }
    });
    ui.add_space(2.0);
}

pub fn gold_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    th::primary(ui, text)
}

/// `ffxii-mod call <op> '<args>'`: the CLI line that does the same as a button.
pub fn cli(op: &str, args: &Value) -> String {
    format!("ffxii-mod call {op} '{}'", serde_json::to_string(args).unwrap_or_default())
}

/// Which mod folder or save an op changes, as snapshot args; None for read-only ops.
pub fn snap_target(op: &str, a: &Value) -> Option<Value> {
    let m = a.get("mod").and_then(Value::as_str);
    let save = a.get("save").and_then(Value::as_str);
    let write = a.get("write").and_then(Value::as_bool).unwrap_or(false);
    match op {
        "item_set" | "shop_edit" | "randomize" | "formula" | "table_import" | "mod_set" | "chest_place" | "board_edit" | "license_cost" | "mod_new" | "job_new" | "job_set" | "job_delete" => {
            m.map(|m| json!({"mod": m}))
        }
        "balance" if !a.get("show").and_then(Value::as_bool).unwrap_or(false) => m.map(|m| json!({"mod": m})),
        "gambit_set" | "equip_set" => save.map(|s| json!({"save": s})),
        "gambit_auto" | "equip_optimize" if write => save.map(|s| json!({"save": s})),
        _ => None,
    }
}

/// History label of a batch: its formula and how many tables it ran on, or its first step and the rest's count.
fn batch_label(ran: &[(String, Value)]) -> String {
    let (op, a) = &ran[0];
    if ran.len() == 1 {
        return label_for(op, a);
    }
    if ran.iter().all(|(o, x)| o == "formula" && x["expr"] == a["expr"]) {
        return format!("{} ({} tables)", a["expr"].as_str().unwrap_or(""), ran.len());
    }
    format!("{} + {} more", label_for(op, a), ran.len() - 1)
}

fn label_for(op: &str, a: &Value) -> String {
    match op {
        "formula" => format!("{}: {}", a["table"].as_str().unwrap_or(""), a["expr"].as_str().unwrap_or("")),
        "item_set" => format!("Item {}", a["item"].as_str().unwrap_or("")),
        "shop_edit" => format!("Shop {}", a["shop"]),
        "randomize" => format!("Randomize ({})", a["seed"].as_str().unwrap_or("")),
        "mod_set" => format!("Layer {}", a["mod"].as_str().unwrap_or("")),
        "balance" => "Balance".into(),
        "chest_place" => format!("Chest {} #{}", a["map"].as_str().unwrap_or(""), a["slot"]),
        "board_edit" => "License board".into(),
        "license_cost" => "License costs".into(),
        "job_new" => format!("New job {}", a["name"].as_str().unwrap_or("")),
        "job_set" => format!("Job {}", a["job"].as_str().unwrap_or("")),
        "job_delete" => format!("Delete job {}", a["job"].as_str().unwrap_or("")),
        "gambit_set" | "gambit_auto" => "Gambits".into(),
        "equip_set" | "equip_optimize" => "Equipment".into(),
        "table_import" => format!("Import {}", a["table"].as_str().unwrap_or("")),
        "mod_new" => format!("New mod {}", a["mod"].as_str().unwrap_or("")),
        o => o.to_string(),
    }
}

impl Studio {
    fn new(cc: &eframe::CreationContext, ctx: Ctx) -> Studio {
        th::fonts(&cc.egui_ctx);
        th::apply(&cc.egui_ctx);
        let (tx, rx) = channel();
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        let shot = std::env::var("FFXII_MOD_SHOT").ok().map(|p| (p, 0));
        let surface = match env("FFXII_MOD_TAB").to_lowercase().as_str() {
            "shops" => Surface::Shops,
            "randomizer" => Surface::Randomizer,
            "gambits" => Surface::Gambits,
            "equipment" => Surface::Equipment,
            "licenses" | "board" => Surface::Board,
            "balancer" => Surface::Balancer,
            "placement" => Surface::Placement,
            "diff" => Surface::Diff,
            "find" => Surface::Find,
            "tools" => Surface::Tools,
            "actions" => Surface::Actions,
            "viewport" => Surface::Viewport,
            "" if env("FFXII_MOD_MODE") == "review" => Surface::Diff,
            "" if env("FFXII_MOD_MODE") == "play" => Surface::Viewport,
            "" | "items" => Surface::Table("weapons".into()),
            t => Surface::Table(t.to_string()),
        };
        let mut s = Studio {
            ctx: Arc::new(Mutex::new(ctx)),
            tx,
            rx,
            busy: vec![],
            status: "Ready.".into(),
            status_bad: false,
            mods: vec![],
            mods_root: String::new(),
            ask_queue: vec![],
            mod_id: std::env::var("FFXII_MOD_ID").unwrap_or_else(|_| crate::toolbar::Prefs::load().mod_id),
            new_mod: String::new(),
            mode: match env("FFXII_MOD_MODE").as_str() {
                "play" => 0,
                "review" => 2,
                _ => 1,
            },
            pro: env("FFXII_MOD_SIMPLE") != "1",
            rail: surface.rail(),
            surface: surface.clone(),
            compare: env("FFXII_MOD_COMPARE") == "1",
            outline_find: env("FFXII_MOD_FIND"),
            open: HashSet::new(),
            focus_find: false,
            tables: vec![],
            all: BTreeMap::new(),
            grid: crate::gui_grid::Grid::default(),
            layers: vec![],
            hidden: env("FFXII_MOD_HIDE").split(',').filter(|x| !x.is_empty()).map(str::to_string).collect(),
            diff: None,
            hist: vec![],
            hist_pos: 0,
            hist_goal: None,
            recording: None,
            actions: vec![],
            deck: crate::gui_deck::Deck::default(),
            boards: vec![],
            prefs: crate::toolbar::Prefs::load(),
            item_sel: None,
            item_edit: vec![],
            shop_list: vec![],
            shop_sel: None,
            shop_add: String::new(),
            seed: "crystal".into(),
            rando_pool: 0,
            rando_armlet: true,
            rando_kind: true,
            rando_spawn: false,
            rando_result: None,
            gam: crate::gui_save::SaveUi::default(),
            eq: crate::gui_equip::EquipUi::default(),
            lb: crate::gui_board::BoardUi::default(),
            bal: crate::gui_balance::BalanceUi::default(),
            pl: crate::gui_place::PlaceUi::default(),
            shot,
            shot_img: Arc::new(Mutex::new(None)),
            started: false,
        };
        if let Surface::Table(k) = &surface {
            s.grid.key = k.clone();
        }
        s.gam.path = env("FFXII_MOD_SAVE");
        s.grid.sel = env("FFXII_MOD_SEL").split(',').filter_map(|x| x.trim().parse().ok()).collect();
        s.deck.tab = match env("FFXII_MOD_DECK").as_str() {
            "history" => 1,
            "diff" => 2,
            "actions" => 3,
            _ => 0,
        };
        s.deck.palette = env("FFXII_MOD_PALETTE") == "1";
        s.deck.palette_q = env("FFXII_MOD_PALETTE_Q");
        s.actions = crate::gui_deck::builtin_actions();
        s.open.insert("tables".into());
        s
    }

    /// Run one operation on a worker thread; its result comes back tagged. A change is snapshotted first.
    pub fn run_op(&mut self, tag: &str, op: &str, args: Value) {
        self.run_steps(tag, vec![(op.to_string(), args)], true);
    }

    /// Run operations in order on one worker thread. With `history`, each change is snapshotted first and
    /// reported as a history entry; the tag gets the last result (or all results when there are several).
    pub fn run_steps(&mut self, tag: &str, steps: Vec<(String, Value)>, history: bool) {
        if history {
            if let Some(r) = self.recording.as_mut() {
                for (op, a) in &steps {
                    if snap_target(op, a).is_some() {
                        r.push((op.clone(), a.clone()));
                    }
                }
            }
        }
        let ctx = self.ctx.clone();
        let tx = self.tx.clone();
        let tag = tag.to_string();
        self.busy.push(tag.clone());
        let many = steps.len() > 1;
        std::thread::spawn(move || {
            let mut c = match ctx.lock() {
                Ok(c) => c,
                Err(_) => {
                    let _ = tx.send((tag, Err("internal error (lock)".into())));
                    return;
                }
            };
            // One snapshot per mod or save for the whole batch, so one undo takes the batch back.
            let mut done: Vec<(Value, Value, Vec<(String, Value)>)> = vec![];
            let mut all = vec![];
            let mut err = None;
            for (op, a) in steps {
                let target = history.then(|| snap_target(&op, &a)).flatten();
                if let Some(sa) = target.clone().filter(|sa| !done.iter().any(|d| d.0 == *sa)) {
                    match ops::call(&mut c, "snapshot", &sa) {
                        Ok(v) => done.push((sa, v, vec![])),
                        Err(e) => {
                            err = Some(format!("snapshot before {op}: {e}"));
                            break;
                        }
                    }
                }
                match ops::call(&mut c, &op, &a) {
                    Ok(v) => {
                        if let Some(d) = target.and_then(|sa| done.iter_mut().find(|d| d.0 == sa)) {
                            d.2.push((op, a));
                        }
                        all.push(v);
                    }
                    Err(e) => {
                        err = Some(e);
                        break;
                    }
                }
            }
            for (_, b, ran) in done.into_iter().filter(|d| !d.2.is_empty()) {
                let label = batch_label(&ran);
                let (op, args) = ran.into_iter().next().unwrap();
                let _ = tx.send(("__hist".into(), Ok(json!({"op": op, "args": args, "label": label, "before": b["id"], "target": b["target"]}))));
            }
            if let Some(e) = err {
                let _ = tx.send((tag, Err(e)));
                return;
            }
            let out = if many { Value::Array(all) } else { all.pop().unwrap_or(Value::Null) };
            let _ = tx.send((tag, Ok(out)));
        });
    }

    pub fn set_status(&mut self, s: impl Into<String>, bad: bool) {
        self.status = s.into();
        self.status_bad = bad;
    }

    pub fn busy_with(&self, t: &str) -> bool {
        self.busy.iter().any(|b| b == t)
    }

    /// The `mods` argument for merged views: every enabled layer except the hidden ones (None = all enabled).
    pub fn visible(&self) -> Option<Vec<String>> {
        if self.hidden.is_empty() {
            return None;
        }
        Some(
            self.layers
                .iter()
                .filter(|l| l["enabled"].as_bool().unwrap_or(true))
                .filter_map(|l| l["id"].as_str())
                .filter(|id| !self.hidden.contains(*id))
                .map(str::to_string)
                .collect(),
        )
    }

    pub fn vis_args(&self, mut a: Value) -> Value {
        if let Some(v) = self.visible() {
            a["mods"] = json!(v);
        }
        a
    }

    /// Re-read everything a change can affect: layers, the merged tables, the diff.
    pub fn reload_views(&mut self) {
        crate::gui_board::reset(self);
        self.run_op("mods", "mods_list", json!({}));
        self.run_op("layers", "layers", json!({}));
        self.reload_tables();
        self.run_op("diff", "diff", self.vis_args(json!({})));
        if let Some(n) = self.shop_sel.as_ref().and_then(|s| s["shop"].as_u64()) {
            self.run_op("shop", "shop_show", json!({"shop": n}));
        }
    }

    pub fn reload_tables(&mut self) {
        let keys: Vec<String> = crate::layers::TABLES.iter().map(|t| t.0.to_string()).collect();
        let steps: Vec<(String, Value)> = keys.iter().map(|k| ("table".to_string(), self.vis_args(json!({"table": k})))).collect();
        self.run_steps("tables_all", steps, false);
    }

    pub fn go(&mut self, s: Surface) {
        self.rail = s.rail();
        if self.mode == 0 && s != Surface::Viewport {
            self.mode = 1;
        }
        match &s {
            Surface::Table(k) => {
                if self.grid.key != *k {
                    self.grid.key = k.clone();
                    self.grid.sel.clear();
                    self.grid.anchor = None;
                    self.item_sel = None;
                }
            }
            Surface::Shops if self.shop_list.is_empty() => self.run_op("shops", "shops_list", json!({})),
            Surface::Gambits => crate::gui_save::on_start(self),
            Surface::Equipment => crate::gui_equip::on_start(self),
            Surface::Board => crate::gui_board::on_start(self),
            Surface::Balancer => crate::gui_balance::on_start(self),
            Surface::Placement => crate::gui_place::on_start(self),
            Surface::Diff => self.run_op("diff", "diff", self.vis_args(json!({}))),
            _ => {}
        }
        self.surface = s;
    }

    pub fn undo(&mut self) {
        if self.hist_pos == 0 || self.busy_with("undo") || self.busy_with("redo") {
            return;
        }
        let h = &self.hist[self.hist_pos - 1];
        let steps = vec![("snapshot".to_string(), json!({"save": h.target})), ("restore".to_string(), json!({"id": h.before}))];
        self.run_steps("undo", steps, false);
    }

    pub fn redo(&mut self) {
        if self.hist_pos >= self.hist.len() || self.busy_with("undo") || self.busy_with("redo") {
            return;
        }
        let Some(id) = self.hist[self.hist_pos].redo.clone() else { return };
        self.run_steps("redo", vec![("restore".to_string(), json!({"id": id}))], false);
    }

    /// Step through history until `pos` entries are applied.
    pub fn history_to(&mut self, pos: usize) {
        self.hist_goal = Some(pos);
        self.history_step();
    }

    fn history_step(&mut self) {
        let Some(g) = self.hist_goal else { return };
        if g < self.hist_pos {
            self.undo();
        } else if g > self.hist_pos {
            self.redo();
        } else {
            self.hist_goal = None;
        }
    }

    /// Replay an action on the current mod (its `mod` args become the current mod; `save` args the current save).
    pub fn play_action(&mut self, i: usize) {
        let Some(a) = self.actions.get(i).cloned() else { return };
        let steps: Vec<(String, Value)> = a
            .steps
            .iter()
            .map(|(op, args)| {
                let mut args = args.clone();
                if args.get("mod").is_some() || matches!(op.as_str(), "formula" | "balance" | "randomize" | "license_cost") {
                    args["mod"] = json!(self.mod_id);
                }
                if args.get("save").is_some() && !self.gam.path.is_empty() {
                    args["save"] = json!(self.gam.path);
                }
                (op.clone(), args)
            })
            .collect();
        self.set_status(format!("Playing action '{}' ({} steps) on mod '{}'…", a.name, steps.len(), self.mod_id), false);
        self.run_steps("action", steps, true);
    }

    fn finish(&mut self, tag: String, r: Result<Value, String>) {
        if tag != "__hist" {
            self.busy.retain(|t| t != &tag);
        }
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                self.hist_goal = None;
                if tag == "board_show" && crate::gui_board::job_gone(self) {
                    return;
                }
                self.set_status(e, true);
                return;
            }
        };
        match tag.as_str() {
            "__hist" => {
                let op = v["op"].as_str().unwrap_or("").to_string();
                self.hist.truncate(self.hist_pos);
                self.hist.push(Hist {
                    label: v["label"].as_str().unwrap_or("").to_string(),
                    op,
                    args: v["args"].clone(),
                    before: v["before"].as_str().unwrap_or("").to_string(),
                    redo: None,
                    target: v["target"].as_str().unwrap_or("").to_string(),
                });
                self.hist_pos = self.hist.len();
                if !self.busy.iter().any(|b| b == "action") {
                    self.reload_views();
                }
            }
            "undo" => {
                let redo = v[0]["id"].as_str().map(str::to_string);
                if self.hist_pos > 0 {
                    self.hist[self.hist_pos - 1].redo = redo;
                    self.hist_pos -= 1;
                    self.set_status(format!("Undid: {}", self.hist[self.hist_pos].label), false);
                }
                self.reload_views();
                self.history_step();
            }
            "redo" => {
                if self.hist_pos < self.hist.len() {
                    self.hist_pos += 1;
                    self.set_status(format!("Redid: {}", self.hist[self.hist_pos - 1].label), false);
                }
                self.reload_views();
                self.history_step();
            }
            "action" => {
                self.set_status("Action done.", false);
                self.reload_views();
            }
            "mods" => {
                self.mods_root = v["root"].as_str().unwrap_or("").to_string();
                self.mods = v["mods"].as_array().cloned().unwrap_or_default();
                if self.deck.actions_loaded.is_none() && !self.mods_root.is_empty() {
                    crate::gui_deck::load_actions(self);
                }
            }
            "layers" => {
                let first = self.layers.is_empty();
                self.layers = v.as_array().cloned().unwrap_or_default();
                if first && !self.hidden.is_empty() {
                    // The views asked for before the layer list came in could not name the visible layers.
                    self.reload_tables();
                    self.run_op("diff", "diff", self.vis_args(json!({})));
                }
            }
            "tables" => self.tables = v.as_array().cloned().unwrap_or_default(),
            "tables_all" => {
                for t in v.as_array().cloned().unwrap_or_default() {
                    if let Some(k) = t["table"].as_str() {
                        self.all.insert(k.to_string(), t.clone());
                    }
                }
            }
            "table" => {
                if let Some(k) = v["table"].as_str() {
                    self.all.insert(k.to_string(), v.clone());
                }
            }
            "diff" => self.diff = Some(v),
            "boards" => self.boards = v.as_array().cloned().unwrap_or_default(),
            "item" => {
                self.item_edit = v["fields"]
                    .as_array()
                    .map(|f| f.iter().map(|x| (x["field"].as_str().unwrap_or("").to_string(), x["value"].to_string())).collect())
                    .unwrap_or_default();
                self.item_sel = Some(v);
            }
            "item_set" => self.set_status(format!("Saved to mod '{}': {} patch lines.", self.mod_id, v["lines"].as_u64().unwrap_or(0)), false),
            "formula" | "grid_edit" => self.set_status(format!("Mod '{}': {} fields changed.", self.mod_id, v["lines"].as_u64().unwrap_or(0)), false),
            "find_replace" => {
                let n: u64 = v.as_array().map(|a| a.iter().filter_map(|x| x["lines"].as_u64()).sum()).unwrap_or(v["lines"].as_u64().unwrap_or(0));
                self.set_status(format!("Replaced in mod '{}': {n} fields.", self.mod_id), false);
            }
            "export" => self.set_status(format!("Exported {} rows to {}", v["rows"], v["path"].as_str().unwrap_or("")), false),
            "import" => self.set_status(format!("Imported into mod '{}': {} cells changed.", self.mod_id, v["changed_cells"]), false),
            "checkpoint" => {
                self.hist.truncate(self.hist_pos);
                self.hist.push(Hist {
                    label: format!("Checkpoint: {}", self.mod_id),
                    op: "snapshot".into(),
                    args: json!({"mod": self.mod_id}),
                    before: v["id"].as_str().unwrap_or("").to_string(),
                    redo: None,
                    target: v["target"].as_str().unwrap_or("").to_string(),
                });
                self.hist_pos = self.hist.len();
                self.set_status(format!("Mod '{}' is saved (every edit is written as you make it); checkpoint added to History.", self.mod_id), false);
            }
            "shops" => self.shop_list = v.as_array().cloned().unwrap_or_default(),
            "shop" => self.shop_sel = Some(v),
            "shop_edit" => self.set_status(format!("Shop saved to mod '{}'.", self.mod_id), false),
            "randomize" => {
                self.set_status(
                    format!("Randomizer mod '{}' written: {} chests, lock-out check {}.", v["mod"].as_str().unwrap_or(""), v["chests"], v["lockout_check"].as_str().unwrap_or("?")),
                    false,
                );
                self.rando_result = Some(v);
            }
            "ask" => crate::gui_deck::ask_done(self, v),
            "palette" => crate::gui_deck::palette_done(self, v),
            "board_show" | "board_edit" | "license_cost" | "jobs_list" | "job_new" | "job_set" | "job_delete" => crate::gui_board::finish(self, &tag, v),
            "balance_show" | "balance_save" => crate::gui_balance::finish(self, &tag, v),
            "chest_maps" | "map_chests" | "chest_place" => crate::gui_place::finish(self, &tag, v),
            t if t.starts_with("save_eq") => crate::gui_equip::finish(self, t, v),
            t if t.starts_with("save") => crate::gui_save::finish(self, t, v),
            _ => {}
        }
    }

    pub fn mod_picker(&mut self, ui: &mut egui::Ui, width: f32) {
        let ids: Vec<String> = self.mods.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect();
        egui::ComboBox::from_id_salt("mod").selected_text(RichText::new(&self.mod_id).color(th::TEXT).strong()).width(width).show_ui(ui, |ui| {
            for id in &ids {
                ui.selectable_value(&mut self.mod_id, id.clone(), id);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.new_mod).hint_text("new mod id").desired_width(120.0));
                if ui.button("Create").on_hover_text(cli("mod_new", &json!({"mod": "<id>"}))).clicked() && crate::modfs::valid_id(self.new_mod.trim()) {
                    let id = self.new_mod.trim().to_string();
                    self.run_op("mods", "mod_new", json!({"mod": id}));
                    self.mod_id = id;
                    self.new_mod.clear();
                    self.reload_views();
                }
            });
        })
        .response
        .on_hover_text("The mod your edits are written to (the active layer)");
    }

    // ---------------- Top bar

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            // Mark: a small save-crystal badge.
            let (r, _) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 6.0, Color32::from_rgb(40, 72, 150));
            th::icon(ui.painter(), r.shrink(3.0), Icon::Saves, th::TEXT);
            ui.label(RichText::new("Mod Studio").strong().color(th::TEXT));
            ui.add_space(6.0);
            let modes = [("Play", th::MODE_PLAY), ("Edit", th::MODE_EDIT), ("Review", th::MODE_REVIEW)];
            if let Some(m) = th::segmented(ui, &modes, self.mode, &["Live game through the dev port (F5)", "Edit data, saves and the world (F6)", "Changes against vanilla and other mods (F7)"]) {
                self.set_mode(m);
            }
            if let Some(i) = th::segmented(ui, &[("Simple", th::ACCENT), ("Pro", th::ACCENT)], self.pro as usize, &["One guided panel (Tab)", "Every tool (Tab)"]) {
                self.pro = i == 1;
            }
            ui.add_space(4.0);
            // Breadcrumb: mod > surface > selection.
            self.mod_picker(ui, 130.0);
            if self.pro {
                ui.label(RichText::new(">").color(th::TEXT_FAINT));
                ui.label(RichText::new(self.surface.label()).color(th::TEXT_DIM));
            }
            if let (Surface::Table(_), true) = (&self.surface, self.pro) {
                let n = self.grid.sel.len();
                if n == 1 {
                    let name = self.grid.selected_rows(self).first().and_then(|r| r["name"].as_str().map(str::to_string)).unwrap_or_default();
                    ui.label(RichText::new(">").color(th::TEXT_FAINT));
                    ui.label(RichText::new(name).color(th::TEXT));
                } else if n > 1 {
                    ui.label(RichText::new(">").color(th::TEXT_FAINT));
                    ui.label(RichText::new(format!("{n} rows")).color(th::TEXT));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("?").strong())).on_hover_text("Shortcuts (F1)").clicked() {
                    self.deck.help = !self.deck.help;
                }
                let save_tip = format!("Every edit is written to the mod as you make it. Save checks that and adds a checkpoint to History (Ctrl+S).\n{}", cli("snapshot", &json!({"mod": self.mod_id})));
                if th::primary(ui, "Save").on_hover_text(save_tip).clicked() {
                    self.checkpoint();
                }
                if th::icon_button(ui, Icon::Compare, self.compare, 20.0, "Compare: vanilla next to modded (C)").clicked() {
                    self.compare = !self.compare;
                }
                let can_redo = self.hist_pos < self.hist.len() && self.hist[self.hist_pos].redo.is_some();
                ui.add_enabled_ui(can_redo, |ui| {
                    if th::icon_button(ui, Icon::Redo, false, 20.0, "Redo (Ctrl+Y)").clicked() {
                        self.redo();
                    }
                });
                ui.add_enabled_ui(self.hist_pos > 0, |ui| {
                    let tip = match self.hist_pos {
                        0 => "Undo (Ctrl+Z)".to_string(),
                        p => format!("Undo: {} (Ctrl+Z)", self.hist[p - 1].label),
                    };
                    if th::icon_button(ui, Icon::Undo, false, 20.0, &tip).clicked() {
                        self.undo();
                    }
                });
                ui.separator();
                if self.pro {
                    self.tool_strip(ui);
                }
            });
        });
    }

    /// Tools for the current surface (right to left).
    fn tool_strip(&mut self, ui: &mut egui::Ui) {
        if th::icon_button(ui, Icon::Command, self.deck.palette, 20.0, "Command palette: every op (Ctrl+K)").clicked() {
            self.deck.palette = true;
        }
        let rec = self.recording.is_some();
        if th::icon_button(ui, Icon::Record, rec, 20.0, if rec { "Stop recording the action (Ctrl+R)" } else { "Record an action (Ctrl+R)" }).clicked() {
            crate::gui_deck::toggle_record(self);
        }
        if let Surface::Table(k) = self.surface.clone() {
            let a = json!({"table": k, "format": "csv"});
            if th::icon_button(ui, Icon::Import, self.grid.import_open, 20.0, &format!("Import CSV or JSON into the mod\n{}", cli("table_import", &json!({"mod": self.mod_id, "table": k, "path": "<file>"})))).clicked() {
                self.grid.import_open = !self.grid.import_open;
            }
            if th::icon_button(ui, Icon::Export, false, 20.0, &format!("Export the merged table as CSV (Ctrl+E; Shift for JSON)\n{}", cli("table_export", &a))).clicked() {
                let json = ui.input(|i| i.modifiers.shift);
                self.run_op("export", "table_export", json!({"table": k, "format": if json { "json" } else { "csv" }}));
            }
            if th::icon_button(ui, Icon::Formula, self.grid.formula_focus, 20.0, &format!("Column formula (F2), e.g. price *= 1.5 where attack > 40\n{}", cli("formula", &json!({"mod": self.mod_id, "table": k, "expr": "<formula>"})))).clicked() {
                self.grid.formula_focus = true;
            }
        }
        if th::icon_button(ui, Icon::Find, self.surface == Surface::Find, 20.0, "Find and replace across all data (Ctrl+H)").clicked() {
            self.go(Surface::Find);
        }
        if th::icon_button(ui, Icon::Select, matches!(self.surface, Surface::Table(_)), 20.0, "Select rows: click, Ctrl+click, Shift+click, Ctrl+A").clicked() {
            if !matches!(self.surface, Surface::Table(_)) {
                let k = if self.grid.key.is_empty() { "weapons".to_string() } else { self.grid.key.clone() };
                self.go(Surface::Table(k));
            }
        }
    }

    pub fn set_mode(&mut self, m: usize) {
        self.mode = m;
        match m {
            0 => self.surface = Surface::Viewport,
            2 => {
                self.surface = Surface::Diff;
                self.deck.tab = 2;
                self.run_op("diff", "diff", self.vis_args(json!({})));
            }
            _ => {
                if matches!(self.surface, Surface::Viewport | Surface::Diff) {
                    let k = if self.grid.key.is_empty() { "weapons".to_string() } else { self.grid.key.clone() };
                    self.surface = Surface::Table(k);
                }
            }
        }
        self.rail = self.surface.rail();
    }

    pub fn checkpoint(&mut self) {
        self.run_steps("checkpoint", vec![("snapshot".into(), json!({"mod": self.mod_id}))], false);
    }

    // ---------------- Rail and outliner

    fn rail_panel(&mut self, ui: &mut egui::Ui) {
        if let Some(t) = crate::toolbar::show(ui, &mut self.prefs, &self.surface) {
            let to = t.surface();
            if to == self.surface {
                self.toggle_list();
            } else {
                self.go(to);
            }
        }
    }

    pub fn toggle_list(&mut self) {
        self.prefs.list = !self.prefs.list;
        self.prefs.save();
    }

    fn open_rail(&mut self, r: Rail) {
        match r {
            Rail::Saves if self.surface.rail() != Rail::Saves => self.go(Surface::Gambits),
            Rail::Board if self.surface.rail() != Rail::Board => self.go(Surface::Board),
            Rail::World if self.surface.rail() != Rail::World => self.go(Surface::Placement),
            Rail::Mods if self.surface.rail() != Rail::Mods => self.go(Surface::Diff),
            Rail::Ai if self.surface.rail() != Rail::Ai => self.go(Surface::Actions),
            Rail::Data if self.surface.rail() != Rail::Data => self.go(Surface::Table(if self.grid.key.is_empty() { "weapons".into() } else { self.grid.key.clone() })),
            _ => {}
        }
    }

    fn outliner(&mut self, ui: &mut egui::Ui) {
        let r = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let w = ui.available_width() - 20.0;
                let r = ui.add(egui::TextEdit::singleline(&mut self.outline_find).hint_text("Search").desired_width(w));
                if ui.add(egui::Button::new(RichText::new("<").color(th::TEXT_FAINT)).frame(false)).on_hover_text("Hide this list (Ctrl+B, or click the tool again)").clicked() {
                    self.toggle_list();
                }
                r
            })
            .inner;
        if self.focus_find {
            r.request_focus();
            self.focus_find = false;
        }
        ui.add_space(2.0);
        let q = self.outline_find.trim().to_lowercase();
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| match self.rail {
            Rail::Data => {
                self.outline_tables(ui, &q, &["consumables", "weapons", "offhand", "head", "body", "accessories", "magicks", "technicks"]);
                self.leaf(ui, "Shops", "every shop's stock lists", Surface::Shops);
                self.leaf(ui, "Find and replace", "across all tables", Surface::Find);
            }
            Rail::Saves => crate::gui_deck::outline_saves(self, ui, &q),
            Rail::Board => {
                th::section(ui, "Jobs");
                crate::gui_board::outline(self, ui, &q);
                th::section(ui, "Data");
                self.outline_tables(ui, &q, &["licenses"]);
            }
            Rail::World => crate::gui_deck::outline_world(self, ui, &q),
            Rail::Mods => crate::gui_deck::outline_mods(self, ui, &q),
            Rail::Ai => crate::gui_deck::outline_ai(self, ui, &q),
        });
    }

    pub fn leaf(&mut self, ui: &mut egui::Ui, label: &str, sub: &str, s: Surface) {
        let on = self.surface == s;
        let r = ui.add(egui::Button::selectable(on, RichText::new(label).color(if on { th::TEXT } else { th::TEXT_DIM })).min_size(Vec2::new(ui.available_width(), 18.0)));
        let r = r.on_hover_text(format!("{sub}\nop: {}", s.op()));
        if r.clicked() {
            self.go(s);
        }
    }

    /// Tables as tree nodes; rows matching the search are listed under their table.
    fn outline_tables(&mut self, ui: &mut egui::Ui, q: &str, keys: &[&str]) {
        for k in keys {
            let Ok(t) = crate::layers::table(k) else { continue };
            let rows = self.all.get(*k).and_then(|v| v["rows"].as_array().cloned()).unwrap_or_default();
            let changed = rows.iter().filter(|r| r["cells"].as_array().map(|c| c.iter().any(|c| c["value"] != c["vanilla"])).unwrap_or(false)).count();
            let hits: Vec<&Value> = if q.is_empty() {
                vec![]
            } else {
                rows.iter().filter(|r| r["name"].as_str().unwrap_or("").to_lowercase().contains(q) || r["id"].as_str().unwrap_or("").to_lowercase() == q).collect()
            };
            if !q.is_empty() && hits.is_empty() {
                continue;
            }
            let key = format!("t:{k}");
            let open = self.open.contains(&key) || !q.is_empty();
            let on = self.surface == Surface::Table(k.to_string());
            ui.horizontal(|ui| {
                let arrow = if open { "v" } else { ">" };
                if ui.add(egui::Button::new(RichText::new(arrow).color(th::TEXT_FAINT).monospace()).frame(false)).clicked() {
                    if !self.open.remove(&key) {
                        self.open.insert(key.clone());
                    }
                }
                let r = ui.add(egui::Button::selectable(on, RichText::new(t.1).color(if on { th::TEXT } else { th::TEXT_DIM })));
                if r.on_hover_text(format!("section {}, {} columns\nop: table / formula", t.2, t.4.len())).clicked() {
                    self.go(Surface::Table(k.to_string()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(rows.len().to_string()).small().color(th::TEXT_FAINT));
                    if changed > 0 {
                        th::chip(ui, &format!("{changed}"), th::CARD_SEL, th::ACCENT).on_hover_text(format!("{changed} rows changed by mods"));
                    }
                });
            });
            if open {
                let list: Vec<&Value> = if q.is_empty() { rows.iter().take(400).collect() } else { hits };
                for r in list {
                    let rec = r["rec"].as_u64().unwrap_or(0) as usize;
                    let sel = on && self.grid.sel.contains(&rec);
                    let mods = r["cells"].as_array().map(|c| c.iter().any(|c| c["by"].as_array().map(|b| !b.is_empty()).unwrap_or(false))).unwrap_or(false);
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        let txt = RichText::new(r["name"].as_str().unwrap_or("")).color(if sel { th::TEXT } else { th::TEXT_DIM });
                        let resp = ui.add(egui::Button::selectable(sel, txt));
                        if mods {
                            let p = resp.rect.right_center() + Vec2::new(5.0, 0.0);
                            ui.painter().circle_filled(p, 2.5, th::ACCENT);
                        }
                        if resp.clicked() {
                            self.go(Surface::Table(k.to_string()));
                            let ctrl = ui.input(|i| i.modifiers.command);
                            if !ctrl {
                                self.grid.sel.clear();
                            }
                            if !self.grid.sel.insert(rec) {
                                self.grid.sel.remove(&rec);
                            }
                            self.grid.anchor = Some(rec);
                            self.grid.scroll_to = Some(rec);
                        }
                    });
                }
            }
        }
    }

    // ---------------- Shops and randomizer surfaces (unchanged ops, Studio layout)

    fn shops_tab(&mut self, ui: &mut egui::Ui) {
        if self.shop_list.is_empty() && !self.busy_with("shops") {
            self.run_op("shops", "shops_list", json!({}));
        }
        heading(ui, "Shops", "Each shop has stock lists that the story or clan rank switches between.");
        let h = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(260.0, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                th::block(ui, |ui| {
                    ui.set_min_height(h - 20.0);
                    egui::ScrollArea::vertical().id_salt("shops").auto_shrink([false; 2]).show(ui, |ui| {
                        let q = self.outline_find.trim().to_lowercase();
                        let mut pick = None;
                        for s in &self.shop_list {
                            let n = s["shop"].as_u64().unwrap_or(0);
                            let sample = s["sample"].as_str().unwrap_or("");
                            if !q.is_empty() && !sample.to_lowercase().contains(&q) && n.to_string() != q {
                                continue;
                            }
                            let sel = self.shop_sel.as_ref().map(|x| x["shop"].as_u64() == Some(n)).unwrap_or(false);
                            if ui.add(egui::Button::selectable(sel, format!("Shop {n}  ·  {} items", s["items"])).min_size(Vec2::new(ui.available_width(), 20.0))).on_hover_text(sample).clicked() {
                                pick = Some(n);
                            }
                        }
                        if let Some(n) = pick {
                            self.run_op("shop", "shop_show", json!({"shop": n}));
                        }
                    });
                });
            });
            ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), h), egui::Layout::top_down(egui::Align::Min), |ui| {
                th::block(ui, |ui| {
                    ui.set_min_height(h - 20.0);
                    ui.set_width(ui.available_width());
                    let Some(sel) = self.shop_sel.clone() else {
                        ui.label(RichText::new("Pick a shop.").color(th::TEXT_FAINT));
                        return;
                    };
                    let n = sel["shop"].as_u64().unwrap_or(0);
                    th::section(ui, &format!("Shop {n}"));
                    egui::ScrollArea::vertical().id_salt("stock").auto_shrink([false; 2]).show(ui, |ui| {
                        for st in sel["stocks"].as_array().cloned().unwrap_or_default() {
                            let path = st["path"].as_str().unwrap_or("").to_string();
                            let when: Vec<String> = st["when"].as_array().map(|w| w.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("Stock {}   when {}", if path.is_empty() { "-" } else { &path }, when.join(" and "))).color(th::ACCENT));
                            ui.horizontal_wrapped(|ui| {
                                for it in st["items"].as_array().cloned().unwrap_or_default() {
                                    let name = it["name"].as_str().unwrap_or("");
                                    let a = json!({"mod": self.mod_id, "shop": n, "stock": path, "remove": [it["id"]]});
                                    if ui.button(format!("{name}  x")).on_hover_text(format!("Remove from this list\n{}", cli("shop_edit", &a))).clicked() {
                                        self.run_op("shop_edit", "shop_edit", a);
                                    }
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut self.shop_add).hint_text("item name or id").desired_width(180.0));
                                let a = json!({"mod": self.mod_id, "shop": n, "stock": path, "add": [self.shop_add.trim()]});
                                if ui.button("Add to this list").on_hover_text(cli("shop_edit", &a)).clicked() && !self.shop_add.trim().is_empty() {
                                    self.run_op("shop_edit", "shop_edit", a);
                                }
                            });
                        }
                    });
                });
            });
        });
    }

    pub fn rando_args(&self) -> Value {
        let settings = format!(
            "pool={},armlet={},kind={},spawn={}",
            ["global", "area", "map"][self.rando_pool],
            self.rando_armlet as u8,
            self.rando_kind as u8,
            self.rando_spawn as u8
        );
        json!({"mod": self.mod_id, "seed": self.seed, "settings": settings})
    }

    pub fn new_seed(&mut self) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        self.seed = format!("{:08x}", (t as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32);
    }

    fn rando_tab(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Treasure randomizer", "Shuffle treasure from a seed. The lock-out check runs on every result, so key items stay reachable.");
        th::block(ui, |ui| {
            egui::Grid::new("rando").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.label(RichText::new("Seed").color(th::TEXT_DIM));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.seed).desired_width(200.0));
                    if ui.button("New seed").clicked() {
                        self.new_seed();
                    }
                });
                ui.end_row();
                ui.label(RichText::new("Shuffle within").color(th::TEXT_DIM));
                ui.horizontal(|ui| {
                    for (i, t) in ["The whole world", "Each region", "Each map"].iter().enumerate() {
                        ui.selectable_value(&mut self.rando_pool, i, *t);
                    }
                });
                ui.end_row();
                ui.label(RichText::new("Options").color(th::TEXT_DIM));
                ui.vertical(|ui| {
                    ui.checkbox(&mut self.rando_kind, "Keep gil chests as gil and item chests as items");
                    ui.checkbox(&mut self.rando_armlet, "Keep the Diamond Armlet rule (rare items with the armlet)");
                    ui.checkbox(&mut self.rando_spawn, "Shuffle spawn chances too");
                });
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let a = self.rando_args();
                if th::primary(ui, "Randomize").on_hover_text(cli("randomize", &a)).clicked() {
                    self.run_op("randomize", "randomize", a);
                    self.set_status("Randomizing…", false);
                }
                ui.label(RichText::new(format!("writes mod '{}'", self.mod_id)).color(th::TEXT_FAINT));
            });
        });
        if let Some(r) = self.rando_result.clone() {
            ui.add_space(6.0);
            th::block(ui, |ui| {
                let ok = r["lockout_check"].as_str() == Some("passed");
                ui.horizontal(|ui| {
                    if ok {
                        th::chip(ui, "LOCK-OUT CHECK PASSED", th::OK_BG, th::OK_INK);
                    } else {
                        th::chip(ui, "LOCK-OUT CHECK FAILED", th::ERR_BG, th::ERR_INK);
                    }
                });
                egui::Grid::new("rres").num_columns(2).show(ui, |ui| {
                    for (k, label) in [("chests", "Chests"), ("items_moved", "Items moved"), ("progression_placed", "Progress items placed"), ("patch_files", "Patch files")] {
                        ui.label(RichText::new(label).color(th::TEXT_DIM));
                        ui.label(r[k].to_string());
                        ui.end_row();
                    }
                });
                ui.label(RichText::new("The spoiler log is in the mod folder only.").color(th::TEXT_FAINT).small());
            });
        }
    }

    fn center(&mut self, ui: &mut egui::Ui) {
        match self.surface.clone() {
            Surface::Table(_) => crate::gui_grid::surface(self, ui),
            Surface::Shops => self.shops_tab(ui),
            Surface::Find => crate::gui_grid::find_surface(self, ui),
            Surface::Randomizer => {
                egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| self.rando_tab(ui));
            }
            Surface::Gambits => {
                egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| crate::gui_save::gambits_tab(self, ui));
            }
            Surface::Equipment => {
                egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| crate::gui_equip::equip_tab(self, ui));
            }
            Surface::Board => crate::gui_board::board_tab(self, ui),
            Surface::Balancer => {
                egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| crate::gui_balance::balance_tab(self, ui));
            }
            Surface::Placement => crate::gui_place::place_tab(self, ui),
            Surface::Diff => crate::gui_deck::diff_surface(self, ui),
            Surface::Viewport => crate::gui_deck::viewport_surface(self, ui),
            Surface::Actions => crate::gui_deck::actions_surface(self, ui),
            Surface::Tools => crate::gui_tools::tools_surface(self, ui),
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        use egui::Key;
        let typing = ctx.egui_wants_keyboard_input();
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        if cmd && pressed(Key::K) {
            self.deck.palette = !self.deck.palette;
            self.deck.palette_q.clear();
        }
        if pressed(Key::Escape) {
            self.deck.palette = false;
            self.deck.help = false;
        }
        if pressed(Key::F1) {
            self.deck.help = !self.deck.help;
        }
        if cmd && pressed(Key::Z) && !typing {
            if shift {
                self.redo()
            } else {
                self.undo()
            }
        }
        if cmd && pressed(Key::Y) && !typing {
            self.redo();
        }
        if cmd && pressed(Key::S) {
            self.checkpoint();
        }
        if cmd && pressed(Key::F) {
            self.focus_find = true;
        }
        if cmd && pressed(Key::B) {
            self.toggle_list();
        }
        if cmd && pressed(Key::H) {
            self.go(Surface::Find);
        }
        if cmd && pressed(Key::R) {
            crate::gui_deck::toggle_record(self);
        }
        if cmd && pressed(Key::E) {
            if let Surface::Table(k) = self.surface.clone() {
                self.run_op("export", "table_export", json!({"table": k, "format": if shift { "json" } else { "csv" }}));
            }
        }
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].iter().enumerate() {
            if cmd && pressed(*k) {
                self.rail = RAILS[i].0;
                self.open_rail(self.rail);
            }
        }
        if pressed(Key::F5) {
            self.set_mode(0);
        }
        if pressed(Key::F6) {
            self.set_mode(1);
        }
        if pressed(Key::F7) {
            self.set_mode(2);
        }
        if !typing {
            if pressed(Key::Tab) {
                self.pro = !self.pro;
            }
            if pressed(Key::C) && !cmd {
                self.compare = !self.compare;
            }
            if pressed(Key::F2) {
                self.grid.formula_focus = true;
            }
            if cmd && pressed(Key::A) {
                if let Surface::Table(_) = self.surface {
                    self.grid.select_all = true;
                }
            }
        }
    }

    fn shoot(&mut self, ctx: &egui::Context) {
        if self.surface == Surface::Viewport && self.deck.dev_tex.is_none() && self.deck.dev.lock().is_ok_and(|d| d.up) {
            return;
        }
        let Some((path, frames)) = self.shot.as_mut() else { return };
        *frames += 1;
        if *frames == 120 || (*frames > 120 && self.busy.is_empty() && *frames % 30 == 0 && *frames < 500) {
            let slot = self.shot_img.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                *slot.lock().unwrap() = Some(img);
            })));
        }
        let path = path.clone();
        let got = self.shot_img.lock().unwrap().take();
        if let Some(img) = got {
            if self.busy.is_empty() && self.ask_queue.is_empty() {
                if let Err(e) = write_png(&path, img.resolution()[0] as u32, img.resolution()[1] as u32, img.pixels()) {
                    eprintln!("screenshot: {e}");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if *frames > 1500 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

fn write_png(path: &str, w: u32, h: u32, px: &[Color32]) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = px.iter().flat_map(|c| c.to_array()).collect();
    wr.write_image_data(&data).map_err(|e| e.to_string())
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        if !self.started {
            self.run_op("mods", "mods_list", json!({}));
            self.run_op("layers", "layers", json!({}));
            self.run_op("tables", "tables", json!({}));
            self.run_op("boards", "boards_list", json!({}));
            self.reload_tables();
            self.run_op("diff", "diff", self.vis_args(json!({})));
            let s = self.surface.clone();
            self.go(s);
            if let Ok(p) = std::env::var("FFXII_MOD_PICK") {
                match self.surface {
                    Surface::Shops => {
                        if let Ok(n) = p.parse::<u64>() {
                            self.run_op("shop", "shop_show", json!({"shop": n}));
                        }
                    }
                    Surface::Table(_) => self.run_op("item", "item_show", json!({"item": p})),
                    _ => {}
                }
            }
            if let Ok(q) = std::env::var("FFXII_MOD_ASK") {
                self.ask_queue = q.split(";;").map(str::to_string).collect();
            }
            ctx.set_zoom_factor(self.prefs.zoom);
            crate::gui_deck::start_devport(self);
            self.started = true;
        }
        while let Ok((tag, r)) = self.rx.try_recv() {
            self.finish(tag, r);
        }
        if self.busy.is_empty() && !self.ask_queue.is_empty() {
            let tab = self.deck.tab;
            self.deck.prompt = self.ask_queue.remove(0);
            crate::gui_deck::ask(self);
            self.deck.tab = tab;
        }
        if !self.busy.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        }
        let z = ctx.zoom_factor();
        if self.started && self.prefs.mod_id != self.mod_id && !ctx.input(|i| i.pointer.any_down()) {
            self.prefs.mod_id = self.mod_id.clone();
            self.prefs.save();
        }
        if self.started && (z - self.prefs.zoom).abs() > 0.01 && ctx.input(|i| i.modifiers.command) {
            self.prefs.zoom = z;
            self.prefs.save();
        }
        self.keys(ctx);
        self.shoot(ctx);

        let bar = |fill: Color32, m: egui::Margin| egui::Frame::new().fill(fill).inner_margin(m).stroke(egui::Stroke::new(1.0, th::LINE_SOFT));
        egui::Panel::top("top").exact_size(30.0).frame(bar(th::TOP_BG, egui::Margin::symmetric(6, 2))).show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status").exact_size(20.0).frame(bar(th::TOP_BG, egui::Margin::symmetric(6, 1))).show(ui, |ui| crate::gui_deck::status_strip(self, ui));
        if !self.pro {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th::BG).inner_margin(egui::Margin::same(12))).show(ui, |ui| th::pinned(ui, |ui| crate::gui_deck::simple(self, ui)));
        } else {
            egui::Panel::bottom("deck").resizable(true).default_size(104.0).min_size(60.0).max_size(460.0).frame(bar(th::PANEL_BG, egui::Margin::symmetric(6, 4))).show(ui, |ui| th::pinned(ui, |ui| crate::gui_deck::deck(self, ui)));
            egui::Panel::left("tools").resizable(true).default_size(self.prefs.size + 6.0).min_size(22.0).max_size(150.0).frame(bar(th::TOP_BG, egui::Margin::symmetric(2, 3))).show(ui, |ui| th::pinned(ui, |ui| self.rail_panel(ui)));
            if self.prefs.list {
                egui::Panel::left("list").resizable(true).default_size(146.0).min_size(90.0).max_size(400.0).frame(bar(th::PANEL_BG, egui::Margin::same(4))).show(ui, |ui| th::pinned(ui, |ui| self.outliner(ui)));
            }
            egui::Panel::right("inspector").resizable(true).default_size(250.0).min_size(160.0).frame(bar(th::PANEL_BG, egui::Margin::same(6))).show(ui, |ui| th::pinned(ui, |ui| crate::gui_grid::inspector(self, ui)));
            egui::CentralPanel::default().frame(egui::Frame::new().fill(th::BG).inner_margin(egui::Margin::same(5))).show(ui, |ui| th::pinned(ui, |ui| self.center(ui)));
        }
        crate::gui_deck::overlays(self, ctx);
    }
}
