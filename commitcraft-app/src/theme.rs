use egui::{Color32, Context, RichText, Stroke, Style, Ui, Visuals};

pub const BASE: Color32 = Color32::from_rgb(19, 21, 28);
pub const PANEL: Color32 = Color32::from_rgb(25, 28, 37);
pub const INSET: Color32 = Color32::from_rgb(31, 35, 46);
pub const BORDER: Color32 = Color32::from_rgb(48, 54, 71);
pub const TEXT: Color32 = Color32::from_rgb(233, 237, 246);
pub const MUTED: Color32 = Color32::from_rgb(159, 170, 193);
pub const ACCENT: Color32 = Color32::from_rgb(167, 151, 255);
pub const GREEN: Color32 = Color32::from_rgb(123, 220, 177);
pub const RED: Color32 = Color32::from_rgb(247, 143, 151);

pub fn apply(context: &Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = PANEL;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.extreme_bg_color = BASE;
    visuals.faint_bg_color = INSET;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(64, 53, 108);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    visuals.widgets.inactive.bg_fill = INSET;
    visuals.widgets.inactive.weak_bg_fill = INSET;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(52, 54, 76);
    visuals.widgets.hovered.weak_bg_fill = visuals.widgets.hovered.bg_fill;
    visuals.widgets.active.bg_fill = Color32::from_rgb(71, 60, 115);
    let mut style = Style {
        visuals,
        ..Style::default()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    context.set_global_style(style);
}

pub fn heading(ui: &mut Ui, title: &str, count: Option<usize>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(17.0).strong());
        if let Some(count) = count {
            ui.label(RichText::new(count.to_string()).small().color(MUTED));
        }
    });
}

pub fn empty(ui: &mut Ui, message: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(message).color(MUTED));
}

pub fn panel(fill: Color32, margin: i8) -> egui::Frame {
    egui::Frame::new().fill(fill).inner_margin(margin)
}

pub fn mark(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    let center = rect.center();
    let radius = size * 0.36;
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            center + egui::vec2(0.0, -radius),
            center + egui::vec2(radius, 0.0),
            center + egui::vec2(0.0, radius),
            center + egui::vec2(-radius, 0.0),
        ],
        ACCENT,
        Stroke::NONE,
    ));
}
