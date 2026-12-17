// Mod Studio's look: the Spira Studio palette (director-deck native_theme.rs, studio_dark) and its density.
// Flat panels, hairline borders, one blue accent, small-caps section labels, Segoe UI and Consolas.
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Vec2};

pub const BG: Color32 = Color32::from_rgb(20, 22, 26);
pub const TOP_BG: Color32 = Color32::from_rgb(29, 32, 38);
pub const PANEL_BG: Color32 = Color32::from_rgb(34, 37, 44);
pub const CARD_BG: Color32 = Color32::from_rgb(42, 46, 56);
pub const CARD_HOVER: Color32 = Color32::from_rgb(50, 55, 68);
pub const CARD_SEL: Color32 = Color32::from_rgb(44, 62, 94);
pub const FIELD_BG: Color32 = Color32::from_rgb(23, 25, 31);
pub const TEXT: Color32 = Color32::from_rgb(240, 242, 246);
pub const TEXT_DIM: Color32 = Color32::from_rgb(184, 190, 202);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(130, 137, 150);
pub const LINE: Color32 = Color32::from_rgb(84, 91, 105);
pub const LINE_SOFT: Color32 = Color32::from_rgb(53, 57, 68);
pub const ACCENT: Color32 = Color32::from_rgb(106, 166, 255);
pub const ON_ACCENT: Color32 = Color32::from_rgb(7, 17, 32);
pub const LIVE: Color32 = Color32::from_rgb(74, 222, 128);
pub const IDLE: Color32 = Color32::from_rgb(154, 163, 178);
pub const AGENT: Color32 = Color32::from_rgb(203, 181, 255);
pub const OK_BG: Color32 = Color32::from_rgb(18, 53, 36);
pub const OK_INK: Color32 = Color32::from_rgb(134, 239, 172);
pub const WARN_BG: Color32 = Color32::from_rgb(61, 44, 11);
pub const WARN_INK: Color32 = Color32::from_rgb(252, 211, 77);
pub const ERR_BG: Color32 = Color32::from_rgb(64, 26, 34);
pub const ERR_INK: Color32 = Color32::from_rgb(253, 164, 175);
pub const MODE_PLAY: Color32 = Color32::from_rgb(251, 191, 36);
pub const MODE_EDIT: Color32 = Color32::from_rgb(106, 166, 255);
pub const MODE_REVIEW: Color32 = Color32::from_rgb(45, 212, 191);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL_BG;
    v.window_fill = PANEL_BG;
    v.extreme_bg_color = FIELD_BG;
    v.faint_bg_color = CARD_BG;
    v.override_text_color = None;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(8);
    v.hyperlink_color = ACCENT;
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL_BG;
    w.noninteractive.weak_bg_fill = CARD_BG;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE_SOFT);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.bg_fill = CARD_BG;
    w.inactive.weak_bg_fill = CARD_BG;
    w.inactive.bg_stroke = Stroke::new(1.0, LINE_SOFT);
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.hovered.bg_fill = CARD_HOVER;
    w.hovered.weak_bg_fill = CARD_HOVER;
    w.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    w.active.bg_fill = CARD_SEL;
    w.active.weak_bg_fill = CARD_SEL;
    w.active.bg_stroke = Stroke::new(1.5, ACCENT);
    w.active.fg_stroke = Stroke::new(1.0, TEXT);
    w.open = w.active;
    for x in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        x.corner_radius = CornerRadius::same(5);
    }
    v.selection.bg_fill = Color32::from_rgb(52, 84, 140);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);
    let mut s = (*ctx.global_style()).clone();
    s.spacing.item_spacing = Vec2::new(5.0, 2.0);
    s.spacing.button_padding = Vec2::new(6.0, 1.0);
    s.spacing.interact_size = Vec2::new(26.0, 18.0);
    s.spacing.slider_width = 130.0;
    s.spacing.scroll.floating = false;
    s.spacing.scroll.bar_width = 6.0;
    s.spacing.scroll.dormant_background_opacity = 0.0;
    for (ts, size) in [
        (egui::TextStyle::Body, 12.5),
        (egui::TextStyle::Button, 12.5),
        (egui::TextStyle::Monospace, 12.0),
        (egui::TextStyle::Small, 11.0),
        (egui::TextStyle::Heading, 14.5),
    ] {
        if let Some(f) = s.text_styles.get_mut(&ts) {
            f.size = size;
        }
    }
    ctx.set_global_style(s);
}

