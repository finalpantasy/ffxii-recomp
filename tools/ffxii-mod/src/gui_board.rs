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

pub struct NewJob {
    name: String,
    about: String,
    from: String,
    slot: usize,
}

#[derive(Default)]
pub struct BoardUi {
    board: usize,
    /// A custom job without a slot that is open instead of a slot.
    job: Option<String>,
    /// `jobs_list` of the mod in `jobs_of`.
    jobs: Value,
    jobs_of: String,
    new: Option<NewJob>,
    /// Job id, its saved name, and the name being typed.
    name: (String, String, String),
    /// The same for its description.
    about: (String, String, String),
    add: String,
    show: Option<Value>,
    loaded: (usize, Option<String>, String),
    sel: Option<(usize, usize)>,
    drag: Option<(usize, usize)>,
    cost: u32,
    find: String,
    cut: Vec<String>,
    view: crate::theme::View,
}

pub fn on_start(s: &mut Studio) {
    if s.lb.board == 0 {
        if std::env::var("FFXII_MOD_NEWJOB").is_ok() {
            s.lb.new = Some(NewJob { name: "Spellblade".into(), about: String::new(), from: "4".into(), slot: 1 });
        }
        s.lb.job = std::env::var("FFXII_MOD_JOB").ok();
        s.lb.sel = std::env::var("FFXII_MOD_CELL").ok().and_then(|v| v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
        s.lb.find = std::env::var("FFXII_MOD_FIND").unwrap_or_default();
        s.lb.board = std::env::var("FFXII_MOD_PICK").ok().and_then(|p| p.parse().ok()).filter(|n| (1..=12).contains(n)).unwrap_or(1);
    }
    if s.lb.loaded != (s.lb.board, s.lb.job.clone(), s.mod_id.clone()) {
        load(s);
    }
}

fn load(s: &mut Studio) {
    if !s.lb.loaded.2.is_empty() && s.lb.loaded.2 != s.mod_id {
        s.lb.job = None;
    }
    s.lb.loaded = (s.lb.board, s.lb.job.clone(), s.mod_id.clone());
    let a = with_board(s, json!({"mod": s.mod_id}));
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
        "jobs_list" => s.lb.jobs = v,
        "job_new" | "job_set" | "job_delete" => {
            let slot = v["replaces"].as_u64().map(|n| n as usize);
            let name = v["name"].as_str().unwrap_or("").to_string();
            s.lb.job = match (tag, slot) {
                ("job_delete", _) | (_, Some(_)) => None,
                _ => v["job"].as_str().map(str::to_string),
            };
            if let Some(n) = slot {
                s.lb.board = n;
            }
            s.set_status(match (tag, slot) {
                ("job_delete", _) => format!("Deleted the job from mod '{}'.", s.mod_id),
                (_, Some(n)) => format!("{name} takes the place of {} in mod '{}'.", crate::board::JOBS[n - 1], s.mod_id),
                _ => format!("{name} is added beside the 12 jobs (job wheel page {}, sign {}).", v["wheel_page"].as_u64().unwrap_or(2), v["game_id"].as_u64().unwrap_or(12) % 12 + 1),
            }, false);
            s.lb.jobs_of.clear();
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
    if s.lb.loaded != (s.lb.board, s.lb.job.clone(), s.mod_id.clone()) && s.lb.board != 0 {
        load(s);
    }
    let Some(show) = s.lb.show.clone() else {
        ui.spinner();
        return;
    };
    let cells = show["cells"].as_array().cloned().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(RichText::new(show["job"].as_str().unwrap_or("")).strong().size(14.0));
        if show["custom"].is_object() {
            let r = show["board"].as_u64().unwrap_or(0) as usize;
            let t = if r == 0 { match show["custom"]["game_id"].as_u64() { Some(g) => format!("ADDED JOB  PAGE {} SIGN {}", g / 12 + 1, g % 12 + 1), None => "ADDED JOB".to_string() } } else { format!("REPLACES {}", crate::board::JOBS[r - 1].to_uppercase()) };
            crate::theme::chip(ui, &t, crate::theme::CARD_SEL, GOLD);
        }
        ui.label(RichText::new(format!("{} licenses", cells.len())).color(MUTED));
        if show["edited"].as_bool() == Some(true) && !show["custom"].is_object() {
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
        s.lb.sel = hover_cell.filter(|_| s.lb.new.is_none());
    }
    if let Some((x, y)) = s.lb.sel.filter(|q| !cells.iter().any(|c| xy(c) == *q)) {
        p.rect_stroke(at(x, y), 2, Stroke::new(1.5, GOLD), egui::StrokeKind::Inside);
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
        let a = with_board(s, json!({"mod": s.mod_id, "moves": [{"from": [f.0, f.1], "to": [t.0, t.1]}]}));
        s.run_op("board_edit", "board_edit", a);
    }
}

/// The right inspector for the selected license.
pub fn inspector(s: &mut Studio, ui: &mut egui::Ui) {
    let Some(c) = s.lb.sel.and_then(|(x, y)| cell(s, x, y)) else {
        match s.lb.sel.filter(|_| s.lb.new.is_none()) {
            Some((x, y)) => add_card(s, ui, x, y),
            None => job_card(s, ui),
        }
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
    let a = with_board(s, json!({"mod": s.mod_id, "set": [{"x": c["x"], "y": c["y"], "license": Value::Null}]}));
    let del = !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Delete));
    if ui.button("Remove from this board (Del)").on_hover_text(crate::gui::cli("board_edit", &a)).clicked() || del {
        s.lb.sel = None;
        s.run_op("board_edit", "board_edit", a);
    }
}


fn kept<'a>(s: &'a Studio) -> impl Iterator<Item = &'a Value> {
    s.lb.jobs["jobs"].as_array().into_iter().flatten()
}

