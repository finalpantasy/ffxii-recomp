// Mod Studio's License Board tab: the 24 x 24 board of one job on a zoomable canvas, tiles colored by
// license kind. Drag a tile onto another cell to move it (onto a tile to swap), click one to see it and set
// its LP cost. Every change is the board_edit or license_cost op, written to the current mod.
use crate::gui::{gold_button, Studio};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use serde_json::{json, Value};

const MUTED: Color32 = crate::theme::TEXT_DIM;
const GOLD: Color32 = crate::theme::ACCENT;
const BAD: Color32 = crate::theme::ERR_INK;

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
    view: crate::theme::View,
}

pub fn on_start(s: &mut Studio) {
    if s.lb.board == 0 {
        s.lb.sel = std::env::var("FFXII_MOD_CELL").ok().and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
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
    if name.starts_with('+') {
        return name.split_whitespace().next().unwrap_or(name).to_string(); // "+230 HP" -> "+230"
    }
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
    if s.lb.loaded != (s.lb.board, s.mod_id.clone()) && s.lb.board != 0 {
        load(s);
    }
    let job = crate::board::JOBS[s.lb.board.saturating_sub(1).min(11)];
    let Some(show) = s.lb.show.clone() else {
        ui.spinner();
        return;
    };
    let cells = show["cells"].as_array().cloned().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(RichText::new(job).strong().size(14.0));
        ui.label(RichText::new(format!("{} licenses", cells.len())).color(MUTED));
        if show["edited"].as_bool() == Some(true) {
            crate::theme::chip(ui, "EDITED IN THIS MOD", crate::theme::CARD_SEL, GOLD);
        }
        if !s.lb.cut.is_empty() {
            crate::theme::chip(ui, &format!("{} CUT OFF", s.lb.cut.len()), crate::theme::ERR_BG, BAD).on_hover_text(s.lb.cut.join("\n"));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::TextEdit::singleline(&mut s.lb.find).hint_text("Highlight a license").desired_width(160.0));
            ui.horizontal(|ui| s.lb.view.buttons(ui));
        });
    });
    // Legend: the kinds this board uses.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (k, n, _) in KINDS {
            let count = cells.iter().filter(|c| c["kind"].as_u64() == Some(k as u64)).count();
            if count > 0 {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(9.0), egui::Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(2), kind_color(k));
                ui.label(RichText::new(format!("{n} {count}")).small().color(MUTED));
                ui.add_space(8.0);
            }
        }
    });
    ui.add_space(2.0);
    canvas(s, ui, &cells);
}

fn xy(c: &Value) -> (usize, usize) {
    (c["x"].as_u64().unwrap_or(0) as usize, c["y"].as_u64().unwrap_or(0) as usize)
}

