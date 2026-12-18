// Data grids: every data table as a dense sortable, filterable, multi-select spreadsheet over the merged view
// (game plus visible layers), with column formulas, compare columns, and the inspector that shows each field's
// vanilla value, merged value and which layers set it. Edits are `formula` ops (operation patches in the mod).
use crate::gui::{cli, Studio, Surface};
use crate::theme as th;
use eframe::egui::{self, Color32, RichText, Sense, Stroke, Vec2};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Grid {
    pub key: String,
    pub sel: BTreeSet<usize>,
    pub anchor: Option<usize>,
    pub sort: Option<(usize, bool)>, // column (0 id, 1 name, 2.. table columns), descending
    pub filter: String,
    pub only_changed: bool,
    pub formula: String,
    pub formula_focus: bool,
    pub select_all: bool,
    pub scroll_to: Option<usize>,
    pub import_open: bool,
    pub import_path: String,
    pub edits: BTreeMap<String, String>,
    pub edits_for: Vec<usize>,
    pub item_for: Option<usize>,
    pub find_col: String,
    pub find_where: String,
    pub find_with: String,
    pub find_hits: Option<Vec<(String, Value)>>,
}

impl Grid {
    pub fn rows<'a>(&self, s: &'a Studio) -> Vec<&'a Value> {
        s.all.get(&self.key).and_then(|v| v["rows"].as_array()).map(|a| a.iter().collect()).unwrap_or_default()
    }
    pub fn cols(&self, s: &Studio) -> Vec<String> {
        s.all.get(&self.key).and_then(|v| v["columns"].as_array()).map(|a| a.iter().filter_map(|c| c["name"].as_str().map(str::to_string)).collect()).unwrap_or_default()
    }
    pub fn selected_rows(&self, s: &Studio) -> Vec<Value> {
        self.rows(s).into_iter().filter(|r| self.sel.contains(&(r["rec"].as_u64().unwrap_or(0) as usize))).cloned().collect()
    }
}

fn rec(r: &Value) -> usize {
    r["rec"].as_u64().unwrap_or(0) as usize
}

fn changed(r: &Value) -> bool {
    r["cells"].as_array().map(|c| c.iter().any(|c| c["value"] != c["vanilla"] || c["by"].as_array().map(|b| !b.is_empty()).unwrap_or(false))).unwrap_or(false)
}

/// The filter language, the same as a formula's `where`: terms joined by `and`, each `field op value`
/// (>= <= != = > < ~) on id, name or a column (merged value), or plain text matched against name and id.
pub fn row_matches(filter: &str, key: &str, cols: &[String], r: &Value) -> bool {
    let f = filter.trim();
    if f.is_empty() {
        return true;
    }
    let lower = f.to_lowercase();
    lower.split(" and ").all(|term| {
        let term = term.trim();
        if term == "changed" {
            return changed(r);
        }
        for op in [">=", "<=", "!=", "=", ">", "<", "~"] {
            if let Some((a, b)) = term.split_once(op) {
                let (a, b) = (a.trim(), b.trim().trim_matches(['"', '\'']));
                let text = match a {
                    "kind" | "table" => Some(key.to_string()),
                    "name" => Some(r["name"].as_str().unwrap_or("").to_lowercase()),
                    "id" => Some(r["id"].as_str().unwrap_or("").to_lowercase()),
                    _ => None,
                };
                if let Some(t) = text {
                    return match op {
                        "~" => t.contains(b),
                        "=" => t == b,
                        "!=" => t != b,
                        _ => false,
                    };
                }
                if let Some(i) = cols.iter().position(|c| c == a) {
                    let v = r["cells"][i]["value"].as_f64().unwrap_or(0.0);
                    let Ok(w) = b.parse::<f64>() else { return false };
                    return match op {
                        ">=" => v >= w,
                        "<=" => v <= w,
                        "!=" => v != w,
                        "=" => v == w,
                        ">" => v > w,
                        "<" => v < w,
                        _ => false,
                    };
                }
            }
        }
        r["name"].as_str().unwrap_or("").to_lowercase().contains(term) || r["id"].as_str().unwrap_or("").to_lowercase().contains(term)
    })
}

