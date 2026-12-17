// Mod Studio's Placement surface: the outliner picks a map, the zoomable plot shows its treasure chests on a top-down plot (world x right,
// z down), drag a chest to move it, click one to change its spawn and gil chances and items. Every
// change is the chest_place op, written to the current mod (that map's chest patch only).
use crate::gui::{gold_button, Studio};
use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use serde_json::{json, Value};

const MUTED: Color32 = crate::theme::TEXT_DIM;
const GOLD: Color32 = crate::theme::ACCENT;
const GOLD_LIGHT: Color32 = crate::theme::TEXT;
const ICE: Color32 = crate::theme::ACCENT;

#[derive(Default)]
pub struct PlaceUi {
    pub(crate) maps: Vec<Value>,
    pub(crate) view: crate::theme::View,
    pub(crate) map: String,
    pub(crate) chests: Vec<Value>,
    loaded: (String, String),
    pub(crate) sel: Option<u64>,
    drag: Option<u64>,
    edit: Edit,
    started: bool,
}

#[derive(Default, Clone)]
struct Edit {
    x: f64,
    z: f64,
    spawn: u32,
    gil: u32,
    items: [String; 4],
}

pub fn on_start(s: &mut Studio) {
    if !s.pl.started {
        s.pl.started = true;
        s.pl.map = std::env::var("FFXII_MOD_PICK").ok().filter(|p| p.contains('_')).unwrap_or_default();
        s.pl.sel = std::env::var("FFXII_MOD_SLOT").ok().and_then(|v| v.parse().ok());
        s.run_op("chest_maps", "chest_maps", json!({"mod": s.mod_id}));
    }
    if !s.pl.map.is_empty() && s.pl.loaded != (s.pl.map.clone(), s.mod_id.clone()) {
        load(s);
    }
}

fn load(s: &mut Studio) {
    s.pl.loaded = (s.pl.map.clone(), s.mod_id.clone());
    s.run_op("map_chests", "map_chests", json!({"map": s.pl.map, "mod": s.mod_id}));
}

fn pick(s: &mut Studio, slot: u64) {
    s.pl.sel = Some(slot);
    if let Some(c) = s.pl.chests.iter().find(|c| c["slot"].as_u64() == Some(slot)) {
        let n = |v: &Value| v["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| if v["id"] == "FFFF" { "none".into() } else { v["id"].as_str().unwrap_or("").to_string() });
        s.pl.edit = Edit {
            x: c["x"].as_f64().unwrap_or(0.0),
            z: c["z"].as_f64().unwrap_or(0.0),
            spawn: c["spawn"].as_u64().unwrap_or(0) as u32,
            gil: c["gil_chance"].as_u64().unwrap_or(0) as u32,
            items: [n(&c["items"][0]), n(&c["items"][1]), n(&c["armlet_items"][0]), n(&c["armlet_items"][1])],
        };
    }
}

pub fn finish(s: &mut Studio, tag: &str, v: Value) {
    match tag {
        "chest_maps" => s.pl.maps = v.as_array().cloned().unwrap_or_default(),
        "map_chests" => {
            s.pl.chests = v["chests"].as_array().cloned().unwrap_or_default();
            if let Some(k) = s.pl.sel {
                pick(s, k);
            }
        }
        "chest_place" => {
            let skipped = v["skipped"].as_array().map(|a| a.len()).unwrap_or(0);
            s.set_status(format!("Chest {} in {} saved to mod '{}'{}.", v["chest"]["slot"], s.pl.map, s.mod_id, if skipped > 0 { format!(" ({skipped} language copies differ and were left alone)") } else { String::new() }), false);
            load(s);
            s.run_op("chest_maps", "chest_maps", json!({"mod": s.mod_id}));
        }
        _ => {}
    }
}

fn place(s: &mut Studio, slot: u64, extra: Value) {
    let mut a = json!({"mod": s.mod_id, "map": s.pl.map, "slot": slot});
    if let Value::Object(m) = extra {
        for (k, v) in m {
            a[k] = v;
        }
    }
    s.run_op("chest_place", "chest_place", a);
}

pub fn place_tab(s: &mut Studio, ui: &mut egui::Ui) {
    on_start(s);
    if s.pl.map.is_empty() {
        ui.label(RichText::new("Chest placement").strong().size(14.0));
        ui.label(RichText::new("Pick a map under \"Chests per map\" in the outliner. The search box above it narrows the list (gol, sav_d).").color(MUTED));
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(&s.pl.map).strong().size(14.0));
        ui.label(RichText::new(format!("{} chests", s.pl.chests.len())).color(MUTED));
        let n = s.pl.chests.iter().filter(|c| c["changed"].as_bool() == Some(true)).count();
        if n > 0 {
            crate::theme::chip(ui, &format!("{n} CHANGED"), crate::theme::WARN_BG, crate::theme::WARN_INK);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.horizontal(|ui| s.pl.view.buttons(ui));
            ui.label(RichText::new("drag a pin to move its chest").small().color(crate::theme::TEXT_FAINT));
        });
    });
    ui.add_space(2.0);
    plot(s, ui);
}