/// Segoe UI and Consolas from the Windows font folder when present; egui's own fonts stay as fallback.
pub fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let mut any = false;
    for (name, path, fam) in [
        ("segoe", r"C:\Windows\Fonts\segoeui.ttf", egui::FontFamily::Proportional),
        ("consolas", r"C:\Windows\Fonts\consola.ttf", egui::FontFamily::Monospace),
    ] {
        if let Ok(b) = std::fs::read(path) {
            // Consolas sits higher than Segoe UI at the same size; lower it so both share a baseline in a row.
            let y = if name == "consolas" { 0.14 } else { 0.0 };
            let d = egui::FontData::from_owned(b).tweak(egui::FontTweak { y_offset_factor: y, ..Default::default() });
            f.font_data.insert(name.into(), std::sync::Arc::new(d));
            f.families.entry(fam).or_default().insert(0, name.into());
            any = true;
        }
    }
    if any {
        ctx.set_fonts(f);
    }
}

/// Small-caps section label ("INSPECTOR", "LAYERS").
pub fn section(ui: &mut egui::Ui, t: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(t.to_uppercase()).size(10.5).color(TEXT_FAINT).strong());
}

/// A panel block: card fill, hairline border.
pub fn block<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD_BG)
        .stroke(Stroke::new(1.0, LINE_SOFT))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| add(ui))
        .inner
}

/// The primary (accent-filled) button.
pub fn primary(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).color(ON_ACCENT).strong()).fill(ACCENT))
}

/// A badge chip ("GEAR", "2 MODS").
pub fn chip(ui: &mut egui::Ui, text: &str, bg: Color32, ink: Color32) -> egui::Response {
    let font = egui::FontId::proportional(10.0);
    let g = ui.painter().layout_no_wrap(text.to_string(), font, ink);
    let (r, resp) = ui.allocate_exact_size(g.size() + Vec2::new(8.0, 3.0), egui::Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(3), bg);
    ui.painter().galley(r.min + Vec2::new(4.0, 1.5), g, ink);
    resp
}

/// A segmented control; returns the clicked index if it changed.
pub fn segmented(ui: &mut egui::Ui, items: &[(&str, Color32)], sel: usize, tips: &[&str]) -> Option<usize> {
    let mut out = None;
    egui::Frame::new().fill(FIELD_BG).stroke(Stroke::new(1.0, LINE_SOFT)).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            for (i, (t, col)) in items.iter().enumerate() {
                let on = i == sel;
                let txt = RichText::new(*t).color(if on { ON_ACCENT } else { TEXT_DIM }).strong();
                let b = egui::Button::new(txt).fill(if on { *col } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).corner_radius(CornerRadius::same(4));
                let mut r = ui.add(b);
                if let Some(tp) = tips.get(i) {
                    r = r.on_hover_text(*tp);
                }
                if r.clicked() && !on {
                    out = Some(i);
                }
            }
        });
    });
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Sword,
    Shield,
    Helm,
    Armor,
    Ring,
    Potion,
    Magick,
    Gear,
    Card,
    Shop,
    Chest,
    Dice,
    Sliders,
    Person,
    Gambit,
    Data,
    Saves,
    Board,
    World,
    Mods,
    Ai,
    Undo,
    Redo,
    Compare,
    Save,
    Search,
    Command,
    Eye,
    Select,
    Formula,
    Find,
    Export,
    Import,
    Record,
    Play,
}