/// Rows in display order: filtered, then sorted.
fn view(s: &Studio) -> Vec<Value> {
    let g = &s.grid;
    let cols = g.cols(s);
    let mut v: Vec<Value> = g.rows(s).into_iter().filter(|r| (!g.only_changed || changed(r)) && row_matches(&g.filter, &g.key, &cols, r)).cloned().collect();
    if let Some((c, desc)) = g.sort {
        v.sort_by(|a, b| {
            let o = match c {
                0 => a["id"].as_str().cmp(&b["id"].as_str()),
                1 => a["name"].as_str().cmp(&b["name"].as_str()),
                k => a["cells"][k - 2]["value"].as_i64().cmp(&b["cells"][k - 2]["value"].as_i64()),
            };
            if desc {
                o.reverse()
            } else {
                o
            }
        });
    }
    v
}

pub fn surface(s: &mut Studio, ui: &mut egui::Ui) {
    let key = s.grid.key.clone();
    let Ok(t) = crate::layers::table(&key) else {
        ui.label("Unknown table.");
        return;
    };
    if !s.all.contains_key(&key) {
        if !s.busy_with("tables_all") {
            s.run_op("table", "table", s.vis_args(json!({"table": key})));
        }
        ui.spinner();
        return;
    }
    let rows = view(s);
    let cols = s.grid.cols(s);
    let total = s.grid.rows(s).len();
    let nchanged = s.grid.rows(s).iter().filter(|r| changed(r)).count();

    // Header: title, counts, filter.
    ui.horizontal(|ui| {
        ui.label(RichText::new(t.1).strong().size(14.0).color(th::TEXT));
        th::chip(ui, &format!("SECTION {}", t.2), th::CARD_BG, th::TEXT_DIM);
        ui.label(RichText::new(format!("{} of {total} rows · {nchanged} changed · {} selected", rows.len(), s.grid.sel.len())).color(th::TEXT_FAINT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.toggle_value(&mut s.grid.only_changed, "Changed only").on_hover_text("Show only rows a mod changes");
            ui.toggle_value(&mut s.compare, "Compare").on_hover_text("Vanilla next to merged (C)");
            ui.add(egui::TextEdit::singleline(&mut s.grid.filter).hint_text("Filter: text, or attack > 40 and price < 500").desired_width(260.0));
            { let r = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover()).0; th::icon(ui.painter(), r, th::Icon::Search, th::TEXT_FAINT); }
        });
    });
    // Formula bar.
    let scope_recs: Vec<usize> = if !s.grid.sel.is_empty() {
        s.grid.sel.iter().copied().collect()
    } else if !s.grid.filter.trim().is_empty() || s.grid.only_changed {
        rows.iter().map(rec).collect()
    } else {
        vec![]
    };
    let scope = if !s.grid.sel.is_empty() {
        format!("Apply to {} selected", s.grid.sel.len())
    } else if !scope_recs.is_empty() {
        format!("Apply to {} shown", scope_recs.len())
    } else {
        "Apply to all".to_string()
    };
    egui::Frame::new().fill(th::FIELD_BG).stroke(Stroke::new(1.0, if s.grid.formula_focus { th::ACCENT } else { th::LINE_SOFT })).corner_radius(5).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("fx").monospace().strong().color(th::ACCENT));
            let hint = format!("{} *= 1.5 where {} > 40   (ops = += -= *= =?, where: column, name ~ text, id)", cols.first().map(String::as_str).unwrap_or("price"), cols.get(1).map(String::as_str).unwrap_or("price"));
            let r = ui.add(egui::TextEdit::singleline(&mut s.grid.formula).hint_text(hint).font(egui::TextStyle::Monospace).frame(egui::Frame::NONE).desired_width((ui.available_width() - 130.0).max(120.0)));
            if s.grid.formula_focus {
                r.request_focus();
                s.grid.formula_focus = false;
            }
            let mut a = json!({"mod": s.mod_id, "table": key, "expr": s.grid.formula.trim()});
            if !scope_recs.is_empty() {
                a["recs"] = json!(scope_recs);
            }
            let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (th::primary(ui, &scope).on_hover_text(cli("formula", &a)).clicked() || go) && !s.grid.formula.trim().is_empty() {
                s.run_op("formula", "formula", a);
            }
        });
    });
    if s.grid.import_open {
        if s.grid.import_path.is_empty() {
            let root = std::path::PathBuf::from(&s.mods_root);
            let base = root.parent().map(|p| p.join("ffxii-mod-studio").join("exports")).unwrap_or_default();
            s.grid.import_path = base.join(format!("{key}.csv")).display().to_string();
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Import").color(th::TEXT_DIM));
            ui.add(egui::TextEdit::singleline(&mut s.grid.import_path).desired_width(ui.available_width() - 200.0));
            let a = json!({"mod": s.mod_id, "table": key, "path": s.grid.import_path});
            if th::primary(ui, "Import into mod").on_hover_text(cli("table_import", &a)).clicked() {
                s.run_op("import", "table_import", a);
                s.grid.import_open = false;
            }
        });
    }
    ui.add_space(3.0);

    // Columns: id, name, then each field (vanilla and merged when comparing), then the layers that set the row.
    let cmp = s.compare;
    let mut widths: Vec<(String, f32, GCol)> = vec![("ID".into(), 52.0, GCol::Id), ("Name".into(), 0.0, GCol::Name)];
    for (i, c) in cols.iter().enumerate() {
        if cmp {
            widths.push((format!("{c} (vanilla)"), 92.0, GCol::Van(i)));
        }
        widths.push((c.replace('_', " "), 92.0, GCol::Val(i)));
    }
    let used: f32 = widths.iter().map(|w| w.1).sum::<f32>() - widths[1].1;
    widths.push(("Set by".into(), (ui.available_width() - used - 196.0).clamp(74.0, 260.0), GCol::By));
    let fixed: f32 = widths.iter().map(|w| w.1).sum();
    let name_w = (ui.available_width() - fixed - 8.0).max(140.0);
    widths[1].1 = name_w;
    let row_h = 18.0;

    // Header row.
    let (hr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
    ui.painter().rect_filled(hr, 0.0, th::TOP_BG);
    let mut x = hr.left() + 6.0;
    for (name, w, k) in &widths {
        let r = egui::Rect::from_min_size(egui::pos2(x, hr.top()), Vec2::new(*w, 22.0));
        let resp = ui.interact(r, ui.scope_id().with(("hdr", name)), Sense::click());
        let sk = k.sort_key();
        let arrow = match (s.grid.sort, sk) {
            (Some((c, d)), Some(k2)) if c == k2 => {
                if d {
                    " v"
                } else {
                    " ^"
                }
            }
            _ => "",
        };
        let col = if resp.hovered() && sk.is_some() { th::TEXT } else { th::TEXT_DIM };
        let right = matches!(k, GCol::Van(_) | GCol::Val(_));
        let (px, align) = if right { (r.right() - 8.0, egui::Align2::RIGHT_CENTER) } else { (r.left(), egui::Align2::LEFT_CENTER) };
        ui.painter().text(egui::pos2(px, r.center().y), align, format!("{}{arrow}", name.to_uppercase()), egui::FontId::proportional(10.5), col);
        if let (true, Some(k2)) = (resp.clicked(), sk) {
            s.grid.sort = match s.grid.sort {
                Some((c, false)) if c == k2 => Some((k2, true)),
                Some((c, true)) if c == k2 => None,
                _ => Some((k2, false)),
            };
        }
        if let GCol::Val(i) | GCol::Van(i) = k {
            let help = crate::layers::table(&key).ok().and_then(|t| t.4.get(*i)).map(|c| format!("{} ({} at 0x{:X}); click to sort", c.help, c.ty, c.off)).unwrap_or_default();
            resp.on_hover_text(help);
        }
        x += w;
    }

    if s.grid.select_all {
        s.grid.sel = rows.iter().map(rec).collect();
        s.grid.select_all = false;
    }
    let mut scroll = egui::ScrollArea::vertical().id_salt(("grid", key.clone())).auto_shrink([false; 2]);
    if let Some(target) = s.grid.scroll_to.take() {
        if let Some(i) = rows.iter().position(|r| rec(r) == target) {
            scroll = scroll.vertical_scroll_offset((i as f32 * row_h - 120.0).max(0.0));
        }
    }
    let mut click: Option<(usize, usize, egui::Modifiers)> = None;
    scroll.show_rows(ui, row_h, rows.len(), |ui, range| {
        for i in range {
            let r = &rows[i];
            let rc = rec(r);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
            let p = ui.painter();
            let sel = s.grid.sel.contains(&rc);
            let bg = if sel {
                th::CARD_SEL
            } else if resp.hovered() {
                th::CARD_HOVER
            } else if i % 2 == 1 {
                Color32::from_rgb(25, 27, 32)
            } else {
                th::BG
            };
            p.rect_filled(rect, 0.0, bg);
            if sel {
                p.rect_filled(egui::Rect::from_min_size(rect.min, Vec2::new(2.0, row_h)), 0.0, th::ACCENT);
            }
            let mut x = rect.left() + 6.0;
            let mut hover_tip = None;
            let pointer = resp.hover_pos();
            for (_, w, k) in &widths {
                let cell = egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(*w, row_h));
                let cy = cell.center().y;
                let font = egui::FontId::proportional(12.5);
                let mono = egui::FontId::monospace(12.0);
                match *k {
                    GCol::Id => {
                        p.text(egui::pos2(cell.left(), cy), egui::Align2::LEFT_CENTER, r["id"].as_str().unwrap_or(""), mono, th::TEXT_FAINT);
                    }
                    GCol::Name => {
                        p.with_clip_rect(cell.shrink2(Vec2::new(0.0, 0.0))).text(egui::pos2(cell.left(), cy), egui::Align2::LEFT_CENTER, r["name"].as_str().unwrap_or(""), font, th::TEXT);
                    }
                    GCol::By => {
                        let mut mods: Vec<String> = vec![];
                        for c in r["cells"].as_array().cloned().unwrap_or_default() {
                            for b in c["by"].as_array().cloned().unwrap_or_default() {
                                let m = b["mod"].as_str().unwrap_or("").to_string();
                                if !mods.contains(&m) {
                                    mods.push(m);
                                }
                            }
                        }
                        let mut job = egui::text::LayoutJob::simple_singleline(mods.join(", "), egui::FontId::proportional(11.0), th::TEXT_FAINT);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(cell.width() - 8.0);
                        let g = ui.fonts_mut(|f| f.layout_job(job));
                        let y = cy - g.size().y / 2.0;
                        ui.painter().galley(egui::pos2(cell.left() + 4.0, y), g, th::TEXT_FAINT);
                    }
                    GCol::Van(idx) => {
                        let c = &r["cells"][idx];
                        p.text(egui::pos2(cell.right() - 8.0, cy), egui::Align2::RIGHT_CENTER, c["vanilla"].to_string(), mono, th::TEXT_FAINT);
                    }
                    GCol::Val(k) => {
                        let c = &r["cells"][k];
                        let (v, van) = (c["value"].as_i64().unwrap_or(0), c["vanilla"].as_i64().unwrap_or(0));
                        let by = c["by"].as_array().cloned().unwrap_or_default();
                        let over = c["over"].as_array().cloned().unwrap_or_default();
                        let col = if !over.is_empty() {
                            th::WARN_INK
                        } else if v != van {
                            th::ACCENT
                        } else {
                            th::TEXT_DIM
                        };
                        p.text(egui::pos2(cell.right() - 8.0, cy), egui::Align2::RIGHT_CENTER, v.to_string(), mono, col);
                        if !by.is_empty() {
                            p.circle_filled(egui::pos2(cell.right() - 3.0, cell.top() + 5.0), 2.2, if !over.is_empty() { th::WARN_INK } else { th::ACCENT });
                        }
                        if pointer.map(|q| cell.contains(q)).unwrap_or(false) {
                            let mut t = format!("{}: vanilla {van}, merged {v}", cols[k]);
                            for b in &by {
                                t += &format!("\n  {}  {}", b["mod"].as_str().unwrap_or(""), b["op"].as_str().unwrap_or(""));
                            }
                            for b in &over {
                                t += &format!("\n  {}  {}  (overridden: conflict)", b["mod"].as_str().unwrap_or(""), b["op"].as_str().unwrap_or(""));
                            }
                            hover_tip = Some(t);
                        }
                    }
                }
                x += w;
            }
            let resp = match hover_tip {
                Some(t) => resp.on_hover_text(t),
                None => resp,
            };
            if resp.clicked() {
                click = Some((i, rc, ui.input(|i| i.modifiers)));
            }
        }
    });
    if let Some((i, rc, m)) = click {
        if m.shift {
            let a = s.grid.anchor.and_then(|a| rows.iter().position(|r| rec(r) == a)).unwrap_or(i);
            let (lo, hi) = (a.min(i), a.max(i));
            if !m.command {
                s.grid.sel.clear();
            }
            for r in &rows[lo..=hi] {
                s.grid.sel.insert(rec(r));
            }
        } else if m.command {
            if !s.grid.sel.insert(rc) {
                s.grid.sel.remove(&rc);
            }
            s.grid.anchor = Some(rc);
        } else {
            s.grid.sel.clear();
            s.grid.sel.insert(rc);
            s.grid.anchor = Some(rc);
        }
    }
}


