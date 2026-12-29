use eframe::egui::{self, Color32, CornerRadius, Margin, Shadow, Stroke};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdeThemePreset {
    #[default]
    ForgeDark,
    ForgeLight,
    CobaltForge,
    TokyoNight,
    CatppuccinMocha,
    NordicAurora,
    SolarLight,
}

impl IdeThemePreset {
    pub const ALL: &'static [Self] = &[
        Self::ForgeDark,
        Self::ForgeLight,
        Self::CobaltForge,
        Self::TokyoNight,
        Self::CatppuccinMocha,
        Self::NordicAurora,
        Self::SolarLight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ForgeDark => "Precision Futurism Dark",
            Self::ForgeLight => "Precision Futurism Light",
            Self::CobaltForge => "Cobalt Forge",
            Self::TokyoNight => "Tokyo Night",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::NordicAurora => "Nordic Aurora",
            Self::SolarLight => "Solar Light",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, Self::ForgeLight | Self::SolarLight)
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn from_name(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "forgedark" | "forge dark" | "precision futurism" | "precision futurism dark" => Self::ForgeDark,
            "forgelight" | "forge light" | "precision futurism light" => Self::ForgeLight,
            "cobaltforge" | "cobalt forge" => Self::CobaltForge,
            "tokyonight" | "tokyo night" | "tokyo-night" => Self::TokyoNight,
            "catppuccinmocha" | "catppuccin mocha" | "catppuccin" => Self::CatppuccinMocha,
            "nordicaurora" | "nordic aurora" | "nord" => Self::NordicAurora,
            "solarlight" | "solar light" | "light" => Self::SolarLight,
            _ => Self::ForgeDark,
        }
    }
}

/// Typed layout, spacing, radius, and motion design tokens for Bille's IDE (Precision Futurism).
#[allow(dead_code)]
pub struct ForgeDesignTokens;

#[allow(dead_code)]
impl ForgeDesignTokens {
    pub const SPACING_SCALE: [f32; 6] = [4.0, 8.0, 12.0, 16.0, 24.0, 32.0];

    pub const RADIUS_SM: u8 = 4;
    pub const RADIUS_MD: u8 = 6;
    pub const RADIUS_LG: u8 = 8;
    pub const RADIUS_XL: u8 = 8;
    pub const RADIUS_PILL: u8 = 99;

    pub const ACTIVITY_BAR_W: f32 = 48.0;
    pub const SIDEBAR_DEFAULT_W: f32 = 260.0;
    pub const EDITOR_TAB_H: f32 = 38.0;
    pub const STATUS_BAR_H: f32 = 24.0;
    pub const PANEL_HEADER_H: f32 = 36.0;
    pub const COMMAND_PALETTE_MAX_W: f32 = 640.0;
    pub const AI_PANEL_DEFAULT_W: f32 = 360.0;
    pub const BOTTOM_PANEL_DEFAULT_H: f32 = 240.0;

