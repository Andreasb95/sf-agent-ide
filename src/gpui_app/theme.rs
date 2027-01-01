use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

/// Applies Bille's IDE "Precision Futurism" dark palette to GPUI Kit's global theme.
pub fn apply_billes_dark_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
    theme.colors.background = rgb(0x0D0E11).into();
    theme.colors.foreground = rgb(0xE3E2E6).into();
    theme.colors.title_bar = rgb(0x121316).into();
    theme.colors.tab_bar = rgb(0x121316).into();
    theme.colors.sidebar = rgb(0x121316).into();
    theme.colors.secondary = rgb(0x17191E).into();
    theme.colors.muted = rgb(0x1B1D23).into();
    theme.colors.border = rgb(0x23262E).into();
    theme.colors.primary = rgb(0x2563EB).into();
    theme.colors.primary_foreground = rgb(0xFFFFFF).into();
    theme.colors.accent = rgb(0x1F222B).into();
    theme.colors.accent_foreground = rgb(0xE3E2E6).into();
    theme.font_size = px(13.0);
    theme.mono_font_size = px(12.5);
    });
}

pub fn cobalt() -> Hsla {
    rgb(0x2563EB).into()
}

pub fn teal() -> Hsla {
    rgb(0x04B4A2).into()
}

pub fn success_col() -> Hsla {
    rgb(0x34D399).into()
}

pub fn warning_col() -> Hsla {
    rgb(0xFBBF24).into()
}

pub fn danger_col() -> Hsla {
    rgb(0xF87171).into()
}
