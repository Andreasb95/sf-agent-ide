use crate::theme::{CobaltForgePalette, ForgeDesignTokens};
use crate::ui::icons::{UiIcon, paint_icon};
use eframe::egui::{self, Color32, CornerRadius, CursorIcon, Margin, RichText, Sense, Stroke, vec2};

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
    Error,
    Info,
}

/// Primary CTA button (`#388BFD` fill, white text, 6px radius, pointing-hand cursor).
#[allow(dead_code)]
pub fn primary_button(ui: &mut egui::Ui, label: &str, p: CobaltForgePalette) -> egui::Response {
    styled_button(ui, label, None, p.primary_container, p.on_primary_container, Stroke::NONE, p)
}

/// Secondary surface button (`#1E222B` fill, subtle 1px border, 6px radius).
#[allow(dead_code)]
pub fn secondary_button(ui: &mut egui::Ui, label: &str, p: CobaltForgePalette) -> egui::Response {
    styled_button(
        ui,
        label,
        None,
        p.surface_high,
        p.on_surface,
        Stroke::new(1.0_f32, p.outline_variant),
        p,
    )
}

/// Ghost / subtle button without resting background.
#[allow(dead_code)]
pub fn ghost_button(ui: &mut egui::Ui, label: &str, p: CobaltForgePalette) -> egui::Response {
    styled_button(ui, label, None, Color32::TRANSPARENT, p.on_surface_variant, Stroke::NONE, p)
}

/// Danger / destructive button.
#[allow(dead_code)]
pub fn danger_button(ui: &mut egui::Ui, label: &str, p: CobaltForgePalette) -> egui::Response {
    styled_button(
        ui,
        label,
        None,
        Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 36),
        p.error,
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 90)),
        p,
    )
}

/// Button with a leading 14px vector icon.
#[allow(dead_code)]
pub fn icon_text_button(
    ui: &mut egui::Ui,
    ic: UiIcon,
    label: &str,
    primary: bool,
    p: CobaltForgePalette,
) -> egui::Response {
    if primary {
        styled_button(ui, label, Some(ic), p.primary_container, p.on_primary_container, Stroke::NONE, p)
    } else {
        styled_button(
            ui,
            label,
            Some(ic),
            p.surface_high,
            p.on_surface,
            Stroke::new(1.0_f32, p.outline_variant),
            p,
        )
    }
}

/// Compact square icon-only button (26x26) with hover background and pointing hand.
#[allow(dead_code)]
pub fn icon_button(
    ui: &mut egui::Ui,
    ic: UiIcon,
    active: bool,
    tooltip: &str,
    p: CobaltForgePalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    if resp.hovered() || active {
        let fill = if active { p.surface_highest } else { p.surface_high };
        ui.painter().rect_filled(rect, CornerRadius::same(ForgeDesignTokens::RADIUS_MD), fill);
        if active {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(ForgeDesignTokens::RADIUS_MD),
                Stroke::new(1.0_f32, p.outline_variant),
                egui::StrokeKind::Inside,
            );
        }
    }
    let fg = if active { p.primary } else if resp.hovered() { p.on_surface } else { p.on_surface_variant };
    paint_icon(ui.painter(), rect.center(), 14.0, ic, fg);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

fn styled_button(
    ui: &mut egui::Ui,
    label: &str,
    ic: Option<UiIcon>,
    bg: Color32,
    fg: Color32,
    stroke: Stroke,
    p: CobaltForgePalette,
) -> egui::Response {
    let font = egui::FontId::new(12.5, egui::FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let icon_w = if ic.is_some() { 18.0 } else { 0.0 };
    let pad = vec2(10.0, 6.0);
    let size = vec2(galley.size().x + icon_w + pad.x * 2.0, (galley.size().y + pad.y * 2.0).max(28.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());

    let fill = if resp.is_pointer_button_down_on() {
        if bg == p.primary_container {
            p.primary
        } else {
            p.surface_highest
        }
    } else if resp.hovered() {
        if bg == p.primary_container {
            Color32::from_rgb(
                bg.r().saturating_add(16),
                bg.g().saturating_add(16),
                bg.b().saturating_add(8),
            )
        } else {
            p.surface_highest
        }
    } else {
        bg
    };

    let active_stroke = if resp.has_focus() {
        Stroke::new(1.0_f32, p.primary)
    } else if resp.hovered() && stroke == Stroke::NONE && bg == Color32::TRANSPARENT {
        Stroke::new(1.0_f32, p.outline_variant)
    } else {
        stroke
    };

    ui.painter()
        .rect_filled(rect, CornerRadius::same(ForgeDesignTokens::RADIUS_MD), fill);
    if active_stroke != Stroke::NONE {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(ForgeDesignTokens::RADIUS_MD),
            active_stroke,
            egui::StrokeKind::Inside,
        );
    }

    let text_x = if let Some(icon_kind) = ic {
        let icon_center = egui::pos2(rect.left() + pad.x + 7.0, rect.center().y);
        paint_icon(ui.painter(), icon_center, 14.0, icon_kind, fg);
        rect.left() + pad.x + 18.0
    } else {
        rect.center().x - galley.size().x * 0.5
    };
    let text_pos = egui::pos2(text_x, rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(text_pos, galley, fg);

    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Compact semantic badge pill.
#[allow(dead_code)]
pub fn badge(ui: &mut egui::Ui, text: &str, tone: BadgeTone, p: CobaltForgePalette) {
    let (fg, bg) = match tone {
        BadgeTone::Neutral => (p.on_surface_variant, p.surface_high),
        BadgeTone::Accent => (
            p.primary,
            Color32::from_rgba_unmultiplied(p.primary.r(), p.primary.g(), p.primary.b(), 32),
        ),
        BadgeTone::Success => (
            p.success,
            Color32::from_rgba_unmultiplied(p.success.r(), p.success.g(), p.success.b(), 32),
        ),
        BadgeTone::Warning => (
            p.warning,
            Color32::from_rgba_unmultiplied(p.warning.r(), p.warning.g(), p.warning.b(), 32),
        ),
        BadgeTone::Error => (
            p.error,
            Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 32),
        ),
        BadgeTone::Info => (
            p.accent_cyan,
            Color32::from_rgba_unmultiplied(p.accent_cyan.r(), p.accent_cyan.g(), p.accent_cyan.b(), 32),
        ),
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 50)))
        .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_SM))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(10.5).strong());
        });
}