/// A slot's name as this mod has it (a custom job's name where one took the slot).
pub fn slot_name(s: &Studio, n: usize) -> String {
    let v = &s.lb.jobs["slots"][n.saturating_sub(1)];
    v["name"].as_str().map(str::to_string).unwrap_or_else(|| crate::board::JOBS[n.clamp(1, 12) - 1].to_string())
}

/// The board the op calls mean: a kept job by id, or a slot.
fn with_board(s: &Studio, mut a: Value) -> Value {
    match &s.lb.job {
        Some(j) => a["job"] = json!(j),
        None => a["board"] = json!(s.lb.board),
    }
    a
}

fn open_board(s: &mut Studio, n: usize, job: Option<String>) {
    if s.lb.board != n || s.lb.job != job {
        s.lb.sel = None;
        s.lb.view.fit();
    }
    s.lb.board = n;
    s.lb.job = job;
    s.lb.new = None;
    s.go(crate::gui::Surface::Board);
}

fn slot_combo(ui: &mut egui::Ui, id: &str, cur: usize, names: &[String]) -> Option<usize> {
    let text = |n: usize| if n == 0 { "Nothing: add it as a new job".to_string() } else { names[n - 1].clone() };
    let mut pick = None;
    egui::ComboBox::from_id_salt(id).selected_text(text(cur)).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
        for n in (1..=12).chain([0]) {
            if ui.selectable_label(n == cur, text(n)).clicked() && n != cur {
                pick = Some(n);
            }
        }
    });
    pick
}