    pub const MOTION_HOVER_SECS: f32 = 0.10;
    pub const MOTION_BUTTON_SECS: f32 = 0.12;
    pub const MOTION_DROPDOWN_SECS: f32 = 0.14;
    pub const MOTION_PANEL_SECS: f32 = 0.18;
    pub const MOTION_MODAL_SECS: f32 = 0.20;
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct CobaltForgePalette {
    pub surface: Color32,
    pub surface_lowest: Color32,
    pub surface_low: Color32,
    pub surface_container: Color32,
    pub surface_high: Color32,
    pub surface_highest: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub primary: Color32,
    pub primary_container: Color32,
    pub on_primary: Color32,
    pub on_primary_container: Color32,
    pub secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub tertiary: Color32,
    pub info: Color32,
    pub accent_cyan: Color32,
    pub accent_purple: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
}

impl CobaltForgePalette {
    pub fn for_preset(preset: IdeThemePreset) -> Self {
        match preset {
            // Modern Zed / Linear / Cursor Dark — default theme
            IdeThemePreset::ForgeDark => Self {
                surface: Color32::from_rgb(0x0F, 0x11, 0x15),
                surface_lowest: Color32::from_rgb(0x0B, 0x0D, 0x10),
                surface_low: Color32::from_rgb(0x0F, 0x11, 0x15),
                surface_container: Color32::from_rgb(0x16, 0x19, 0x20),
                surface_high: Color32::from_rgb(0x1E, 0x22, 0x2B),
                surface_highest: Color32::from_rgb(0x28, 0x2E, 0x3A),
                outline: Color32::from_rgb(0x30, 0x36, 0x42),
                outline_variant: Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                primary: Color32::from_rgb(0x38, 0x8B, 0xFD),
                primary_container: Color32::from_rgb(0x38, 0x8B, 0xFD),
                on_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                on_primary_container: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                secondary: Color32::from_rgb(0x9B, 0x85, 0xFF),
                secondary_container: Color32::from_rgb(0x6D, 0x56, 0xD9),
                on_secondary_container: Color32::from_rgb(0xF5, 0xF3, 0xFF),
                tertiary: Color32::from_rgb(0x43, 0xD5, 0xD5),
                info: Color32::from_rgb(0x38, 0x8B, 0xFD),
                accent_cyan: Color32::from_rgb(0x43, 0xD5, 0xD5),
                accent_purple: Color32::from_rgb(0x9B, 0x85, 0xFF),
                success: Color32::from_rgb(0x3F, 0xB9, 0x50),
                warning: Color32::from_rgb(0xD2, 0x99, 0x22),
                error: Color32::from_rgb(0xF8, 0x51, 0x49),
                on_surface: Color32::from_rgb(0xE6, 0xED, 0xF3),
                on_surface_variant: Color32::from_rgb(0x8B, 0x94, 0x9E),
            },
            // Precision Futurism Light — secondary Bille's IDE theme
            IdeThemePreset::ForgeLight => Self {
                surface: Color32::from_rgb(0xF1, 0xF5, 0xF9),
                surface_lowest: Color32::from_rgb(0xF8, 0xFA, 0xFC),
                surface_low: Color32::from_rgb(0xED, 0xF2, 0xF7),
                surface_container: Color32::from_rgb(0xE8, 0xEE, 0xF5),
                surface_high: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface_highest: Color32::from_rgb(0xDD, 0xE6, 0xF2),
                outline: Color32::from_rgb(0x94, 0xA3, 0xB8),
                outline_variant: Color32::from_rgb(0xCB, 0xD5, 0xE1),
                primary: Color32::from_rgb(0x1D, 0x6F, 0xE2),
                primary_container: Color32::from_rgb(0x25, 0x63, 0xEB),
                on_primary: Color32::WHITE,
                on_primary_container: Color32::WHITE,
                secondary: Color32::from_rgb(0x6D, 0x4A, 0xFF),
                secondary_container: Color32::from_rgb(0x6D, 0x4A, 0xFF),
                on_secondary_container: Color32::WHITE,
                tertiary: Color32::from_rgb(0x0E, 0x9B, 0x9B),
                info: Color32::from_rgb(0x1D, 0x6F, 0xE2),
                accent_cyan: Color32::from_rgb(0x0E, 0x9B, 0x9B),
                accent_purple: Color32::from_rgb(0x6D, 0x4A, 0xFF),
                success: Color32::from_rgb(0x16, 0x9C, 0x6B),
                warning: Color32::from_rgb(0xC4, 0x83, 0x1D),
                error: Color32::from_rgb(0xD6, 0x45, 0x55),
                on_surface: Color32::from_rgb(0x0F, 0x17, 0x2A),
                on_surface_variant: Color32::from_rgb(0x47, 0x55, 0x69),
            },
            // Exact tokens from Stitch DESIGN.md (Cobalt Forge Design System — Dark)
            IdeThemePreset::CobaltForge => Self {
                surface: Color32::from_rgb(0x12, 0x13, 0x16),
                surface_lowest: Color32::from_rgb(0x0D, 0x0E, 0x11),
                surface_low: Color32::from_rgb(0x1B, 0x1B, 0x1F),
                surface_container: Color32::from_rgb(0x1F, 0x1F, 0x23),
                surface_high: Color32::from_rgb(0x29, 0x2A, 0x2D),
                surface_highest: Color32::from_rgb(0x34, 0x35, 0x38),
                outline: Color32::from_rgb(0x8D, 0x90, 0xA0),
                outline_variant: Color32::from_rgb(0x43, 0x46, 0x55),
                primary: Color32::from_rgb(0xB4, 0xC5, 0xFF),
                primary_container: Color32::from_rgb(0x25, 0x63, 0xEB),
                on_primary: Color32::from_rgb(0x00, 0x2A, 0x78),
                on_primary_container: Color32::from_rgb(0xEE, 0xEF, 0xFF),
                secondary: Color32::from_rgb(0x4F, 0xDB, 0xC8),
                secondary_container: Color32::from_rgb(0x04, 0xB4, 0xA2),
                on_secondary_container: Color32::from_rgb(0x00, 0x24, 0x20),
                tertiary: Color32::from_rgb(0xFF, 0xB5, 0x96),
                info: Color32::from_rgb(0x60, 0xA5, 0xFA),
                accent_cyan: Color32::from_rgb(0x4F, 0xDB, 0xC8),
                accent_purple: Color32::from_rgb(0xC0, 0x84, 0xFC),
                success: Color32::from_rgb(0x34, 0xD3, 0x99),
                warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
                error: Color32::from_rgb(0xFF, 0xB4, 0xAB),
                on_surface: Color32::from_rgb(0xE3, 0xE2, 0xE6),
                on_surface_variant: Color32::from_rgb(0xC3, 0xC6, 0xD7),
            },
            IdeThemePreset::TokyoNight => Self {
                surface: Color32::from_rgb(0x1A, 0x1B, 0x26),
                surface_lowest: Color32::from_rgb(0x13, 0x14, 0x1C),
                surface_low: Color32::from_rgb(0x16, 0x17, 0x22),
                surface_container: Color32::from_rgb(0x1F, 0x23, 0x35),
                surface_high: Color32::from_rgb(0x29, 0x2E, 0x42),
                surface_highest: Color32::from_rgb(0x33, 0x39, 0x52),
                outline: Color32::from_rgb(0x6B, 0x73, 0x96),
                outline_variant: Color32::from_rgb(0x34, 0x3B, 0x58),
                primary: Color32::from_rgb(0x7A, 0xA2, 0xF7),
                primary_container: Color32::from_rgb(0x3D, 0x59, 0xA1),
                on_primary: Color32::from_rgb(0x0E, 0x13, 0x26),
                on_primary_container: Color32::WHITE,
                secondary: Color32::from_rgb(0x7D, 0xCF, 0xFF),
                secondary_container: Color32::from_rgb(0x2A, 0xC3, 0xDE),
                on_secondary_container: Color32::from_rgb(0x0B, 0x19, 0x24),
                tertiary: Color32::from_rgb(0xFF, 0x9E, 0x64),
                info: Color32::from_rgb(0x7A, 0xA2, 0xF7),
                accent_cyan: Color32::from_rgb(0x7D, 0xCF, 0xFF),
                accent_purple: Color32::from_rgb(0xBB, 0x9A, 0xF7),
                success: Color32::from_rgb(0x9E, 0xCE, 0x6A),
                warning: Color32::from_rgb(0xE0, 0xAF, 0x68),
                error: Color32::from_rgb(0xF7, 0x76, 0x8E),
                on_surface: Color32::from_rgb(0xC0, 0xCA, 0xF5),
                on_surface_variant: Color32::from_rgb(0x88, 0x92, 0xB0),
            },
            IdeThemePreset::CatppuccinMocha => Self {
                surface: Color32::from_rgb(0x1E, 0x1E, 0x2E),
                surface_lowest: Color32::from_rgb(0x11, 0x11, 0x1B),
                surface_low: Color32::from_rgb(0x18, 0x18, 0x25),
                surface_container: Color32::from_rgb(0x24, 0x24, 0x37),
                surface_high: Color32::from_rgb(0x31, 0x32, 0x44),
                surface_highest: Color32::from_rgb(0x3D, 0x3F, 0x54),
                outline: Color32::from_rgb(0x6C, 0x70, 0x86),
                outline_variant: Color32::from_rgb(0x45, 0x47, 0x5A),
                primary: Color32::from_rgb(0x89, 0xB4, 0xFA),
                primary_container: Color32::from_rgb(0x45, 0x78, 0xD6),
                on_primary: Color32::from_rgb(0x11, 0x11, 0x1B),
                on_primary_container: Color32::WHITE,
                secondary: Color32::from_rgb(0x94, 0xE2, 0xD5),
                secondary_container: Color32::from_rgb(0x74, 0xC7, 0xEC),
                on_secondary_container: Color32::from_rgb(0x11, 0x11, 0x1B),
                tertiary: Color32::from_rgb(0xFA, 0xB3, 0x87),
                info: Color32::from_rgb(0x89, 0xB4, 0xFA),
                accent_cyan: Color32::from_rgb(0x94, 0xE2, 0xD5),
                accent_purple: Color32::from_rgb(0xCB, 0xA6, 0xF7),
                success: Color32::from_rgb(0xA6, 0xE3, 0xA1),
                warning: Color32::from_rgb(0xF9, 0xE2, 0xAF),
                error: Color32::from_rgb(0xF3, 0x8B, 0xA8),
                on_surface: Color32::from_rgb(0xCD, 0xD6, 0xF4),
                on_surface_variant: Color32::from_rgb(0xA6, 0xAD, 0xC8),
            },
            IdeThemePreset::NordicAurora => Self {
                surface: Color32::from_rgb(0x2E, 0x34, 0x40),
                surface_lowest: Color32::from_rgb(0x24, 0x29, 0x33),
                surface_low: Color32::from_rgb(0x29, 0x2E, 0x39),
                surface_container: Color32::from_rgb(0x33, 0x3A, 0x47),
                surface_high: Color32::from_rgb(0x3B, 0x42, 0x52),
                surface_highest: Color32::from_rgb(0x43, 0x4C, 0x5E),
                outline: Color32::from_rgb(0x6D, 0x78, 0x8F),
                outline_variant: Color32::from_rgb(0x4C, 0x56, 0x6A),
                primary: Color32::from_rgb(0x88, 0xC0, 0xD0),
                primary_container: Color32::from_rgb(0x5E, 0x81, 0xAC),
                on_primary: Color32::from_rgb(0x1E, 0x24, 0x2E),
                on_primary_container: Color32::WHITE,
                secondary: Color32::from_rgb(0x8F, 0xBC, 0xBB),
                secondary_container: Color32::from_rgb(0x5E, 0x9C, 0x9A),
                on_secondary_container: Color32::WHITE,
                tertiary: Color32::from_rgb(0xD0, 0x87, 0x70),
                info: Color32::from_rgb(0x81, 0xA1, 0xC1),
                accent_cyan: Color32::from_rgb(0x8F, 0xBC, 0xBB),
                accent_purple: Color32::from_rgb(0xB4, 0x8E, 0xAD),
                success: Color32::from_rgb(0xA3, 0xBE, 0x8C),
                warning: Color32::from_rgb(0xEB, 0xCB, 0x8B),
                error: Color32::from_rgb(0xBF, 0x61, 0x6A),
                on_surface: Color32::from_rgb(0xEC, 0xEF, 0xF4),
                on_surface_variant: Color32::from_rgb(0xB5, 0xBE, 0xCE),
            },
            // Exact tokens from Stitch DESIGN.md (Cobalt Forge Design System — Light)
            IdeThemePreset::SolarLight => Self {
                surface: Color32::from_rgb(0xFA, 0xF9, 0xFD),
                surface_lowest: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                surface_low: Color32::from_rgb(0xF5, 0xF3, 0xF7),
                surface_container: Color32::from_rgb(0xEF, 0xED, 0xF1),
                surface_high: Color32::from_rgb(0xE9, 0xE7, 0xEC),
                surface_highest: Color32::from_rgb(0xE3, 0xE2, 0xE6),
                outline: Color32::from_rgb(0x73, 0x76, 0x86),
                outline_variant: Color32::from_rgb(0xC3, 0xC6, 0xD7),
                primary: Color32::from_rgb(0x00, 0x4A, 0xC6),
                primary_container: Color32::from_rgb(0x25, 0x63, 0xEB),
                on_primary: Color32::WHITE,
                on_primary_container: Color32::from_rgb(0xEE, 0xEF, 0xFF),
                secondary: Color32::from_rgb(0x00, 0x6B, 0x5F),
                secondary_container: Color32::from_rgb(0x0D, 0x94, 0x88),
                on_secondary_container: Color32::WHITE,
                tertiary: Color32::from_rgb(0x94, 0x37, 0x00),
                info: Color32::from_rgb(0x25, 0x63, 0xEB),
                accent_cyan: Color32::from_rgb(0x00, 0x6B, 0x5F),
                accent_purple: Color32::from_rgb(0x7C, 0x3A, 0xED),
                success: Color32::from_rgb(0x15, 0x80, 0x3D),
                warning: Color32::from_rgb(0xB4, 0x53, 0x09),
                error: Color32::from_rgb(0xBA, 0x1A, 0x1A),
                on_surface: Color32::from_rgb(0x1B, 0x1B, 0x1F),
                on_surface_variant: Color32::from_rgb(0x43, 0x46, 0x55),
            },
        }
    }

