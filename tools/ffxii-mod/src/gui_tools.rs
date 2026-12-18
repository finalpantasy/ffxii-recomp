// Mod Studio's tools page: the twenty modding tools as cards. Each card lists its ops; clicking one opens that op's
// form in the command palette, so every tool works here the same way it does in the CLI, MCP and the JSON API.
use crate::gui::Studio;
use crate::theme as th;
use eframe::egui::{self, RichText};

/// (module, title, what it is for), in the owner's order.
const TOOLS: [(&str, &str, &str); 20] = [
    ("live", "Live editor", "Change item and enemy fields while the game runs, through the dev port; keep a change as a patch."),
    ("boardx", "License boards", "Fill, mirror, shift, check and export license boards (the Jobs page edits them cell by cell)."),
    ("mapview", "Map placements", "Chests, NPCs and spawns placed on a map, as a list or a top-down picture."),
    ("events", "Events and cutscenes", "An event script's lines and timing as a timeline; edit the confirmed parts."),
    ("gambit_build", "Gambit builder", "Every gambit condition in plain words; build a gambit list from simple rules."),
    ("formulas", "Formulas", "Damage, steal, EXP and LP formulas at named stages, written as a script mod."),
    ("textlive", "Text editor", "Find and edit game text and see it in the running game."),
    ("textures", "Texture workbench", "Export textures to PNG, edit them, and bring them back by hash."),
    ("models", "Model swap", "Show one character or monster with another's model, with a compatibility check."),
    ("sound", "Sound banks", "List, export and replace sound bank entries and music."),
    ("conflicts", "Conflicts", "Which mods change the same things, who wins, and a fix for each overlap."),
    ("package", "Package for Nexus", "Check mod.ini and files, write a readme and zip the mod."),
    ("testrun", "Mod test runner", "Load each mod in a hidden, muted game and report errors."),
    ("saveedit", "Save editor", "Edit gil, items, stats and more in a save, with undo."),
    ("drops", "Drop simulator", "Drop, steal, poach and chest odds, and a simulation of many tries."),
    ("sheets", "Balance spreadsheet", "Every table out to CSV and back in as patch lines."),
    ("translate", "Translation kit", "Export text for translators, import translations, see coverage."),
    ("helper", "AI helper", "Say what you want in plain words and get the ops that do it; every tool is also on MCP."),
    ("profiler", "Mod profiler", "How much time each mod's hooks take in the running game."),
    ("rebase", "Mod updater", "Carry a mod's patches over to a new game or tool version and list what needs attention."),
];

pub fn tools_surface(s: &mut Studio, ui: &mut egui::Ui) {
    crate::gui::heading(ui, "Modding tools", "each tool is a set of ops: click one to fill in its form and run it on the active mod");
    let groups = crate::tools::groups();
    let cat = crate::ops::catalog();
    let mut open = None;
    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        let w = ui.available_width();
        let cols = ((w / 360.0).floor() as usize).clamp(1, 4);
        let cw = (w - 12.0 * (cols as f32 - 1.0)) / cols as f32 - 4.0;
        for row in TOOLS.chunks(cols).enumerate() {
            ui.horizontal_top(|ui| {
                for (k, (m, title, what)) in row.1.iter().enumerate() {
                    let n = row.0 * cols + k + 1;
                    let ops: &[&str] = groups.iter().find(|g| g.0 == *m).map(|g| g.1.as_slice()).unwrap_or(&[]);
                    ui.vertical(|ui| {
                        ui.set_width(cw);
                        th::block(ui, |ui| {
                            ui.set_width(cw - 16.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{n:02}")).monospace().color(th::TEXT_FAINT));
                                ui.label(RichText::new(*title).strong().color(th::TEXT));
                            });
                            ui.label(RichText::new(*what).color(th::TEXT_DIM));
                            ui.add_space(2.0);
                            if ops.is_empty() {
                                ui.label(RichText::new("Not built yet").small().color(th::TEXT_FAINT));
                            }
                            ui.horizontal_wrapped(|ui| {
                                for op in ops {
                                    let desc = cat.iter().find(|c| c.0 == *op).map(|c| c.1).unwrap_or("");
                                    if ui.button(RichText::new(*op).monospace().small()).on_hover_text(desc).clicked() {
                                        open = Some(op.to_string());
                                    }
                                }
                            });
                        });
                    });
                }
            });
            ui.add_space(8.0);
        }
    });
    if let Some(op) = open {
        crate::gui_deck::open_op(s, op);
    }
}
