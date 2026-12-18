// The deck and everything around the work surface: the bottom deck (ask, history, diff, actions), the status
// strip, the layer stack, the command palette, Simple mode, the outliners of the Saves/World/Mods/AI rails,
// and the dev-port probe for the live game view.
use crate::gui::{cli, snap_target, Action, Studio, Surface};
use crate::theme::{self as th, Icon};
use eframe::egui::{self, Color32, RichText, Vec2};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Dev {
    pub up: bool,
    pub frames: u64,
    pub want_shot: bool,
    pub frame: Option<egui::ColorImage>,
    pub err: String,
}

#[derive(Default)]
pub struct Deck {
    pub tab: usize,
    pub prompt: String,
    pub log: Vec<(bool, String)>,
    pub plan: Vec<(String, Value)>,
    pub palette: bool,
    pub palette_q: String,
    pub palette_sel: usize,
    pub form: Option<(String, Vec<(String, String, String, bool)>)>,
    pub palette_out: Option<String>,
    pub help: bool,
    pub actions_loaded: Option<std::path::PathBuf>,
    pub action_name: String,
    pub dev: Arc<Mutex<Dev>>,
    pub dev_tex: Option<egui::TextureHandle>,
    pub dev_live: bool,
    pub dev_last: f64,
}

pub fn studio_dir(s: &Studio) -> std::path::PathBuf {
    let root = std::path::PathBuf::from(&s.mods_root);
    root.parent().map(|p| p.join("ffxii-mod-studio")).unwrap_or_else(|| std::path::PathBuf::from("ffxii-mod-studio"))
}

pub fn builtin_actions() -> Vec<Action> {
    let f = |t: &str, e: &str| ("formula".to_string(), json!({"mod": "", "table": t, "expr": e}));
    let prices = |k: f64| -> Vec<(String, Value)> {
        ["consumables", "weapons", "offhand", "head", "body", "accessories"].iter().map(|t| f(t, &format!("price *= {k}"))).collect()
    };
    let bal = |v: [u32; 4]| ("balance".to_string(), json!({"mod": "", "enemy_hp": v[0], "enemy_strength": v[1], "xp": v[2], "lp": v[3]}));
    vec![
        Action { name: "Cheaper shops (-25%)".into(), steps: prices(0.75), builtin: true, help: "price *= 0.75 on every table with a price".into() },
        Action { name: "Pricier shops (+50%)".into(), steps: prices(1.5), builtin: true, help: "price *= 1.5 on every table with a price".into() },
        Action { name: "Stronger weapons (+20%)".into(), steps: vec![f("weapons", "attack *= 1.2")], builtin: true, help: "attack *= 1.2 on weapons".into() },
        Action { name: "Tougher armor (+20%)".into(), steps: vec![f("offhand", "defense *= 1.2"), f("head", "defense *= 1.2"), f("body", "defense *= 1.2")], builtin: true, help: "defense *= 1.2 on shields, head and body".into() },
        Action { name: "Cheap licenses (-50% LP)".into(), steps: vec![f("licenses", "cost *= 0.5")], builtin: true, help: "cost *= 0.5 on the license table".into() },
        Action { name: "Story mode".into(), steps: vec![bal([60, 70, 150, 150])], builtin: true, help: "balance: foes 60% HP, 70% strength; 150% EXP and LP".into() },
        Action { name: "Hard mode".into(), steps: vec![bal([200, 140, 100, 100])], builtin: true, help: "balance: foes 200% HP, 140% strength".into() },
        Action { name: "Fast leveling".into(), steps: vec![bal([100, 100, 300, 300])], builtin: true, help: "balance: 300% EXP and LP".into() },
    ]
}

pub fn load_actions(s: &mut Studio) {
    let dir = studio_dir(s).join("actions");
    s.deck.actions_loaded = Some(dir.clone());
    s.actions.retain(|a| a.builtin);
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let mut files: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "json").unwrap_or(false)).collect();
    files.sort();
    for p in files {
        let Ok(t) = std::fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
        let steps = v["steps"].as_array().cloned().unwrap_or_default().iter().map(|x| (x["op"].as_str().unwrap_or("").to_string(), x["args"].clone())).collect();
        s.actions.push(Action { name: v["name"].as_str().unwrap_or("action").to_string(), steps, builtin: false, help: p.display().to_string() });
    }
}

pub fn toggle_record(s: &mut Studio) {
    match s.recording.take() {
        None => {
            s.recording = Some(vec![]);
            s.set_status("Recording an action: every change you make now is added to it. Ctrl+R stops.", false);
        }
        Some(steps) if steps.is_empty() => s.set_status("Recording stopped; nothing was recorded.", false),
        Some(steps) => {
            let n = s.actions.iter().filter(|a| !a.builtin).count() + 1;
            let name = if s.deck.action_name.trim().is_empty() { format!("Action {n}") } else { s.deck.action_name.trim().to_string() };
            let dir = studio_dir(s).join("actions");
            let file: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
            let body = json!({"name": name, "steps": steps.iter().map(|(o, a)| json!({"op": o, "args": a})).collect::<Vec<_>>()});
            let path = dir.join(format!("{file}.json"));
            let r = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, serde_json::to_string_pretty(&body).unwrap()));
            match r {
                Ok(_) => s.set_status(format!("Saved action '{name}' ({} steps) to {}", steps.len(), path.display()), false),
                Err(e) => s.set_status(format!("{}: {e}", path.display()), true),
            }
            s.deck.action_name.clear();
            load_actions(s);
        }
    }
}

// ---------------- Outliners for the other rails

pub fn row(ui: &mut egui::Ui, on: bool, label: &str, right: &str) -> egui::Response {
    let r = ui.add(egui::Button::selectable(on, RichText::new(label).color(if on { th::TEXT } else { th::TEXT_DIM })).truncate().min_size(Vec2::new(ui.available_width(), 18.0)));
    if !right.is_empty() {
        ui.painter().text(r.rect.right_center() - Vec2::new(6.0, 0.0), egui::Align2::RIGHT_CENTER, right, egui::FontId::proportional(10.5), th::TEXT_FAINT);
    }
    r
}

pub fn outline_saves(s: &mut Studio, ui: &mut egui::Ui, q: &str) {
    if s.gam.saves.is_empty() && !s.busy.iter().any(|b| b.starts_with("save")) {
        crate::gui_save::on_start(s);
    }
    th::section(ui, "Saves");
    let fname = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string();
    let mut pick = None;
    for x in s.gam.saves.clone() {
        let p = x["save"].as_str().unwrap_or("").to_string();
        let label = crate::gui_save::save_label(&x);
        // One short line here; the save picker and the tooltip have the rest.
        let short: Vec<&str> = label.trim_start_matches("Save ").split("  ·  ").collect();
        if !q.is_empty() && !label.to_lowercase().contains(q) {
            continue;
        }
        if row(ui, fname(&p) == fname(&s.gam.path), short.first().unwrap_or(&""), &short.get(1..3.min(short.len())).unwrap_or(&[]).join("  ·  ")).on_hover_text(&label).clicked() {
            pick = Some(p);
        }
    }
    if let Some(p) = pick {
        s.gam.path = p;
        crate::gui_save::load(s);
        if s.surface.rail() != crate::gui::Rail::Saves {
            s.go(Surface::Gambits);
        }
    }
    if let Some(show) = s.gam.show.clone() {
        ui.add_space(4.0);
        th::section(ui, "Characters in this save");
        for (i, c) in show["characters"].as_array().cloned().unwrap_or_default().iter().enumerate() {
            let n = c["name"].as_str().unwrap_or("");
            ui.horizontal(|ui| {
                let on = s.gam.ch == i && matches!(s.surface, Surface::Gambits | Surface::Equipment);
                if row(ui, on, &format!("{n}   Lv {}", c["level"]), "").clicked() {
                    s.gam.ch = i;
                    s.gam.set = (c["active_set"].as_u64().unwrap_or(1) as usize).saturating_sub(1);
                    if !matches!(s.surface, Surface::Gambits | Surface::Equipment) {
                        s.go(Surface::Gambits);
                    }
                }
            });
            if s.gam.ch == i {
                for k in 0..3 {
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        let active = c["active_set"].as_u64() == Some(k as u64 + 1);
                        if row(ui, s.gam.set == k && s.surface == Surface::Gambits, &format!("Gambit set {}{}", k + 1, if active { " (active)" } else { "" }), "").clicked() {
                            s.gam.set = k;
                            s.go(Surface::Gambits);
                        }
                    });
                }
            }
        }
    }
    ui.add_space(4.0);
    th::section(ui, "Tools");
    if row(ui, s.surface == Surface::Gambits, "Gambits", "edit, auto-setup").clicked() {
        s.go(Surface::Gambits);
    }
    if row(ui, s.surface == Surface::Equipment, "Equipment", "optimize").clicked() {
        s.go(Surface::Equipment);
    }
}