fn canvas(s: &mut Studio, ui: &mut egui::Ui, cells: &[Value]) {
    let find = s.lb.find.trim().to_lowercase();
    // Fit the used cells plus one free ring, so there is somewhere to drag a license to.
    let mut b = [23.0f64, 23.0, 0.0, 0.0];
    for c in cells {
        let (x, y) = xy(c);
        b = [b[0].min(x as f64 - 1.0), b[1].min(y as f64 - 1.0), b[2].max(x as f64 + 2.0), b[3].max(y as f64 + 2.0)];
    }
    let mut view = s.lb.view.clone();
    let (rect, bg) = view.canvas(ui, [b[0].max(0.0), b[1].max(0.0), b[2].min(24.0), b[3].min(24.0)], 110.0);
    let cs = view.scale();
    let p = ui.painter_at(rect);
    let grid = Stroke::new(1.0, crate::theme::LINE_SOFT);
    let board = egui::Rect::from_two_pos(view.px(rect, 0.0, 0.0), view.px(rect, 24.0, 24.0));
    p.rect_filled(board, 0, crate::theme::PANEL_BG);
    for k in 0..=24 {
        let (v, h) = (view.px(rect, k as f64, 0.0).x, view.px(rect, 0.0, k as f64).y);
        p.line_segment([egui::pos2(v, board.top()), egui::pos2(v, board.bottom())], grid);
        p.line_segment([egui::pos2(board.left(), h), egui::pos2(board.right(), h)], grid);
    }
    let at = |x: usize, y: usize| egui::Rect::from_min_size(view.px(rect, x as f64, y as f64), Vec2::splat(cs)).shrink(1.0);
    let pointer = ui.ctx().pointer_latest_pos();
    let hover_cell = pointer.filter(|q| rect.contains(*q)).map(|q| view.at(rect, q)).filter(|(x, y)| (0.0..24.0).contains(x) && (0.0..24.0).contains(y)).map(|(x, y)| (x as usize, y as usize));
    let mut drop: Option<((usize, usize), (usize, usize))> = None;
    if bg.clicked() {
        s.lb.sel = None;
    }
    for c in cells {
        let (x, y) = xy(c);
        let r = at(x, y);
        let hit_area = r.intersect(rect);
        if !hit_area.is_positive() {
            continue;
        }
        let resp = ui.interact(hit_area, ui.scope_id().with(("lb", x, y)), egui::Sense::click_and_drag());
        let name = c["name"].as_str().unwrap_or("");
        let hit = !find.is_empty() && name.to_lowercase().contains(&find);
        let base = kind_color(c["kind"].as_u64().unwrap_or(0) as u8);
        let dim = s.lb.drag == Some((x, y)) || (!find.is_empty() && !hit);
        // A dark tile with a color edge: the kind reads at a glance and the text stays legible.
        let tile = crate::theme::CARD_BG.lerp_to_gamma(base, if dim { 0.08 } else if resp.hovered() { 0.55 } else { 0.38 });
        p.rect_filled(r, 2, tile);
        p.rect_filled(egui::Rect::from_min_size(r.min, Vec2::new(r.width(), (cs * 0.07).clamp(2.0, 5.0))), 2, if dim { base.gamma_multiply(0.35) } else { base });
        let ink = if dim { crate::theme::TEXT_FAINT } else { crate::theme::TEXT };
        let tp = p.with_clip_rect(hit_area);
        if cs >= 46.0 {
            // Room for the whole name, wrapped, and the cost.
            let fs = (cs * 0.17).clamp(9.5, 13.0);
            let mut job = egui::text::LayoutJob::simple(name.to_string(), egui::FontId::proportional(fs), ink, r.width() - 6.0);
            job.wrap.max_rows = 3;
            job.halign = egui::Align::Center;
            let g = ui.fonts_mut(|f| f.layout_job(job));
            tp.galley(egui::pos2(r.center().x, r.top() + cs * 0.12), g, ink);
            tp.text(r.right_bottom() - Vec2::new(4.0, 2.0), egui::Align2::RIGHT_BOTTOM, format!("{} LP", c["cost"]), egui::FontId::proportional(fs), if dim { ink } else { MUTED });
        } else if cs >= 15.0 {
            let two = cs >= 30.0;
            let fs = (cs * if two { 0.34 } else { 0.42 }).clamp(7.0, 13.0);
            let c0 = if two { r.center() - Vec2::new(0.0, cs * 0.14) } else { r.center() + Vec2::new(0.0, 1.0) };
            let code = short(name);
            // Long codes (Acc22, WM13) shrink to stay inside the tile.
            let cfs = fs * (3.4 / code.chars().count().max(1) as f32).min(1.0);
            tp.text(c0, egui::Align2::CENTER_CENTER, code, egui::FontId::proportional(cfs), ink);
            if two {
                tp.text(r.center_bottom() - Vec2::new(0.0, 1.0), egui::Align2::CENTER_BOTTOM, c["cost"].to_string(), egui::FontId::proportional(fs - 1.5), MUTED);
            }
        }
        if s.lb.sel == Some((x, y)) || hit {
            p.rect_stroke(r, 2, Stroke::new(2.0, if s.lb.sel == Some((x, y)) { GOLD } else { crate::theme::WARN_INK }), egui::StrokeKind::Outside);
        }
        if resp.drag_started() {
            s.lb.drag = Some((x, y));
        }
        if resp.drag_stopped() {
            if let (Some(f), Some(t)) = (s.lb.drag.take(), hover_cell) {
                if f != t {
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
            p.rect_stroke(at(t.0, t.1), 2, Stroke::new(2.0, GOLD), egui::StrokeKind::Outside);
        }
        if let Some(c) = cells.iter().find(|c| xy(c) == f) {
            let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("lbdrag")));
            fg.rect_filled(egui::Rect::from_center_size(q, Vec2::splat(cs)), 2, kind_color(c["kind"].as_u64().unwrap_or(0) as u8));
            fg.text(q, egui::Align2::CENTER_CENTER, short(c["name"].as_str().unwrap_or("")), egui::FontId::proportional((cs * 0.34).clamp(8.0, 13.0)), Color32::WHITE);
        }
    }
    s.lb.view = view;
    if let Some((f, t)) = drop {
        // Show the move at once; the op writes it and the board reloads.
        if let Some(cs) = s.lb.show.as_mut().and_then(|v| v["cells"].as_array_mut()) {
            for c in cs.iter_mut() {
                let at = xy(c);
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
}

/// The right inspector for the selected license.
pub fn inspector(s: &mut Studio, ui: &mut egui::Ui) {
    let Some(c) = s.lb.sel.and_then(|(x, y)| cell(s, x, y)) else {
        ui.label(RichText::new("Click a license to see and edit it. Drag it to an empty cell to move it, or onto another license to swap them.").color(MUTED));
        return;
    };
    ui.label(RichText::new(c["name"].as_str().unwrap_or("")).strong().size(14.0));
    let kind = KINDS.iter().find(|k| c["kind"].as_u64() == Some(k.0 as u64)).map(|k| k.1).unwrap_or("Other");
    ui.label(RichText::new(format!("{kind}  ·  cell {}, {}  ·  license {}", c["x"], c["y"], c["license"])).small().color(crate::theme::TEXT_FAINT));
    if let Some(d) = c["desc"].as_str().filter(|d| !d.is_empty()) {
        ui.label(RichText::new(d).color(MUTED));
    }
    ui.add_space(4.0);
    let merged = s.all.get("licenses").and_then(|t| t["rows"].as_array()).and_then(|r| r.iter().find(|r| r["rec"] == c["license"])).map(|r| r["cells"][0].clone()).unwrap_or(Value::Null);
    egui::Grid::new("lb_insp").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
        let a = json!({"mod": s.mod_id, "costs": [{"license": c["license"], "cost": s.lb.cost}]});
        ui.label(RichText::new("LP cost").color(MUTED));
        ui.horizontal(|ui| {
            let r = ui.add(egui::DragValue::new(&mut s.lb.cost).range(0..=255));
            let go = r.drag_stopped() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            let dirty = c["cost"].as_u64() != Some(s.lb.cost as u64);
            if dirty && (gold_button(ui, "Set").on_hover_text(crate::gui::cli("license_cost", &a)).clicked() || go) {
                s.run_op("license_cost", "license_cost", a);
            }
        });
        ui.end_row();
        if !merged.is_null() {
            ui.label(RichText::new("Vanilla").color(MUTED));
            ui.label(RichText::new(merged["vanilla"].to_string()).monospace());
            ui.end_row();
            ui.label(RichText::new("Set by").color(MUTED));
            ui.horizontal_wrapped(|ui| {
                let by = merged["by"].as_array().cloned().unwrap_or_default();
                if by.is_empty() {
                    ui.label(RichText::new("the game").color(crate::theme::TEXT_FAINT));
                }
                for l in by {
                    crate::theme::chip(ui, &format!("{}  {}", l["mod"].as_str().unwrap_or(""), l["op"].as_str().unwrap_or("")), crate::theme::CARD_SEL, GOLD);
                }
            });
            ui.end_row();
        }
    });
    ui.label(RichText::new("The cost applies to this license on all 12 boards.").small().color(crate::theme::TEXT_FAINT));
    ui.add_space(4.0);
    let a = json!({"mod": s.mod_id, "board": s.lb.board, "set": [{"x": c["x"], "y": c["y"], "license": Value::Null}]});
    let del = !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Delete));
    if ui.button("Remove from this board (Del)").on_hover_text(crate::gui::cli("board_edit", &a)).clicked() || del {
        s.lb.sel = None;
        s.run_op("board_edit", "board_edit", a);
    }
}

/// The 12 boards, for the outliner.
pub fn outline(s: &mut Studio, ui: &mut egui::Ui, q: &str) {
    for (i, j) in crate::board::JOBS.iter().enumerate() {
        if !q.is_empty() && !j.to_lowercase().contains(q) {
            continue;
        }
        if crate::gui_deck::row(ui, s.surface == crate::gui::Surface::Board && s.lb.board == i + 1, j, "").clicked() {
            if s.lb.board != i + 1 {
                s.lb.sel = None;
                s.lb.view.fit();
            }
            s.lb.board = i + 1;
            s.go(crate::gui::Surface::Board);
        }
    }
}
