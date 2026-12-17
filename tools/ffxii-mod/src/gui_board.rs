// Mod Studio's License Board tab: the 24 x 24 board of one job, drawn as tiles colored by license
// kind. Drag a tile onto another cell to move it (onto a tile to swap), click one to see it and set
// its LP cost. Every change is the board_edit or license_cost op, written to the current mod.
use crate::gui::{card, gold_button, heading, Studio};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use serde_json::{json, Value};

const MUTED: Color32 = Color32::from_rgb(158, 168, 184);
const GOLD: Color32 = Color32::from_rgb(226, 190, 116);
const GOLD_LIGHT: Color32 = Color32::from_rgb(248, 224, 164);
const BAD: Color32 = Color32::from_rgb(240, 120, 110);

/// License kinds (section 12 record +2) with a color and a legend name.
const KINDS: [(u8, &str, [u8; 3]); 10] = [
    (0x80, "Weapons", [196, 92, 80]),
    (0x81, "Armor", [176, 132, 72]),
    (0x82, "Shields", [150, 150, 96]),
    (0x83, "Accessories", [92, 156, 120]),
    (0x84, "Magicks", [86, 120, 206]),
    (0x85, "Technicks", [150, 96, 190]),
    (0x86, "Quickenings", [220, 170, 70]),
    (0x87, "Espers", [210, 110, 160]),
    (0x88, "Augments", [70, 160, 170]),
    (0x89, "Gambit Slots", [120, 130, 150]),
];

fn kind_color(k: u8) -> Color32 {
    KINDS.iter().find(|x| x.0 == k).map(|x| Color32::from_rgb(x.2[0], x.2[1], x.2[2])).unwrap_or(Color32::from_rgb(110, 110, 120))
}

#[derive(Default)]
pub struct BoardUi {
    board: usize,
    show: Option<Value>,
    loaded: (usize, String),
    sel: Option<(usize, usize)>,
    drag: Option<(usize, usize)>,
    cost: u32,
    find: String,
    cut: Vec<String>,
}

pub fn on_start(s: &mut Studio) {
    if s.lb.board == 0 {
        s.lb.find = std::env::var("FFXII_MOD_FIND").unwrap_or_default();
        s.lb.board = std::env::var("FFXII_MOD_PICK").ok().and_then(|p| p.parse().ok()).filter(|n| (1..=12).contains(n)).unwrap_or(1);
    }
    if s.lb.loaded != (s.lb.board, s.mod_id.clone()) {
        load(s);
    }
}

fn load(s: &mut Studio) {
    s.lb.loaded = (s.lb.board, s.mod_id.clone());
    let a = json!({"board": s.lb.board, "mod": s.mod_id});
    s.run_op("board_show", "board_show", a);
}

pub fn finish(s: &mut Studio, tag: &str, v: Value) {
    match tag {
        "board_show" => {
            s.lb.show = Some(v);
            if let Some((x, y)) = s.lb.sel {
                s.lb.cost = cell(s, x, y).map(|c| c["cost"].as_u64().unwrap_or(0) as u32).unwrap_or(0);
            }
        }
        "board_edit" => {
            s.lb.cut = v["cut_off"].as_array().cloned().unwrap_or_default().iter().map(|c| format!("{} ({}, {})", c["name"].as_str().unwrap_or(""), c["x"], c["y"])).collect();
            s.set_status(
                if s.lb.cut.is_empty() { format!("Board saved to mod '{}'.", s.mod_id) } else { format!("Board saved to mod '{}', but {} license(s) are cut off from the rest.", s.mod_id, s.lb.cut.len()) },
                !s.lb.cut.is_empty(),
            );
            load(s);
        }
        "license_cost" => {
            s.set_status(format!("LP cost saved to mod '{}' as an operation patch.", s.mod_id), false);
            load(s);
        }
        _ => {}
    }
}

fn cell(s: &Studio, x: usize, y: usize) -> Option<Value> {
    s.lb.show.as_ref()?["cells"].as_array()?.iter().find(|c| c["x"].as_u64() == Some(x as u64) && c["y"].as_u64() == Some(y as u64)).cloned()
}

fn short(name: &str) -> String {
    // "Black Magick 10" -> "BM10", "Swords 3" -> "Sw3", "Essentials" -> "Ess"
    let words: Vec<&str> = name.split_whitespace().collect();
    let num = words.last().filter(|w| w.chars().all(|c| c.is_ascii_digit())).copied();
    let base: Vec<&str> = words.iter().copied().filter(|w| Some(*w) != num).collect();
    let head = if base.len() >= 2 {
        base.iter().filter_map(|w| w.chars().find(|c| c.is_alphanumeric() || *c == '+')).collect::<String>()
    } else {
        base.first().map(|w| w.chars().take(3).collect()).unwrap_or_default()
    };
    format!("{head}{}", num.unwrap_or(""))
}