pub fn outline_world(s: &mut Studio, ui: &mut egui::Ui, q: &str) {
    th::section(ui, "Treasure");
    if row(ui, s.surface == Surface::Randomizer, "Randomizer", "seeded").clicked() {
        s.go(Surface::Randomizer);
    }
    th::section(ui, "Enemies");
    if row(ui, s.surface == Surface::Balancer, "Foe HP, strength, EXP, LP", "").clicked() {
        s.go(Surface::Balancer);
    }
    th::section(ui, "Live game");
    if row(ui, s.surface == Surface::Viewport, "Viewport", if s.deck.dev.lock().map(|d| d.up).unwrap_or(false) { "connected" } else { "offline" }).clicked() {
        s.set_mode(0);
    }
    th::section(ui, "Chests per map");
    if s.pl.maps.is_empty() && !s.busy_with("chest_maps") {
        crate::gui_place::on_start(s);
    }
    let mut pick = None;
    for m in &s.pl.maps {
        let name = m["map"].as_str().unwrap_or("");
        if !q.is_empty() && !name.contains(q) {
            continue;
        }
        let ch = m["changed"].as_u64().unwrap_or(0);
        let right = if ch > 0 { format!("{} · {ch} changed", m["chests"]) } else { m["chests"].to_string() };
        if row(ui, s.surface == Surface::Placement && s.pl.map == name, name, &right).clicked() {
            pick = Some(name.to_string());
        }
    }
    if let Some(n) = pick {
        s.pl.map = n;
        s.pl.sel = None;
        s.pl.view.fit();
        s.pl.chests.clear();
        s.go(Surface::Placement);
    }
}

pub fn outline_mods(s: &mut Studio, ui: &mut egui::Ui, q: &str) {
    th::section(ui, "Review");
    let c = s.diff.as_ref().and_then(|d| d["field_conflicts"].as_u64()).unwrap_or(0);
    if row(ui, s.surface == Surface::Diff, "Changes and conflicts", &if c > 0 { format!("{c} conflicts") } else { String::new() }).clicked() {
        s.go(Surface::Diff);
    }
    th::section(ui, "Mods folder");
    for m in s.mods.clone() {
        let id = m["id"].as_str().unwrap_or("").to_string();
        if !q.is_empty() && !id.contains(q) {
            continue;
        }
        let on = id == s.mod_id;
        if row(ui, on, &format!("{}  ({id})", m["name"].as_str().unwrap_or(&id)), if m["enabled"].as_bool() == Some(false) { "off" } else { "" }).on_hover_text("Make this the active mod").clicked() {
            s.mod_id = id;
        }
    }
    ui.add_space(4.0);
    ui.label(RichText::new(&s.mods_root).small().color(th::TEXT_FAINT));
}

pub fn outline_ai(s: &mut Studio, ui: &mut egui::Ui, q: &str) {
    th::section(ui, "Actions and presets");
    let mut play = None;
    for (i, a) in s.actions.iter().enumerate() {
        if !q.is_empty() && !a.name.to_lowercase().contains(q) {
            continue;
        }
        ui.horizontal(|ui| {
            if th::icon_button(ui, Icon::Play, false, 20.0, &format!("Play on mod '{}'", s.mod_id)).clicked() {
                play = Some(i);
            }
            ui.label(RichText::new(&a.name).color(th::TEXT_DIM)).on_hover_text(&a.help);
        });
    }
    if let Some(i) = play {
        s.play_action(i);
    }
    ui.add_space(4.0);
    if row(ui, s.surface == Surface::Actions, "Manage actions", "").clicked() {
        s.go(Surface::Actions);
    }
    if row(ui, s.surface == Surface::Tools, "Modding tools", "").clicked() {
        s.go(Surface::Tools);
    }
    th::section(ui, "Command palette");
    if row(ui, false, "Every op (Ctrl+K)", "").clicked() {
        s.deck.palette = true;
    }
}

// ---------------- Layer stack (right panel, under the inspector)

pub fn layer_stack(s: &mut Studio, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        th::section(ui, "Layers");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new("eye: preview · box: in game").small().color(th::TEXT_FAINT));
        });
    });
    let mut layers = s.layers.clone();
    layers.reverse(); // highest rank on top, as in an image editor
    let counts: std::collections::HashMap<String, usize> = {
        let mut m = std::collections::HashMap::new();
        if let Some(d) = &s.diff {
            for f in d["fields"].as_array().cloned().unwrap_or_default() {
                for l in f["layers"].as_array().cloned().unwrap_or_default() {
                    *m.entry(l["mod"].as_str().unwrap_or("").to_string()).or_insert(0) += 1;
                }
                for l in f["over"].as_array().cloned().unwrap_or_default() {
                    *m.entry(l["mod"].as_str().unwrap_or("").to_string()).or_insert(0) += 1;
                }
            }
        }
        m
    };
    let mut toggle_vis = None;
    let mut set = None;
    let mut activate = None;
    egui::ScrollArea::vertical().id_salt("layers").auto_shrink([false; 2]).show(ui, |ui| {
        for (i, l) in layers.iter().enumerate() {
            let id = l["id"].as_str().unwrap_or("").to_string();
            let active = id == s.mod_id;
            let vis = !s.hidden.contains(&id);
            let enabled = l["enabled"].as_bool().unwrap_or(true);
            let fill = if active { th::CARD_SEL } else { th::CARD_BG };
            egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, if active { th::ACCENT } else { th::LINE_SOFT })).corner_radius(4).inner_margin(egui::Margin::symmetric(4, 3)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::click());
                    th::icon(ui.painter(), r, Icon::Eye, if vis { th::TEXT } else { th::LINE });
                    if resp.on_hover_text("Show or hide this layer in the merged view (preview only)").clicked() {
                        toggle_vis = Some(id.clone());
                    }
                    let mut en = enabled;
                    let a = json!({"mod": id, "enabled": !enabled});
                    if ui.checkbox(&mut en, "").on_hover_text(format!("On in game (mod.ini enabled)\n{}", cli("mod_set", &a))).changed() {
                        set = Some(a);
                    }
                    let name = l["name"].as_str().unwrap_or(&id).to_string();
                    let r = ui.add(egui::Label::new(RichText::new(&name).strong().color(if vis { th::TEXT } else { th::TEXT_FAINT })).sense(egui::Sense::click()));
                    if r.on_hover_text(format!("{id}: priority {}, {} data lines, {} patch files, {} files. Click to make it the active mod.", l["priority"], l["data_lines"], l["patch_files"], l["files"])).clicked() {
                        activate = Some(id.clone());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Order: up raises the rank above the layer over it.
                        let above = if i > 0 { layers.get(i - 1) } else { None };
                        let below = layers.get(i + 1);
                        if ui.add_enabled(below.is_some(), egui::Button::new("v").small()).on_hover_text("Lower (below the next layer)").clicked() {
                            let p = below.and_then(|b| b["priority"].as_i64()).unwrap_or(0) - 1;
                            set = Some(json!({"mod": id, "priority": p}));
                        }
                        if ui.add_enabled(above.is_some(), egui::Button::new("^").small()).on_hover_text("Raise (above the layer over it)").clicked() {
                            let p = above.and_then(|b| b["priority"].as_i64()).unwrap_or(0) + 1;
                            set = Some(json!({"mod": id, "priority": p}));
                        }
                        if active {
                            th::chip(ui, "ACTIVE", th::ACCENT, th::ON_ACCENT);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    let n = counts.get(&id).copied().unwrap_or(0);
                    let own = if l["name"].as_str() == Some(id.as_str()) { String::new() } else { format!("{id} · ") };
                    ui.label(RichText::new(format!("{own}p{} · {n} fields", l["priority"])).small().color(th::TEXT_FAINT));
                    if l["scripts"].as_bool() == Some(true) {
                        th::chip(ui, "LUAU", th::FIELD_BG, th::AGENT);
                    }
                    if l["files"].as_u64().unwrap_or(0) > 0 {
                        th::chip(ui, &format!("{} FILES", l["files"]), th::FIELD_BG, th::TEXT_DIM);
                    }
                    if !enabled {
                        th::chip(ui, "OFF IN GAME", th::WARN_BG, th::WARN_INK);
                    }
                });
            });
            ui.add_space(2.0);
        }
        egui::Frame::new().fill(th::FIELD_BG).stroke(egui::Stroke::new(1.0, th::LINE_SOFT)).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Vanilla").strong().color(th::TEXT_DIM));
                ui.label(RichText::new("game data, locked").small().color(th::TEXT_FAINT));
            });
        });
    });
    if let Some(id) = toggle_vis {
        if !s.hidden.remove(&id) {
            s.hidden.insert(id);
        }
        s.reload_tables();
        s.run_op("diff", "diff", s.vis_args(json!({})));
    }
    if let Some(a) = set {
        s.run_op("mod_set", "mod_set", a);
    }
    if let Some(id) = activate {
        s.mod_id = id;
    }
}

