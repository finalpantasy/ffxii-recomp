// The tool bar at the left edge: one small icon per tool. Drag an icon to put it anywhere in the bar, drag the bar's
// edge to fit more columns, right-click for the icon size. Order, size, zoom and the list's state are kept in ui.json.
use crate::gui::Surface;
use crate::theme::{self as th, Icon};
use eframe::egui::{self, Pos2, Rect, Sense, Vec2};
use serde_json::{json, Value};

pub struct Tool {
    pub key: &'static str,
    pub icon: Icon,
    pub tip: &'static str,
}

const fn t(key: &'static str, icon: Icon, tip: &'static str) -> Tool {
    Tool { key, icon, tip }
}

pub const TOOLS: &[Tool] = &[
    t("weapons", Icon::Sword, "Weapons"),
    t("offhand", Icon::Shield, "Shields and ammunition"),
    t("head", Icon::Helm, "Head armor"),
    t("body", Icon::Armor, "Body armor"),
    t("accessories", Icon::Ring, "Accessories"),
    t("consumables", Icon::Potion, "Items"),
    t("magicks", Icon::Magick, "Magicks"),
    t("technicks", Icon::Gear, "Technicks"),
    t("jobs", Icon::Board, "Jobs and license boards"),
    t("licenses", Icon::Card, "License costs"),
    t("shops", Icon::Shop, "Shops"),
    t("chests", Icon::Chest, "Chests on the map"),
    t("randomizer", Icon::Dice, "Treasure randomizer"),
    t("balancer", Icon::Sliders, "Enemies and rewards"),
    t("equipment", Icon::Person, "Characters and equipment (save)"),
    t("gambits", Icon::Gambit, "Gambits (save)"),
    t("layers", Icon::Mods, "Mods, changes and conflicts"),
    t("find", Icon::Find, "Find and replace"),
    t("actions", Icon::Ai, "Actions and presets"),
    t("live", Icon::Play, "Live game"),
];

impl Tool {
    pub fn surface(&self) -> Surface {
        match self.key {
            "jobs" => Surface::Board,
            "shops" => Surface::Shops,
            "chests" => Surface::Placement,
            "randomizer" => Surface::Randomizer,
            "balancer" => Surface::Balancer,
            "equipment" => Surface::Equipment,
            "gambits" => Surface::Gambits,
            "layers" => Surface::Diff,
            "find" => Surface::Find,
            "tools" => Surface::Tools,
            "actions" => Surface::Actions,
            "live" => Surface::Viewport,
            k => Surface::Table(k.into()),
        }
    }
}

pub struct Prefs {
    pub order: Vec<&'static str>,
    pub size: f32,
    pub zoom: f32,
    pub list: bool,
    /// The mod that was open last.
    pub mod_id: String,
    drag: Option<&'static str>,
}

fn file() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("FFXII_MOD_UI") {
        return Some(p.into());
    }
    Some(std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("ffxii-mod-studio").join("ui.json"))
}

impl Prefs {
    pub fn load() -> Prefs {
        let v: Value = file().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Prefs::parse(&v)
    }
    /// Unknown tools are dropped and tools the file does not know yet go to the end.
    pub fn parse(v: &Value) -> Prefs {
        let mut order: Vec<&'static str> = vec![];
        for k in v["order"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if let Some(t) = TOOLS.iter().find(|t| t.key == k && !order.contains(&t.key)) {
                order.push(t.key);
            }
        }
        for t in TOOLS {
            if !order.contains(&t.key) {
                order.push(t.key);
            }
        }
        let num = |k: &str, d: f64, lo: f64, hi: f64| v[k].as_f64().unwrap_or(d).clamp(lo, hi) as f32;
        Prefs { order, size: num("icon", 22.0, 16.0, 40.0), zoom: num("zoom", 0.9, 0.5, 2.5), list: v["list"].as_bool().unwrap_or(true), mod_id: v["mod"].as_str().filter(|m| crate::modfs::valid_id(m)).unwrap_or("my-mod").into(), drag: None }
    }
    pub fn json(&self) -> Value {
        json!({"order": self.order, "icon": self.size, "zoom": (self.zoom as f64 * 100.0).round() / 100.0, "list": self.list, "mod": self.mod_id})
    }
    pub fn save(&self) {
        let Some(p) = file() else { return };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, serde_json::to_string_pretty(&self.json()).unwrap_or_default());
    }
}