/// Consistent 36px panel header with optional icon, title, muted subtitle, and 1px bottom divider.
#[allow(dead_code)]
pub fn panel_header(
    ui: &mut egui::Ui,
    ic: Option<UiIcon>,
    title: &str,
    subtitle: Option<&str>,
    p: CobaltForgePalette,
    right: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_height(20.0);
            ui.horizontal(|ui| {
                if let Some(icon_kind) = ic {
                    crate::ui::icons::icon(ui, icon_kind, 14.0, p.on_surface_variant);
                }
                ui.label(RichText::new(title).color(p.on_surface).size(12.0).strong());
                if let Some(sub) = subtitle {
                    ui.label(RichText::new(sub).color(p.on_surface_variant).size(11.0));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
            });
        });
    divider_h(ui, p);
}

/// Calm, centered empty state with vector icon, title, muted description, and optional primary CTA.
#[allow(dead_code)]
pub fn empty_state(
    ui: &mut egui::Ui,
    ic: UiIcon,
    title: &str,
    subtitle: &str,
    action_label: Option<&str>,
    p: CobaltForgePalette,
) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        crate::ui::icons::icon(ui, ic, 24.0, p.on_surface_variant);
        ui.add_space(8.0);
        ui.label(RichText::new(title).color(p.on_surface).size(13.5).strong());
        ui.add_space(4.0);
        ui.label(RichText::new(subtitle).color(p.on_surface_variant).size(12.0));
        if let Some(btn) = action_label {
            ui.add_space(12.0);
            if primary_button(ui, btn, p).clicked() {
                clicked = true;
            }
        }
        ui.add_space(24.0);
    });
    clicked
}

/// Consistent search input (`#0B0D10` background, 1px subtle border, `#388BFD` focus border, clear button).
#[allow(dead_code)]
pub fn search_input(
    ui: &mut egui::Ui,
    query: &mut String,
    placeholder: &str,
    p: CobaltForgePalette,
) -> egui::Response {
    let mut resp_out = None;
    egui::Frame::new()
        .fill(p.surface_lowest)
        .stroke(Stroke::new(1.0_f32, p.outline_variant))
        .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_MD))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                crate::ui::icons::icon(ui, UiIcon::Search, 14.0, p.on_surface_variant);
                let w = (ui.available_width() - if query.is_empty() { 4.0 } else { 22.0 }).max(60.0);
                let te = egui::TextEdit::singleline(query)
                    .hint_text(RichText::new(placeholder).color(p.on_surface_variant).size(12.0))
                    .frame(false)
                    .desired_width(w);
                let resp = ui.add(te);
                if !query.is_empty() && icon_button(ui, UiIcon::X, false, "Clear", p).clicked() {
                    query.clear();
                }
                resp_out = Some(resp);
            });
        });
    resp_out.expect("search_input always renders TextEdit")
}

/// Interactive list row with `#1E222B` selected, `#282E3A` hover, 6px radius, and pointing hand cursor.
#[allow(dead_code)]
pub fn list_row(
    ui: &mut egui::Ui,
    selected: bool,
    p: CobaltForgePalette,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let resp = egui::Frame::new()
        .fill(if selected { p.surface_high } else { Color32::TRANSPARENT })
        .stroke(if selected {
            Stroke::new(1.0_f32, p.outline_variant)
        } else {
            Stroke::NONE
        })
        .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_MD))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, add_contents)
        .response
        .interact(Sense::click());
    if resp.hovered() && !selected {
        ui.painter().rect_filled(
            resp.rect,
            CornerRadius::same(ForgeDesignTokens::RADIUS_MD),
            Color32::from_rgba_unmultiplied(p.surface_highest.r(), p.surface_highest.g(), p.surface_highest.b(), 140),
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Subtle 1px horizontal divider (~7% white opacity on dark themes).
#[allow(dead_code)]
pub fn divider_h(ui: &mut egui::Ui, p: CobaltForgePalette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.outline_variant);
}

/// Muted section heading for sidebars and modals.
#[allow(dead_code)]
pub fn section_heading(ui: &mut egui::Ui, text: &str, p: CobaltForgePalette) {
    ui.label(RichText::new(text).color(p.on_surface_variant).size(11.0).strong());
}