// ---------------- Diff view (center in Review mode, and the deck's Diff tab)

pub fn diff_list(s: &mut Studio, ui: &mut egui::Ui, compact: bool) {
    let Some(d) = s.diff.clone() else {
        ui.spinner();
        return;
    };
    let fields = d["fields"].as_array().cloned().unwrap_or_default();
    let fc = d["file_conflicts"].as_array().cloned().unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} fields changed", fields.len())).strong());
        let c = d["field_conflicts"].as_u64().unwrap_or(0);
        if c > 0 {
            th::chip(ui, &format!("{c} FIELD CONFLICTS"), th::WARN_BG, th::WARN_INK);
        } else {
            th::chip(ui, "NO FIELD CONFLICTS", th::OK_BG, th::OK_INK);
        }
        if !fc.is_empty() {
            th::chip(ui, &format!("{} FILE CONFLICTS", fc.len()), th::ERR_BG, th::ERR_INK);
        }
        if !s.hidden.is_empty() {
            th::chip(ui, &format!("{} LAYERS HIDDEN", s.hidden.len()), th::FIELD_BG, th::TEXT_DIM);
        }
    });
    for f in &fc {
        ui.label(RichText::new(format!("File {} is shipped by {}", f["file"].as_str().unwrap_or(""), f["mods"])).color(th::ERR_INK).small());
    }
    let mut sorted = fields.clone();
    sorted.sort_by_key(|f| !f["conflict"].as_bool().unwrap_or(false));
    let h = if compact { 20.0 } else { 22.0 };
    let mut go = None;
    egui::ScrollArea::vertical().id_salt(("diff", compact)).auto_shrink([false; 2]).show_rows(ui, h, sorted.len(), |ui, range| {
        // Names and fields give way before the layer chips do.
        let k = ((ui.available_width() - 420.0) / 480.0).clamp(0.62, 1.0);
        for f in &sorted[range] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.set_min_height(h - 2.0);
                let conflict = f["conflict"].as_bool().unwrap_or(false);
                if conflict {
                    th::chip(ui, "CONFLICT", th::WARN_BG, th::WARN_INK);
                }
                th::cell(ui, 82.0 * k, RichText::new(f["table"].as_str().unwrap_or("")).small().color(th::TEXT_FAINT), egui::Sense::hover());
                if th::cell(ui, 170.0 * k, RichText::new(f["name"].as_str().unwrap_or("")).color(th::TEXT), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    go = Some((f["table"].as_str().unwrap_or("").to_string(), f["id"].as_str().unwrap_or("").to_string()));
                }
                th::cell(ui, 90.0 * k, RichText::new(f["field"].as_str().unwrap_or("").replace('_', " ")).color(th::TEXT_DIM), egui::Sense::hover());
                th::cell(ui, 104.0, RichText::new(format!("{} -> {}", f["vanilla"], f["value"])).monospace().color(th::ACCENT), egui::Sense::hover());
                for l in f["layers"].as_array().cloned().unwrap_or_default() {
                    th::chip(ui, &format!("{}  {}", l["mod"].as_str().unwrap_or(""), l["op"].as_str().unwrap_or("")), th::FIELD_BG, th::TEXT_DIM);
                }
                for l in f["over"].as_array().cloned().unwrap_or_default() {
                    loser_chip(s, ui, l["mod"].as_str().unwrap_or(""), l["op"].as_str().unwrap_or(""));
                }
            });
        }
    });
    if let Some((t, id)) = go {
        s.mode = 1;
        s.go(Surface::Table(t.clone()));
        if let Some(r) = s.all.get(&t).and_then(|v| v["rows"].as_array().cloned()).and_then(|rows| rows.into_iter().find(|r| r["id"].as_str() == Some(&id))) {
            let rc = r["rec"].as_u64().unwrap_or(0) as usize;
            s.grid.sel = [rc].into();
            s.grid.scroll_to = Some(rc);
        }
    }
}

/// An overridden set. Clicking it raises that layer above every other, so its value wins.
pub fn loser_chip(s: &mut Studio, ui: &mut egui::Ui, id: &str, op: &str) {
    let top = s.layers.iter().filter_map(|l| l["priority"].as_i64()).max().unwrap_or(0);
    let a = json!({"mod": id, "priority": top + 1});
    let t = RichText::new(format!("{id}  {op}")).small().strikethrough().color(th::WARN_INK);
    if ui.add(egui::Button::new(t).small().fill(th::WARN_BG)).on_hover_text(format!("Overridden by a higher layer. Click to put '{id}' on top so this value wins.\n{}", cli("mod_set", &a))).clicked() {
        s.run_op("mod_set", "mod_set", a);
    }
}

pub fn diff_surface(s: &mut Studio, ui: &mut egui::Ui) {
    crate::gui::heading(ui, "Changes and conflicts", "every field the visible layers change against vanilla (op: diff)");
    th::block(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(ui.available_height() - 4.0);
        diff_list(s, ui, false);
    });
}

// ---------------- Live game (dev port)

pub fn start_devport(s: &mut Studio) {
    let dev = s.deck.dev.clone();
    let port: u16 = std::env::var("FFXII_DEVPORT").ok().and_then(|p| p.parse().ok()).unwrap_or(7750);
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Read, Write};
        loop {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
            let want = dev.lock().map(|d| d.want_shot).unwrap_or(false);
            let r = (|| -> Result<(u64, Option<egui::ColorImage>), String> {
                let st = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(250)).map_err(|e| e.to_string())?;
                st.set_read_timeout(Some(std::time::Duration::from_secs(8))).ok();
                let mut w = st.try_clone().map_err(|e| e.to_string())?;
                let mut rd = BufReader::new(st);
                let mut req = |line: &str| -> Result<String, String> {
                    w.write_all(format!("{line}\n").as_bytes()).map_err(|e| e.to_string())?;
                    let mut head = String::new();
                    rd.read_line(&mut head).map_err(|e| e.to_string())?;
                    let (stat, n) = head.trim_end().split_once(' ').ok_or("bad reply")?;
                    let mut buf = vec![0u8; n.parse::<usize>().map_err(|_| "bad reply")?];
                    rd.read_exact(&mut buf).map_err(|e| e.to_string())?;
                    let t = String::from_utf8_lossy(&buf).into_owned();
                    if stat == "ok" {
                        Ok(t)
                    } else {
                        Err(t)
                    }
                };
                let p = req("ping")?;
                let frames = p.split_whitespace().skip_while(|t| *t != "frames").nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                let mut img = None;
                if want {
                    let path = std::env::temp_dir().join(format!("ffxii-mod-studio-{}.ppm", std::process::id()));
                    let _ = std::fs::remove_file(&path);
                    req(&format!("shot {}", path.display()))?;
                    let d = std::fs::read(&path).map_err(|e| e.to_string())?;
                    let _ = std::fs::remove_file(&path);
                    img = ppm(&d);
                }
                Ok((frames, img))
            })();
            if let Ok(mut d) = dev.lock() {
                match r {
                    Ok((f, img)) => {
                        d.up = true;
                        d.frames = f;
                        d.err.clear();
                        if want {
                            d.want_shot = false;
                            if img.is_some() {
                                d.frame = img;
                            }
                        }
                    }
                    Err(e) => {
                        d.up = false;
                        d.err = e;
                        d.want_shot = false;
                    }
                }
            }
            // Ping every 2 s, sooner when a frame is asked for.
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                if dev.lock().map(|d| d.want_shot).unwrap_or(false) {
                    break;
                }
            }
        }
    });
}

/// P6 PPM to an egui image, halved when larger than 1600 pixels.
fn ppm(d: &[u8]) -> Option<egui::ColorImage> {
    let mut f = vec![];
    let mut i = 0;
    while f.len() < 4 {
        while i < d.len() && d[i].is_ascii_whitespace() {
            i += 1;
        }
        let s = i;
        while i < d.len() && !d[i].is_ascii_whitespace() {
            i += 1;
        }
        f.push(std::str::from_utf8(&d[s..i]).ok()?.to_string());
    }
    i += 1;
    let (w, h): (usize, usize) = (f[1].parse().ok()?, f[2].parse().ok()?);
    let px = d.get(i..i + w * h * 3)?;
    let k = if w > 1600 { 2 } else { 1 };
    let (w2, h2) = (w / k, h / k);
    let mut out = Vec::with_capacity(w2 * h2);
    for y in 0..h2 {
        for x in 0..w2 {
            let o = ((y * k) * w + x * k) * 3;
            out.push(Color32::from_rgb(px[o], px[o + 1], px[o + 2]));
        }
    }
    Some(egui::ColorImage::new([w2, h2], out))
}