/// Draw the bar; returns the tool that was clicked.
pub fn show(ui: &mut egui::Ui, p: &mut Prefs, on: &Surface) -> Option<&'static Tool> {
    let area = ui.available_rect_before_wrap();
    let cols = ((area.width() + 0.5) / p.size).floor().max(1.0) as usize;
    let left = area.left() + ((area.width() - cols as f32 * p.size) * 0.5).max(0.0);
    let at = |i: usize| Rect::from_min_size(Pos2::new(left + (i % cols) as f32 * p.size, area.top() + (i / cols) as f32 * p.size), Vec2::splat(p.size));
    let mut clicked = None;
    let (mut changed, mut dropped) = (false, false);
    let mut size = p.size;
    let mut reset = false;
    let bg = ui.interact(area, ui.scope_id().with("toolbar"), Sense::click());
    let mut menu = |ui: &mut egui::Ui| {
        for (n, v) in [("Small icons", 18.0), ("Medium icons", 22.0), ("Large icons", 28.0)] {
            if ui.selectable_label((size - v).abs() < 0.5, n).clicked() {
                size = v;
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Reset order").clicked() {
            reset = true;
            ui.close();
        }
    };
    bg.context_menu(&mut menu);
    let mut ghost = None;
    for (i, key) in p.order.clone().into_iter().enumerate() {
        let Some(tool) = TOOLS.iter().find(|t| t.key == key) else { continue };
        let r = at(i);
        let resp = ui.interact(r, ui.scope_id().with(("tool", key)), Sense::click_and_drag());
        if resp.drag_started() {
            p.drag = Some(key);
        }
        if resp.drag_stopped() {
            dropped = true;
        }
        let sel = tool.surface() == *on;
        let paint = ui.painter();
        let b = r.shrink(1.0);
        if p.drag == Some(key) {
            paint.rect_stroke(b, 3.0, egui::Stroke::new(1.0, th::LINE), egui::StrokeKind::Inside);
            ghost = Some(tool.icon);
        } else {
            if sel || resp.hovered() {
                paint.rect_filled(b, 3.0, if sel { th::CARD_SEL } else { th::CARD_HOVER });
            }
            th::icon(paint, r, tool.icon, if sel { th::ACCENT } else if resp.hovered() { th::TEXT } else { th::TEXT_DIM });
        }
        if resp.clicked() {
            clicked = Some(tool);
        }
        resp.context_menu(&mut menu);
        if p.drag.is_none() {
            resp.on_hover_text(format!("{}\nDrag to move. Right-click for sizes.", tool.tip));
        }
    }
    if let (Some(key), Some(q)) = (p.drag, ui.ctx().pointer_latest_pos()) {
        // The icon moves to the cell under the pointer while it is dragged, so the bar shows the result at once.
        let c = ((q.x - left) / p.size).floor().clamp(0.0, cols as f32 - 1.0) as usize;
        let row = ((q.y - area.top()) / p.size).floor().max(0.0) as usize;
        let to = (row * cols + c).min(p.order.len() - 1);
        let from = p.order.iter().position(|k| *k == key).unwrap_or(to);
        if from != to {
            let k = p.order.remove(from);
            p.order.insert(to, k);
            changed = true;
        }
        if let Some(ic) = ghost {
            let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("toolghost")));
            let r = Rect::from_center_size(q, Vec2::splat(p.size));
            fg.rect_filled(r, 3.0, th::CARD_SEL);
            th::icon(&fg, r, ic, th::ACCENT);
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if reset {
        p.order = TOOLS.iter().map(|t| t.key).collect();
    }
    if dropped {
        p.drag = None;
    }
    if dropped || reset || size != p.size {
        p.size = size;
        p.save();
    }
    if changed {
        ui.ctx().request_repaint();
    }
    clicked
}