// ---------------- Inspector (right panel): the selection's fields, plus the layer stack below.

pub fn inspector(s: &mut Studio, ui: &mut egui::Ui) {
    egui::Panel::bottom("layers_panel").resizable(true).default_size(250.0).min_size(120.0).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 6))).show(ui, |ui| crate::gui_deck::layer_stack(s, ui));
    egui::ScrollArea::vertical().id_salt("inspector").auto_shrink([false; 2]).show(ui, |ui| match s.surface.clone() {
        Surface::Table(k) => table_inspector(s, ui, &k),
        other => context_inspector(s, ui, &other),
    });
}

fn table_inspector(s: &mut Studio, ui: &mut egui::Ui, key: &str) {
    let Ok(t) = crate::layers::table(key) else { return };
    let rows = s.grid.selected_rows(s);
    let cols = s.grid.cols(s);
    th::section(ui, "Inspector");
    if rows.is_empty() {
        ui.label(RichText::new(t.1).strong().size(14.0));
        ui.label(RichText::new(format!("Battle pack section {}. Select rows in the grid (Shift and Ctrl for many, Ctrl+A for all shown) to see and edit their fields.", t.2)).color(th::TEXT_DIM));
        ui.add_space(4.0);
        th::section(ui, "Columns");
        for c in t.4 {
            ui.horizontal(|ui| {
                ui.label(RichText::new(c.name.replace('_', " ")).color(th::TEXT));
                ui.label(RichText::new(format!("{} · 0x{:X} · {}", c.ty, c.off, c.help)).color(th::TEXT_FAINT).small());
            });
        }
        return;
    }
    let recs: Vec<usize> = rows.iter().map(rec).collect();
    if s.grid.edits_for != recs {
        s.grid.edits_for = recs.clone();
        s.grid.edits.clear();
    }
    if rows.len() == 1 {
        let r = &rows[0];
        ui.label(RichText::new(r["name"].as_str().unwrap_or("")).strong().size(15.0));
        ui.horizontal(|ui| {
            th::chip(ui, &t.1.to_uppercase(), th::CARD_SEL, th::ACCENT);
            ui.label(RichText::new(format!("id {} · record {}", r["id"].as_str().unwrap_or(""), recs[0])).color(th::TEXT_FAINT).small());
        });
    } else {
        egui::Frame::new().fill(Color32::from_rgb(30, 42, 64)).stroke(Stroke::new(1.0, th::ACCENT)).corner_radius(5).inner_margin(6).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(format!("MULTI-SELECTION ({} ROWS)", rows.len())).strong().size(11.0).color(th::ACCENT));
            let names: Vec<&str> = rows.iter().take(6).filter_map(|r| r["name"].as_str()).collect();
            ui.label(RichText::new(format!("{}{}", names.join(", "), if rows.len() > 6 { ", …" } else { "" })).color(th::TEXT_DIM).small());
            ui.label(RichText::new("An edit applies to every selected row: a value sets it, an operation (*=1.5, +=5) changes each.").color(th::TEXT_FAINT).small());
        });
    }
    ui.add_space(4.0);
    for (i, c) in t.4.iter().enumerate() {
        let name = cols.get(i).cloned().unwrap_or_else(|| c.name.to_string());
        let vals: Vec<i64> = rows.iter().map(|r| r["cells"][i]["value"].as_i64().unwrap_or(0)).collect();
        let vans: Vec<i64> = rows.iter().map(|r| r["cells"][i]["vanilla"].as_i64().unwrap_or(0)).collect();
        let span = |v: &[i64]| -> String {
            let (lo, hi) = (v.iter().min().copied().unwrap_or(0), v.iter().max().copied().unwrap_or(0));
            if lo == hi {
                lo.to_string()
            } else {
                format!("{lo}-{hi} (mixed)")
            }
        };
        let mut lost: Vec<(String, String)> = vec![];
        let mut blame: Vec<(String, String)> = vec![];
        for r in &rows {
            for b in r["cells"][i]["over"].as_array().cloned().unwrap_or_default() {
                let e = (b["mod"].as_str().unwrap_or("").to_string(), b["op"].as_str().unwrap_or("").to_string());
                if !lost.contains(&e) {
                    lost.push(e);
                }
            }
            for b in r["cells"][i]["by"].as_array().cloned().unwrap_or_default() {
                let e = (b["mod"].as_str().unwrap_or("").to_string(), b["op"].as_str().unwrap_or("").to_string());
                if !blame.contains(&e) {
                    blame.push(e);
                }
            }
        }
        th::block(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(c.name.replace('_', " ")).strong().color(th::TEXT)).on_hover_text(format!("{} ({} at 0x{:X})", c.help, c.ty, c.off));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let differs = vals != vans;
                    ui.label(RichText::new(span(&vals)).monospace().color(if differs { th::ACCENT } else { th::TEXT }));
                });
            });
            egui::Grid::new(("insp", i)).num_columns(2).spacing([8.0, 2.0]).show(ui, |ui| {
                ui.label(RichText::new("Vanilla").small().color(th::TEXT_FAINT));
                ui.label(RichText::new(span(&vans)).monospace().small().color(th::TEXT_DIM));
                ui.end_row();
                ui.label(RichText::new("Set by").small().color(th::TEXT_FAINT));
                ui.horizontal_wrapped(|ui| {
                    if blame.is_empty() {
                        ui.label(RichText::new("game data").small().color(th::TEXT_FAINT));
                    }
                    for (m, op) in &blame {
                        th::chip(ui, &format!("{m}  {op}"), if *m == s.mod_id { th::CARD_SEL } else { th::FIELD_BG }, if *m == s.mod_id { th::ACCENT } else { th::TEXT_DIM });
                    }
                });
                ui.end_row();
                if !lost.is_empty() {
                    ui.label(RichText::new("Overridden").small().color(th::WARN_INK));
                    ui.horizontal_wrapped(|ui| {
                        for (m, op) in &lost {
                            crate::gui_deck::loser_chip(s, ui, m, op);
                        }
                    });
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                let e = s.grid.edits.entry(name.clone()).or_default();
                let r = ui.add(egui::TextEdit::singleline(e).hint_text("value, or *=1.5 / +=5").desired_width(ui.available_width() - 64.0));
                let txt = e.trim().to_string();
                let expr = if txt.starts_with(['*', '+', '-', '=']) { format!("{name} {txt}") } else { format!("{name} = {txt}") };
                let a = json!({"mod": s.mod_id, "table": key, "expr": expr, "recs": recs});
                let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Apply").on_hover_text(cli("formula", &a)).clicked() || go) && !txt.is_empty() {
                    s.run_op("grid_edit", "formula", a);
                    s.grid.edits.clear();
                }
            });
        });
        ui.add_space(3.0);
    }
    // Every field of a single item (item_show), as in the first Items tool.
    if rows.len() == 1 && !["licenses", "magicks", "technicks"].contains(&key) {
        let id = rows[0]["id"].as_str().unwrap_or("").to_string();
        if s.grid.item_for != Some(recs[0]) {
            s.grid.item_for = Some(recs[0]);
            s.item_sel = None;
            s.run_op("item", "item_show", json!({"item": format!("0x{id}")}));
        }
        let Some(sel) = s.item_sel.clone() else { return };
        ui.add_space(4.0);
        th::section(ui, "Other fields (game values)");
        let fields = sel["fields"].as_array().cloned().unwrap_or_default();
        egui::Grid::new("allfields").num_columns(2).spacing([8.0, 3.0]).striped(true).show(ui, |ui| {
            for (i, f) in fields.iter().enumerate() {
                if t.4.iter().any(|c| Some(c.name) == f["field"].as_str()) {
                    continue; // shown above with its merged value and layers
                }
                ui.label(RichText::new(f["field"].as_str().unwrap_or("").replace('_', " ")).color(th::TEXT_DIM)).on_hover_text(format!(
                    "{} {} at {}: {}",
                    f["for"].as_str().unwrap_or(""),
                    f["type"].as_str().unwrap_or(""),
                    f["offset"].as_str().unwrap_or(""),
                    f["confirmed"].as_str().unwrap_or("")
                ));
                if let Some(e) = s.item_edit.get_mut(i) {
                    ui.add(egui::TextEdit::singleline(&mut e.1).desired_width(110.0));
                }
                ui.end_row();
            }
        });
        let edits: Vec<String> = fields.iter().zip(&s.item_edit).filter(|(f, e)| f["value"].to_string() != e.1.trim()).map(|(_, e)| format!("{}={}", e.0, e.1.trim())).collect();
        let a = json!({"mod": s.mod_id, "item": format!("0x{id}"), "edits": edits});
        if ui.add_enabled(!edits.is_empty(), egui::Button::new("Save fields to mod")).on_hover_text(cli("item_set", &a)).clicked() {
            s.run_op("item_set", "item_set", a);
            s.grid.item_for = None;
        }
    }
}