pub fn viewport_surface(s: &mut Studio, ui: &mut egui::Ui) {
    let (up, frames, err) = s.deck.dev.lock().map(|d| (d.up, d.frames, d.err.clone())).unwrap_or_default();
    if let Some(img) = s.deck.dev.lock().ok().and_then(|mut d| d.frame.take()) {
        s.deck.dev_tex = Some(ui.ctx().load_texture("devframe", img, egui::TextureOptions::LINEAR));
    }
    ui.horizontal(|ui| {
        th::chip(ui, if up { "DEV PORT CONNECTED" } else { "DEV PORT OFFLINE" }, if up { th::OK_BG } else { th::FIELD_BG }, if up { th::OK_INK } else { th::TEXT_DIM });
        if up {
            ui.label(RichText::new(format!("{frames} frames presented")).color(th::TEXT_FAINT));
            if ui.button("Grab frame").on_hover_text("ffxii-dev shot").clicked() {
                if let Ok(mut d) = s.deck.dev.lock() {
                    d.want_shot = true;
                }
            }
            ui.toggle_value(&mut s.deck.dev_live, "Live (every 2 s)");
        }
    });
    let now = ui.input(|i| i.time);
    if up && now - s.deck.dev_last > 2.0 && (s.deck.dev_live || s.deck.dev_tex.is_none()) {
        s.deck.dev_last = now;
        if let Ok(mut d) = s.deck.dev.lock() {
            d.want_shot = true;
        }
    }
    ui.add_space(4.0);
    let avail = ui.available_size();
    if let Some(t) = &s.deck.dev_tex {
        let sz = t.resolution_vec2();
        let k = (avail.x / sz.x).min(avail.y / sz.y);
        ui.image((t.id(), sz * k));
    } else if up {
        ui.label(RichText::new("Waiting for a frame from the game…").color(th::TEXT_DIM));
    } else {
        th::block(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("No game connected.").strong());
            ui.label(RichText::new("Start the recomp with the dev port on (FFXII_DEVPORT=7750), for example hidden and muted:").color(th::TEXT_DIM));
            ui.label(RichText::new(format!("ffxii-dev launch --mods {}", s.mods_root)).monospace().color(th::TEXT));
            ui.label(RichText::new("Mod changes reach the game when it opens the file again (area, battle or menu loads); turn on --mods-watch for live reload.").color(th::TEXT_FAINT).small());
            if !err.is_empty() {
                ui.label(RichText::new(format!("last try: {err}")).small().color(th::TEXT_FAINT));
            }
        });
    }
}

// ---------------- Actions surface

pub fn actions_surface(s: &mut Studio, ui: &mut egui::Ui) {
    crate::gui::heading(ui, "Actions and presets", "replay recorded steps on the active mod, like image-editor actions");
    th::block(ui, |ui| {
        ui.horizontal(|ui| {
            let rec = s.recording.is_some();
            ui.add(egui::TextEdit::singleline(&mut s.deck.action_name).hint_text("name for the next recording").desired_width(240.0));
            let label = if rec { "Stop and save" } else { "Record" };
            if th::primary(ui, label).on_hover_text("Ctrl+R").clicked() {
                toggle_record(s);
            }
            if let Some(r) = &s.recording {
                th::chip(ui, &format!("REC · {} STEPS", r.len()), th::ERR_BG, th::ERR_INK);
            }
            if let Some(d) = &s.deck.actions_loaded {
                ui.label(RichText::new(d.display().to_string()).small().color(th::TEXT_FAINT));
            }
        });
    });
    ui.add_space(4.0);
    let mut play = None;
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        for (i, a) in s.actions.iter().enumerate() {
            th::block(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if th::icon_button(ui, Icon::Play, false, 22.0, &format!("Play on mod '{}'", s.mod_id)).clicked() {
                        play = Some(i);
                    }
                    ui.label(RichText::new(&a.name).strong());
                    th::chip(ui, if a.builtin { "PRESET" } else { "RECORDED" }, th::FIELD_BG, if a.builtin { th::ACCENT } else { th::AGENT });
                    ui.label(RichText::new(&a.help).small().color(th::TEXT_FAINT));
                });
                for (op, args) in &a.steps {
                    let mut args = args.clone();
                    if args.get("mod").is_some() {
                        args["mod"] = json!(s.mod_id);
                    }
                    ui.label(RichText::new(cli(op, &args)).monospace().small().color(th::TEXT_DIM));
                }
            });
            ui.add_space(3.0);
        }
    });
    if let Some(i) = play {
        s.play_action(i);
    }
}

// ---------------- Bottom deck

pub fn deck(s: &mut Studio, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        th::section(ui, "Deck");
        for (i, t) in ["Ask", "History", "Diff", "Actions"].iter().enumerate() {
            let n = match i {
                1 => format!(" {}", s.hist.len()),
                2 => s.diff.as_ref().and_then(|d| d["fields"].as_array().map(|a| format!(" {}", a.len()))).unwrap_or_default(),
                _ => String::new(),
            };
            if ui.selectable_label(s.deck.tab == i, format!("{t}{n}")).clicked() {
                s.deck.tab = i;
            }
        }
    });
    ui.separator();
    match s.deck.tab {
        0 => ask_panel(s, ui),
        1 => history_panel(s, ui),
        2 => diff_list(s, ui, true),
        _ => {
            let mut play = None;
            egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (i, a) in s.actions.iter().enumerate() {
                        if ui.button(format!("> {}", a.name)).on_hover_text(&a.help).clicked() {
                            play = Some(i);
                        }
                    }
                });
            });
            if let Some(i) = play {
                s.play_action(i);
            }
        }
    }
}

fn history_panel(s: &mut Studio, ui: &mut egui::Ui) {
    let mut to = None;
    egui::ScrollArea::vertical().auto_shrink([false; 2]).stick_to_bottom(true).show(ui, |ui| {
        let r = ui.selectable_label(s.hist_pos == 0, RichText::new("Open (before any change this session)").color(th::TEXT_DIM));
        if r.clicked() {
            to = Some(0);
        }
        for (i, h) in s.hist.iter().enumerate() {
            let applied = i < s.hist_pos;
            ui.horizontal(|ui| {
                let txt = RichText::new(format!("{:>3}  {}", i + 1, h.label)).color(if applied { th::TEXT } else { th::TEXT_FAINT });
                if ui.selectable_label(s.hist_pos == i + 1, txt).on_hover_text(format!("{}\nsnapshot {} of {}", cli(&h.op, &h.args), h.before, h.target)).clicked() {
                    to = Some(i + 1);
                }
                if !applied {
                    th::chip(ui, "UNDONE", th::FIELD_BG, th::TEXT_FAINT);
                }
            });
        }
    });
    if let Some(p) = to {
        s.history_to(p);
    }
}

fn ask_panel(s: &mut Studio, ui: &mut egui::Ui) {
    let bar_h = 44.0;
    egui::ScrollArea::vertical().max_height(ui.available_height() - bar_h).auto_shrink([false; 2]).stick_to_bottom(true).show(ui, |ui| {
        if s.deck.log.is_empty() {
            ui.label(RichText::new("Ask for a change in plain words, or type a formula or an op. Examples:").color(th::TEXT_DIM));
            ui.horizontal_wrapped(|ui| {
            for e in ["make weapons 20% stronger", "potions cost 40", "double exp", "halve magicks mp", "halve license costs", "armor defense +10% where defense > 20", "randomize treasure seed moogle", "shop_show shop=3"] {
                if ui.link(RichText::new(e).monospace()).clicked() {
                    s.deck.prompt = e.to_string();
                }
                ui.add_space(8.0);
            }
            });
        }
        for (you, t) in &s.deck.log {
            ui.horizontal_wrapped(|ui| {
                th::chip(ui, if *you { "YOU" } else { "STUDIO" }, if *you { th::CARD_SEL } else { th::FIELD_BG }, if *you { th::ACCENT } else { th::AGENT });
                ui.label(RichText::new(t).color(if *you { th::TEXT } else { th::TEXT_DIM }));
            });
        }
    });
    prompt_bar(s, ui);
}