/// Vector rail and tool icons, drawn with strokes so they stay crisp at any scale.
pub fn icon(p: &egui::Painter, r: Rect, k: Icon, col: Color32) {
    let c = r.center();
    let s = r.width().min(r.height()) * 0.3;
    let st = Stroke::new((r.width() * 0.055).clamp(1.1, 1.6), col);
    let pt = |x: f32, y: f32| Pos2::new(c.x + x * s, c.y + y * s);
    let line = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], st);
    };
    let shape = |v: &[(f32, f32)], fill: f32| {
        let pts: Vec<Pos2> = v.iter().map(|q| pt(q.0, q.1)).collect();
        p.add(egui::Shape::convex_polygon(pts, col.gamma_multiply(fill), st));
    };
    let boxed = |a: (f32, f32), b: (f32, f32)| {
        p.rect_stroke(Rect::from_two_pos(pt(a.0, a.1), pt(b.0, b.1)), 1.0, st, egui::StrokeKind::Middle);
    };
    match k {
        Icon::Sword => {
            shape(&[(1.05, -1.05), (0.95, -0.55), (-0.3, 0.6), (-0.6, 0.3), (0.55, -0.95)], 0.35);
            line(pt(-0.85, 0.05), pt(-0.05, 0.85));
            line(pt(-0.5, 0.5), pt(-1.0, 1.0));
        }
        Icon::Shield => shape(&[(-0.85, -0.9), (0.85, -0.9), (0.8, 0.15), (0.0, 1.05), (-0.8, 0.15)], 0.3),
        Icon::Helm => {
            shape(&[(-0.9, 0.4), (-0.85, -0.3), (-0.4, -0.9), (0.4, -0.9), (0.85, -0.3), (0.9, 0.4)], 0.3);
            line(pt(-1.05, 0.4), pt(1.05, 0.4));
            line(pt(0.0, -0.2), pt(0.0, 0.95));
        }
        Icon::Armor => {
            shape(&[(-0.6, -0.1), (0.6, -0.1), (0.55, 1.0), (-0.55, 1.0)], 0.3);
            for f in [-1.0, 1.0] {
                line(pt(f * 0.6, -0.1), pt(f * 1.05, -0.2));
                line(pt(f * 1.05, -0.2), pt(f * 0.75, -0.95));
                line(pt(f * 0.75, -0.95), pt(f * 0.3, -0.95));
                line(pt(f * 0.3, -0.95), pt(0.0, -0.55));
            }
        }
        Icon::Ring => {
            p.circle_stroke(pt(0.0, 0.35), 0.65 * s, st);
            shape(&[(-0.4, -0.75), (0.0, -1.1), (0.4, -0.75), (0.0, -0.3)], 0.6);
        }
        Icon::Potion => {
            shape(&[(-0.3, -0.25), (0.3, -0.25), (0.8, 0.6), (0.55, 1.0), (-0.55, 1.0), (-0.8, 0.6)], 0.35);
            boxed((-0.3, -1.0), (0.3, -0.25));
        }
        Icon::Magick => {
            shape(&[(0.0, -1.1), (0.55, -0.1), (0.6, 0.5), (0.3, 1.0), (-0.3, 1.0), (-0.6, 0.5), (-0.55, -0.1)], 0.3);
            shape(&[(0.0, 0.1), (0.25, 0.6), (0.0, 0.95), (-0.25, 0.6)], 0.8);
        }
        Icon::Gear => {
            p.circle_stroke(c, 0.62 * s, st);
            p.circle_filled(c, 0.2 * s, col);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                line(pt(a.cos() * 0.65, a.sin() * 0.65), pt(a.cos() * 1.05, a.sin() * 1.05));
            }
        }
        Icon::Card => {
            boxed((-1.0, -0.7), (1.0, 0.7));
            p.circle_filled(pt(-0.5, -0.1), 0.22 * s, col);
            line(pt(0.05, -0.2), pt(0.7, -0.2));
            line(pt(0.05, 0.2), pt(0.7, 0.2));
        }
        Icon::Shop => {
            shape(&[(-0.8, -0.3), (0.8, -0.3), (0.95, 1.0), (-0.95, 1.0)], 0.3);
            line(pt(-0.4, -0.3), pt(-0.35, -0.95));
            line(pt(-0.35, -0.95), pt(0.35, -0.95));
            line(pt(0.35, -0.95), pt(0.4, -0.3));
        }
        Icon::Chest => {
            shape(&[(-1.0, -0.2), (-0.8, -0.8), (0.8, -0.8), (1.0, -0.2)], 0.4);
            boxed((-1.0, -0.2), (1.0, 0.85));
            p.circle_filled(pt(0.0, 0.1), 0.2 * s, col);
        }
        Icon::Dice => {
            boxed((-0.85, -0.85), (0.85, 0.85));
            for (x, y) in [(-0.4, -0.4), (0.4, 0.4), (0.0, 0.0), (0.4, -0.4), (-0.4, 0.4)] {
                p.circle_filled(pt(x, y), 0.15 * s, col);
            }
        }
        Icon::Sliders => {
            for (y, x) in [(-0.7, 0.4), (0.0, -0.4), (0.7, 0.15)] {
                line(pt(-1.0, y), pt(1.0, y));
                p.circle_filled(pt(x, y), 0.24 * s, col);
            }
        }
        Icon::Person => {
            p.circle_stroke(pt(0.0, -0.5), 0.45 * s, st);
            shape(&[(-0.9, 1.0), (-0.65, 0.35), (-0.25, 0.15), (0.25, 0.15), (0.65, 0.35), (0.9, 1.0)], 0.3);
        }
        Icon::Gambit => {
            for y in [-0.7, 0.0, 0.7] {
                p.circle_filled(pt(-0.8, y), 0.16 * s, col);
                line(pt(-0.35, y), pt(1.0, y));
            }
        }
        Icon::Data => {
            p.rect_stroke(Rect::from_two_pos(pt(-1.0, -0.9), pt(1.0, 0.9)), 1.5, st, egui::StrokeKind::Middle);
            line(pt(-1.0, -0.3), pt(1.0, -0.3));
            line(pt(-1.0, 0.3), pt(1.0, 0.3));
            line(pt(-0.3, -0.9), pt(-0.3, 0.9));
        }
        Icon::Saves => {
            // A save crystal: a tall diamond.
            let pts = vec![pt(0.0, -1.05), pt(0.62, -0.15), pt(0.0, 1.05), pt(-0.62, -0.15)];
            p.add(egui::Shape::closed_line(pts, st));
            line(pt(-0.62, -0.15), pt(0.62, -0.15));
        }
        Icon::Board => {
            for i in 0..3 {
                for j in 0..3 {
                    let o = Vec2::new(-0.95 + i as f32 * 0.7, -0.95 + j as f32 * 0.7) * s;
                    let rr = Rect::from_min_size(c + o, Vec2::splat(0.5 * s));
                    if (i + j) % 2 == 0 {
                        p.rect_filled(rr, 1.0, col);
                    } else {
                        p.rect_stroke(rr, 1.0, Stroke::new(1.0, col), egui::StrokeKind::Middle);
                    }
                }
            }
        }
        Icon::World => {
            let head = pt(0.0, -0.3);
            p.circle_stroke(head, 0.55 * s, st);
            p.circle_filled(head, 0.18 * s, col);
            line(pt(-0.4, 0.05), pt(0.0, 1.0));
            line(pt(0.4, 0.05), pt(0.0, 1.0));
        }
        Icon::Mods => {
            for (k, y) in [(0, -0.55f32), (1, 0.0), (2, 0.55)] {
                let pts = vec![pt(0.0, y - 0.45), pt(1.0, y), pt(0.0, y + 0.45), pt(-1.0, y)];
                if k == 0 {
                    p.add(egui::Shape::convex_polygon(pts, col.gamma_multiply(0.35), st));
                } else {
                    p.add(egui::Shape::closed_line(pts, st));
                }
            }
        }
        Icon::Ai => {
            let star = |cx: f32, cy: f32, rr: f32| {
                let pts: Vec<Pos2> = (0..8)
                    .map(|i| {
                        let a = i as f32 * std::f32::consts::FRAC_PI_4;
                        let l = if i % 2 == 0 { rr } else { rr * 0.32 };
                        pt(cx + a.cos() * l, cy + a.sin() * l)
                    })
                    .collect();
                p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
            };
            star(-0.25, 0.15, 0.85);
            star(0.65, -0.6, 0.4);
        }
        Icon::Undo | Icon::Redo => {
            let f = if k == Icon::Undo { 1.0 } else { -1.0 };
            let pts: Vec<Pos2> = (0..=14).map(|i| {
                let a = std::f32::consts::PI * (1.0 - i as f32 / 14.0);
                pt(f * (0.2 + a.cos() * 0.75), 0.35 - a.sin() * 0.85)
            }).collect();
            p.add(egui::Shape::line(pts, st));
            let head = vec![pt(f * -1.05, 0.2), pt(f * -0.05, 0.2), pt(f * -0.55, 0.9)];
            p.add(egui::Shape::convex_polygon(head, col, Stroke::NONE));
        }
        Icon::Command => {
            line(pt(-0.9, -0.6), pt(-0.2, 0.0));
            line(pt(-0.2, 0.0), pt(-0.9, 0.6));
            line(pt(0.1, 0.7), pt(0.95, 0.7));
        }
        Icon::Compare => {
            p.rect_stroke(Rect::from_two_pos(pt(-1.0, -0.8), pt(1.0, 0.8)), 1.5, st, egui::StrokeKind::Middle);
            p.rect_filled(Rect::from_two_pos(pt(-1.0, -0.8), pt(0.0, 0.8)), 1.5, col.gamma_multiply(0.45));
            line(pt(0.0, -1.05), pt(0.0, 1.05));
        }
        Icon::Save => {
            p.rect_stroke(Rect::from_two_pos(pt(-0.9, -0.9), pt(0.9, 0.9)), 1.5, st, egui::StrokeKind::Middle);
            p.rect_filled(Rect::from_two_pos(pt(-0.5, -0.9), pt(0.5, -0.35)), 1.0, col);
            p.rect_stroke(Rect::from_two_pos(pt(-0.55, 0.15), pt(0.55, 0.9)), 1.0, Stroke::new(1.0, col), egui::StrokeKind::Middle);
        }
        Icon::Search | Icon::Find => {
            p.circle_stroke(pt(-0.2, -0.2), 0.6 * s, st);
            line(pt(0.25, 0.25), pt(0.9, 0.9));
        }
        Icon::Eye => {
            let up: Vec<Pos2> = (0..=12).map(|i| {
                let t = i as f32 / 12.0 * 2.0 - 1.0;
                pt(t, -(1.0 - t * t) * 0.55)
            }).collect();
            let dn: Vec<Pos2> = up.iter().map(|q| Pos2::new(q.x, c.y + (c.y - q.y))).collect();
            p.add(egui::Shape::line(up, st));
            p.add(egui::Shape::line(dn, st));
            p.circle_filled(c, 0.28 * s, col);
        }
        Icon::Select => {
            let pts = vec![pt(-0.6, -0.95), pt(0.65, 0.25), pt(0.05, 0.3), pt(-0.3, 0.95)];
            p.add(egui::Shape::convex_polygon(pts, col.gamma_multiply(0.35), st));
        }
        Icon::Formula => {
            p.text(c, egui::Align2::CENTER_CENTER, "fx", egui::FontId::proportional(s * 2.0), col);
        }
        Icon::Export | Icon::Import => {
            p.rect_stroke(Rect::from_two_pos(pt(-0.9, -0.1), pt(0.9, 0.95)), 1.5, st, egui::StrokeKind::Middle);
            let (a, b) = if k == Icon::Export { (pt(0.0, 0.45), pt(0.0, -1.05)) } else { (pt(0.0, -1.05), pt(0.0, 0.45)) };
            line(a, b);
            line(b, b + Vec2::new(-0.35 * s, if k == Icon::Export { 0.35 } else { -0.35 } * s));
            line(b, b + Vec2::new(0.35 * s, if k == Icon::Export { 0.35 } else { -0.35 } * s));
        }
        Icon::Record => {
            p.circle_stroke(c, 0.85 * s, st);
            p.circle_filled(c, 0.5 * s, col);
        }
        Icon::Play => {
            let pts = vec![pt(-0.6, -0.9), pt(0.9, 0.0), pt(-0.6, 0.9)];
            p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
    }
}