fn plot(s: &mut Studio, ui: &mut egui::Ui) {
    let pts: Vec<(f64, f64)> = s.pl.chests.iter().flat_map(|c| [(c["x"].as_f64().unwrap_or(0.0), c["z"].as_f64().unwrap_or(0.0)), (c["orig_x"].as_f64().unwrap_or(0.0), c["orig_z"].as_f64().unwrap_or(0.0))]).collect();
    if pts.is_empty() {
        ui.spinner();
        return;
    }
    let (mut x0, mut x1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for (x, z) in &pts {
        x0 = x0.min(*x);
        x1 = x1.max(*x);
        z0 = z0.min(*z);
        z1 = z1.max(*z);
    }
    let pad = (x1 - x0).max(z1 - z0).max(40.0) * 0.12;
    let mut view = s.pl.view.clone();
    let (rect, bg) = view.canvas(ui, [x0 - pad, z0 - pad, x1 + pad, z1 + pad], 60.0);
    if bg.clicked() {
        s.pl.sel = None;
    }
    let p = ui.painter_at(rect);
    let to_px = |x: f64, z: f64| view.px(rect, x, z);
    let to_world = |q: egui::Pos2| view.at(rect, q);
    // The grid step keeps lines at least 40 px apart; every fifth line is brighter and labeled.
    let step = [1.0f64, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0].into_iter().find(|k| *k as f32 * view.scale() >= 40.0).unwrap_or(1000.0);
    let ((wx0, wz0), (wx1, wz1)) = (to_world(rect.min), to_world(rect.max));
    let ink = egui::FontId::monospace(9.5);
    for vertical in [true, false] {
        let (lo, hi) = if vertical { (wx0, wx1) } else { (wz0, wz1) };
        let mut k = (lo / step).ceil() as i64;
        while k as f64 * step <= hi {
            let w = k as f64 * step;
            let st = Stroke::new(1.0, if k % 5 == 0 { crate::theme::LINE_SOFT } else { crate::theme::LINE_SOFT.gamma_multiply(0.45) });
            if vertical {
                let x = to_px(w, 0.0).x;
                p.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], st);
                if k % 5 == 0 {
                    p.text(egui::pos2(x + 3.0, rect.top() + 2.0), egui::Align2::LEFT_TOP, format!("{w:.0}"), ink.clone(), crate::theme::TEXT_FAINT);
                }
            } else {
                let y = to_px(0.0, w).y;
                p.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], st);
                if k % 5 == 0 {
                    p.text(egui::pos2(rect.left() + 3.0, y + 2.0), egui::Align2::LEFT_TOP, format!("{w:.0}"), ink.clone(), crate::theme::TEXT_FAINT);
                }
            }
            k += 1;
        }
    }
    p.text(rect.left_bottom() + Vec2::new(8.0, -8.0), egui::Align2::LEFT_BOTTOM, format!("x right, z down  ·  grid {step:.0}"), egui::FontId::proportional(11.0), MUTED);
    let pointer = ui.ctx().pointer_latest_pos();
    let mut drop = None;
    let mut click = None;
    let mut taken: Vec<egui::Rect> = vec![]; // item names already drawn, so they never overlap
    for c in &s.pl.chests {
        let slot = c["slot"].as_u64().unwrap_or(0);
        let at = to_px(c["x"].as_f64().unwrap_or(0.0), c["z"].as_f64().unwrap_or(0.0));
        let was = to_px(c["orig_x"].as_f64().unwrap_or(0.0), c["orig_z"].as_f64().unwrap_or(0.0));
        if (at - was).length() > 0.5 {
            p.line_segment([was, at], Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 200, 255, 90)));
            p.circle_stroke(was, 5.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 200, 255, 120)));
        }
        let r = egui::Rect::from_center_size(at, Vec2::splat(22.0)).intersect(rect);
        if !r.is_positive() {
            continue;
        }
        let resp = ui.interact(r, ui.scope_id().with(("pl", slot)), egui::Sense::click_and_drag());
        let sel = s.pl.sel == Some(slot);
        let dragging = s.pl.drag == Some(slot);
        let col = if c["changed"].as_bool() == Some(true) { crate::theme::WARN_INK } else { ICE };
        let h = if sel || resp.hovered() { 10.0 } else { 8.0 };
        let dia = |q: egui::Pos2, h: f32| vec![q + Vec2::new(0.0, -h), q + Vec2::new(h * 0.7, 0.0), q + Vec2::new(0.0, h), q + Vec2::new(-h * 0.7, 0.0)];
        p.add(egui::Shape::convex_polygon(dia(at, h), if dragging { col.gamma_multiply(0.35) } else { col }, Stroke::new(if sel { 2.0 } else { 1.0 }, Color32::WHITE)));
        p.text(at + Vec2::new(11.0, -8.0), egui::Align2::LEFT_TOP, slot.to_string(), egui::FontId::proportional(12.0), crate::theme::TEXT);
        let item = c["items"][0]["name"].as_str().unwrap_or("").to_string();
        let g = ui.fonts_mut(|f| f.layout_no_wrap(item, egui::FontId::proportional(10.0), crate::theme::TEXT_FAINT));
        let label = egui::Rect::from_min_size(at + Vec2::new(11.0, 5.0), g.size());
        if !taken.iter().any(|t| t.expand(4.0).intersects(label)) {
            p.galley(label.min, g, crate::theme::TEXT_FAINT);
            taken.push(label);
        }
        if resp.drag_started() {
            s.pl.drag = Some(slot);
        }
        if dragging {
            if let Some(q) = pointer {
                p.add(egui::Shape::convex_polygon(dia(q, 9.0), GOLD, Stroke::new(1.5, Color32::WHITE)));
                let (wx, wz) = to_world(q);
                p.text(q + Vec2::new(12.0, 6.0), egui::Align2::LEFT_TOP, format!("{wx:.1}, {wz:.1}"), egui::FontId::proportional(12.0), GOLD_LIGHT);
            }
        }
        if resp.drag_stopped() {
            if let (Some(_), Some(q)) = (s.pl.drag.take(), pointer) {
                if rect.contains(q) {
                    drop = Some((slot, to_world(q)));
                }
            }
        }
        if resp.clicked() {
            click = Some(slot);
        }
        resp.on_hover_text(format!(
            "Chest {slot}  ({:.1}, {:.1})\n{} / {}   spawn {}%  gil {}%",
            c["x"].as_f64().unwrap_or(0.0),
            c["z"].as_f64().unwrap_or(0.0),
            c["items"][0]["name"].as_str().unwrap_or(""),
            c["items"][1]["name"].as_str().unwrap_or(""),
            c["spawn"],
            c["gil_chance"]
        ));
    }
    s.pl.view = view;
    if let Some(k) = click {
        pick(s, k);
    }
    if let Some((slot, (x, z))) = drop {
        let (x, z) = ((x * 10.0).round() / 10.0, (z * 10.0).round() / 10.0);
        if let Some(c) = s.pl.chests.iter_mut().find(|c| c["slot"].as_u64() == Some(slot)) {
            c["x"] = json!(x);
            c["z"] = json!(z);
            c["changed"] = json!(true);
        }
        pick(s, slot);
        place(s, slot, json!({"x": x, "z": z}));
    }
}