pub fn prompt_bar(s: &mut Studio, ui: &mut egui::Ui) {
    egui::Frame::new().fill(th::FIELD_BG).stroke(egui::Stroke::new(1.0, th::LINE)).corner_radius(5).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            { let r = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover()).0; th::icon(ui.painter(), r, Icon::Ai, th::AGENT); }
            let r = ui.add(egui::TextEdit::singleline(&mut s.deck.prompt).hint_text("Ask for a change (runs the same ops; Enter)").frame(egui::Frame::NONE).desired_width(ui.available_width() - 70.0));
            let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (th::primary(ui, "Run").clicked() || go) && !s.deck.prompt.trim().is_empty() {
                ask(s);
            }
        });
    });
}

/// Turn a request into ops and run them (each change goes through history like any edit).
pub fn ask(s: &mut Studio) {
    let text = s.deck.prompt.trim().to_string();
    s.deck.prompt.clear();
    s.deck.log.push((true, text.clone()));
    match plan(s, &text) {
        Ok(Plan::Steps(steps)) => {
            let lines: Vec<String> = steps.iter().map(|(o, a)| cli(o, a)).collect();
            s.deck.log.push((false, format!("Running {} op{}:\n{}", steps.len(), if steps.len() == 1 { "" } else { "s" }, lines.join("\n"))));
            s.deck.plan = steps.clone();
            s.run_steps("ask", steps, true);
        }
        Ok(Plan::Undo) => {
            s.deck.log.push((false, "Undo.".into()));
            s.undo();
        }
        Ok(Plan::Redo) => {
            s.deck.log.push((false, "Redo.".into()));
            s.redo();
        }
        Ok(Plan::Record(on)) => {
            if s.recording.is_some() != on {
                toggle_record(s);
            }
            let msg = s.status.clone();
            s.deck.log.push((false, msg));
        }
        Ok(Plan::Play(i)) => {
            s.play_action(i);
            let msg = s.status.clone();
            s.deck.log.push((false, msg));
        }
        Err(e) => s.deck.log.push((false, e)),
    }
    s.deck.tab = 0;
}

pub fn ask_done(s: &mut Studio, v: Value) {
    let lines: u64 = match &v {
        Value::Array(a) => a.iter().filter_map(|x| x["lines"].as_u64()).sum(),
        v => v["lines"].as_u64().unwrap_or(0),
    };
    let msg = if lines > 0 { format!("Done: {lines} fields changed in mod '{}'. Ctrl+Z undoes it.", s.mod_id) } else { format!("Done.\n{}", short(&v)) };
    s.deck.log.push((false, msg));
    s.set_status("Ask: done.", false);
}

fn short(v: &Value) -> String {
    let t = serde_json::to_string_pretty(v).unwrap_or_default();
    if t.len() > 1200 {
        format!("{}…", &t[..1200])
    } else {
        t
    }
}

pub enum Plan {
    Steps(Vec<(String, Value)>),
    Undo,
    Redo,
    Record(bool),
    Play(usize),
}

fn num_before(words: &[String], i: usize) -> Option<f64> {
    if i == 0 {
        return None;
    }
    words[i - 1].trim_end_matches(['%', 'x']).parse().ok()
}