/// Where an added job sits on the job wheel: a page of twelve signs. Click a free sign to move it there.
fn wheel_spot(s: &mut Studio, ui: &mut egui::Ui, job: &str, game_id: u64) {
    let key = egui::Id::unique("wheel_spot_page");
    let (shown_for, mut page) = ui.data(|d| d.get_temp::<(String, u64)>(key)).unwrap_or_default();
    if shown_for != job || !(1..=9).contains(&page) {
        page = (game_id / 12).clamp(1, 9);
    }
    let all: Vec<Value> = s.lb.jobs["wheel"].as_array().cloned().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(RichText::new("On the job wheel").small().color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(page < 9, egui::Button::new(">").small()).clicked() {
                page += 1;
            }
            ui.label(RichText::new(format!("Page {}", page + 1)).small());
            if ui.add_enabled(page > 1, egui::Button::new("<").small()).clicked() {
                page -= 1;
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(key, (job.to_string(), page)));
    let size = ui.available_width().min(230.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let c = rect.center();
    let ring = size * 0.38;
    let gold = Color32::from_rgb(226, 190, 116);
    p.circle_stroke(c, ring, Stroke::new(1.0, crate::theme::LINE_SOFT));
    p.circle_filled(c, size * 0.2, crate::theme::FIELD_BG);
    let me = all.iter().find(|v| v["game_id"].as_u64() == Some(game_id)).and_then(|v| v["name"].as_str()).unwrap_or("").to_string();
    p.text(c - Vec2::new(0.0, 7.0), egui::Align2::CENTER_CENTER, format!("Page {}", page + 1), egui::FontId::proportional(13.0), crate::theme::TEXT);
    p.text(c + Vec2::new(0.0, 9.0), egui::Align2::CENTER_CENTER, if game_id / 12 == page { me } else { String::new() }, egui::FontId::proportional(11.0), gold);
    let mut pick = None;
    for k in 0..12u64 {
        let n = page * 12 + k;
        let a = k as f32 * std::f32::consts::TAU / 12.0;
        let at = c + Vec2::new(a.sin(), -a.cos()) * ring;
        let r = size * 0.075;
        let other = all.iter().find(|v| v["game_id"].as_u64() == Some(n) && n != game_id);
        let resp = ui.interact(egui::Rect::from_center_size(at, Vec2::splat(r * 2.0)), ui.scope_id().with(("sign", n)), egui::Sense::click());
        let (fill, stroke) = if n == game_id {
            (gold, Stroke::new(2.0, Color32::WHITE))
        } else if other.is_some() {
            (crate::theme::CARD_SEL, Stroke::new(1.0, crate::theme::ACCENT))
        } else if resp.hovered() {
            (crate::theme::CARD_HOVER, Stroke::new(1.5, gold))
        } else {
            (crate::theme::CARD_BG, Stroke::new(1.0, crate::theme::LINE))
        };
        p.circle(at, r, fill, stroke);
        let ink = if n == game_id { crate::theme::ON_ACCENT } else { crate::theme::TEXT_DIM };
        p.text(at, egui::Align2::CENTER_CENTER, (k + 1).to_string(), egui::FontId::proportional(11.0), ink);
        let tip = match other {
            Some(o) => format!("{} (mod {})", o["name"].as_str().unwrap_or(""), o["mod"].as_str().unwrap_or("")),
            None if n == game_id => "This job".into(),
            None => format!("Free: move this job here (game job {n})"),
        };
        if resp.on_hover_text(tip).clicked() && other.is_none() && n != game_id {
            pick = Some(n);
        }
    }
    if let Some(n) = pick {
        let a = json!({"mod": s.mod_id, "job": job, "game_id": n});
        s.run_op("job_set", "job_set", a);
    }
    ui.label(RichText::new("In game, the job list beside the wheel shows every job; with wheel pages, D-pad up/down turns the page.").small().color(crate::theme::TEXT_FAINT));
}

/// The job card: make a job, or rename the open one and choose what it replaces.
fn job_card(s: &mut Studio, ui: &mut egui::Ui) {
    let slots: Vec<String> = crate::board::JOBS.iter().enumerate().map(|(i, j)| {
        let n = slot_name(s, i + 1);
        if n == *j { n } else { format!("{j} (now {n})") }
    }).collect();
    if let Some(mut f) = s.lb.new.take() {
        ui.label(RichText::new("New job").strong().size(14.0));
        ui.label(RichText::new("Name").small().color(MUTED));
        ui.add(egui::TextEdit::singleline(&mut f.name).hint_text("Spellblade").char_limit(crate::jobs::NAME_MAX).desired_width(f32::INFINITY));
        about_edit(ui, &mut f.about);
        ui.label(RichText::new("Start from").small().color(MUTED));
        let mut starts = vec![("blank".to_string(), "Empty board".to_string())];
        starts.extend((1..=12).map(|n| (n.to_string(), slot_name(s, n))));
        starts.extend(kept(s).filter(|j| j["replaces"].is_null()).map(|j| (j["job"].as_str().unwrap_or("").to_string(), j["name"].as_str().unwrap_or("").to_string())));
        let cur = starts.iter().find(|x| x.0 == f.from).map(|x| x.1.clone()).unwrap_or_default();
        egui::ComboBox::from_id_salt("jobfrom").selected_text(cur).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
            for (k, n) in &starts {
                ui.selectable_value(&mut f.from, k.clone(), n);
            }
        });
        ui.label(RichText::new("Replaces in the game").small().color(MUTED));
        if let Some(n) = slot_combo(ui, "jobslot", f.slot, &slots) {
            f.slot = n;
        }
        ui.add_space(4.0);
        let a = json!({"mod": s.mod_id, "name": f.name.trim(), "description": f.about.trim(), "from": f.from, "replaces": if f.slot == 0 { Value::Null } else { json!(f.slot) }});
        let mut close = false;
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(!f.name.trim().is_empty(), |ui| gold_button(ui, "Create job")).inner.on_hover_text(crate::gui::cli("job_new", &a)).clicked() {
                s.run_op("job_new", "job_new", a);
                close = true;
            }
            close |= ui.button("Cancel").clicked();
        });
        ui.label(RichText::new("A new job is added beside the 12 jobs: in game it shows in the job list beside the wheel. Or pick a job for it to replace: that job comes back when you change this or turn the mod off.").small().color(crate::theme::TEXT_FAINT));
        if !close {
            s.lb.new = Some(f);
        }
        return;
    }
    let custom = s.lb.show.as_ref().map(|v| v["custom"].clone()).unwrap_or_default();
    if let Some(id) = custom["job"].as_str().map(str::to_string) {
        let name = custom["name"].as_str().unwrap_or("").to_string();
        if s.lb.name.0 != id || s.lb.name.1 != name {
            s.lb.name = (id.clone(), name.clone(), name.clone());
        }
        ui.horizontal(|ui| {
            crate::theme::chip(ui, "YOUR JOB", crate::theme::CARD_SEL, GOLD);
            ui.label(RichText::new(format!("from {}", custom["from"].as_str().unwrap_or(""))).small().color(crate::theme::TEXT_FAINT));
        });
        ui.label(RichText::new("Name").small().color(MUTED));
        let r = ui.add(egui::TextEdit::singleline(&mut s.lb.name.2).char_limit(crate::jobs::NAME_MAX).desired_width(f32::INFINITY));
        if r.lost_focus() && s.lb.name.2.trim() != name && !s.lb.name.2.trim().is_empty() {
            let a = json!({"mod": s.mod_id, "job": id, "name": s.lb.name.2.trim()});
            s.run_op("job_set", "job_set", a);
        }
        let about = custom["description"].as_str().unwrap_or("").to_string();
        if s.lb.about.0 != id || s.lb.about.1 != about {
            s.lb.about = (id.clone(), about.clone(), about.clone());
        }
        if about_edit(ui, &mut s.lb.about.2).lost_focus() && s.lb.about.2.trim() != about {
            let a = json!({"mod": s.mod_id, "job": id, "description": s.lb.about.2.trim()});
            s.run_op("job_set", "job_set", a);
        }
        ui.label(RichText::new("Replaces in the game").small().color(MUTED));
        let cur = custom["replaces"].as_u64().unwrap_or(0) as usize;
        if let Some(n) = slot_combo(ui, "jobslot2", cur, &slots) {
            let a = json!({"mod": s.mod_id, "job": id, "replaces": if n == 0 { Value::Null } else { json!(n) }});
            s.run_op("job_set", "job_set", a);
        }
        if cur == 0 {
            if let Some(g) = custom["game_id"].as_u64() {
                ui.add_space(4.0);
                wheel_spot(s, ui, &id, g);
            }
        }
        ui.add_space(4.0);
        let a = json!({"mod": s.mod_id, "job": id});
        if ui.button("Delete job").on_hover_text(format!("The original job comes back. Undo brings this one back.\n{}", crate::gui::cli("job_delete", &a))).clicked() {
            s.run_op("job_delete", "job_delete", a);
        }
    } else {
        ui.label(RichText::new(slot_name(s, s.lb.board)).strong().size(14.0));
        if ui.button("Make a new job from this").clicked() {
            s.lb.new = Some(NewJob { name: String::new(), about: String::new(), from: s.lb.board.to_string(), slot: 0 });
        }
    }
    ui.add_space(4.0);
    ui.label(RichText::new("Click a license to edit it, or an empty cell to add one. Drag to move or swap.").small().color(crate::theme::TEXT_FAINT));
}

