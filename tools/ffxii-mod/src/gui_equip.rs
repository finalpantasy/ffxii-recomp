// Mod Studio's Equipment tab: pick a save and a goal, add needs (immunities, element resists and
// boosts), preview what the optimizer would equip, then apply. Every action is the equip_optimize
// op, so the CLI and MCP do the same; applying backs the save up first.
use crate::gui::{card, gold_button, heading, Studio};
use eframe::egui::{self, Color32, RichText};
use serde_json::{json, Value};

const MUTED: Color32 = crate::theme::TEXT_DIM;
const GOLD_LIGHT: Color32 = crate::theme::TEXT;
const GOOD: Color32 = crate::theme::OK_INK;
const BAD: Color32 = crate::theme::ERR_INK;

#[derive(Default)]
pub struct EquipUi {
    goal: usize,
    chars: Vec<bool>,
    foe_defense: f32,
    immune: Vec<bool>,
    resist: [bool; 8],
    boost: [bool; 8],
    result: Option<Value>,
    seen: String,
}

pub fn on_start(s: &mut Studio) {
    crate::gui_save::on_start(s);
    if s.eq.foe_defense == 0.0 {
        s.eq.foe_defense = 10.0;
        s.eq.immune = vec![false; crate::equip::AILMENTS.len()];
    }
}

fn args(s: &Studio, write: bool) -> Value {
    let e = &s.eq;
    let mut a = json!({"save": s.gam.path, "goal": crate::equip::GOALS[e.goal].0, "foe_defense": e.foe_defense, "write": write});
    let chars: Vec<usize> = e.chars.iter().enumerate().filter(|x| *x.1).map(|x| x.0).collect();
    if !chars.is_empty() {
        a["characters"] = json!(chars);
    }
    let immune: Vec<&str> = crate::equip::AILMENTS.iter().zip(&e.immune).filter(|x| *x.1).map(|x| crate::equip::STATUS[*x.0]).collect();
    let el = |m: &[bool; 8]| -> Vec<&str> { crate::equip::ELEMENTS.iter().zip(m).filter(|x| *x.1).map(|x| *x.0).collect() };
    a["needs"] = json!({"immune": immune, "resist": el(&e.resist), "boost": el(&e.boost)});
    a
}

fn preview(s: &mut Studio) {
    let a = args(s, false);
    s.run_op("save_eq_preview", "equip_optimize", a);
}

pub fn finish(s: &mut Studio, tag: &str, v: Value) {
    if s.eq.chars.is_empty() {
        let mut c = vec![false; 6];
        for x in v["characters"].as_array().cloned().unwrap_or_default() {
            if let Some(i) = x["character"].as_u64().filter(|&i| i < 6) {
                c[i as usize] = true;
            }
        }
        s.eq.chars = c;
    }
    if tag == "save_eq_apply" {
        let backup = v["backup"].as_str().unwrap_or("").rsplit(['/', '\\']).next().unwrap_or("").to_string();
        let n = v["characters"].as_array().map(|c| c.iter().filter(|x| x["changed"].as_bool() == Some(true)).count()).unwrap_or(0);
        s.set_status(format!("Equipped {n} character(s). Backup: {backup}"), false);
        s.eq.result = None;
        preview(s);
        return;
    }
    s.eq.result = Some(v);
    s.set_status("Preview ready. Nothing is written until you press Apply.", false);
}


fn list(v: &Value) -> String {
    let s: Vec<&str> = v.as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if s.is_empty() { "-".into() } else { s.join(", ") }
}

pub fn equip_tab(s: &mut Studio, ui: &mut egui::Ui) {
    heading(ui, "Equipment", "Pick a goal and the optimizer equips each character from the save's inventory and their licenses, using the game's own damage formulas. The save is backed up before it is written.");
    crate::gui_save::save_picker(s, ui);
    let Some(show) = s.gam.show.clone() else {
        ui.add_space(8.0);
        ui.label(RichText::new("Pick a save to start. Close the game first, or load the save again after writing.").color(MUTED));
        return;
    };
    if s.eq.seen != s.gam.path {
        s.eq.seen = s.gam.path.clone();
        s.eq.chars.clear();
        s.eq.result = None;
        preview(s);
    }
    ui.add_space(6.0);
    let mut changed = false;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(450.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Goal").size(14.0).color(GOLD_LIGHT));
            ui.horizontal_wrapped(|ui| {
                for (i, (k, d)) in crate::equip::GOALS.iter().enumerate() {
                    let t = if *k == "hp" { "HP".to_string() } else { let mut t = k.to_string(); t[..1].make_ascii_uppercase(); t };
                    changed |= ui.radio_value(&mut s.eq.goal, i, RichText::new(t)).on_hover_text(*d).changed();
                }
            });
            ui.label(RichText::new(crate::equip::GOALS[s.eq.goal].1).color(MUTED).small());
            ui.add_space(6.0);
            ui.label(RichText::new("Characters").size(14.0).color(GOLD_LIGHT));
            ui.horizontal_wrapped(|ui| {
                let chars = show["characters"].as_array().cloned().unwrap_or_default();
                for (i, c) in chars.iter().enumerate().take(6) {
                    if s.eq.chars.len() <= i {
                        break;
                    }
                    changed |= ui.checkbox(&mut s.eq.chars[i], c["name"].as_str().unwrap_or("")).changed();
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Foe Defense").color(MUTED));
                changed |= ui.add(egui::Slider::new(&mut s.eq.foe_defense, 0.0..=80.0).integer()).drag_stopped();
            });
        });
        ui.add_space(8.0);
        card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Needs (met first, then the goal)").size(14.0).color(GOLD_LIGHT));
            ui.label(RichText::new("Immune to").color(MUTED));
            ui.horizontal_wrapped(|ui| {
                for (k, &b) in crate::equip::AILMENTS.iter().enumerate() {
                    if let Some(x) = s.eq.immune.get_mut(k) {
                        changed |= ui.checkbox(x, crate::equip::STATUS[b]).changed();
                    }
                }
            });
            for (label, m) in [("Resist (absorb, immune or halve)", &mut s.eq.resist), ("Boost (element potency)", &mut s.eq.boost)] {
                ui.label(RichText::new(label).color(MUTED));
                ui.horizontal_wrapped(|ui| {
                    for (k, e) in crate::equip::ELEMENTS.iter().enumerate() {
                        let mut t = e.to_string();
                        t[..1].make_ascii_uppercase();
                        changed |= ui.checkbox(&mut m[k], t).changed();
                    }
                });
            }
        });
        });
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0), egui::Layout::top_down(egui::Align::Min), |ui| results(s, ui));
    });
    if changed {
        preview(s);
    }
}