/// A small, predictable request parser over the ops: op lines, formulas, and common phrasings.
fn plan(s: &Studio, text: &str) -> Result<Plan, String> {
    let low = text.to_lowercase();
    let cat = crate::ops::catalog();
    // 1. "op {json}" or "op key=value ..."
    let first = low.split_whitespace().next().unwrap_or("");
    if let Some((op, _, schema)) = cat.iter().find(|c| c.0 == first) {
        let rest = text[first.len()..].trim();
        let mut a = if rest.starts_with('{') {
            serde_json::from_str(rest).map_err(|e| format!("Arguments are not JSON: {e}"))?
        } else {
            let mut m = json!({});
            for kv in rest.split_whitespace() {
                if let Some((k, v)) = kv.split_once('=') {
                    m[k] = serde_json::from_str(v).unwrap_or(json!(v));
                }
            }
            m
        };
        let props = &schema["properties"];
        if props.get("mod").is_some() && a.get("mod").is_none() {
            a["mod"] = json!(s.mod_id);
        }
        if props.get("save").is_some() && a.get("save").is_none() && !s.gam.path.is_empty() {
            a["save"] = json!(s.gam.path);
        }
        return Ok(Plan::Steps(vec![(op.to_string(), a)]));
    }
    if low == "undo" {
        return Ok(Plan::Undo);
    }
    if low == "redo" {
        return Ok(Plan::Redo);
    }
    if low == "record" || low == "stop" {
        return Ok(Plan::Record(low == "record"));
    }
    if let Some(n) = low.strip_prefix("play ") {
        let n = n.trim();
        let i = s.actions.iter().position(|a| a.name.to_lowercase() == n).or_else(|| s.actions.iter().position(|a| a.name.to_lowercase().starts_with(n)));
        return i.map(Plan::Play).ok_or_else(|| format!("No action named '{n}'. The Actions tab lists them."));
    }
    if let Some(expr) = text.trim().get(8..).filter(|_| low.starts_with("replace ")) {
        let f = crate::layers::parse_formula(expr)?;
        let steps = crate::gui_grid::replace_steps(&s.mod_id, &f.col, expr);
        return if steps.is_empty() { Err(format!("No table has a field '{}'.", f.col)) } else { Ok(Plan::Steps(steps)) };
    }
    let words: Vec<String> = low.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).map(str::to_string).collect();
    let has = |w: &str| words.iter().any(|x| x.starts_with(w));
    // 2. Treasure.
    if has("randomi") || (has("shuffle") && (has("treasure") || has("chest") || has("loot"))) {
        let mut a = s.rando_args();
        if let Some(i) = words.iter().position(|w| w == "seed") {
            if let Some(sd) = words.get(i + 1) {
                a["seed"] = json!(sd);
            }
        }
        return Ok(Plan::Steps(vec![("randomize".into(), a)]));
    }
    // 3. Balance presets and multipliers.
    let preset = |v: [u32; 4]| Plan::Steps(vec![("balance".into(), json!({"mod": s.mod_id, "enemy_hp": v[0], "enemy_strength": v[1], "xp": v[2], "lp": v[3]}))]);
    if low.contains("story mode") || low.contains("easy mode") {
        return Ok(preset([60, 70, 150, 150]));
    }
    if low.contains("hard mode") {
        return Ok(preset([200, 140, 100, 100]));
    }
    if low.contains("brutal") {
        return Ok(preset([400, 200, 80, 80]));
    }
    if low.contains("fast level") {
        return Ok(preset([100, 100, 300, 300]));
    }
    // Multiplier in the text: double, triple, half, N%, Nx, xN.
    let mut mult: Option<f64> = None;
    let mut setv: Option<f64> = None;
    let mut add: Option<f64> = None;
    let up = ["more", "higher", "increase", "up", "stronger", "pricier", "expensive", "raise", "boost", "tougher", "faster"].iter().any(|w| has(w));
    let down = ["less", "lower", "decrease", "down", "cheaper", "weaker", "off", "reduce", "cut", "slower"].iter().any(|w| has(w));
    for (i, w) in words.iter().enumerate() {
        match w.as_str() {
            "double" | "twice" | "doubled" => mult = Some(2.0),
            "triple" | "thrice" => mult = Some(3.0),
            "halve" | "half" | "halved" => mult = Some(0.5),
            "free" => setv = Some(0.0),
            _ => {}
        }
        if let Some(p) = w.strip_suffix('%').and_then(|n| n.trim_start_matches(['+', '-']).parse::<f64>().ok()) {
            let neg = w.starts_with('-') || (down && !w.starts_with('+'));
            mult = Some(if neg { 1.0 - p / 100.0 } else { 1.0 + p / 100.0 });
        } else if let Some(n) = w.strip_suffix('x').and_then(|n| n.parse::<f64>().ok()).or_else(|| w.strip_prefix('x').and_then(|n| n.parse::<f64>().ok())) {
            mult = Some(n);
        } else if w == "percent" {
            if let Some(p) = num_before(&words, i) {
                mult = Some(if down { 1.0 - p / 100.0 } else { 1.0 + p / 100.0 });
            }
        } else if let Some(n) = w.strip_prefix('+').and_then(|n| n.parse::<f64>().ok()) {
            add = Some(n);
        } else if matches!(w.as_str(), "to" | "cost" | "costs" | "=" | "at") {
            if let Some(n) = words.get(i + 1).and_then(|n| n.trim_end_matches(['.', 'g']).parse::<f64>().ok()) {
                setv = Some(n);
            }
        } else if w == "by" {
            if let Some(n) = words.get(i + 1).and_then(|n| n.parse::<f64>().ok()) {
                add = Some(if down { -n } else { n });
            }
        }
    }
    let _ = up;
    let exp = has("exp") || has("xp") || has("experience");
    let foes = has("enem") || has("foe") || has("monster");
    if (exp || foes || (has("lp") && !has("licen"))) && (mult.is_some() || setv.is_some()) {
        let pct = |m: f64| (m * 100.0).round() as u32;
        let mut a = json!({"mod": s.mod_id});
        let m = mult.unwrap_or(1.0);
        if exp {
            a["xp"] = json!(pct(m));
        }
        if has("lp") && !has("licen") {
            a["lp"] = json!(pct(m));
        }
        if foes {
            if has("hp") || has("health") || has("tough") || !(has("strength") || has("damage") || has("attack")) {
                a["enemy_hp"] = json!(pct(m));
            }
            if has("strength") || has("damage") || has("attack") || has("hit") {
                a["enemy_strength"] = json!(pct(m));
            }
        }
        return Ok(Plan::Steps(vec![("balance".into(), a)]));
    }
    // 4. Table formulas.
    let mut tables: Vec<&str> = vec![];
    let mut push = |t: &'static str| {
        if !tables.contains(&t) {
            tables.push(t);
        }
    };
    if has("weapon") || has("sword") || has("bow") || has("gun") || has("spear") || has("staff") || has("rod") {
        push("weapons");
    }
    if has("shield") || has("ammo") || has("offhand") || has("arrow") || has("bolt") {
        push("offhand");
    }
    if has("helm") || has("hat") || has("head") {
        push("head");
    }
    if has("armor") || has("armour") {
        push("head");
        push("body");
        push("offhand");
    }
    if has("body") || has("robe") || has("vest") || has("mail") {
        push("body");
    }
    if has("accessor") {
        push("accessories");
    }
    if has("consumable") || has("item") || has("potion") || has("ether") || has("phoenix") {
        push("consumables");
    }
    if has("licen") {
        push("licenses");
    }
    let spells = ["magicks", "spell", "cure", "raise", "fire", "blizzard", "thunder", "holy", "flare"].iter().any(|w| has(w));
    if spells || has("mp") {
        push("magicks");
    }
    if has("technick") {
        push("technicks");
    }
    if has("gear") || has("equipment") {
        for t in ["weapons", "offhand", "head", "body", "accessories"] {
            push(t);
        }
    }
    let ability = tables.iter().all(|t| ["magicks", "technicks"].contains(t)) && !tables.is_empty();
    let mut col = if ability {
        if has("mp") || has("cost") || has("cheap") || has("free") { "mp" } else if has("chance") || has("hit") { "chance" } else if has("radius") || has("area") { "radius" } else { "power" }
    } else if has("attack") || has("damage") || has("power") || (has("stronger") && tables.contains(&"weapons")) {
        "attack"
    } else if has("magick") || has("mres") {
        "magick_resist"
    } else if has("defen") || has("tougher") {
        "defense"
    } else if has("evade") || has("evasion") {
        "evade"
    } else if has("price") || has("cost") || has("cheap") || has("expensive") || has("pricier") || has("gil") || has("lp") || has("free") {
        "price"
    } else {
        ""
    };
    if tables.is_empty() && col == "price" {
        for t in ["consumables", "weapons", "offhand", "head", "body", "accessories"] {
            tables.push(t);
        }
    }
    if tables == ["licenses"] && (col == "price" || col.is_empty()) {
        col = "cost";
    }
    if col.is_empty() && tables.len() == 1 && tables[0] == "weapons" {
        col = "attack";
    }
    if col.is_empty() && !tables.is_empty() && tables.iter().all(|t| ["offhand", "head", "body"].contains(t)) {
        col = "defense";
    }
    // Explicit formula "col op value [where ...]" anywhere in the text wins.
    let formula = crate::layers::parse_formula(text).ok();
    let (op, val) = if let Some(f) = &formula {
        col = Box::leak(f.col.clone().into_boxed_str());
        (f.op.clone(), f.val)
    } else if let Some(v) = setv {
        ("=".to_string(), v)
    } else if let Some(m) = mult {
        ("*=".to_string(), m)
    } else if let Some(a) = add {
        if a < 0.0 {
            ("-=".to_string(), -a)
        } else {
            ("+=".to_string(), a)
        }
    } else {
        return Err("I could not turn that into a change. Try a formula (price *= 1.5 where attack > 40), a phrase like \"weapons 20% stronger\" or \"double exp\", or an op name (Ctrl+K lists them all). An AI agent can drive every op through `ffxii-mod mcp`.".into());
    };
    if col.is_empty() || tables.is_empty() {
        if formula.is_some() && matches!(s.surface, Surface::Table(_)) {
            tables = vec![Box::leak(s.grid.key.clone().into_boxed_str())];
        } else {
            return Err("Which table? Name one (weapons, armor, shields, accessories, items, licenses) or open it first.".into());
        }
    }
    let wh = low.split_once(" where ").map(|x| x.1.trim().to_string());
    let name_filter = ["named", "called"].iter().find_map(|k| words.iter().position(|w| w == k).and_then(|i| words.get(i + 1))).cloned().or_else(|| {
        if has("potion") && tables == ["consumables"] {
            Some("potion".to_string())
        } else {
            None
        }
    });
    let mut conds = vec![];
    if let Some(w) = wh {
        conds.push(w);
    }
    if let Some(n) = name_filter {
        conds.push(format!("name ~ {n}"));
    }
    let vs = if val.fract() == 0.0 { format!("{}", val as i64) } else { format!("{val:.3}").trim_end_matches('0').to_string() };
    let expr = if conds.is_empty() { format!("{col} {op} {vs}") } else { format!("{col} {op} {vs} where {}", conds.join(" and ")) };
    let steps: Vec<(String, Value)> = tables
        .iter()
        .filter(|t| crate::layers::table(t).map(|t| t.4.iter().any(|c| c.name == col)).unwrap_or(false))
        .map(|t| ("formula".to_string(), json!({"mod": s.mod_id, "table": t, "expr": expr})))
        .collect();
    if steps.is_empty() {
        return Err(format!("No table among {} has a '{col}' column.", tables.join(", ")));
    }
    Ok(Plan::Steps(steps))
}

// ---------------- Status strip

pub fn status_strip(s: &mut Studio, ui: &mut egui::Ui) {
    ui.horizontal_centered(|ui| {
        let (mc, mn) = [(th::MODE_PLAY, "PLAY"), (th::MODE_EDIT, "EDIT"), (th::MODE_REVIEW, "REVIEW")][s.mode];
        ui.painter().circle_filled(ui.cursor().min + Vec2::new(5.0, 10.0), 4.0, mc);
        ui.add_space(12.0);
        ui.label(RichText::new(mn).small().strong().color(mc));
        let sep = |ui: &mut egui::Ui| {
            ui.label(RichText::new("|").small().color(th::LINE));
        };
        sep(ui);
        ui.label(RichText::new(format!("mod {}", s.mod_id)).small().color(th::TEXT_DIM));
        sep(ui);
        let save = s.gam.path.rsplit(['/', '\\']).next().unwrap_or("").to_string();
        ui.label(RichText::new(if save.is_empty() { "no save".to_string() } else { format!("save {save}") }).small().color(th::TEXT_DIM));
        sep(ui);
        ui.label(RichText::new(format!("{} layers{}", s.layers.len(), if s.hidden.is_empty() { String::new() } else { format!(" ({} hidden)", s.hidden.len()) })).small().color(th::TEXT_DIM));
        sep(ui);
        let changed = s.diff.as_ref().and_then(|d| d["fields"].as_array().map(|a| a.len())).unwrap_or(0);
        ui.label(RichText::new(format!("{changed} fields changed")).small().color(th::TEXT_DIM));
        sep(ui);
        ui.label(RichText::new(format!("history {}/{}", s.hist_pos, s.hist.len())).small().color(th::TEXT_DIM));
        if let Some(r) = &s.recording {
            sep(ui);
            ui.label(RichText::new(format!("REC {}", r.len())).small().strong().color(th::ERR_INK));
        }
        sep(ui);
        let (up, frames) = s.deck.dev.lock().map(|d| (d.up, d.frames)).unwrap_or((false, 0));
        ui.painter().circle_filled(ui.cursor().min + Vec2::new(5.0, 10.0), 3.5, if up { th::LIVE } else { th::IDLE });
        ui.add_space(12.0);
        ui.label(RichText::new(if up { format!("game connected · {frames} frames") } else { "game offline".to_string() }).small().color(th::TEXT_DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(&s.status).small().color(if s.status_bad { th::ERR_INK } else { th::TEXT_DIM }));
            if !s.busy.is_empty() {
                ui.spinner();
            }
        });
    });
}

// ---------------- Simple mode: one guided panel

