// FFXII Mod Studio: the desktop face of ffxii-mod. Every button runs an operation from ops.rs (the same ones
// the CLI, MCP and HTTP API call), on a worker thread, so the window never blocks and an AI can repeat
// anything a player does here. Output is always a mod folder; save edits back the save up first.
use crate::ops::{self, Ctx};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

const GOLD: Color32 = Color32::from_rgb(226, 190, 116);
const GOLD_LIGHT: Color32 = Color32::from_rgb(248, 224, 164);
const MUTED: Color32 = Color32::from_rgb(158, 168, 184);
const ICE: Color32 = Color32::from_rgb(120, 200, 255);
const BAD: Color32 = Color32::from_rgb(240, 120, 110);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Items,
    Shops,
    Randomizer,
    Gambits,
    Equipment,
    Licenses,
    Balancer,
    Placement,
}

const TABS: &[(Tab, &str, &str)] = &[
    (Tab::Items, "Items", "Prices and stats of all gear"),
    (Tab::Shops, "Shops", "What each shop sells, tier by tier"),
    (Tab::Randomizer, "Randomizer", "Shuffle treasure with a lock-out check"),
    (Tab::Gambits, "Gambits", "Edit or auto-build a save's gambit sets"),
    (Tab::Equipment, "Equipment", "Optimize each character's gear"),
    (Tab::Licenses, "License Board", "Move licenses and change their cost"),
    (Tab::Balancer, "Balancer", "Enemies, EXP, LP and prices"),
    (Tab::Placement, "Placement", "Put chests and items anywhere"),
];

/// One finished operation: (job tag, result).
type Done = (String, Result<Value, String>);

pub struct Studio {
    ctx: Arc<Mutex<Ctx>>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    busy: Vec<String>,
    tab: Tab,
    status: String,
    status_bad: bool,
    mods: Vec<Value>,
    mods_root: String,
    pub(crate) mod_id: String,
    new_mod: String,
    // Items
    item_find: String,
    item_kind: usize,
    item_list: Vec<Value>,
    item_sel: Option<Value>,
    item_edit: Vec<(String, String)>,
    // Shops
    shop_list: Vec<Value>,
    shop_sel: Option<Value>,
    shop_add: String,
    // Randomizer
    seed: String,
    rando_pool: usize,
    rando_armlet: bool,
    rando_kind: bool,
    rando_spawn: bool,
    rando_result: Option<Value>,
    // Gambits (save)
    pub(crate) gam: crate::gui_save::SaveUi,
    pub(crate) eq: crate::gui_equip::EquipUi,
    pub(crate) lb: crate::gui_board::BoardUi,
    pub(crate) bal: crate::gui_balance::BalanceUi,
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
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("FFXII Mod Studio", opts, Box::new(move |cc| Ok(Box::new(Studio::new(cc, ctx)))))
        .map_err(|e| format!("window: {e}"))
}

fn style(ctx: &egui::Context) {
    let mut s = (*ctx.global_style()).clone();
    let v = &mut s.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(10, 13, 20);
    v.window_fill = Color32::from_rgba_unmultiplied(18, 24, 38, 245);
    v.extreme_bg_color = Color32::from_rgba_unmultiplied(255, 255, 255, 14);
    v.faint_bg_color = Color32::from_rgba_unmultiplied(255, 255, 255, 6);
    v.override_text_color = Some(Color32::from_rgb(242, 240, 235));
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(226, 190, 116, 70);
    v.selection.stroke = Stroke::new(1.0, GOLD_LIGHT);
    v.hyperlink_color = ICE;
    for (w, a) in [
        (&mut v.widgets.inactive, 20u8),
        (&mut v.widgets.hovered, 36),
        (&mut v.widgets.active, 52),
        (&mut v.widgets.open, 40),
    ] {
        w.bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, a);
        w.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, a);
        w.corner_radius = CornerRadius::same(9);
        w.bg_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, a / 2 + 10));
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 28));
    v.widgets.noninteractive.corner_radius = CornerRadius::same(12);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(226, 190, 116, 120));
    v.window_corner_radius = CornerRadius::same(14);
    s.spacing.item_spacing = Vec2::new(10.0, 8.0);
    s.spacing.button_padding = Vec2::new(12.0, 6.0);
    s.spacing.interact_size.y = 28.0;
    for (ts, size) in [
        (egui::TextStyle::Body, 15.0),
        (egui::TextStyle::Button, 15.0),
        (egui::TextStyle::Monospace, 13.5),
        (egui::TextStyle::Small, 12.5),
        (egui::TextStyle::Heading, 22.0),
    ] {
        if let Some(f) = s.text_styles.get_mut(&ts) {
            f.size = size;
        }
    }
    ctx.set_global_style(s);
}