/// The right inspector for the selected chest.
pub fn inspector(s: &mut Studio, ui: &mut egui::Ui) {
    let Some(slot) = s.pl.sel else {
        ui.label(RichText::new("Click a pin to edit its chest, or drag it to a new spot. Yellow pins are changed by this mod, with a line from where they were. Positions are world units.").color(MUTED));
        return;
    };
    let mut save = false;
    let mut reset = false;
    {
        ui.label(RichText::new(format!("{} chest {slot}", s.pl.map)).strong().size(14.0));
        ui.add_space(4.0);
        egui::Grid::new("pl_edit").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            let e = &mut s.pl.edit;
            ui.label("Position x");
            ui.add(egui::DragValue::new(&mut e.x).speed(0.1).range(-3276.0..=3276.0));
            ui.end_row();
            ui.label("Position z");
            ui.add(egui::DragValue::new(&mut e.z).speed(0.1).range(-3276.0..=3276.0));
            ui.end_row();
            ui.label("Appears");
            ui.spacing_mut().slider_width = 110.0;
            ui.add(egui::Slider::new(&mut e.spawn, 0..=100).suffix("%"));
            ui.end_row();
            ui.label("Gil instead");
            ui.add(egui::Slider::new(&mut e.gil, 0..=100).suffix("%"));
            ui.end_row();
            for (k, l) in ["Item (50%)", "Item (50%)", "Armlet (95%)", "Armlet (5%)"].iter().enumerate() {
                ui.label(*l);
                ui.add(egui::TextEdit::singleline(&mut e.items[k]).desired_width(f32::INFINITY).hint_text("name, hex id or none"));
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            save = gold_button(ui, "Save chest").clicked();
            reset = ui.button("Back to original").clicked();
        });
    }
    if save {
        let e = s.pl.edit.clone();
        place(s, slot, json!({"x": e.x, "z": e.z, "spawn": e.spawn, "gil_chance": e.gil, "items": [e.items[0], e.items[1]], "armlet": [e.items[2], e.items[3]]}));
    }
    if reset {
        place(s, slot, json!({"reset": true}));
    }
}
