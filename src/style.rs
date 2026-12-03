//! The app's look: a dark theme with a warm accent, and a little more breathing room
//! than egui's defaults. Applied once at startup from `main.rs`.

use egui::{Color32, Stroke, Vec2};

/// Page background, also used in `index.html` and `assets/manifest.json`.
pub const BACKGROUND: Color32 = Color32::from_rgb(0x14, 0x16, 0x1f);
/// Backdrop behind the rendered fractal.
pub const CANVAS: Color32 = Color32::from_rgb(0x0b, 0x0c, 0x10);
/// Accent for links, selections and highlights.
pub const ACCENT: Color32 = Color32::from_rgb(0xf2, 0x99, 0x4a);
/// Secondary text, such as hints under headings.
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0x9c, 0xa5);

pub fn apply(ctx: &egui::Context) {
    // Always use the dark theme, whatever the system preference.
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKGROUND;
        visuals.window_fill = BACKGROUND;
        visuals.extreme_bg_color = CANVAS;
        visuals.hyperlink_color = ACCENT;
        visuals.selection.bg_fill = ACCENT.linear_multiply(0.45);
        visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT.linear_multiply(0.7));
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);

        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.slider_width = 180.0;
    });
}