/// A frosted card: dark translucent fill, hairline border, light top edge.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let r = egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(22, 30, 46, 170))
        .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 30)))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| add(ui));
    let rect = r.response.rect;
    let p = ui.painter();
    let y = rect.top() + 0.5;
    p.line_segment(
        [egui::pos2(rect.left() + 16.0, y), egui::pos2(rect.right() - 16.0, y)],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 50)),
    );
    r.inner
}

pub fn heading(ui: &mut egui::Ui, title: &str, sub: &str) {
    ui.label(RichText::new(title).size(24.0).color(GOLD_LIGHT));
    if !sub.is_empty() {
        ui.label(RichText::new(sub).color(MUTED));
    }
    ui.add_space(6.0);
}

pub fn gold_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::from_rgb(30, 22, 8)).strong())
            .fill(GOLD)
            .corner_radius(CornerRadius::same(9)),
    )
}

/// The save-crystal mark: a faceted diamond in sapphire and ice with a gold glint.
fn crystal(p: &egui::Painter, c: egui::Pos2, h: f32, t: f32) {
    let w = h * 0.42 * (0.75 + 0.25 * (t * 0.7).cos().abs());
    let top = c + Vec2::new(0.0, -h * 0.5);
    let bot = c + Vec2::new(0.0, h * 0.5);
    let mid_y = c.y - h * 0.12;
    let l = egui::pos2(c.x - w, mid_y);
    let r = egui::pos2(c.x + w, mid_y);
    let m = egui::pos2(c.x + w * 0.25 * (t * 0.7).sin(), mid_y);
    let deep = Color32::from_rgb(26, 60, 160);
    let bright = Color32::from_rgb(110, 205, 255);
    let tri = |a, b, cc, col| p.add(egui::Shape::convex_polygon(vec![a, b, cc], col, Stroke::NONE));
    tri(top, l, m, bright);
    tri(top, m, r, Color32::from_rgb(70, 140, 230));
    tri(l, bot, m, deep);
    tri(m, bot, r, Color32::from_rgb(40, 90, 200));
    let edge = Stroke::new(1.0, Color32::from_rgba_unmultiplied(220, 245, 255, 110));
    for (a, b) in [(top, l), (top, r), (l, bot), (r, bot), (top, m), (m, bot), (l, m), (m, r)] {
        p.line_segment([a, b], edge);
    }
    p.circle_filled(top + Vec2::new(0.0, h * 0.18), 1.6, GOLD_LIGHT);
}

