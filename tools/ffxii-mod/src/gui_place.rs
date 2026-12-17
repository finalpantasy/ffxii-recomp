// Mod Studio's Placement tab: pick a map, see its treasure chests on a top-down plot (world x right,
// z down), drag a chest to move it, click one to change its spawn and gil chances and items. Every
// change is the chest_place op, written to the current mod (that map's chest patch only).
use crate::gui::{card, gold_button, heading, Studio};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use serde_json::{json, Value};

const MUTED: Color32 = Color32::from_rgb(158, 168, 184);
const GOLD: Color32 = Color32::from_rgb(226, 190, 116);
const GOLD_LIGHT: Color32 = Color32::from_rgb(248, 224, 164);
const ICE: Color32 = Color32::from_rgb(150, 200, 255);

#[derive(Default)]
pub struct PlaceUi {
    maps: Vec<Value>,
    find: String,
    map: String,
    chests: Vec<Value>,
    loaded: (String, String),
    sel: Option<u64>,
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
        s.pl.find = std::env::var("FFXII_MOD_FIND").unwrap_or_default();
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
    heading(ui, "Placement", "Move any treasure chest and choose what it holds. Drag a chest on the plot, or click it to edit.");
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        // Map list
        ui.allocate_ui_with_layout(Vec2::new(220.0, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
            card(ui, |ui| {
                ui.set_width(192.0);
                ui.add(egui::TextEdit::singleline(&mut s.pl.find).hint_text("find a map (gol, sav_d)").desired_width(190.0));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt("pl_maps").max_height(ui.available_height() - 20.0).show(ui, |ui| {
                    let f = s.pl.find.trim().to_lowercase();
                    let mut clicked = None;
                    for m in &s.pl.maps {
                        let name = m["map"].as_str().unwrap_or("");
                        if !f.is_empty() && !name.contains(&f) {
                            continue;
                        }
                        let ch = m["changed"].as_u64().unwrap_or(0);
                        let label = if ch > 0 { format!("{name}  ({} chests, {ch} changed)", m["chests"]) } else { format!("{name}  ({} chests)", m["chests"]) };
                        let t = RichText::new(label).color(if ch > 0 { GOLD_LIGHT } else { Color32::from_rgb(220, 222, 226) });
                        if ui.selectable_label(s.pl.map == name, t).clicked() {
                            clicked = Some(name.to_string());
                        }
                    }
                    if let Some(n) = clicked {
                        s.pl.map = n;
                        s.pl.sel = None;
                        s.pl.chests.clear();
                    }
                });
            });
        });
        if s.pl.map.is_empty() {
            ui.label(RichText::new("Pick a map on the left.").color(MUTED));
            return;
        }
        plot(s, ui);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 0.0), egui::Layout::top_down(egui::Align::Min), |ui| side(s, ui));
    });
}