/// A square icon button for the rail and tool strip.
pub fn icon_button(ui: &mut egui::Ui, k: Icon, on: bool, size: f32, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    let p = ui.painter();
    let fill = if on { CARD_SEL } else if resp.hovered() { CARD_HOVER } else { Color32::TRANSPARENT };
    p.rect_filled(r, CornerRadius::same(5), fill);
    if on {
        p.rect_stroke(r, CornerRadius::same(5), Stroke::new(1.0, ACCENT), egui::StrokeKind::Inside);
    }
    icon(p, r, k, if on { ACCENT } else if resp.hovered() { TEXT } else { TEXT_DIM });
    resp.on_hover_text(tip)
}

/// Run a panel's contents inside exactly the space the panel has. Contents that ask for more are clipped instead
/// of growing a resizable panel a little every frame.
pub fn pinned<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let rect = ui.available_rect_before_wrap();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
    let r = add(&mut child);
    ui.advance_cursor_after_rect(rect);
    r
}

/// A fixed-width, left-aligned, truncated text cell, so rows line up as columns.
pub fn cell(ui: &mut egui::Ui, w: f32, text: RichText, sense: egui::Sense) -> egui::Response {
    let h = ui.available_height().min(20.0);
    ui.allocate_ui_with_layout(Vec2::new(w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(w);
        ui.add(egui::Label::new(text).truncate().sense(sense))
    })
    .inner
}

