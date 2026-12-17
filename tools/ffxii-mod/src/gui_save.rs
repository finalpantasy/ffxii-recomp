// Mod Studio's Gambits tab: pick a save, edit any character's three gambit sets slot by slot, or let
// auto-setup build them from what the save has unlocked. Writes go through the gambit_set op, which backs the
// save up first.
use crate::gui::{card, gold_button, heading, Studio};
use eframe::egui::{self, Color32, RichText};
use serde_json::{json, Value};

const MUTED: Color32 = crate::theme::TEXT_DIM;
const GOLD_LIGHT: Color32 = crate::theme::TEXT;
const ICE: Color32 = crate::theme::ACCENT;

#[derive(Clone, PartialEq)]
struct SlotEdit {
    on: bool,
    cond: String, // hex id or ""
    action: String,
}

#[derive(Default)]
pub struct SaveUi {
    pub path: String,    pub typed: String,
    pub(crate) saves: Vec<Value>,
    pub show: Option<Value>,
    pub(crate) ch: usize,
    pub(crate) set: usize,
    opts: Vec<Option<Value>>,
    edit: Vec<Vec<Vec<SlotEdit>>>, // [char][set][slot]
    orig: Vec<Vec<Vec<SlotEdit>>>,
    names: std::collections::HashMap<String, String>,
    preset: usize,
    notes: Vec<String>,
    listed: bool,
}