fn plot(s: &mut Studio, ui: &mut egui::Ui) {
    let side = (ui.available_height() - 4.0).min(ui.available_width() - 520.0).max(400.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::hover());
    let p = ui.painter_at(rect.expand(2.0));
    p.rect_filled(rect, CornerRadius::same(10), Color32::from_rgba_unmultiplied(10, 14, 22, 200));
    let pts: Vec<(f64, f64)> = s.pl.chests.iter().flat_map(|c| [(c["x"].as_f64().unwrap_or(0.0), c["z"].as_f64().unwrap_or(0.0)), (c["orig_x"].as_f64().unwrap_or(0.0), c["orig_z"].as_f64().unwrap_or(0.0))]).collect();
    if pts.is_empty() {
        return;
    }
    let (mut x0, mut x1, mut z0, mut z1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for (x, z) in &pts {
        x0 = x0.min(*x);
        x1 = x1.max(*x);
        z0 = z0.min(*z);
        z1 = z1.max(*z);
    }
    let span = (x1 - x0).max(z1 - z0).max(40.0) * 1.25;
    let (cx, cz) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
    let to_px = |x: f64, z: f64| rect.center() + Vec2::new(((x - cx) / span) as f32 * side, ((z - cz) / span) as f32 * side);
    let to_world = |q: egui::Pos2| (cx + ((q.x - rect.center().x) / side) as f64 * span, cz + ((q.y - rect.center().y) / side) as f64 * span);
    // grid every 10 units
    let step = if span > 400.0 { 50.0 } else { 10.0 };
    let st = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 12));
    let mut g = ((cx - span / 2.0) / step).floor() * step;
    while g <= cx + span / 2.0 {
        let a = to_px(g, cz - span / 2.0);
        p.line_segment([a, egui::pos2(a.x, rect.bottom())], st);
        g += step;
    }
    let mut g = ((cz - span / 2.0) / step).floor() * step;
    while g <= cz + span / 2.0 {
        let a = to_px(cx - span / 2.0, g);
        p.line_segment([a, egui::pos2(rect.right(), a.y)], st);
        g += step;
    }
    p.text(rect.left_bottom() + Vec2::new(8.0, -8.0), egui::Align2::LEFT_BOTTOM, format!("x {:.0}..{:.0}   z {:.0}..{:.0}   grid {step:.0}", cx - span / 2.0, cx + span / 2.0, cz - span / 2.0, cz + span / 2.0), egui::FontId::proportional(11.0), MUTED);
    let pointer = ui.ctx().pointer_latest_pos();
    let mut drop = None;
    let mut click = None;
    for c in &s.pl.chests {
        let slot = c["slot"].as_u64().unwrap_or(0);
        let at = to_px(c["x"].as_f64().unwrap_or(0.0), c["z"].as_f64().unwrap_or(0.0));
        let was = to_px(c["orig_x"].as_f64().unwrap_or(0.0), c["orig_z"].as_f64().unwrap_or(0.0));
        if (at - was).length() > 0.5 {
            p.line_segment([was, at], Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 200, 255, 90)));
            p.circle_stroke(was, 5.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(150, 200, 255, 120)));
        }
        let r = egui::Rect::from_center_size(at, Vec2::splat(22.0));
        let resp = ui.interact(r, ui.scope_id().with(("pl", slot)), egui::Sense::click_and_drag());
        let sel = s.pl.sel == Some(slot);
        let dragging = s.pl.drag == Some(slot);
        let col = if c["changed"].as_bool() == Some(true) { GOLD } else { ICE };
        let h = if sel || resp.hovered() { 10.0 } else { 8.0 };
        let dia = |q: egui::Pos2, h: f32| vec![q + Vec2::new(0.0, -h), q + Vec2::new(h * 0.7, 0.0), q + Vec2::new(0.0, h), q + Vec2::new(-h * 0.7, 0.0)];
        p.add(egui::Shape::convex_polygon(dia(at, h), if dragging { col.gamma_multiply(0.35) } else { col }, Stroke::new(if sel { 2.0 } else { 1.0 }, Color32::WHITE)));
        p.text(at + Vec2::new(12.0, -10.0), egui::Align2::LEFT_TOP, slot.to_string(), egui::FontId::proportional(12.0), Color32::WHITE);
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

fn side(s: &mut Studio, ui: &mut egui::Ui) {
    let Some(slot) = s.pl.sel else {
        card(ui, |ui| {
            ui.label(RichText::new(format!("{}: {} chests", s.pl.map, s.pl.chests.len())).color(GOLD_LIGHT));
            ui.label(RichText::new("Click a chest to edit it, or drag it to a new spot. Ice-blue chests are original; gold ones are changed by this mod, with a line from where they were.").color(MUTED));
            ui.label(RichText::new("Positions are world units, as the dev tools' pos shows them (x right, z down on this plot).").color(MUTED).size(12.0));
        });
        return;
    };
    let mut save = false;
    let mut reset = false;
    card(ui, |ui| {
        ui.label(RichText::new(format!("{} chest {slot}", s.pl.map)).size(17.0).color(GOLD_LIGHT));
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
            for (k, l) in ["Item (50%)", "Item (50%)", "With Diamond Armlet (95%)", "With Diamond Armlet (5%)"].iter().enumerate() {
                ui.label(*l);
                ui.add(egui::TextEdit::singleline(&mut e.items[k]).desired_width(170.0).hint_text("name, hex id or none"));
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            save = gold_button(ui, "Save chest").clicked();
            reset = ui.button("Back to original").clicked();
        });
    });
    if save {
        let e = s.pl.edit.clone();
        place(s, slot, json!({"x": e.x, "z": e.z, "spawn": e.spawn, "gil_chance": e.gil, "items": [e.items[0], e.items[1]], "armlet": [e.items[2], e.items[3]]}));
    }
    if reset {
        place(s, slot, json!({"reset": true}));
    }
}