fn results(s: &mut Studio, ui: &mut egui::Ui) {
    let Some(r) = s.eq.result.clone() else {
        ui.spinner();
        return;
    };
    let chars = r["characters"].as_array().cloned().unwrap_or_default();
    let any = chars.iter().any(|c| c["changed"].as_bool() == Some(true));
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(any, egui::Button::new(RichText::new("Apply to save").strong()).fill(crate::theme::ACCENT)).clicked() {
            let a = args(s, true);
            s.run_op("save_eq_apply", "equip_optimize", a);
        }
        let _ = gold_button;
        ui.label(RichText::new(if any { "Writes every changed character. Backs the save up first." } else { "Already the best gear for this goal." }).color(MUTED));
    });
    ui.add_space(4.0);
    let mut order: Vec<&Value> = chars.iter().collect();
    order.sort_by_key(|c| c["changed"].as_bool() != Some(true));
    for c in order {
        card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let changed = c["changed"].as_bool() == Some(true);
            ui.horizontal(|ui| {
                ui.label(RichText::new(c["name"].as_str().unwrap_or("")).size(14.0).color(GOLD_LIGHT));
                ui.label(RichText::new(format!("Lv {}", c["level"])).color(MUTED));
                if c["needs_total"].as_u64().unwrap_or(0) > 0 {
                    let (m, t) = (c["needs_met"].as_u64().unwrap_or(0), c["needs_total"].as_u64().unwrap_or(0));
                    ui.label(RichText::new(format!("needs {m}/{t}")).color(if m == t { GOOD } else { BAD }));
                }
                if !changed {
                    ui.label(RichText::new("already best").color(MUTED));
                }
            });
            let (b, a) = (&c["before"], &c["after"]);
            if changed {
                egui::Grid::new(("eqg", c["character"].as_u64())).num_columns(4).spacing([12.0, 3.0]).show(ui, |ui| {
                    for k in crate::equip::SLOTS {
                        let (o, n) = (c["current"][k]["name"].as_str().unwrap_or(""), c["new"][k]["name"].as_str().unwrap_or(""));
                        if o == n {
                            continue;
                        }
                        let mut t = k.to_string();
                        t[..1].make_ascii_uppercase();
                        ui.label(RichText::new(t).color(MUTED));
                        ui.label(if o.is_empty() { "-" } else { o });
                        ui.label(RichText::new("->").color(MUTED));
                        ui.label(RichText::new(if n.is_empty() { "-" } else { n }).color(GOOD));
                        ui.end_row();
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (n, k) in [("Damage", "damage"), ("Attack", "attack"), ("Defense", "defense"), ("Magick Resist", "magick_resist"), ("Evade", "evade"), ("HP", "hp"), ("MP", "mp"), ("Strength", "strength"), ("Magick", "magick"), ("Vitality", "vitality"), ("Speed", "speed")] {
                        let (x, y) = (b[k].as_i64().unwrap_or(0), a[k].as_i64().unwrap_or(0));
                        if x != y {
                            ui.label(RichText::new(format!("{n} {x} -> {y}")).color(if y > x { GOOD } else { BAD }));
                            ui.add_space(8.0);
                        }
                    }
                });
            } else {
                let gear: Vec<&str> = crate::equip::SLOTS.iter().filter_map(|k| c["current"][*k]["name"].as_str()).filter(|n| !n.is_empty()).collect();
                ui.label(RichText::new(gear.join(" · ")).color(MUTED));
            }
            let eff = format!("Damage {}   Immune: {}   Auto: {}   Resists: {}", a["damage"], list(&a["immune"]), list(&a["auto"]), list(&a["resists"]));
            ui.label(RichText::new(eff).color(MUTED).small());
        });
        ui.add_space(6.0);
    }
}
