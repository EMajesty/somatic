use egui::{Color32, CornerRadius, Margin, Stroke, Style, Visuals};

pub const BG_CANVAS: Color32 = Color32::from_rgb(15, 18, 24);
pub const BG_PANEL: Color32 = Color32::from_rgb(22, 26, 34);
pub const BG_SURFACE: Color32 = Color32::from_rgb(30, 35, 46);
pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(48, 56, 72);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(226, 232, 240);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(142, 154, 174);
pub const ACCENT_CYAN: Color32 = Color32::from_rgb(56, 189, 248);
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 158, 11);
pub const ACCENT_EMERALD: Color32 = Color32::from_rgb(52, 211, 153);
pub const ACCENT_ROSE: Color32 = Color32::from_rgb(248, 113, 113);
pub const ACCENT_VIOLET: Color32 = Color32::from_rgb(167, 139, 250);

pub fn apply_engineering_theme(ctx: &egui::Context) {
    let mut style = Style::default();
    let mut visuals = Visuals::dark();

    visuals.window_fill = BG_PANEL;
    visuals.panel_fill = BG_PANEL;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.faint_bg_color = BG_SURFACE;
    visuals.code_bg_color = Color32::from_rgb(18, 22, 30);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(3);

    visuals.widgets.inactive.bg_fill = BG_SURFACE;
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(34, 40, 52);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(3);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 52, 68);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 52, 68);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(3);

    visuals.widgets.active.bg_fill = Color32::from_rgb(36, 68, 96);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_CYAN);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(3);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(56, 189, 248, 56);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_CYAN);

    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    visuals.window_corner_radius = CornerRadius::same(4);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(7.0, 3.0);
    style.spacing.window_margin = Margin::same(8);
    style.spacing.indent = 14.0;
    style.spacing.scroll.bar_width = 7.0;

    ctx.set_style(style);
}

pub fn dock_style(egui_style: &Style) -> egui_dock::Style {
    let mut style = egui_dock::Style::from_egui(egui_style);
    style.tab_bar.bg_fill = Color32::from_rgb(17, 20, 27);
    style.tab_bar.hline_color = BORDER_HAIRLINE;
    style.tab_bar.height = 25.0;
    style.tab.active.bg_fill = BG_PANEL;
    style.tab.active.text_color = TEXT_PRIMARY;
    style.tab.active.outline_color = BORDER_HAIRLINE;
    style.tab.inactive.bg_fill = Color32::from_rgb(18, 21, 28);
    style.tab.inactive.text_color = TEXT_MUTED;
    style.tab.focused.bg_fill = BG_PANEL;
    style.tab.focused.text_color = ACCENT_CYAN;
    style.tab.focused.outline_color = ACCENT_CYAN;
    style.separator.width = 2.0;
    style.separator.color_idle = BORDER_HAIRLINE;
    style.separator.color_hovered = ACCENT_CYAN;
    style.separator.color_dragged = ACCENT_AMBER;
    style.main_surface_border_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    style
}

pub fn rgb_to_color32(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}