fn context_inspector(s: &mut Studio, ui: &mut egui::Ui, sf: &Surface) {
    th::section(ui, "Inspector");
    match sf {
        Surface::Board => crate::gui_board::inspector(s, ui),
        Surface::Placement if !s.pl.map.is_empty() => crate::gui_place::inspector(s, ui),
        _ => {}
    }
    if matches!(sf, Surface::Board | Surface::Placement) {
        ui.add_space(8.0);
        th::section(ui, "About");
    }
    ui.label(RichText::new(sf.label()).strong().size(14.0));
    let (what, ops): (&str, &[&str]) = match sf {
        Surface::Shops => ("Each shop's stock lists. Removing or adding an item writes the stock list into the active mod.", &["shops_list", "shop_show", "shop_edit"]),
        Surface::Find => ("Find rows across every table with a where condition, then change the matched field everywhere at once (one formula per table, all undoable together).", &["formula"]),
        Surface::Randomizer => ("Shuffles chest contents from a seed into the active mod and runs the lock-out check.", &["randomize", "check"]),
        Surface::Gambits => ("A save's gambit sets per character. The save is backed up before every write, and History can undo it.", &["save_list", "save_show", "gambit_set", "gambit_auto"]),
        Surface::Equipment => ("Optimizes or sets each character's gear from inventory and licenses. Writes the save after a backup.", &["equip_options", "equip_optimize", "equip_set"]),
        Surface::Board => ("Jobs and their license boards. A new job is added beside the 12, or takes the place of one.", &["boards_list", "jobs_list", "job_new", "job_set", "board_show", "board_edit", "license_cost"]),
        Surface::Balancer => ("Foe HP and strength, EXP and LP as a runtime Luau script, plus shop prices as operation patches.", &["balance"]),
        Surface::Placement => ("Chests of one map on a top-down plot. Drag to move, click to edit contents.", &["chest_maps", "map_chests", "chest_place"]),
        Surface::Diff => ("Every field the visible layers change against vanilla, with each layer's operation, and the conflicts.", &["diff", "layers"]),
        Surface::Viewport => ("The running game through the dev port (FFXII_DEVPORT=7750). Use ffxii-dev to launch it hidden.", &["ffxii-dev shot", "ffxii-dev ping"]),
        Surface::Actions => ("Recorded steps and built-in presets. Playing one runs its ops on the active mod, undone in one step.", &["(any op)"]),
        Surface::Tools => ("The twenty modding tools. Each one is a set of ops, the same in the CLI, MCP and the JSON API; click an op to fill in its form.", &["(every tool op)"]),
        Surface::Table(_) => ("", &[]),
    };
    ui.label(RichText::new(what).color(th::TEXT_DIM));
    ui.add_space(4.0);
    egui::CollapsingHeader::new(RichText::new("Commands").small().color(th::TEXT_FAINT)).show(ui, |ui| {
        for o in ops {
            ui.label(RichText::new(if o.starts_with("ffxii-dev") { o.to_string() } else { format!("ffxii-mod call {o}") }).monospace().small().color(th::TEXT_FAINT));
        }
    });
    ui.add_space(4.0);
    th::section(ui, "Writes to");
    if !matches!(sf, Surface::Gambits | Surface::Equipment) {
        ui.horizontal(|ui| {
            th::chip(ui, "ACTIVE MOD", th::CARD_SEL, th::ACCENT);
            ui.label(RichText::new(&s.mod_id).strong());
        });
    } else if !s.gam.path.is_empty() {
        ui.horizontal(|ui| {
            th::chip(ui, "SAVE", th::WARN_BG, th::WARN_INK);
            ui.label(RichText::new(s.gam.path.rsplit(['/', '\\']).next().unwrap_or("")).strong());
        });
    }
}