    #[allow(dead_code)]
    pub fn dark() -> Self {
        Self::for_preset(IdeThemePreset::ForgeDark)
    }

    #[allow(dead_code)]
    pub fn light() -> Self {
        Self::for_preset(IdeThemePreset::ForgeLight)
    }

    /// Ultra-subtle 1px divider (~7% white opacity on dark themes, ~8% black on light).
    pub fn subtle_divider(&self, is_dark: bool) -> Color32 {
        if is_dark {
            Color32::from_white_alpha(18)
        } else {
            Color32::from_black_alpha(20)
        }
    }
}

/// Configure modern sans-serif UI font (Inter / Segoe UI) and crisp monospace font (JetBrains Mono / Consolas).
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let local_fonts_dir = std::env::var_os("LOCALAPPDATA")
        .map(|d| std::path::PathBuf::from(d).join("Microsoft").join("Windows").join("Fonts"));

    let mut ui_candidates: Vec<std::path::PathBuf> = Vec::new();
    let mut mono_candidates: Vec<std::path::PathBuf> = Vec::new();

    if let Some(dir) = &local_fonts_dir {
        ui_candidates.push(dir.join("Inter-Regular.ttf"));
        ui_candidates.push(dir.join("Inter.ttf"));
        mono_candidates.push(dir.join("JetBrainsMono-Regular.ttf"));
        mono_candidates.push(dir.join("JetBrainsMonoNerdFont-Regular.ttf"));
        mono_candidates.push(dir.join("CascadiaMono.ttf"));
    }