pub fn simple(s: &mut Studio, ui: &mut egui::Ui) {
    let h = ui.available_height();
    ui.horizontal_top(|ui| {
        let w = ui.available_width() - 400.0;
        ui.allocate_ui_with_layout(Vec2::new(w, h), egui::Layout::top_down(egui::Align::Min), |ui| {
            th::block(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(h - 20.0);
                ui.horizontal(|ui| {
                    th::section(ui, &format!("What mod '{}' and the other layers change", s.mod_id));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.toggle_value(&mut s.compare, "Before / after");
                    });
                });
                // Per-table summary, then the field list.
                let d = s.diff.clone().unwrap_or(json!({}));
                let fields = d["fields"].as_array().cloned().unwrap_or_default();
                // One row of equal tiles, one per table.
                let tile = (ui.available_width() / crate::layers::TABLES.len() as f32 - 24.0).max(60.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for t in crate::layers::TABLES {
                        let n = fields.iter().filter(|f| f["table"] == t.0).count();
                        th::block(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(tile);
                                ui.label(RichText::new(n.to_string()).size(18.0).strong().color(if n > 0 { th::ACCENT } else { th::TEXT_FAINT }));
                                ui.label(RichText::new(t.1).small().color(th::TEXT_DIM));
                            });
                        });
                    }
                });
                ui.add_space(4.0);
                if fields.is_empty() {
                    ui.label(RichText::new("Nothing changed yet. Pick a quick change on the right, or ask for one below.").color(th::TEXT_DIM));
                } else if s.compare {
                    egui::ScrollArea::vertical().id_salt("simplecmp").max_height(ui.available_height() - 50.0).auto_shrink([false; 2]).show(ui, |ui| {
                        egui::Grid::new("simplecmp_g").num_columns(4).striped(true).spacing([16.0, 2.0]).show(ui, |ui| {
                            for h in ["Item", "Field", "Before", "After"] {
                                ui.label(RichText::new(h.to_uppercase()).small().color(th::TEXT_FAINT));
                            }
                            ui.end_row();
                            for f in fields.iter().take(600) {
                                ui.label(f["name"].as_str().unwrap_or(""));
                                ui.label(RichText::new(f["field"].as_str().unwrap_or("").replace('_', " ")).color(th::TEXT_DIM));
                                ui.label(RichText::new(f["vanilla"].to_string()).monospace().color(th::TEXT_FAINT));
                                ui.label(RichText::new(f["value"].to_string()).monospace().color(th::ACCENT));
                                ui.end_row();
                            }
                        });
                    });
                } else {
                    let ui_h = ui.available_height() - 50.0;
                    ui.allocate_ui(Vec2::new(ui.available_width(), ui_h), |ui| diff_list(s, ui, true));
                }
                ui.add_space(4.0);
                prompt_bar(s, ui);
                if let Some((_, t)) = s.deck.log.last() {
                    ui.label(RichText::new(t).small().color(th::TEXT_DIM));
                }
            });
        });
        ui.allocate_ui_with_layout(Vec2::new(388.0, h), egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical().id_salt("simpleside").auto_shrink([false; 2]).show(ui, |ui| simple_side(s, ui));
        });
    });
}

fn step(ui: &mut egui::Ui, n: usize, title: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 9.0, th::ACCENT);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(11.0), th::ON_ACCENT);
        ui.label(RichText::new(title).strong().color(th::TEXT));
    });
}

fn simple_side(s: &mut Studio, ui: &mut egui::Ui) {
    th::block(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(ui.available_height() - 20.0);
        ui.label(RichText::new("Make a mod").size(16.0).strong());
        ui.label(RichText::new("Every change is a small patch in your mod. The game files are never touched, and Undo takes any step back.").color(th::TEXT_DIM));
        ui.add_space(6.0);
        step(ui, 1, "Choose or create your mod");
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            s.mod_picker(ui, 220.0);
        });
        ui.add_space(6.0);
        step(ui, 2, "Quick changes");
        let mut play = None;
        ui.horizontal_wrapped(|ui| {
            ui.add_space(24.0);
            for (i, a) in s.actions.iter().enumerate().filter(|(_, a)| a.builtin) {
                if ui.button(&a.name).on_hover_text(&a.help).clicked() {
                    play = Some(i);
                }
            }
        });
        if let Some(i) = play {
            s.play_action(i);
        }
        ui.add_space(6.0);
        step(ui, 3, "Shuffle the treasure");
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.add(egui::TextEdit::singleline(&mut s.seed).desired_width(120.0));
            if ui.button("New seed").clicked() {
                s.new_seed();
            }
            let a = s.rando_args();
            if ui.button("Randomize").on_hover_text(cli("randomize", &a)).clicked() {
                s.run_op("randomize", "randomize", a);
            }
        });
        if let Some(r) = &s.rando_result {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                let ok = r["lockout_check"].as_str() == Some("passed");
                th::chip(ui, if ok { "LOCK-OUT CHECK PASSED" } else { "LOCK-OUT CHECK FAILED" }, if ok { th::OK_BG } else { th::ERR_BG }, if ok { th::OK_INK } else { th::ERR_INK });
                ui.label(RichText::new(format!("{} chests", r["chests"])).small().color(th::TEXT_DIM));
            });
        }
        ui.add_space(6.0);
        step(ui, 4, "Set up your party (needs a save)");
        if s.gam.saves.is_empty() && !s.busy.iter().any(|b| b.starts_with("save")) {
            crate::gui_save::on_start(s);
        }
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            let fname = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string();
            let cur = s.gam.saves.iter().find(|x| x["save"].as_str().map(fname) == Some(fname(&s.gam.path))).map(crate::gui_save::save_label).unwrap_or_else(|| "pick a save".into());
            let mut pick = None;
            egui::ComboBox::from_id_salt("simple_save").selected_text(cur).width(300.0).show_ui(ui, |ui| {
                for x in &s.gam.saves {
                    if ui.selectable_label(false, crate::gui_save::save_label(x)).clicked() {
                        pick = x["save"].as_str().map(str::to_string);
                    }
                }
            });
            if let Some(p) = pick {
                s.gam.path = p;
                crate::gui_save::load(s);
            }
        });
        let has_save = !s.gam.path.is_empty();
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            let ga = json!({"save": s.gam.path, "preset": "balanced", "write": true});
            if ui.add_enabled(has_save, egui::Button::new("Auto gambits")).on_hover_text(format!("Builds gambit sets from what each character has unlocked; backs the save up first.\n{}", cli("gambit_auto", &ga))).clicked() {
                s.run_op("save_auto_simple", "gambit_auto", ga);
            }
            let ea = json!({"save": s.gam.path, "goal": "balanced", "write": true});
            if ui.add_enabled(has_save, egui::Button::new("Best equipment")).on_hover_text(format!("Equips the party from inventory and licenses; backs the save up first.\n{}", cli("equip_optimize", &ea))).clicked() {
                s.run_op("save_eq_simple", "equip_optimize", ea);
            }
        });
        ui.add_space(10.0);
        if th::primary(ui, "Open full Studio tools").on_hover_text("Pro mode: grids, layers, formulas, history (Tab)").clicked() {
            s.pro = true;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(s.hist_pos > 0, egui::Button::new("Undo")).clicked() {
                s.undo();
            }
            ui.label(RichText::new(format!("{} changes this session", s.hist_pos)).small().color(th::TEXT_FAINT));
        });
    });
}

// ---------------- Overlays: command palette and shortcuts

#[derive(Clone)]
enum Cmd {
    Go(Surface),
    Mode(usize),
    Pro,
    Undo,
    Redo,
    Compare,
    Record,
    Export(bool),
    Checkpoint,
    Action(usize),
    Op(String),
}

fn commands(s: &Studio) -> Vec<(String, String, Cmd)> {
    let mut v: Vec<(String, String, Cmd)> = vec![];
    for t in crate::layers::TABLES {
        v.push((format!("Open table: {}", t.1), "table".into(), Cmd::Go(Surface::Table(t.0.to_string()))));
    }
    for sf in [Surface::Shops, Surface::Find, Surface::Randomizer, Surface::Gambits, Surface::Equipment, Surface::Board, Surface::Balancer, Surface::Placement, Surface::Diff, Surface::Viewport, Surface::Actions, Surface::Tools] {
        v.push((format!("Go to: {}", sf.label()), sf.op().into(), Cmd::Go(sf)));
    }
    v.push(("Mode: Play".into(), "F5".into(), Cmd::Mode(0)));
    v.push(("Mode: Edit".into(), "F6".into(), Cmd::Mode(1)));
    v.push(("Mode: Review".into(), "F7".into(), Cmd::Mode(2)));
    v.push(("Toggle Simple / Pro".into(), "Tab".into(), Cmd::Pro));
    v.push(("Undo".into(), "Ctrl+Z".into(), Cmd::Undo));
    v.push(("Redo".into(), "Ctrl+Y".into(), Cmd::Redo));
    v.push(("Compare vanilla / modded".into(), "C".into(), Cmd::Compare));
    v.push(("Record / stop action".into(), "Ctrl+R".into(), Cmd::Record));
    v.push(("Export table as CSV".into(), "Ctrl+E".into(), Cmd::Export(false)));
    v.push(("Export table as JSON".into(), "Ctrl+Shift+E".into(), Cmd::Export(true)));
    v.push(("Save checkpoint".into(), "Ctrl+S".into(), Cmd::Checkpoint));
    for (i, a) in s.actions.iter().enumerate() {
        v.push((format!("Play action: {}", a.name), a.help.clone(), Cmd::Action(i)));
    }
    for (op, desc, _) in crate::ops::catalog() {
        v.push((format!("op {op}"), desc.to_string(), Cmd::Op(op.to_string())));
    }
    v
}