/// A zoomable, pannable view of a 2D work surface (the license board, a chest map). Until the user
/// zooms or pans it keeps fitting its content to the space it has.
#[derive(Default, Clone)]
pub struct View {
    scale: f32,
    center: [f64; 2],
    moved: bool,
}

impl View {
    pub fn fit(&mut self) {
        self.moved = false;
    }
    /// Pixels per content unit.
    pub fn scale(&self) -> f32 {
        self.scale
    }
    pub fn zoom(&mut self, k: f32) {
        self.scale *= k;
        self.moved = true;
    }
    pub fn px(&self, rect: egui::Rect, x: f64, y: f64) -> egui::Pos2 {
        rect.center() + Vec2::new((x - self.center[0]) as f32, (y - self.center[1]) as f32) * self.scale
    }
    pub fn at(&self, rect: egui::Rect, q: egui::Pos2) -> (f64, f64) {
        let d = (q - rect.center()) / self.scale.max(1e-6);
        (self.center[0] + d.x as f64, self.center[1] + d.y as f64)
    }
    /// Fills the space left, draws the backdrop and handles wheel zoom (around the pointer), drag to
    /// pan and double-click to fit. `bounds` is the content's x0, y0, x1, y1.
    pub fn canvas(&mut self, ui: &mut egui::Ui, bounds: [f64; 4], max_scale: f32) -> (egui::Rect, egui::Response) {
        let size = ui.available_size().max(Vec2::splat(120.0));
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        ui.painter().rect(rect, 4, BG, Stroke::new(1.0, LINE_SOFT), egui::StrokeKind::Inside);
        let (w, h) = ((bounds[2] - bounds[0]).max(1e-3), (bounds[3] - bounds[1]).max(1e-3));
        let fit = ((rect.width() as f64 / w).min(rect.height() as f64 / h) as f32).min(max_scale);
        if resp.double_clicked() {
            self.fit();
        }
        if !self.moved || self.scale <= 0.0 {
            self.scale = fit;
            self.center = [(bounds[0] + bounds[2]) / 2.0, (bounds[1] + bounds[3]) / 2.0];
        }
        if resp.dragged() {
            let d = resp.drag_delta() / self.scale;
            self.center[0] -= d.x as f64;
            self.center[1] -= d.y as f64;
            self.moved = true;
        }
        if let Some(q) = ui.ctx().pointer_latest_pos().filter(|q| rect.contains(*q)) {
            let wheel = ui.input(|i| i.smooth_scroll_delta().y);
            if wheel != 0.0 {
                let (x, y) = self.at(rect, q);
                self.scale *= (wheel / 240.0).exp();
                self.scale = self.scale.clamp(fit * 0.5, max_scale.max(fit));
                let d = (q - rect.center()) / self.scale;
                self.center = [x - d.x as f64, y - d.y as f64];
                self.moved = true;
            }
        }
        self.scale = self.scale.clamp(fit * 0.5, max_scale.max(fit));
        (rect, resp)
    }
    /// Zoom buttons for a toolbar.
    pub fn buttons(&mut self, ui: &mut egui::Ui) {
        if ui.small_button("-").on_hover_text("Zoom out (mouse wheel)").clicked() {
            self.zoom(1.0 / 1.25);
        }
        if ui.small_button("+").on_hover_text("Zoom in (mouse wheel)").clicked() {
            self.zoom(1.25);
        }
        if ui.small_button("Fit").on_hover_text("Fit everything (double-click the background)").clicked() {
            self.fit();
        }
    }
}