/// The two lines the job wheel shows. Empty keeps the description of the job it started from.
fn about_edit(ui: &mut egui::Ui, t: &mut String) -> egui::Response {
    ui.label(RichText::new("Description on the job wheel").small().color(MUTED));
    ui.add(egui::TextEdit::multiline(t).hint_text("Same as the job it starts from").char_limit(2 * crate::jobs::ABOUT_LINE + 1).desired_rows(3).desired_width(f32::INFINITY))
}

/// An empty cell: every license, the ones not on this board first.
fn add_card(s: &mut Studio, ui: &mut egui::Ui, x: usize, y: usize) {
    ui.label(RichText::new("Add a license").strong().size(14.0));
    ui.label(RichText::new(format!("cell {x}, {y}")).small().color(crate::theme::TEXT_FAINT));
    ui.add(egui::TextEdit::singleline(&mut s.lb.add).hint_text("Search licenses").desired_width(f32::INFINITY));
    let q = s.lb.add.trim().to_lowercase();
    let on: std::collections::HashSet<u64> = s.lb.show.as_ref().and_then(|v| v["cells"].as_array()).into_iter().flatten().filter_map(|c| c["license"].as_u64()).collect();
    let mut rows: Vec<(u64, String)> = s.all.get("licenses").and_then(|v| v["rows"].as_array()).into_iter().flatten().filter_map(|r| Some((r["rec"].as_u64()?, r["name"].as_str()?.to_string()))).filter(|r| !r.1.trim().is_empty() && (q.is_empty() || r.1.to_lowercase().contains(&q))).collect();
    rows.sort_by_key(|r| on.contains(&r.0));
    let mut pick = None;
    egui::ScrollArea::vertical().id_salt("addlic").max_height((ui.available_height() * 0.6).max(120.0)).auto_shrink([false, true]).show_rows(ui, 18.0, rows.len(), |ui, range| {
        for (id, name) in &rows[range] {
            if crate::gui_deck::row(ui, false, name, if on.contains(id) { "on board" } else { "" }).clicked() {
                pick = Some(*id);
            }
        }
    });
    if let Some(id) = pick {
        let a = with_board(s, json!({"mod": s.mod_id, "set": [{"x": x, "y": y, "license": id}]}));
        s.run_op("board_edit", "board_edit", a);
    }
}

