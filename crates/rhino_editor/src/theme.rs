//! Внешний вид. Задача темы: не мешать. Тёмный спокойный фон, один акцентный
//! цвет, крупные отступы и мягкие скругления. Рамок минимум, разделение
//! панелей держится на разнице оттенков, а не на линиях.

use egui::{Color32, FontId, Margin, Rounding, Stroke, TextStyle, Visuals};

pub const BG: Color32 = Color32::from_rgb(20, 22, 26);
pub const PANEL: Color32 = Color32::from_rgb(27, 29, 34);
pub const SURFACE: Color32 = Color32::from_rgb(35, 38, 44);
pub const SURFACE_HI: Color32 = Color32::from_rgb(44, 48, 56);
pub const LINE: Color32 = Color32::from_rgb(46, 50, 58);
pub const TEXT: Color32 = Color32::from_rgb(222, 225, 230);
pub const MUTED: Color32 = Color32::from_rgb(132, 139, 150);
pub const ACCENT: Color32 = Color32::from_rgb(111, 155, 255);
pub const GOOD: Color32 = Color32::from_rgb(110, 205, 150);
pub const WARN: Color32 = Color32::from_rgb(240, 190, 90);
pub const BAD: Color32 = Color32::from_rgb(240, 110, 110);
pub const COND: Color32 = Color32::from_rgb(38, 44, 58);
pub const ACT: Color32 = Color32::from_rgb(36, 50, 46);

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.window_margin = Margin::same(16.0);
    style.spacing.menu_margin = Margin::same(8.0);
    style.spacing.indent = 18.0;
    style.spacing.scroll.floating = true;

    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(19.0)),
        (TextStyle::Body, FontId::proportional(14.5)),
        (TextStyle::Button, FontId::proportional(14.5)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.5)),
    ]
    .into();

    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(16, 17, 20);
    v.faint_bg_color = SURFACE;
    v.code_bg_color = Color32::from_rgb(16, 17, 20);
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.window_rounding = Rounding::same(14.0);
    v.menu_rounding = Rounding::same(10.0);
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.window_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 12.0),
        blur: 32.0,
        spread: 0.0,
        color: Color32::from_black_alpha(110),
    };
    v.popup_shadow = v.window_shadow;

    let r = Rounding::same(8.0);
    v.widgets.noninteractive.bg_fill = PANEL;
    v.widgets.noninteractive.weak_bg_fill = PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.noninteractive.rounding = r;

    v.widgets.inactive.bg_fill = SURFACE;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.rounding = r;

    v.widgets.hovered.bg_fill = SURFACE_HI;
    v.widgets.hovered.weak_bg_fill = SURFACE_HI;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.hovered.rounding = r;
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = ACCENT.linear_multiply(0.5);
    v.widgets.active.weak_bg_fill = ACCENT.linear_multiply(0.5);
    v.widgets.active.rounding = r;
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = SURFACE_HI;
    v.widgets.open.weak_bg_fill = SURFACE_HI;
    v.widgets.open.rounding = r;

    style.visuals = v;
    // Одинаковый стиль для светлой и тёмной системной темы:
    // редактор всегда выглядит так, как задумано.
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

/// Подпись секции: мелко, приглушённо, без лишних рамок.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text.to_uppercase()).size(11.0).color(MUTED).strong());
    ui.add_space(2.0);
}

pub fn muted(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).color(MUTED)
}

pub fn panel_frame() -> egui::Frame {
    egui::Frame::none().fill(PANEL).inner_margin(Margin::same(14.0))
}

pub fn card() -> egui::Frame {
    egui::Frame::none()
        .fill(SURFACE)
        .rounding(10.0)
        .inner_margin(Margin::same(10.0))
}