impl Studio {
    fn new(cc: &eframe::CreationContext, ctx: Ctx) -> Studio {
        style(&cc.egui_ctx);
        let (tx, rx) = channel();
        let shot = std::env::var("FFXII_MOD_SHOT").ok().map(|p| (p, 0));
        let tab = match std::env::var("FFXII_MOD_TAB").unwrap_or_default().to_lowercase().as_str() {
            "shops" => Tab::Shops,
            "randomizer" => Tab::Randomizer,
            "gambits" => Tab::Gambits,
            "equipment" => Tab::Equipment,
            "licenses" => Tab::Licenses,
            "balancer" => Tab::Balancer,
            "placement" => Tab::Placement,
            _ => Tab::Items,
        };
        let mut s = Studio {
            ctx: Arc::new(Mutex::new(ctx)),
            tx,
            rx,
            busy: vec![],
            tab,
            status: "Ready.".into(),
            status_bad: false,
            mods: vec![],
            mods_root: String::new(),
            mod_id: std::env::var("FFXII_MOD_ID").unwrap_or_else(|_| "my-mod".into()),
            new_mod: String::new(),
            item_find: std::env::var("FFXII_MOD_FIND").unwrap_or_default(),
            item_kind: 0,
            item_list: vec![],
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
            shot,
            shot_img: Arc::new(Mutex::new(None)),
            started: false,
        };
        s.gam.path = std::env::var("FFXII_MOD_SAVE").unwrap_or_default();
        s
    }

    /// Run an operation on a worker thread; its result comes back tagged.
    pub fn run_op(&mut self, tag: &str, op: &str, args: Value) {
        let ctx = self.ctx.clone();
        let tx = self.tx.clone();
        let (tag, op) = (tag.to_string(), op.to_string());
        self.busy.push(tag.clone());
        std::thread::spawn(move || {
            let r = match ctx.lock() {
                Ok(mut c) => ops::call(&mut c, &op, &args),
                Err(_) => Err("internal error (lock)".into()),
            };
            let _ = tx.send((tag, r));
        });
    }

    pub fn set_status(&mut self, s: impl Into<String>, bad: bool) {
        self.status = s.into();
        self.status_bad = bad;
    }

    fn refresh_items(&mut self) {
        let kind = ["", "item", "gear", "loot", "magick"][self.item_kind];
        let mut a = json!({});
        if !self.item_find.trim().is_empty() {
            a["find"] = json!(self.item_find.trim());
        }
        if !kind.is_empty() {
            a["kind"] = json!(kind);
        }
        self.run_op("items", "items_list", a);
    }

