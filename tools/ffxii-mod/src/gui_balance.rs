// Mod Studio's Balancer tab: global percentage sliders for enemies, rewards and prices, written to
// the current mod by the balance op (a runtime Luau script plus price operation patches).
use crate::gui::{card, gold_button, heading, Studio};
use eframe::egui::{self, Color32, RichText};
use serde_json::{json, Value};

const MUTED: Color32 = Color32::from_rgb(158, 168, 184);
const GOLD_LIGHT: Color32 = Color32::from_rgb(248, 224, 164);

/// (name, enemy_hp, enemy_strength, xp, lp, prices)
const PRESETS: [(&str, [u32; 5]); 5] = [
    ("Original", [100, 100, 100, 100, 100]),
    ("Story mode", [60, 70, 150, 150, 80]),
    ("Fast leveling", [100, 100, 300, 300, 100]),
    ("Hard", [200, 140, 100, 100, 150]),
    ("Brutal", [400, 200, 80, 80, 200]),
];

#[derive(Default)]
pub struct BalanceUi {
    vals: [u32; 5],
    loaded: Option<String>,
    exists: bool,
}

pub fn on_start(s: &mut Studio) {
    if s.bal.loaded.as_deref() != Some(s.mod_id.as_str()) {
        s.bal.loaded = Some(s.mod_id.clone());
        s.bal.vals = [100; 5];
        if !s.mod_id.is_empty() {
            s.run_op("balance_show", "balance", json!({"mod": s.mod_id, "show": true}));
        }
    }
}

pub fn finish(s: &mut Studio, tag: &str, v: Value) {
    for (k, (key, ..)) in crate::balance::sliders().enumerate() {
        if let Some(x) = v["values"][*key].as_u64() {
            s.bal.vals[k] = x as u32;
        }
    }
    if tag == "balance_save" {
        s.bal.exists = true;
        s.set_status(format!("Balance saved to mod '{}'. Change it later here, in the launcher's Mods tab or in game (F5).", s.mod_id), false);
    } else {
        s.bal.exists = v["exists"].as_bool().unwrap_or(false);
    }
}

pub fn balance_tab(s: &mut Studio, ui: &mut egui::Ui) {
    on_start(s);
    heading(ui, "Balancer", "Global multipliers. 100% is the original game.");
    ui.add_space(6.0);
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Presets").color(MUTED));
            for (name, v) in PRESETS {
                if ui.selectable_label(s.bal.vals == v, name).clicked() {
                    s.bal.vals = v;
                }
            }
        });
    });
    ui.add_space(8.0);
    card(ui, |ui| {
        egui::Grid::new("bal_grid").num_columns(3).spacing([18.0, 14.0]).show(ui, |ui| {
            for (k, (_, label, lo, hi, help)) in crate::balance::sliders().enumerate() {
                ui.label(RichText::new(*label).size(15.5).color(GOLD_LIGHT));
                ui.add(egui::Slider::new(&mut s.bal.vals[k], *lo..=*hi).suffix("%").logarithmic(true).clamping(egui::SliderClamping::Always));
                ui.label(RichText::new(*help).color(MUTED).size(12.5));
                ui.end_row();
            }
        });
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let can = !s.mod_id.is_empty();
        if gold_button(ui, "Save balance").clicked() && can {
            let mut a = json!({"mod": s.mod_id});
            for (k, (key, ..)) in crate::balance::sliders().enumerate() {
                a[*key] = json!(s.bal.vals[k]);
            }
            s.run_op("balance_save", "balance", a);
        }
        ui.label(
            RichText::new(if s.mod_id.is_empty() {
                "Pick or create a mod at the top first.".to_string()
            } else if s.bal.exists {
                format!("Mod '{}' already has a balance; saving replaces it.", s.mod_id)
            } else {
                format!("Saves into mod '{}'.", s.mod_id)
            })
            .color(MUTED),
        );
    });
    ui.add_space(10.0);
    card(ui, |ui| {
        ui.label(RichText::new("How it works").color(GOLD_LIGHT));
        ui.label(RichText::new(
            "Enemy stats live in each area's own data, so enemies, EXP and LP are changed by a small script while you play: \
             enemies get their new HP and strength as an area loads, and each kill's EXP and LP are multiplied. \
             These four are also sliders in the launcher's Mods tab and the in-game Mods menu. \
             Shop prices are operation patches (x multiplier per item), so they stack with other mods that change prices. \
             Enemies in this release drop no gil; gil comes from selling loot.",
        ).color(MUTED));
    });
}