fn run_cmd(s: &mut Studio, c: Cmd) {
    match c {
        Cmd::Go(sf) => s.go(sf),
        Cmd::Mode(m) => s.set_mode(m),
        Cmd::Pro => s.pro = !s.pro,
        Cmd::Undo => s.undo(),
        Cmd::Redo => s.redo(),
        Cmd::Compare => s.compare = !s.compare,
        Cmd::Record => toggle_record(s),
        Cmd::Export(j) => {
            if let Surface::Table(k) = s.surface.clone() {
                s.run_op("export", "table_export", json!({"table": k, "format": if j { "json" } else { "csv" }}));
            }
        }
        Cmd::Checkpoint => s.checkpoint(),
        Cmd::Action(i) => s.play_action(i),
        Cmd::Op(op) => {
            open_op(s, op);
            return;
        }
    }
    s.deck.palette = false;
}

pub fn palette_done(s: &mut Studio, v: Value) {
    s.deck.palette_out = Some(short(&v));
    s.set_status("Op done.", false);
}

pub fn overlays(s: &mut Studio, ctx: &egui::Context) {
    if s.deck.palette {
        let w = 640.0;
        let pos = egui::pos2((ctx.content_rect().width() - w) / 2.0, 70.0);
        egui::Area::new(egui::Id::unique("palette")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new().fill(th::PANEL_BG).stroke(egui::Stroke::new(1.0, th::ACCENT)).corner_radius(8).inner_margin(10).shadow(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) }).show(ui, |ui| {
                ui.set_width(w);
                if let Some((op, mut fields)) = s.deck.form.clone() {
                    ui.horizontal(|ui| {
                        if ui.button("<").on_hover_text("Back to the list").clicked() {
                            s.deck.form = None;
                        }
                        ui.label(RichText::new(format!("op {op}")).strong().monospace());
                    });
                    let desc = crate::ops::catalog().into_iter().find(|c| c.0 == op).map(|c| c.1).unwrap_or("");
                    ui.label(RichText::new(desc).color(th::TEXT_DIM));
                    egui::Grid::new("form").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                        for f in fields.iter_mut() {
                            ui.label(RichText::new(format!("{}{}", f.0, if f.3 { " *" } else { "" })).color(if f.3 { th::TEXT } else { th::TEXT_DIM })).on_hover_text(&f.2);
                            ui.add(egui::TextEdit::singleline(&mut f.1).hint_text(f.2.chars().take(60).collect::<String>()).desired_width(460.0));
                            ui.end_row();
                        }
                    });
                    let mut a = json!({});
                    for f in &fields {
                        let t = f.1.trim();
                        if !t.is_empty() {
                            a[&f.0] = serde_json::from_str(t).unwrap_or(json!(t));
                        }
                    }
                    ui.horizontal(|ui| {
                        let mutates = snap_target(&op, &a).is_some();
                        if th::primary(ui, if mutates { "Run (undoable)" } else { "Run" }).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command) {
                            s.run_op("palette", &op, a.clone());
                        }
                        ui.label(RichText::new(cli(&op, &a)).monospace().small().color(th::TEXT_FAINT));
                    });
                    s.deck.form = Some((op, fields));
                    if let Some(o) = &s.deck.palette_out {
                        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                            ui.label(RichText::new(o).monospace().small().color(th::TEXT_DIM));
                        });
                    }
                    return;
                }
                let r = ui.add(egui::TextEdit::singleline(&mut s.deck.palette_q).hint_text("Type a command, a table, an action or an op").desired_width(w));
                r.request_focus();
                let q = s.deck.palette_q.to_lowercase();
                let all = commands(s);
                let hits: Vec<&(String, String, Cmd)> = all.iter().filter(|(l, d, _)| q.split_whitespace().all(|w| l.to_lowercase().contains(w) || d.to_lowercase().contains(w))).take(14).collect();
                if r.changed() {
                    s.deck.palette_sel = 0;
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    s.deck.palette_sel = (s.deck.palette_sel + 1).min(hits.len().saturating_sub(1));
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    s.deck.palette_sel = s.deck.palette_sel.saturating_sub(1);
                }
                let mut run = None;
                for (i, (l, d, c)) in hits.iter().enumerate() {
                    let on = i == s.deck.palette_sel;
                    let resp = ui.add(egui::Button::selectable(on, RichText::new(l).color(th::TEXT)).min_size(Vec2::new(w, 20.0)));
                    ui.painter().text(resp.rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, d.chars().take(70).collect::<String>(), egui::FontId::proportional(10.5), th::TEXT_FAINT);
                    if resp.clicked() {
                        run = Some(c.clone());
                    }
                }
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(h) = hits.get(s.deck.palette_sel) {
                        run = Some(h.2.clone());
                    }
                }
                if let Some(c) = run {
                    run_cmd(s, c);
                }
            });
        });
    }
    if s.deck.help {
        let w = 520.0;
        egui::Area::new(egui::Id::unique("help")).fixed_pos(egui::pos2((ctx.content_rect().width() - w) / 2.0, 90.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new().fill(th::PANEL_BG).stroke(egui::Stroke::new(1.0, th::LINE)).corner_radius(8).inner_margin(12).show(ui, |ui| {
                ui.set_width(w);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Shortcuts").strong().size(15.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            s.deck.help = false;
                        }
                    });
                });
                egui::Grid::new("keys").num_columns(2).striped(true).spacing([20.0, 3.0]).show(ui, |ui| {
                    for (k, d) in [
                        ("Ctrl+K", "Command palette: every op, table, tool and action"),
                        ("Ctrl+Z / Ctrl+Y", "Undo / redo (unlimited; History lists every step)"),
                        ("Ctrl+S", "Check the mod and add a checkpoint"),
                        ("Ctrl+F", "Search the outliner"),
                        ("Ctrl+H", "Find and replace across all data"),
                        ("F2", "Column formula on the grid"),
                        ("Ctrl+A", "Select every row shown"),
                        ("Click, Shift, Ctrl", "Select one, a range, or add rows"),
                        ("C", "Compare vanilla and modded"),
                        ("Ctrl+E (+Shift)", "Export the table as CSV (JSON)"),
                        ("Ctrl+R", "Record an action / stop and save it"),
                        ("Ctrl+1 … 6", "Data, Saves, Board, World, Mods, AI"),
                        ("F5 / F6 / F7", "Play, Edit, Review"),
                        ("Tab", "Simple or Pro"),
                        ("F1, Esc", "This sheet, close overlays"),
                    ] {
                        ui.label(RichText::new(k).monospace().color(th::ACCENT));
                        ui.label(RichText::new(d).color(th::TEXT_DIM));
                        ui.end_row();
                    }
                });
                ui.label(RichText::new("Hover any button to see the CLI op that does the same.").small().color(th::TEXT_FAINT));
            });
        });
    }
}

/// Opens the command palette on one op's form, with the active mod, save, table and map filled in.
pub fn open_op(s: &mut Studio, op: String) {
            let cat = crate::ops::catalog();
            let Some((_, _, schema)) = cat.iter().find(|c| c.0 == op) else { return };
            let req: Vec<String> = schema["required"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let mut fields = vec![];
            if let Some(p) = schema["properties"].as_object() {
                for (k, d) in p {
                    let pre = match k.as_str() {
                        "mod" => s.mod_id.clone(),
                        "save" => s.gam.path.clone(),
                        "table" => s.grid.key.clone(),
                        "map" => s.pl.map.clone(),
                        _ => String::new(),
                    };
                    let desc = d["description"].as_str().map(str::to_string).unwrap_or_else(|| d["type"].as_str().unwrap_or("").to_string());
                    fields.push((k.clone(), pre, desc, req.contains(k)));
                }
            }
            fields.sort_by_key(|f| !f.3);
            s.deck.form = Some((op, fields));
            s.deck.palette_out = None;
    s.deck.palette = true;
}