pub fn board_tab(s: &mut Studio, ui: &mut egui::Ui) {
    heading(ui, "License Board", "Drag a license onto another cell to move it, or onto another license to swap them. Click one to change its LP cost. Changes go into the current mod.");
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (i, j) in crate::board::JOBS.iter().enumerate() {
                if ui.selectable_label(s.lb.board == i + 1, RichText::new(*j).size(14.5)).clicked() {
                    s.lb.board = i + 1;
                    s.lb.sel = None;
                }
            }
        });
    });
    if s.lb.loaded != (s.lb.board, s.mod_id.clone()) && s.lb.board != 0 {
        load(s);
    }
    let Some(show) = s.lb.show.clone() else {
        ui.spinner();
        return;
    };
    ui.add_space(6.0);
    let cells = show["cells"].as_array().cloned().unwrap_or_default();
    let find = s.lb.find.trim().to_lowercase();
    ui.horizontal_top(|ui| {
        let side = (ui.available_height() - 4.0).min(ui.available_width() - 380.0).max(480.0);
        let cs = (side / 24.0).floor();
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(cs * 24.0), egui::Sense::hover());
        let p = ui.painter_at(rect.expand(2.0));
        p.rect_filled(rect, CornerRadius::same(10), Color32::from_rgba_unmultiplied(10, 14, 22, 200));
        for k in 0..=24 {
            let f = k as f32 * cs;
            let st = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 10));
            p.line_segment([rect.min + Vec2::new(f, 0.0), rect.min + Vec2::new(f, cs * 24.0)], st);
            p.line_segment([rect.min + Vec2::new(0.0, f), rect.min + Vec2::new(cs * 24.0, f)], st);
        }
        let at = |x: usize, y: usize| egui::Rect::from_min_size(rect.min + Vec2::new(x as f32 * cs, y as f32 * cs), Vec2::splat(cs)).shrink(1.5);
        let pointer = ui.ctx().pointer_latest_pos();
        let hover_cell = pointer.filter(|q| rect.contains(*q)).map(|q| (((q.x - rect.min.x) / cs) as usize, ((q.y - rect.min.y) / cs) as usize));
        let font = egui::FontId::proportional((cs * 0.3).clamp(8.0, 12.0));
        let mut drop: Option<((usize, usize), (usize, usize))> = None;
        for c in &cells {
            let (x, y) = (c["x"].as_u64().unwrap_or(0) as usize, c["y"].as_u64().unwrap_or(0) as usize);
            let r = at(x, y);
            let resp = ui.interact(r, ui.scope_id().with(("lb", x, y)), egui::Sense::click_and_drag());
            let name = c["name"].as_str().unwrap_or("");
            let mut col = kind_color(c["kind"].as_u64().unwrap_or(0) as u8);
            if s.lb.drag == Some((x, y)) {
                col = col.gamma_multiply(0.35);
            }
            p.rect_filled(r, CornerRadius::same(4), col);
            let hit = !find.is_empty() && name.to_lowercase().contains(&find);
            if s.lb.sel == Some((x, y)) || hit {
                p.rect_stroke(r.expand(1.0), CornerRadius::same(5), Stroke::new(2.0, if hit { GOLD_LIGHT } else { Color32::WHITE }), egui::StrokeKind::Outside);
            }
            p.text(r.center_top() + Vec2::new(0.0, 2.0), egui::Align2::CENTER_TOP, short(name), font.clone(), Color32::from_rgb(250, 250, 246));
            p.text(r.center_bottom() - Vec2::new(0.0, 2.0), egui::Align2::CENTER_BOTTOM, c["cost"].to_string(), font.clone(), Color32::from_rgba_unmultiplied(255, 255, 255, 190));
            if resp.drag_started() {
                s.lb.drag = Some((x, y));
            }
            if resp.drag_stopped() {
                if let (Some(f), Some(t)) = (s.lb.drag.take(), hover_cell) {
                    if f != t && t.0 < 24 && t.1 < 24 {
                        drop = Some((f, t));
                    }
                }
            }
            if resp.clicked() {
                s.lb.sel = Some((x, y));
                s.lb.cost = c["cost"].as_u64().unwrap_or(0) as u32;
            }
            resp.on_hover_text(format!("{name}  ·  {} LP\n{}", c["cost"], c["desc"].as_str().unwrap_or("")));
        }
        if let (Some(f), Some(q)) = (s.lb.drag, pointer) {
            if let Some(t) = hover_cell {
                p.rect_stroke(at(t.0, t.1), CornerRadius::same(4), Stroke::new(2.0, GOLD), egui::StrokeKind::Outside);
            }
            if let Some(c) = cells.iter().find(|c| c["x"].as_u64() == Some(f.0 as u64) && c["y"].as_u64() == Some(f.1 as u64)) {
                let r = egui::Rect::from_center_size(q, Vec2::splat(cs));
                let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("lbdrag")));
                fg.rect_filled(r, CornerRadius::same(4), kind_color(c["kind"].as_u64().unwrap_or(0) as u8));
                fg.text(r.center(), egui::Align2::CENTER_CENTER, short(c["name"].as_str().unwrap_or("")), font.clone(), Color32::WHITE);
            }
        }
        if let Some((f, t)) = drop {
            // Show the move at once; the op writes it and the board reloads.
            if let Some(cs) = s.lb.show.as_mut().and_then(|v| v["cells"].as_array_mut()) {
                for c in cs.iter_mut() {
                    let at = (c["x"].as_u64().unwrap_or(99) as usize, c["y"].as_u64().unwrap_or(99) as usize);
                    let to = if at == f { t } else if at == t { f } else { continue };
                    c["x"] = json!(to.0);
                    c["y"] = json!(to.1);
                }
            }
            if s.lb.sel == Some(f) {
                s.lb.sel = Some(t);
            }
            let a = json!({"mod": s.mod_id, "board": s.lb.board, "moves": [{"from": [f.0, f.1], "to": [t.0, t.1]}]});
            s.run_op("board_edit", "board_edit", a);
        }
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width().min(380.0), 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::board::JOBS[s.lb.board.saturating_sub(1).min(11)]).size(20.0).color(GOLD_LIGHT));
                    ui.label(RichText::new(format!("{} licenses{}", cells.len(), if show["edited"].as_bool() == Some(true) { " · edited in this mod" } else { "" })).color(MUTED));
                });
                ui.add(egui::TextEdit::singleline(&mut s.lb.find).hint_text("Find a license").desired_width(300.0));
                ui.add_space(4.0);
                let sel = s.lb.sel.and_then(|(x, y)| cell(s, x, y));
                match sel {
                    Some(c) => {
                        ui.label(RichText::new(c["name"].as_str().unwrap_or("")).size(17.0));
                        ui.label(RichText::new(c["desc"].as_str().unwrap_or("")).color(MUTED));
                        ui.label(RichText::new(format!("Cell ({}, {})  ·  license {}", c["x"], c["y"], c["license"])).color(MUTED).small());
                        ui.horizontal(|ui| {
                            ui.label("LP cost");
                            ui.add(egui::DragValue::new(&mut s.lb.cost).range(0..=255));
                            if gold_button(ui, "Set cost").clicked() {
                                let a = json!({"mod": s.mod_id, "costs": [{"license": c["license"], "cost": s.lb.cost}]});
                                s.run_op("license_cost", "license_cost", a);
                            }
                        });
                        ui.label(RichText::new("A cost applies to this license on every board.").color(MUTED).small());
                        if ui.button("Remove from this board").clicked() {
                            let a = json!({"mod": s.mod_id, "board": s.lb.board, "set": [{"x": c["x"], "y": c["y"], "license": Value::Null}]});
                            s.lb.sel = None;
                            s.run_op("board_edit", "board_edit", a);
                        }
                    }
                    None => {
                        ui.label(RichText::new("Click a license to see it and change its cost.").color(MUTED));
                    }
                }
            });
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.label(RichText::new("Kinds").size(16.0).color(GOLD_LIGHT));
                egui::Grid::new("lbkinds").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (i, (k, n, _)) in KINDS.iter().enumerate() {
                        let count = cells.iter().filter(|c| c["kind"].as_u64() == Some(*k as u64)).count();
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, CornerRadius::same(3), kind_color(*k));
                            ui.label(format!("{n} ({count})"));
                        });
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            });
            if !s.lb.cut.is_empty() {
                ui.add_space(8.0);
                card(ui, |ui| {
                    ui.label(RichText::new("Cut off from the board").color(BAD));
                    for c in &s.lb.cut {
                        ui.label(RichText::new(c).small());
                    }
                });
            }
        });
    });
}