fn slots_of(set: &Value) -> Vec<SlotEdit> {
    set.as_array()
        .map(|v| {
            v.iter()
                .map(|s| {
                    let c = s["condition"].as_str().unwrap_or("FFFF");
                    let a = s["action"].as_str().unwrap_or("FFFF");
                    SlotEdit {
                        on: s["on"].as_bool().unwrap_or(false),
                        cond: if c == "FFFF" { String::new() } else { c.to_string() },
                        action: if a == "FFFF" { String::new() } else { a.to_string() },
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn on_start(s: &mut Studio) {
    if !s.gam.listed {
        s.gam.listed = true;
        let mut a = json!({});
        if let Ok(d) = std::env::var("FFXII_MOD_SAVE_DIR") {
            a["dir"] = json!(d);
        }
        s.run_op("save_list", "save_list", a);
    }
    if !s.gam.path.is_empty() && s.gam.show.is_none() {
        load(s);
    }
}

pub fn load(s: &mut Studio) {
    let p = s.gam.path.clone();
    s.gam.show = None;
    s.gam.opts = vec![None; 6];
    s.run_op("save_show", "save_show", json!({"save": p}));
    for c in 0..6 {
        s.run_op(&format!("save_opts:{c}"), "gambit_options", json!({"save": p, "character": c}));
    }
}

pub fn finish(s: &mut Studio, tag: &str, v: Value) {
    let g = &mut s.gam;
    match tag {
        "save_list" => {
            g.saves = v.as_array().cloned().unwrap_or_default();
            if g.path.is_empty() {
                if let Some(p) = g.saves.iter().rev().find(|x| x.get("error").is_none()).and_then(|x| x["save"].as_str()) {
                    g.path = p.to_string();
                }
            }
            if s.gam.show.is_none() && !s.gam.path.is_empty() {
                load(s);
            }
        }
        "save_show" => {
            let chars = v["characters"].as_array().cloned().unwrap_or_default();
            g.edit = chars.iter().map(|c| c["sets"].as_array().map(|ss| ss.iter().map(slots_of).collect()).unwrap_or_default()).collect();
            g.orig = g.edit.clone();
            for c in &chars {
                for set in c["sets"].as_array().cloned().unwrap_or_default() {
                    for sl in set.as_array().cloned().unwrap_or_default() {
                        for (k, n) in [("condition", "condition_name"), ("action", "action_name")] {
                            if let (Some(id), Some(name)) = (sl[k].as_str(), sl[n].as_str()) {
                                g.names.insert(id.to_string(), name.to_string());
                            }
                        }
                    }
                }
            }
            if let Some(c) = chars.get(g.ch) {
                g.set = (c["active_set"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
            }
            g.show = Some(v);
            s.set_status("Save loaded.", false);
        }
        "save_auto" => {
            g.notes.clear();
            for c in v["characters"].as_array().cloned().unwrap_or_default() {
                let ci = c["character"].as_u64().unwrap_or(0) as usize;
                let si = (c["set"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
                for sl in c["slots"].as_array().cloned().unwrap_or_default() {
                    for (k, n) in [("condition", "condition_name"), ("action", "action_name")] {
                        if let (Some(id), Some(name)) = (sl[k].as_str(), sl[n].as_str()) {
                            g.names.insert(id.to_string(), name.to_string());
                        }
                    }
                }
                if let Some(e) = g.edit.get_mut(ci).and_then(|x| x.get_mut(si)) {
                    *e = slots_of(&c["slots"]);
                }
                let skipped = c["notes"].as_array().map(|n| n.len()).unwrap_or(0);
                if skipped > 0 {
                    g.notes.push(format!("{}: {skipped} rule(s) did not fit or are not unlocked yet", c["name"].as_str().unwrap_or("")));
                }
            }
            s.set_status("Auto-setup filled in. Review it, then press Save to write the save.", false);
        }
        t if t.starts_with("save_opts:") => {
            let c: usize = t[10..].parse().unwrap_or(0);
            for k in ["gambits", "actions"] {
                for x in v[k].as_array().cloned().unwrap_or_default() {
                    if let (Some(id), Some(n)) = (x["id"].as_str(), x["name"].as_str()) {
                        g.names.insert(id.to_string(), n.to_string());
                    }
                }
            }
            if c < g.opts.len() {
                g.opts[c] = Some(v);
            }
        }
        t if t.starts_with("save_write") => {
            let backup = v["backup"].as_str().unwrap_or("").to_string();
            let warn = v["warnings"].as_array().map(|w| w.len()).unwrap_or(0);
            s.set_status(
                format!("Saved. Backup: {}{}", backup.rsplit(['/', '\\']).next().unwrap_or(""), if warn > 0 { format!(" ({warn} warning(s))") } else { String::new() }),
                false,
            );
            if let Some(c) = v["character"].as_str().and_then(|n| crate::save::PARTY_NAMES.iter().position(|x| *x == n)) {
                let si = (v["set"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
                if let (Some(o), Some(e)) = (s.gam.orig.get_mut(c).and_then(|x| x.get_mut(si)), s.gam.edit.get(c).and_then(|x| x.get(si))) {
                    *o = e.clone();
                }
            }
        }
        _ => {}
    }
}

fn picker(ui: &mut egui::Ui, id: (usize, &str), value: &mut String, choices: &[(String, String)], names: &std::collections::HashMap<String, String>, width: f32) -> bool {
    let shown = if value.is_empty() { "(empty)".to_string() } else { names.get(value.as_str()).cloned().unwrap_or_else(|| value.clone()) };
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).selected_text(shown).width(width).height(420.0).show_ui(ui, |ui| {
        if ui.selectable_label(value.is_empty(), "(empty)").clicked() {
            value.clear();
            changed = true;
        }
        for (cid, name) in choices {
            if ui.selectable_label(value == cid, name).clicked() {
                *value = cid.clone();
                changed = true;
            }
        }
    });
    changed
}

pub fn gambits_tab(s: &mut Studio, ui: &mut egui::Ui) {
    heading(ui, "Gambits", "Edit a save's gambit sets, or let auto-setup build them from what each character has unlocked. The save is backed up before every write.");
    save_picker(s, ui);
    let Some(show) = s.gam.show.clone() else {
        ui.add_space(8.0);
        ui.label(RichText::new("Pick a save to start. Close the game first, or load the save again after writing.").color(MUTED));
        return;
    };
    let chars = show["characters"].as_array().cloned().unwrap_or_default();
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        for (i, c) in chars.iter().enumerate() {
            let dirty = s.gam.edit.get(i) != s.gam.orig.get(i);
            let txt = format!("{}  Lv {}{}", c["name"].as_str().unwrap_or(""), c["level"], if dirty { " •" } else { "" });
            if ui.selectable_label(s.gam.ch == i, RichText::new(txt).size(14.0)).clicked() {
                s.gam.ch = i;
                s.gam.set = (c["active_set"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
            }
        }
    });
    let ch = s.gam.ch;
    let Some(c) = chars.get(ch) else { return };
    let slots_unlocked = c["slots"].as_u64().unwrap_or(12) as usize;
    let active = (c["active_set"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
    ui.add_space(4.0);
    let opts = s.gam.opts.get(ch).cloned().flatten();
    let list = |k: &str| -> Vec<(String, String)> {
        opts.as_ref()
            .and_then(|o| o[k].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|x| (x["id"].as_str().unwrap_or("").to_string(), x["name"].as_str().unwrap_or("").to_string()))
            .collect()
    };
    let (gchoices, achoices) = (list("gambits"), list("actions"));
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(640.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(c["name"].as_str().unwrap_or("")).size(14.0).color(GOLD_LIGHT));
                ui.label(RichText::new(format!("level {}   ·   {} slots unlocked", c["level"], slots_unlocked)).color(MUTED));
            });
            ui.horizontal(|ui| {
                for k in 0..3 {
                    let t = format!("Set {}{}", ["I", "II", "III"][k], if k == active { " (active)" } else { "" });
                    ui.selectable_value(&mut s.gam.set, k, t);
                }
            });
            ui.add_space(6.0);
            let set = s.gam.set;
            let names = s.gam.names.clone();
            if let Some(slots) = s.gam.edit.get_mut(ch).and_then(|x| x.get_mut(set)) {
                egui::Grid::new("slots").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
                    for (i, sl) in slots.iter_mut().enumerate() {
                        let locked = i >= slots_unlocked;
                        ui.label(RichText::new(format!("{:>2}", i + 1)).color(if locked { MUTED } else { ICE }));
                        ui.checkbox(&mut sl.on, "");
                        picker(ui, (i, "c"), &mut sl.cond, &gchoices, &names, 250.0);
                        picker(ui, (i, "a"), &mut sl.action, &achoices, &names, 170.0);
                        ui.end_row();
                    }
                });
                if slots_unlocked < 12 {
                    ui.label(RichText::new(format!("Slots past {slots_unlocked} need Gambit Slot licenses; the game skips them until then.")).color(MUTED).small());
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let dirty = s.gam.edit.get(ch).and_then(|x| x.get(set)) != s.gam.orig.get(ch).and_then(|x| x.get(set));
                if ui.add_enabled(dirty, egui::Button::new("Undo changes")).clicked() {
                    if let (Some(e), Some(o)) = (s.gam.edit.get_mut(ch).and_then(|x| x.get_mut(set)), s.gam.orig.get(ch).and_then(|x| x.get(set))) {
                        *e = o.clone();
                    }
                }
                if gold_button(ui, "Save to save file").clicked() {
                    let slots: Vec<Value> = s.gam.edit[ch][set]
                        .iter()
                        .map(|x| json!({"condition": if x.cond.is_empty() { Value::Null } else { json!(x.cond) }, "action": if x.action.is_empty() { Value::Null } else { json!(x.action) }, "on": x.on}))
                        .collect();
                    s.run_op(&format!("save_write:{ch}:{set}"), "gambit_set", json!({"save": s.gam.path, "character": ch, "set": set + 1, "slots": slots}));
                }
            });
        }));
        ui.add_space(16.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width().min(560.0), 0.0), egui::Layout::top_down(egui::Align::Min), |ui| card(ui, |ui| {
            ui.label(RichText::new("Auto-setup").size(14.0).color(GOLD_LIGHT));
            ui.label(RichText::new("Builds the best set each character can run now: only gambits you own, magicks and technicks they have learned, and items in the bag.").color(MUTED));
            ui.add_space(6.0);
            for (i, (key, desc)) in crate::gambits::PRESETS.iter().enumerate() {
                let d = desc.split_once(": ").map(|x| x.1).unwrap_or(desc);
                ui.radio_value(&mut s.gam.preset, i, RichText::new(format!("{}  ·  {d}", title(key))));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let preset = crate::gambits::PRESETS[s.gam.preset].0;
                if gold_button(ui, &format!("Fill {}", c["name"].as_str().unwrap_or(""))).clicked() {
                    s.run_op("save_auto", "gambit_auto", json!({"save": s.gam.path, "preset": preset, "characters": [ch], "set": s.gam.set + 1}));
                }
                if ui.button("Fill the whole party").clicked() {
                    s.run_op("save_auto", "gambit_auto", json!({"save": s.gam.path, "preset": preset, "set": s.gam.set + 1}));
                }
            });
            ui.label(RichText::new("Filling only changes the editor. Press Save to write it.").color(MUTED).small());
            for n in &s.gam.notes {
                ui.label(RichText::new(n).color(MUTED).small());
            }
        }));
    });
}

fn title(k: &str) -> String {
    match k {
        "balanced" => "Best performance",
        "cover" => "Cover every angle",
        "healer" => "Healer",
        "damage" => "Damage",
        "items" => "Items only",
        _ => k,
    }
    .to_string()
}

pub fn save_label(x: &Value) -> String {
    if let Some(e) = x["error"].as_str() {
        return format!("Save {}  ·  {}", x["slot"].as_str().unwrap_or("?"), if e.contains("older layout") { "older layout" } else { "unreadable" });
    }
    format!("Save {}  ·  Lv {}  ·  {}  ·  {} gil", x["slot"].as_str().unwrap_or("?"), x["level"], x["play_time"].as_str().unwrap_or(""), x["gil"])
}

/// The save picker card shared by the save tabs (Gambits, Equipment).
pub fn save_picker(s: &mut Studio, ui: &mut egui::Ui) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Save").color(MUTED));
            let fname = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string();
            let label = s.gam.saves.iter().find(|x| x["save"].as_str().map(fname) == Some(fname(&s.gam.path))).map(save_label).unwrap_or_else(|| fname(&s.gam.path));
            let mut pick = None;
            egui::ComboBox::from_id_salt("savepick").selected_text(label).width(420.0).height(400.0).show_ui(ui, |ui| {
                for x in &s.gam.saves {
                    let p = x["save"].as_str().unwrap_or("");
                    if ui.selectable_label(p == s.gam.path, save_label(x)).clicked() {
                        pick = Some(p.to_string());
                    }
                }
            });
            if let Some(p) = pick {
                s.gam.path = p;
                load(s);
            }
            // The full path holds the Windows user name, so it only shows while it is being typed.
            ui.menu_button("Other file...", |ui| {
                ui.label(RichText::new("Paste a save's full path and press Enter").color(MUTED));
                let r = ui.add(egui::TextEdit::singleline(&mut s.gam.typed).hint_text("...\\FFXII_000").desired_width(420.0));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !s.gam.typed.trim().is_empty() {
                    s.gam.path = std::mem::take(&mut s.gam.typed).trim().trim_matches('"').to_string();
                    load(s);
                    ui.close();
                }
            });
            if ui.button("Reload").clicked() {
                load(s);
            }
        });
    });
}
