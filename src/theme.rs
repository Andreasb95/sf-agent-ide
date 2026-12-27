use eframe::egui::{self, Color32, CornerRadius, Stroke};

#[derive(Clone, Copy)]
pub struct CobaltForgePalette {
    pub surface: Color32,
    pub surface_lowest: Color32,
    pub surface_low: Color32,
    pub surface_container: Color32,
    pub surface_high: Color32,
    pub outline_variant: Color32,
    pub primary: Color32,
    pub primary_container: Color32,
    pub on_primary: Color32,
    pub secondary: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
}

impl CobaltForgePalette {
    pub fn dark() -> Self {
        Self {
            surface: Color32::from_rgb(0x10, 0x14, 0x1A),
            surface_lowest: Color32::from_rgb(0x0A, 0x0E, 0x14),
            surface_low: Color32::from_rgb(0x16, 0x1B, 0x22),
            surface_container: Color32::from_rgb(0x1C, 0x20, 0x26),
            surface_high: Color32::from_rgb(0x26, 0x2A, 0x31),
            outline_variant: Color32::from_rgb(0x2B, 0x30, 0x3C),
            primary: Color32::from_rgb(0xAD, 0xC6, 0xFF),
            primary_container: Color32::from_rgb(0x4D, 0x8E, 0xFF),
            on_primary: Color32::from_rgb(0x00, 0x2E, 0x6A),
            secondary: Color32::from_rgb(0xFF, 0xB9, 0x5F),
            success: Color32::from_rgb(0x4A, 0xDE, 0x80),
            warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
            error: Color32::from_rgb(0xFF, 0xB4, 0xAB),
            on_surface: Color32::from_rgb(0xDF, 0xE2, 0xEB),
            on_surface_variant: Color32::from_rgb(0xA8, 0xAB, 0xB4),
        }
    }

    pub fn light() -> Self {
        Self {
            surface: Color32::from_rgb(0xF6, 0xF8, 0xFB),
            surface_lowest: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_low: Color32::from_rgb(0xEE, 0xF2, 0xF6),
            surface_container: Color32::from_rgb(0xE5, 0xEA, 0xF0),
            surface_high: Color32::from_rgb(0xD8, 0xE0, 0xEA),
            outline_variant: Color32::from_rgb(0xCB, 0xD5, 0xE1),
            primary: Color32::from_rgb(0x1D, 0x4E, 0xD8),
            primary_container: Color32::from_rgb(0x25, 0x63, 0xEB),
            on_primary: Color32::WHITE,
            secondary: Color32::from_rgb(0xB4, 0x53, 0x09),
            success: Color32::from_rgb(0x15, 0x80, 0x3D),
            warning: Color32::from_rgb(0xB4, 0x53, 0x09),
            error: Color32::from_rgb(0xB9, 0x1C, 0x1C),
            on_surface: Color32::from_rgb(0x0F, 0x17, 0x2A),
            on_surface_variant: Color32::from_rgb(0x47, 0x55, 0x69),
        }
    }
}

pub fn apply_cobalt_forge_visuals(ctx: &egui::Context, dark_mode: bool) -> CobaltForgePalette {
    let p = if dark_mode {
        CobaltForgePalette::dark()
    } else {
        CobaltForgePalette::light()
    };

    let mut visuals = if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.surface_low;
    visuals.window_fill = p.surface_high;
    visuals.extreme_bg_color = p.surface_lowest;
    visuals.faint_bg_color = p.surface_container;
    visuals.selection.bg_fill = p.primary_container;
    visuals.selection.stroke = Stroke::new(1.0, p.primary);

    visuals.widgets.noninteractive.bg_fill = p.surface_low;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.outline_variant);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.on_surface);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = p.surface_container;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.outline_variant);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.on_surface);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = p.surface_high;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.primary);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.on_surface);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);

    visuals.widgets.active.bg_fill = p.primary_container;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.on_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);

    ctx.set_visuals(visuals);
    p
}