// ---------------- Find and replace across all data.

pub fn find_surface(s: &mut Studio, ui: &mut egui::Ui) {
    crate::gui::heading(ui, "Find and replace", "across every data table, as operation patches in the active mod");
    let mut all_cols: Vec<String> = vec![];
    for t in crate::layers::TABLES {
        for c in t.4 {
            if !all_cols.iter().any(|x| x == c.name) {
                all_cols.push(c.name.to_string());
            }
        }
    }
    if s.grid.find_col.is_empty() {
        s.grid.find_col = "price".into();
    }
    th::block(ui, |ui| {
        egui::Grid::new("findgrid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(RichText::new("Field").color(th::TEXT_DIM));
            egui::ComboBox::from_id_salt("findcol").selected_text(&s.grid.find_col).show_ui(ui, |ui| {
                for c in &all_cols {
                    ui.selectable_value(&mut s.grid.find_col, c.clone(), c);
                }
            });
            ui.end_row();
            ui.label(RichText::new("Find where").color(th::TEXT_DIM));
            ui.add(egui::TextEdit::singleline(&mut s.grid.find_where).hint_text("price = 60   or   name ~ potion and price < 500   (blank: every row)").desired_width(460.0));
            ui.end_row();
            ui.label(RichText::new("Replace with").color(th::TEXT_DIM));
            ui.add(egui::TextEdit::singleline(&mut s.grid.find_with).hint_text("= 75   or   *= 1.2   or   += 10").desired_width(460.0));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui.button("Find").clicked() {
                let mut hits = vec![];
                for t in crate::layers::TABLES {
                    if !t.4.iter().any(|c| c.name == s.grid.find_col) {
                        continue;
                    }
                    let Some(v) = s.all.get(t.0) else { continue };
                    let cols: Vec<String> = t.4.iter().map(|c| c.name.to_string()).collect();
                    for r in v["rows"].as_array().cloned().unwrap_or_default() {
                        if row_matches(&s.grid.find_where, t.0, &cols, &r) {
                            hits.push((t.0.to_string(), r));
                        }
                    }
                }
                s.grid.find_hits = Some(hits);
            }
            let with = s.grid.find_with.trim().to_string();
            let w = if with.starts_with(['*', '+', '-', '=']) { with.clone() } else { format!("= {with}") };
            let wh = s.grid.find_where.trim();
            let expr = if wh.is_empty() { format!("{} {w}", s.grid.find_col) } else { format!("{} {w} where {wh}", s.grid.find_col) };
            let steps = replace_steps(&s.mod_id, &s.grid.find_col, &expr);
            let tip = steps.iter().map(|(o, a)| cli(o, a)).collect::<Vec<_>>().join("\n");
            if ui.add_enabled(!with.is_empty(), egui::Button::new(RichText::new("Replace all").color(th::ON_ACCENT).strong()).fill(th::ACCENT)).on_hover_text(tip).clicked() {
                s.run_steps("find_replace", steps, true);
            }
        });
    });
    if let Some(hits) = s.grid.find_hits.clone() {
        ui.add_space(4.0);
        th::section(ui, &format!("{} matches", hits.len()));
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            egui::Grid::new("findhits").num_columns(4).striped(true).spacing([14.0, 2.0]).show(ui, |ui| {
                for (k, r) in hits.iter().take(2000) {
                    let i = crate::layers::table(k).ok().and_then(|t| t.4.iter().position(|c| c.name == s.grid.find_col)).unwrap_or(0);
                    ui.label(RichText::new(k).color(th::TEXT_FAINT));
                    if ui.link(r["name"].as_str().unwrap_or("")).clicked() {
                        let rc = rec(r);
                        s.go(Surface::Table(k.clone()));
                        s.grid.sel = [rc].into();
                        s.grid.scroll_to = Some(rc);
                    }
                    ui.label(RichText::new(r["id"].as_str().unwrap_or("")).monospace().color(th::TEXT_FAINT));
                    ui.label(RichText::new(r["cells"][i]["value"].to_string()).monospace());
                    ui.end_row();
                }
            });
        });
    }
}

/// One formula op per table that has the field.
pub fn replace_steps(m: &str, col: &str, expr: &str) -> Vec<(String, Value)> {
    tables_with(col).into_iter().map(|k| ("formula".to_string(), json!({"mod": m, "table": k, "expr": expr}))).collect()
}

pub fn tables_with(col: &str) -> Vec<String> {
    crate::layers::TABLES.iter().filter(|t| t.4.iter().any(|c| c.name == col)).map(|t| t.0.to_string()).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum GCol {
    Id,
    Name,
    Van(usize),
    Val(usize),
    By,
}

impl GCol {
    fn sort_key(&self) -> Option<usize> {
        match self {
            GCol::Id => Some(0),
            GCol::Name => Some(1),
            GCol::Val(i) => Some(i + 2),
            _ => None,
        }
    }
}
