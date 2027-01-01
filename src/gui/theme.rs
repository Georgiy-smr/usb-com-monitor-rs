use std::{env, fs, path::PathBuf};

use eframe::egui::{self, Color32, FontFamily, FontId, TextStyle};

pub(super) const BACKGROUND: Color32 = Color32::from_rgb(33, 33, 33);
const CONTROL: Color32 = Color32::from_rgb(48, 48, 50);
const HOVERED: Color32 = Color32::from_rgb(64, 63, 64);
const BORDER: Color32 = Color32::from_rgb(77, 75, 76);
pub(super) const TRAFFIC_BACKGROUND: Color32 = Color32::from_rgb(25, 25, 26);
const ACCENT: Color32 = Color32::from_rgb(255, 105, 0);
const ACCENT_FILL: Color32 = Color32::from_rgb(55, 40, 30);
const ACCENT_BORDER: Color32 = Color32::from_rgb(126, 67, 30);
pub(super) const SEND: Color32 = Color32::from_rgb(255, 139, 77);
pub(super) const RECEIVE: Color32 = Color32::from_rgb(136, 192, 230);
pub(super) const STOP: Color32 = Color32::from_rgb(241, 130, 126);

pub(super) fn accent_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(label).color(ACCENT))
        .fill(ACCENT_FILL)
        .stroke(egui::Stroke::new(1.0_f32, ACCENT_BORDER))
        .corner_radius(3)
}

pub(super) fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = CONTROL;
    visuals.extreme_bg_color = TRAFFIC_BACKGROUND;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(224);
    visuals.widgets.inactive.fg_stroke.color = Color32::from_gray(224);
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.bg_fill = CONTROL;
    visuals.widgets.inactive.weak_bg_fill = CONTROL;
    visuals.widgets.hovered.bg_fill = HOVERED;
    visuals.widgets.hovered.weak_bg_fill = HOVERED;
    visuals.widgets.hovered.bg_stroke.color = ACCENT;
    visuals.widgets.active.bg_stroke.color = ACCENT;
    visuals.selection.bg_fill = Color32::from_rgb(109, 57, 34);
    visuals.selection.stroke.color = ACCENT;
    ctx.set_visuals(visuals);
    let semibold = load_fonts(ctx);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        for (text, size, family) in [
            (TextStyle::Small, 12.0, FontFamily::Proportional),
            (TextStyle::Body, 14.0, FontFamily::Proportional),
            (TextStyle::Button, 14.0, semibold.clone()),
            (TextStyle::Heading, 18.0, semibold),
            (TextStyle::Monospace, 13.0, FontFamily::Monospace),
        ] {
            style.text_styles.insert(text, FontId::new(size, family));
        }
    });
}

fn load_fonts(ctx: &egui::Context) -> FontFamily {
    let semibold = FontFamily::Name("Segoe UI Semibold".into());
    let mut fonts = egui::FontDefinitions::default();
    if let Some(root) = env::var_os("SystemRoot") {
        let folder = PathBuf::from(root).join("Fonts");
        for (file, name, family) in [
            ("segoeui.ttf", "Segoe UI", FontFamily::Proportional),
            ("seguisb.ttf", "Segoe UI Semibold", semibold.clone()),
            ("consola.ttf", "Consolas", FontFamily::Monospace),
        ] {
            if let Ok(data) = fs::read(folder.join(file)) {
                fonts
                    .font_data
                    .insert(name.into(), egui::FontData::from_owned(data).into());
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, name.into());
            }
        }
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts
        .families
        .entry(semibold.clone())
        .or_default()
        .extend(fallback);
    ctx.set_fonts(fonts);
    semibold
}
