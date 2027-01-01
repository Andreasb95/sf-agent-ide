use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

/// Responsive viewport width breakpoints (in logical px, scaled by DPI).
pub const BREAKPOINT_NARROW: f32 = 900.0;
pub const BREAKPOINT_WIDE: f32 = 1600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutTier {
    /// Compact / split-screen (< 900px)
    Narrow,
    /// Standard desktop / laptop (900px – 1600px)
    Medium,
    /// Large 4K / ultrawide (> 1600px)
    Wide,
}

impl LayoutTier {
    pub fn from_width(width: Pixels) -> Self {
        let w: f32 = width.into();
        if w < BREAKPOINT_NARROW {
            Self::Narrow
        } else if w <= BREAKPOINT_WIDE {
            Self::Medium
        } else {
            Self::Wide
        }
    }
}

/// Centralized dark IDE design tokens for Bille's IDE (GitHub-inspired layered elevation).
#[derive(Clone, Copy, Debug)]
pub struct UiTheme {
    // Backgrounds (Layered Elevation)
    pub bg_base: Hsla,
    pub bg_panel: Hsla,
    pub bg_elevated: Hsla,

    // Text Hierarchy (3-tier contrast, no pure #FFFFFF to avoid halation)
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,

    // Borders & Hairlines
    pub border_subtle: Hsla,
    pub border_focus: Hsla,

    // Inline Code / Surfaces
    pub inline_code_bg: Hsla,

    // Semantic Accents
    pub accent_primary: Hsla,
    pub accent_teal: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,

    // Typography Scale (snapped to whole px values for crisp Windows rendering)
    pub header_size: Pixels,
    pub header_line_height: Pixels,
    pub header_weight: FontWeight,

    pub body_size: Pixels,
    pub body_line_height: Pixels,
    pub body_weight: FontWeight,

    pub secondary_size: Pixels,
    pub secondary_line_height: Pixels,

    pub tertiary_size: Pixels,
    pub tertiary_line_height: Pixels,

    pub mono_size: Pixels,
    pub mono_line_height: Pixels,

    // Spacing & Layout Hygiene
    pub pad_x: Pixels,
    pub pad_y: Pixels,
    pub section_gap: Pixels,
    pub large_gap: Pixels,
    pub max_prose_width: Pixels,
}

impl UiTheme {
    pub fn dark() -> Self {
        Self {
            bg_base: rgb(0x0D1117).into(),
            bg_panel: rgb(0x161B22).into(),
            bg_elevated: rgb(0x1C2128).into(),

            text_primary: rgb(0xE6EDF3).into(),
            text_secondary: rgb(0x8B949E).into(),
            text_muted: rgb(0x6E7681).into(),

            border_subtle: rgba(0xFFFFFF14).into(),
            border_focus: rgba(0x58A6FF80).into(),

            inline_code_bg: rgba(0xFFFFFF0F).into(),

            accent_primary: rgb(0x2563EB).into(),
            accent_teal: rgb(0x04B4A2).into(),
            success: rgb(0x34D399).into(),
            warning: rgb(0xFBBF24).into(),
            danger: rgb(0xF87171).into(),

            header_size: px(15.0),
            header_line_height: px(20.0),
            header_weight: FontWeight::SEMIBOLD,

            body_size: px(14.0),
            body_line_height: px(21.0),
            body_weight: FontWeight::NORMAL,

            secondary_size: px(12.0),
            secondary_line_height: px(17.0),

            tertiary_size: px(11.0),
            tertiary_line_height: px(15.0),

            mono_size: px(13.0),
            mono_line_height: px(19.0),

            pad_x: px(16.0),
            pad_y: px(12.0),
            section_gap: px(16.0),
            large_gap: px(24.0),
            max_prose_width: px(760.0),
        }
    }
}

/// Returns the centralized dark UI theme tokens.
#[inline]
pub fn ui_theme() -> UiTheme {
    UiTheme::dark()
}

/// Applies Bille's IDE dark palette to GPUI Kit's global theme.
pub fn apply_billes_dark_theme(cx: &mut App) {
    let t = UiTheme::dark();
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.colors.background = t.bg_base;
        theme.colors.foreground = t.text_primary;
        theme.colors.muted_foreground = t.text_secondary;
        theme.colors.title_bar = t.bg_panel;
        theme.colors.tab_bar = t.bg_panel;
        theme.colors.sidebar = t.bg_panel;
        theme.colors.secondary = t.bg_elevated;
        theme.colors.muted = t.bg_elevated;
        theme.colors.border = t.border_subtle;
        theme.colors.primary = t.accent_primary;
        theme.colors.primary_foreground = t.text_primary;
        theme.colors.accent = t.bg_elevated;
        theme.colors.accent_foreground = t.text_primary;
        theme.font_size = t.body_size;
        theme.mono_font_size = t.mono_size;
    });
}

pub fn cobalt() -> Hsla {
    UiTheme::dark().accent_primary
}

pub fn teal() -> Hsla {
    UiTheme::dark().accent_teal
}

pub fn success_col() -> Hsla {
    UiTheme::dark().success
}

pub fn warning_col() -> Hsla {
    UiTheme::dark().warning
}

pub fn danger_col() -> Hsla {
    UiTheme::dark().danger
}
