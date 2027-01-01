use eframe::egui::{self, Color32};

pub(super) const BACKGROUND: Color32 = Color32::from_rgb(33, 33, 33);
const CONTROL: Color32 = Color32::from_rgb(48, 48, 50);
const HOVERED: Color32 = Color32::from_rgb(64, 63, 64);
const BORDER: Color32 = Color32::from_rgb(77, 75, 76);
pub(super) const TRAFFIC_BACKGROUND: Color32 = Color32::from_rgb(25, 25, 26);
pub(super) const ACCENT: Color32 = Color32::from_rgb(255, 139, 77);
pub(super) const RECEIVE: Color32 = Color32::from_rgb(136, 192, 230);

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
    visuals.widgets.inactive.bg_fill = CONTROL;
    visuals.widgets.inactive.weak_bg_fill = CONTROL;
    visuals.widgets.hovered.bg_fill = HOVERED;
    visuals.widgets.hovered.weak_bg_fill = HOVERED;
    visuals.widgets.hovered.bg_stroke.color = ACCENT;
    visuals.widgets.active.bg_stroke.color = ACCENT;
    visuals.selection.bg_fill = Color32::from_rgb(109, 57, 34);
    visuals.selection.stroke.color = ACCENT;
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
    });
}