/// The jobs, for the list beside the tools: the game's 12 slots, then jobs kept for later.
pub fn outline(s: &mut Studio, ui: &mut egui::Ui, q: &str) {
    if s.lb.jobs_of != s.mod_id {
        s.lb.jobs_of = s.mod_id.clone();
        let a = json!({"mod": s.mod_id});
        s.run_op("jobs_list", "jobs_list", a);
    }
    if ui.add(egui::Button::new("+ New job").min_size(Vec2::new(ui.available_width(), 18.0))).clicked() {
        let n = s.lb.board.clamp(1, 12);
        if s.surface != crate::gui::Surface::Board {
            open_board(s, n, None);
        }
        s.lb.sel = None;
        s.lb.new = Some(NewJob { name: String::new(), about: String::new(), from: n.to_string(), slot: 0 });
    }
    let here = s.surface == crate::gui::Surface::Board;
    for (i, j) in crate::board::JOBS.iter().enumerate() {
        let name = slot_name(s, i + 1);
        if !q.is_empty() && !j.to_lowercase().contains(q) && !name.to_lowercase().contains(q) {
            continue;
        }
        let custom = !s.lb.jobs["slots"][i]["job"].is_null();
        let r = crate::gui_deck::row(ui, here && s.lb.job.is_none() && s.lb.board == i + 1, &name, if custom { "yours" } else { "" });
        let r = if custom { r.on_hover_text(format!("Replaces {j}")) } else { r };
        if r.clicked() {
            open_board(s, i + 1, None);
        }
    }
    let later: Vec<(String, String)> = kept(s).filter(|j| j["replaces"].is_null()).map(|j| (j["job"].as_str().unwrap_or("").to_string(), j["name"].as_str().unwrap_or("").to_string())).collect();
    if !later.is_empty() {
        crate::theme::section(ui, "Added jobs");
        for (id, name) in later {
            if !q.is_empty() && !name.to_lowercase().contains(q) {
                continue;
            }
            if crate::gui_deck::row(ui, here && s.lb.job.as_deref() == Some(id.as_str()), &name, "").clicked() {
                let n = s.lb.board.max(1);
                open_board(s, n, Some(id));
            }
        }
    }
}

/// The mod changed under the board (undo, redo, an action): read the jobs and the board again.
pub fn reset(s: &mut Studio) {
    s.lb.jobs_of.clear();
    s.lb.loaded.0 = 0;
}

/// The open job is no longer in the mod (an undo took it away): show the slot's board instead.
pub fn job_gone(s: &mut Studio) -> bool {
    let gone = s.lb.job.take().is_some();
    if gone {
        load(s);
    }
    gone
}