    fn finish(&mut self, tag: String, r: Result<Value, String>) {
        self.busy.retain(|t| t != &tag);
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                self.set_status(e, true);
                return;
            }
        };
        match tag.as_str() {
            "mods" => {
                self.mods_root = v["root"].as_str().unwrap_or("").to_string();
                self.mods = v["mods"].as_array().cloned().unwrap_or_default();
            }
            "items" => self.item_list = v.as_array().cloned().unwrap_or_default(),
            "item" => {
                self.item_edit = v["fields"]
                    .as_array()
                    .map(|f| f.iter().map(|x| (x["field"].as_str().unwrap_or("").to_string(), x["value"].to_string())).collect())
                    .unwrap_or_default();
                self.item_sel = Some(v);
            }
            "item_set" => {
                self.set_status(format!("Saved to mod '{}': {} patch lines.", self.mod_id, v["lines"].as_u64().unwrap_or(0)), false);
                self.run_op("mods", "mods_list", json!({}));
            }
            "shops" => self.shop_list = v.as_array().cloned().unwrap_or_default(),
            "shop" => self.shop_sel = Some(v),
            "shop_edit" => {
                self.set_status(format!("Shop saved to mod '{}'.", self.mod_id), false);
                if let Some(n) = self.shop_sel.as_ref().and_then(|s| s["shop"].as_u64()) {
                    self.run_op("shop", "shop_show", json!({"shop": n}));
                }
                self.run_op("mods", "mods_list", json!({}));
            }
            "randomize" => {
                self.set_status(
                    format!(
                        "Randomizer mod '{}' written: {} chests, lock-out check {}.",
                        v["mod"].as_str().unwrap_or(""),
                        v["chests"],
                        v["lockout_check"].as_str().unwrap_or("?")
                    ),
                    false,
                );
                self.rando_result = Some(v);
                self.run_op("mods", "mods_list", json!({}));
            }
            "board_show" | "board_edit" | "license_cost" => crate::gui_board::finish(self, &tag, v),
            "balance_show" | "balance_save" => crate::gui_balance::finish(self, &tag, v),
            t if t.starts_with("save_eq") => crate::gui_equip::finish(self, t, v),
            t if t.starts_with("save") => crate::gui_save::finish(self, t, v),
            _ => {}
        }
    }

    fn mod_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Writing to mod").color(MUTED));
            let ids: Vec<String> = self.mods.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect();
            egui::ComboBox::from_id_salt("mod")
                .selected_text(RichText::new(&self.mod_id).color(GOLD_LIGHT))
                .width(200.0)
                .show_ui(ui, |ui| {
                    for id in &ids {
                        ui.selectable_value(&mut self.mod_id, id.clone(), id);
                    }
                });
            ui.add(egui::TextEdit::singleline(&mut self.new_mod).hint_text("new mod id").desired_width(140.0));
            if ui.button("Create").clicked() && crate::modfs::valid_id(self.new_mod.trim()) {
                let id = self.new_mod.trim().to_string();
                self.run_op("mods", "mod_new", json!({"mod": id}));
                self.mod_id = id;
                self.new_mod.clear();
                self.run_op("mods", "mods_list", json!({}));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(&self.mods_root).color(MUTED).small());
            });
        });
    }

    fn items_tab(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Items", "Change prices and stats. Every change is a small patch in your mod, so it merges with other mods.");
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.item_find).hint_text("Search by name").desired_width(260.0));
            let kinds = ["All", "Consumables", "Gear", "Loot", "Magicks"];
            let mut changed = r.changed();
            egui::ComboBox::from_id_salt("kind").selected_text(kinds[self.item_kind]).show_ui(ui, |ui| {
                for (i, k) in kinds.iter().enumerate() {
                    changed |= ui.selectable_value(&mut self.item_kind, i, *k).changed();
                }
            });
            if changed || self.item_list.is_empty() && !self.busy.iter().any(|b| b == "items") && !self.started {
                self.refresh_items();
            }
        });
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                ui.set_min_height(ui.available_height() - 4.0);
                egui::ScrollArea::vertical().id_salt("items").show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut pick = None;
                    for it in &self.item_list {
                        let id = it["id"].as_str().unwrap_or("");
                        let sel = self.item_sel.as_ref().map(|s| s["id"] == it["id"]).unwrap_or(false);
                        let text = format!("{}   {}", it["name"].as_str().unwrap_or(""), id);
                        if ui.selectable_label(sel, text).clicked() {
                            pick = Some(id.to_string());
                        }
                    }
                    if let Some(id) = pick {
                        self.run_op("item", "item_show", json!({"item": format!("0x{id}")}));
                    }
                });
            });
            card(&mut cols[1], |ui| {
                ui.set_min_height(ui.available_height() - 4.0);
                let Some(sel) = self.item_sel.clone() else {
                    ui.label(RichText::new("Pick an item on the left.").color(MUTED));
                    return;
                };
                ui.label(RichText::new(sel["name"].as_str().unwrap_or("")).size(20.0).color(GOLD_LIGHT));
                ui.label(RichText::new(format!("{} {}", sel["kind"].as_str().unwrap_or(""), sel["id"].as_str().unwrap_or(""))).color(MUTED));
                ui.add_space(8.0);
                let fields = sel["fields"].as_array().cloned().unwrap_or_default();
                egui::Grid::new("fields").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    for (i, f) in fields.iter().enumerate() {
                        ui.label(f["field"].as_str().unwrap_or("").replace('_', " ")).on_hover_text(format!("{} {} at {}: {}", f["for"].as_str().unwrap_or(""), f["type"].as_str().unwrap_or(""), f["offset"].as_str().unwrap_or(""), f["confirmed"].as_str().unwrap_or("")));
                        if let Some(e) = self.item_edit.get_mut(i) {
                            ui.add(egui::TextEdit::singleline(&mut e.1).desired_width(120.0));
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(10.0);
                if gold_button(ui, "Save to mod").clicked() {
                    let edits: Vec<String> = fields
                        .iter()
                        .zip(&self.item_edit)
                        .filter(|(f, e)| f["value"].to_string() != e.1.trim())
                        .map(|(_, e)| format!("{}={}", e.0, e.1.trim()))
                        .collect();
                    if edits.is_empty() {
                        self.set_status("Nothing changed.", false);
                    } else {
                        self.run_op("item_set", "item_set", json!({"mod": self.mod_id, "item": format!("0x{}", sel["id"].as_str().unwrap_or("")), "edits": edits}));
                    }
                }
                ui.label(RichText::new("Tip: enter a value, or an operation such as *=2 to scale it.").color(MUTED).small());
            });
        });
    }

    fn shops_tab(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Shops", "Each shop has stock lists that the story or clan rank switches between.");
        if self.shop_list.is_empty() && !self.busy.iter().any(|b| b == "shops") && !self.started {
            self.run_op("shops", "shops_list", json!({}));
        }
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                ui.set_min_height(ui.available_height() - 4.0);
                egui::ScrollArea::vertical().id_salt("shops").show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut pick = None;
                    for s in &self.shop_list {
                        let n = s["shop"].as_u64().unwrap_or(0);
                        let sel = self.shop_sel.as_ref().map(|x| x["shop"].as_u64() == Some(n)).unwrap_or(false);
                        let r = ui.selectable_label(sel, format!("Shop {n}   ·   {} items", s["items"]));
                        if r.clicked() {
                            pick = Some(n);
                        }
                        ui.label(RichText::new(s["sample"].as_str().unwrap_or("")).color(MUTED).small());
                        ui.add_space(2.0);
                    }
                    if let Some(n) = pick {
                        self.run_op("shop", "shop_show", json!({"shop": n}));
                    }
                });
            });
            card(&mut cols[1], |ui| {
                ui.set_min_height(ui.available_height() - 4.0);
                let Some(sel) = self.shop_sel.clone() else {
                    ui.label(RichText::new("Pick a shop on the left.").color(MUTED));
                    return;
                };
                let n = sel["shop"].as_u64().unwrap_or(0);
                ui.label(RichText::new(format!("Shop {n}")).size(20.0).color(GOLD_LIGHT));
                egui::ScrollArea::vertical().id_salt("stock").show(ui, |ui| {
                    for st in sel["stocks"].as_array().cloned().unwrap_or_default() {
                        let path = st["path"].as_str().unwrap_or("").to_string();
                        let when: Vec<String> = st["when"].as_array().map(|w| w.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                        ui.add_space(6.0);
                        ui.label(RichText::new(format!("Stock {}   when {}", if path.is_empty() { "-" } else { &path }, when.join(" and "))).color(ICE));
                        ui.horizontal_wrapped(|ui| {
                            for it in st["items"].as_array().cloned().unwrap_or_default() {
                                let name = it["name"].as_str().unwrap_or("");
                                if ui.button(format!("{name}   x")).on_hover_text("Remove from this list").clicked() {
                                    self.run_op("shop_edit", "shop_edit", json!({"mod": self.mod_id, "shop": n, "stock": path, "remove": [it["id"]]}));
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.shop_add).hint_text("item name or id").desired_width(180.0));
                            if ui.button("Add to this list").clicked() && !self.shop_add.trim().is_empty() {
                                self.run_op("shop_edit", "shop_edit", json!({"mod": self.mod_id, "shop": n, "stock": path, "add": [self.shop_add.trim()]}));
                            }
                        });
                    }
                });
            });
        });
    }

    fn rando_tab(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Randomizer", "Shuffle treasure from a seed. Key progress items stay reachable: the lock-out check runs on every result.");
        card(ui, |ui| {
            egui::Grid::new("rando").num_columns(2).spacing([18.0, 12.0]).show(ui, |ui| {
                ui.label("Seed");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.seed).desired_width(220.0));
                    if ui.button("New seed").clicked() {
                        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
                        self.seed = format!("{:08x}", (t as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32);
                    }
                });
                ui.end_row();
                ui.label("Shuffle within");
                ui.horizontal(|ui| {
                    for (i, t) in ["The whole world", "Each region", "Each map"].iter().enumerate() {
                        ui.selectable_value(&mut self.rando_pool, i, *t);
                    }
                });
                ui.end_row();
                ui.label("Options");
                ui.vertical(|ui| {
                    ui.checkbox(&mut self.rando_kind, "Keep gil chests as gil and item chests as items");
                    ui.checkbox(&mut self.rando_armlet, "Keep the Diamond Armlet rule (rare items with the armlet)");
                    ui.checkbox(&mut self.rando_spawn, "Shuffle spawn chances too");
                });
                ui.end_row();
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if gold_button(ui, "Randomize").clicked() {
                    let settings = format!(
                        "pool={},armlet={},kind={},spawn={}",
                        ["global", "area", "map"][self.rando_pool],
                        self.rando_armlet as u8,
                        self.rando_kind as u8,
                        self.rando_spawn as u8
                    );
                    self.run_op("randomize", "randomize", json!({"mod": self.mod_id, "seed": self.seed, "settings": settings}));
                    self.set_status("Randomizing…", false);
                }
                ui.label(RichText::new(format!("writes mod '{}'", self.mod_id)).color(MUTED));
            });
        });
        if let Some(r) = self.rando_result.clone() {
            ui.add_space(8.0);
            card(ui, |ui| {
                let ok = r["lockout_check"].as_str() == Some("passed");
                ui.label(RichText::new(if ok { "✔ Lock-out check passed" } else { "✖ Lock-out check failed" }).size(18.0).color(if ok { GOLD_LIGHT } else { BAD }));
                egui::Grid::new("rres").num_columns(2).show(ui, |ui| {
                    for (k, label) in [("chests", "Chests"), ("items_moved", "Items moved"), ("progression_placed", "Progress items placed"), ("patch_files", "Patch files")] {
                        ui.label(RichText::new(label).color(MUTED));
                        ui.label(r[k].to_string());
                        ui.end_row();
                    }
                });
                ui.label(RichText::new("The spoiler log is in the mod folder only.").color(MUTED).small());
            });
        }
    }

    fn later_tab(&mut self, ui: &mut egui::Ui, title: &str, what: &str) {
        heading(ui, title, what);
        card(ui, |ui| {
            ui.label(RichText::new("Coming next in this build of Mod Studio.").color(MUTED));
        });
    }

    fn shoot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = self.shot.as_mut() else { return };
        *frames += 1;
        if *frames == 90 || (*frames > 90 && self.busy.is_empty() && *frames % 30 == 0 && *frames < 400) {
            let slot = self.shot_img.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                *slot.lock().unwrap() = Some(img);
            })));
        }
        let path = path.clone();
        let got = self.shot_img.lock().unwrap().take();
        if let Some(img) = got {
            if self.busy.is_empty() {
                if let Err(e) = write_png(&path, img.resolution()[0] as u32, img.resolution()[1] as u32, img.pixels()) {
                    eprintln!("screenshot: {e}");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if *frames > 1200 {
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
            match self.tab {
                Tab::Items => {
                    self.refresh_items();
                    if let Ok(p) = std::env::var("FFXII_MOD_PICK") {
                        self.run_op("item", "item_show", json!({"item": p}));
                    }
                }
                Tab::Shops => {
                    self.run_op("shops", "shops_list", json!({}));
                    if let Some(n) = std::env::var("FFXII_MOD_PICK").ok().and_then(|p| p.parse::<u64>().ok()) {
                        self.run_op("shop", "shop_show", json!({"shop": n}));
                    }
                }
                Tab::Gambits => crate::gui_save::on_start(self),
                Tab::Equipment => crate::gui_equip::on_start(self),
                Tab::Licenses => crate::gui_board::on_start(self),
                _ => {}
            }
            self.started = true;
        }
        while let Ok((tag, r)) = self.rx.try_recv() {
            self.finish(tag, r);
        }
        if !self.busy.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        self.shoot(ctx);
        // Backdrop: deep blue-black with a soft sapphire glow behind the content.
        let screen = ctx.content_rect();
        let bg = ctx.layer_painter(egui::LayerId::background());
        bg.rect_filled(screen, 0.0, Color32::from_rgb(8, 10, 16));
        for (i, a) in [(0, 22u8), (1, 14), (2, 8)] {
            bg.circle_filled(
                egui::pos2(screen.right() - 220.0 + i as f32 * 40.0, screen.top() + 140.0),
                380.0 + i as f32 * 160.0,
                Color32::from_rgba_unmultiplied(40, 80, 170, a),
            );
        }
        let t = ctx.input(|i| i.time) as f32;

        egui::Panel::top("top").frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 12)).fill(Color32::from_rgba_unmultiplied(12, 16, 26, 200))).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(30.0, 40.0), egui::Sense::hover());
                crystal(ui.painter(), rect.center(), 34.0, t);
                ui.vertical(|ui| {
                    ui.label(RichText::new("FFXII Mod Studio").size(22.0).color(GOLD_LIGHT));
                    ui.label(RichText::new("Every change becomes a mod. Your game files are never touched.").color(MUTED).small());
                });
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    self.mod_bar(ui);
                });
            });
        });
        egui::Panel::bottom("status").frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 8)).fill(Color32::from_rgba_unmultiplied(12, 16, 26, 220))).show(ui, |ui| {
            ui.horizontal(|ui| {
                if !self.busy.is_empty() {
                    ui.spinner();
                }
                ui.label(RichText::new(&self.status).color(if self.status_bad { BAD } else { MUTED }));
            });
        });
        egui::Panel::left("nav").exact_size(230.0).resizable(false).frame(egui::Frame::new().inner_margin(egui::Margin::same(12)).fill(Color32::from_rgba_unmultiplied(12, 16, 26, 150))).show(ui, |ui| {
            ui.add_space(6.0);
            for (tab, name, sub) in TABS {
                let sel = self.tab == *tab;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), egui::Sense::click());
                let p = ui.painter();
                if sel || resp.hovered() {
                    p.rect_filled(rect, CornerRadius::same(10), Color32::from_rgba_unmultiplied(226, 190, 116, if sel { 46 } else { 18 }));
                }
                if sel {
                    p.rect_filled(egui::Rect::from_min_size(rect.min + Vec2::new(0.0, 12.0), Vec2::new(3.0, 28.0)), CornerRadius::same(2), GOLD);
                }
                p.text(rect.min + Vec2::new(14.0, 8.0), egui::Align2::LEFT_TOP, *name, egui::FontId::proportional(15.5), if sel { GOLD_LIGHT } else { Color32::from_rgb(232, 232, 228) });
                p.text(rect.min + Vec2::new(14.0, 29.0), egui::Align2::LEFT_TOP, *sub, egui::FontId::proportional(11.5), MUTED);
                if resp.clicked() && !sel {
                    self.tab = *tab;
                    match tab {
                        Tab::Gambits => crate::gui_save::on_start(self),
                Tab::Equipment => crate::gui_equip::on_start(self),
                Tab::Licenses => crate::gui_board::on_start(self),
                        _ => {}
                    }
                }
            }
        });
        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin::same(20))).show(ui, |ui| match self.tab {
            Tab::Items => self.items_tab(ui),
            Tab::Shops => self.shops_tab(ui),
            Tab::Randomizer => self.rando_tab(ui),
            Tab::Gambits => { egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| crate::gui_save::gambits_tab(self, ui)); }
            Tab::Equipment => { egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| crate::gui_equip::equip_tab(self, ui)); }
            Tab::Licenses => crate::gui_board::board_tab(self, ui),
            Tab::Balancer => { egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| crate::gui_balance::balance_tab(self, ui)); }
            Tab::Placement => self.later_tab(ui, "Placement", "Put any chest or item anywhere on a map."),
        });
    }
}