    ui_candidates.extend([
        std::path::PathBuf::from(r"C:\Windows\Fonts\Inter-Regular.ttf"),
        std::path::PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"),
        std::path::PathBuf::from("/usr/share/fonts/truetype/inter/Inter-Regular.ttf"),
        std::path::PathBuf::from("/System/Library/Fonts/SFNS.ttf"),
    ]);

    mono_candidates.extend([
        std::path::PathBuf::from(r"C:\Windows\Fonts\JetBrainsMono-Regular.ttf"),
        std::path::PathBuf::from(r"C:\Windows\Fonts\CascadiaMono.ttf"),
        std::path::PathBuf::from(r"C:\Windows\Fonts\consola.ttf"),
        std::path::PathBuf::from("/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf"),
        std::path::PathBuf::from("/System/Library/Fonts/SFNSMono.ttf"),
    ]);

    if let Some(bytes) = ui_candidates.into_iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert(
            "ui_sans".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            list.insert(0, "ui_sans".to_owned());
        }
    }

    if let Some(bytes) = mono_candidates.into_iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert(
            "code_mono".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            list.insert(0, "code_mono".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

#[allow(dead_code)]
pub fn apply_theme_visuals(ctx: &egui::Context, preset: IdeThemePreset) -> CobaltForgePalette {
    apply_theme_visuals_with_motion(ctx, preset, false)
}

pub fn apply_theme_visuals_with_motion(
    ctx: &egui::Context,
    preset: IdeThemePreset,
    reduced_motion: bool,
) -> CobaltForgePalette {
    let p = CobaltForgePalette::for_preset(preset);
    let dark_mode = preset.is_dark();

    let mut style = (*ctx.style()).clone();
    style.animation_time = if reduced_motion { 0.0 } else { ForgeDesignTokens::MOTION_DROPDOWN_SECS };
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.window_margin = Margin::same(12);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.indent = 16.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;

    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(11.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(13.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(15.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(13.0, egui::FontFamily::Monospace),
    );

    let mut visuals = if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    let hairline = p.subtle_divider(dark_mode);

    // Layered surface elevation + subtle 1px borders + consistent 6px/8px radii
    visuals.panel_fill = p.surface;
    visuals.window_fill = p.surface_container;
    visuals.extreme_bg_color = p.surface_lowest;
    visuals.faint_bg_color = p.surface_high;
    visuals.override_text_color = None;
    visuals.window_corner_radius = CornerRadius::same(ForgeDesignTokens::RADIUS_LG);
    visuals.menu_corner_radius = CornerRadius::same(ForgeDesignTokens::RADIUS_LG);
    visuals.window_shadow = Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_black_alpha(if dark_mode { 140 } else { 36 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(if dark_mode { 115 } else { 28 }),
    };
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(
        p.primary_container.r(),
        p.primary_container.g(),
        p.primary_container.b(),
        if dark_mode { 85 } else { 55 },
    );
    visuals.selection.stroke = Stroke::new(1.0_f32, p.primary);
    visuals.window_stroke = Stroke::new(1.0_f32, hairline);

    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.surface_high;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, hairline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.on_surface);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(ForgeDesignTokens::RADIUS_MD);

    visuals.widgets.inactive.bg_fill = p.surface_high;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::TRANSPARENT);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.on_surface);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(ForgeDesignTokens::RADIUS_SM);

    visuals.widgets.hovered.bg_fill = p.surface_highest;
    visuals.widgets.hovered.weak_bg_fill = p.surface_high;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, hairline);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.on_surface);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(ForgeDesignTokens::RADIUS_SM);

    visuals.widgets.active.bg_fill = p.primary_container;
    visuals.widgets.active.weak_bg_fill = p.primary_container;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.on_primary_container);
    visuals.widgets.active.corner_radius = CornerRadius::same(ForgeDesignTokens::RADIUS_MD);

    visuals.widgets.open.bg_fill = p.surface_highest;
    visuals.widgets.open.weak_bg_fill = p.surface_highest;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.primary);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.on_surface);
    visuals.widgets.open.corner_radius = CornerRadius::same(ForgeDesignTokens::RADIUS_MD);

    style.visuals = visuals;
    ctx.set_style(style);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_presets_cycle_and_report_dark_mode() {
        assert_eq!(IdeThemePreset::ALL.len(), 7);
        assert_eq!(IdeThemePreset::default(), IdeThemePreset::ForgeDark);
        let mut cur = IdeThemePreset::ForgeDark;
        assert!(cur.is_dark());
        for _ in 0..IdeThemePreset::ALL.len() {
            cur = cur.next();
        }
        assert_eq!(cur, IdeThemePreset::ForgeDark);
        assert!(!IdeThemePreset::ForgeLight.is_dark());
        assert!(!IdeThemePreset::SolarLight.is_dark());
        assert_eq!(IdeThemePreset::from_name("forge dark"), IdeThemePreset::ForgeDark);
        assert_eq!(IdeThemePreset::from_name("precision futurism"), IdeThemePreset::ForgeDark);
        assert_eq!(IdeThemePreset::from_name("forge light"), IdeThemePreset::ForgeLight);
        assert_eq!(IdeThemePreset::from_name("cobalt forge"), IdeThemePreset::CobaltForge);
        assert_eq!(IdeThemePreset::from_name("tokyo night"), IdeThemePreset::TokyoNight);
        assert_eq!(IdeThemePreset::from_name("catppuccin"), IdeThemePreset::CatppuccinMocha);
        assert_eq!(IdeThemePreset::from_name("nord"), IdeThemePreset::NordicAurora);
        assert_eq!(IdeThemePreset::from_name("light"), IdeThemePreset::SolarLight);

        // Verify Modern Dark default exact hex tokens
        let fd = CobaltForgePalette::for_preset(IdeThemePreset::ForgeDark);
        assert_eq!(fd.surface_lowest, Color32::from_rgb(0x0B, 0x0D, 0x10));
        assert_eq!(fd.surface, Color32::from_rgb(0x0F, 0x11, 0x15));
        assert_eq!(fd.surface_container, Color32::from_rgb(0x16, 0x19, 0x20));
        assert_eq!(fd.surface_high, Color32::from_rgb(0x1E, 0x22, 0x2B));
        assert_eq!(fd.surface_highest, Color32::from_rgb(0x28, 0x2E, 0x3A));
        assert_eq!(fd.primary, Color32::from_rgb(0x38, 0x8B, 0xFD));
        assert_eq!(fd.on_surface, Color32::from_rgb(0xE6, 0xED, 0xF3));
        assert_eq!(fd.on_surface_variant, Color32::from_rgb(0x8B, 0x94, 0x9E));

        // Verify Stitch DESIGN.md Cobalt Forge dark surface tokens remain intact
        let cf = CobaltForgePalette::for_preset(IdeThemePreset::CobaltForge);
        assert_eq!(cf.surface, Color32::from_rgb(0x12, 0x13, 0x16));
        assert_eq!(cf.surface_lowest, Color32::from_rgb(0x0D, 0x0E, 0x11));
        assert_eq!(cf.primary_container, Color32::from_rgb(0x25, 0x63, 0xEB));
        assert_eq!(cf.secondary, Color32::from_rgb(0x4F, 0xDB, 0xC8));
    }
}
