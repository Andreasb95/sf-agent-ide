use crate::editor::GutterKind;
use crate::lsp_dap::DiagnosticItem;
use crate::theme::CobaltForgePalette;
use eframe::egui::{self, Color32, CornerRadius, Margin, Pos2, Rect, RichText, Sense, Stroke, vec2};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct ToastItem {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub message: String,
    pub created_at: f64,
    pub duration_secs: f64,
}

#[derive(Default)]
pub struct ToastManager {
    next_id: u64,
    items: Vec<ToastItem>,
}

impl ToastManager {
    pub fn push(&mut self, kind: ToastKind, title: impl Into<String>, message: impl Into<String>, now: f64) {
        let id = self.next_id;
        self.next_id += 1;
        let duration_secs = match kind {
            ToastKind::Error => 6.0,
            ToastKind::Warning => 4.8,
            ToastKind::Success | ToastKind::Info => 3.5,
        };
        self.items.push(ToastItem {
            id,
            kind,
            title: title.into(),
            message: message.into(),
            created_at: now,
            duration_secs,
        });
        if self.items.len() > 5 {
            let drain = self.items.len() - 5;
            self.items.drain(..drain);
        }
    }

    pub fn render(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        let now = ctx.input(|i| i.time);
        self.items.retain(|t| now - t.created_at < t.duration_secs);
        if self.items.is_empty() {
            return;
        }
        // Repaint at ~60 FPS while toasts are visible so the countdown bar & hover states are smooth.
        ctx.request_repaint_after(std::time::Duration::from_millis(16));

        let mut dismiss_id: Option<u64> = None;
        egui::Area::new(egui::Id::new("toast_stack"))
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -34.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(360.0);
                    for item in self.items.iter().rev() {
                        let accent = match item.kind {
                            ToastKind::Info => p.accent_cyan,
                            ToastKind::Success => p.success,
                            ToastKind::Warning => p.warning,
                            ToastKind::Error => p.error,
                        };
                        let progress = (1.0 - (now - item.created_at) / item.duration_secs).clamp(0.0, 1.0) as f32;
                        egui::Frame::new()
                            .fill(p.surface_highest)
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 65)))
                            .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_LG))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(240.0);
                                ui.horizontal(|ui| {
                                    let (bar_r, _) = ui.allocate_exact_size(vec2(3.0, 28.0), Sense::hover());
                                    ui.painter().rect_filled(bar_r, 2.0, accent);
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&item.title).color(accent).strong().size(11.5));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui
                                                    .add(egui::Button::new(RichText::new("×").color(p.on_surface_variant).size(12.0)).frame(false))
                                                    .clicked()
                                                {
                                                    dismiss_id = Some(item.id);
                                                }
                                            });
                                        });
                                        ui.label(RichText::new(&item.message).color(p.on_surface).size(11.0));
                                    });
                                });
                                let (prog_bg, _) = ui.allocate_exact_size(vec2(ui.available_width().max(240.0), 2.0), Sense::hover());
                                ui.painter().rect_filled(prog_bg, 1.0, p.outline_variant);
                                let prog_fg = Rect::from_min_size(prog_bg.min, vec2(prog_bg.width() * progress, prog_bg.height()));
                                ui.painter().rect_filled(prog_fg, 1.0, accent);
                            });
                        ui.add_space(5.0);
                    }
                });
            });
        if let Some(id) = dismiss_id {
            self.items.retain(|t| t.id != id);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityIcon {
    Explorer,
    Search,
    Git,
    Salesforce,
    SfDevTools,
    Outline,
    Terminal,
    Agent,
    Zen,
    Theme,
    Settings,
}

pub fn render_activity_button(
    ui: &mut egui::Ui,
    icon: ActivityIcon,
    active: bool,
    badge_count: usize,
    tooltip: &str,
    p: CobaltForgePalette,
) -> egui::Response {
    let size = vec2(32.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();

    if active {
        ui.painter().rect_filled(rect, 6.0, p.surface_high);
        let bar = Rect::from_min_size(rect.left_top() + vec2(0.0, 5.0), vec2(2.0, rect.height() - 10.0));
        ui.painter().rect_filled(bar, 1.0, p.primary);
    } else if hovered {
        ui.painter().rect_filled(rect, 6.0, p.surface_highest);
    }

    let stroke_col = if active {
        p.primary
    } else if hovered {
        p.on_surface
    } else {
        p.on_surface_variant
    };
    paint_activity_icon(ui.painter(), rect.center(), icon, stroke_col);

    if badge_count > 0 {
        let dot_pos = Pos2::new(rect.right() - 5.0, rect.top() + 5.0);
        if badge_count > 9 {
            ui.painter().circle_filled(dot_pos, 6.0, p.secondary_container);
            ui.painter().text(
                dot_pos,
                egui::Align2::CENTER_CENTER,
                if badge_count > 99 { "99" } else { "9+" },
                egui::FontId::proportional(8.0),
                p.on_secondary_container,
            );
        } else {
            ui.painter().circle_filled(dot_pos, 3.8, p.secondary);
        }
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

/// Option A brand mark: 24x24 4px-rounded primary_container badge with `< / >` vector strokes.
pub fn paint_brand_mark(ui: &mut egui::Ui, p: CobaltForgePalette) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, p.primary_container);
    let c = rect.center();
    let s = Stroke::new(1.5_f32, p.on_primary_container);
    ui.painter().line_segment([c + vec2(-3.2, -3.6), c + vec2(-6.2, 0.0)], s);
    ui.painter().line_segment([c + vec2(-6.2, 0.0), c + vec2(-3.2, 3.6)], s);
    ui.painter().line_segment([c + vec2(3.2, -3.6), c + vec2(6.2, 0.0)], s);
    ui.painter().line_segment([c + vec2(6.2, 0.0), c + vec2(3.2, 3.6)], s);
    ui.painter().line_segment([c + vec2(1.2, -4.8), c + vec2(-1.2, 4.8)], s);
}

/// Crisp 12x12 workspace split-pane vector icon (used in Top Bar workspace switcher).
pub fn paint_workspace_split_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    let r = Rect::from_center_size(c, vec2(11.0, 9.5));
    painter.rect_stroke(r, 1.5, s, egui::StrokeKind::Inside);
    painter.line_segment([Pos2::new(r.left() + 3.8, r.top()), Pos2::new(r.left() + 3.8, r.bottom())], s);
}

/// Crisp 12x12 git branch vector icon.
pub fn paint_git_branch_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    let top = c + vec2(-2.6, -3.6);
    let bot = c + vec2(-2.6, 3.6);
    let br = c + vec2(2.8, -1.2);
    painter.line_segment([top, bot], s);
    painter.line_segment([bot + vec2(0.0, -2.0), br], s);
    painter.circle_filled(top, 1.4, color);
    painter.circle_filled(bot, 1.4, color);
    painter.circle_filled(br, 1.4, color);
}

/// Crisp 12x12 magnifying glass vector icon.
pub fn paint_search_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    let lens = c + vec2(-1.5, -1.5);
    painter.circle_stroke(lens, 3.6, s);
    painter.line_segment([lens + vec2(2.6, 2.6), c + vec2(4.5, 4.5)], Stroke::new(1.4_f32, color));
}


/// Maps a file name to a semantic Lucide-style vector icon and accent color.
pub fn file_icon_for_name(
    file_name: &str,
    p: CobaltForgePalette,
) -> (crate::ui::icons::UiIcon, Color32) {
    use crate::ui::icons::UiIcon;
    let lower = file_name.to_lowercase();
    if lower.ends_with(".cls") {
        (UiIcon::Code, Color32::from_rgb(0x38, 0xBD, 0xF8))
    } else if lower.ends_with(".trigger") {
        (UiIcon::Bolt, Color32::from_rgb(0xF5, 0x9E, 0x0B))
    } else if lower.ends_with(".apex") {
        (UiIcon::Bolt, Color32::from_rgb(0x38, 0xBD, 0xF8))
    } else if lower.ends_with(".flow-meta.xml") {
        (UiIcon::Layers, Color32::from_rgb(0xA7, 0x8B, 0xFA))
    } else if lower.ends_with(".permissionset-meta.xml") || lower.ends_with(".profile-meta.xml") {
        (UiIcon::Shield, Color32::from_rgb(0xA7, 0x8B, 0xFA))
    } else if lower.ends_with(".object-meta.xml") || lower.ends_with(".field-meta.xml") {
        (UiIcon::Database, Color32::from_rgb(0x2D, 0xD4, 0xBF))
    } else if lower.ends_with("-meta.xml") || lower.ends_with(".xml") || lower.ends_with(".cmp") || lower.ends_with(".svg") {
        (UiIcon::Xml, Color32::from_rgb(0x2D, 0xD4, 0xBF))
    } else if lower.ends_with(".rs") {
        (UiIcon::Code, Color32::from_rgb(0xF9, 0x73, 0x16))
    } else if lower.ends_with(".toml") {
        (UiIcon::Settings, Color32::from_rgb(0xD9, 0x77, 0x06))
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".cjs") {
        (UiIcon::Js, Color32::from_rgb(0xFA, 0xCC, 0x15))
    } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        (UiIcon::Code, Color32::from_rgb(0x3B, 0x82, 0xF6))
    } else if lower.ends_with(".jsx") {
        (UiIcon::Js, Color32::from_rgb(0x38, 0xBD, 0xF8))
    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
        (UiIcon::Html, Color32::from_rgb(0xFB, 0x71, 0x85))
    } else if lower.ends_with(".css") || lower.ends_with(".scss") {
        (UiIcon::Css, Color32::from_rgb(0x38, 0xBD, 0xF8))
    } else if lower.ends_with(".json") {
        (UiIcon::Braces, Color32::from_rgb(0x34, 0xD3, 0x99))
    } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
        (UiIcon::BookOpen, Color32::from_rgb(0x93, 0xC5, 0xFD))
    } else if lower.ends_with(".soql") || lower.ends_with(".sql") {
        (UiIcon::Database, Color32::from_rgb(0x14, 0xB8, 0xA6))
    } else if lower.ends_with(".py") {
        (UiIcon::Code, Color32::from_rgb(0x60, 0xA5, 0xFA))
    } else if lower.ends_with(".go") {
        (UiIcon::Code, Color32::from_rgb(0x22, 0xD3, 0xEE))
    } else if lower.ends_with(".yml") || lower.ends_with(".yaml") {
        (UiIcon::Settings, Color32::from_rgb(0xF4, 0x72, 0xB6))
    } else if lower.ends_with(".sh") || lower.ends_with(".ps1") || lower.ends_with(".bat") {
        (UiIcon::Terminal, Color32::from_rgb(0x4A, 0xDE, 0x80))
    } else if lower.starts_with(".git") {
        (UiIcon::GitBranch, Color32::from_rgb(0xF8, 0x71, 0x71))
    } else {
        (UiIcon::File, p.on_surface_variant)
    }
}

/// Crisp 15px Lucide-inspired vector file icon for Explorer and Editor tabs.
pub fn paint_file_type_badge(
    ui: &mut egui::Ui,
    file_name: &str,
    p: CobaltForgePalette,
) -> Color32 {
    let (icon_kind, col) = file_icon_for_name(file_name, p);
    crate::ui::icons::icon(ui, icon_kind, 14.0, col);
    col
}

/// Crisp vector chevron (`>` / `v`) for Explorer tree folders.
pub fn paint_tree_chevron(painter: &egui::Painter, center: Pos2, is_open: bool, color: Color32) {
    let s = Stroke::new(1.3_f32, color);
    if is_open {
        painter.line_segment([center + vec2(-3.0, -1.5), center + vec2(0.0, 2.0)], s);
        painter.line_segment([center + vec2(0.0, 2.0), center + vec2(3.0, -1.5)], s);
    } else {
        painter.line_segment([center + vec2(-1.5, -3.0), center + vec2(2.0, 0.0)], s);
        painter.line_segment([center + vec2(2.0, 0.0), center + vec2(-1.5, 3.0)], s);
    }
}

/// Semantic color-coded vector folder icon (closed / open) for 2026 Explorer.
pub fn paint_folder_icon(ui: &mut egui::Ui, dir_name: &str, is_open: bool, p: CobaltForgePalette) {
    let lower = dir_name.to_lowercase();
    let col = match lower.as_str() {
        "src" | "force-app" | "main" | "default" => Color32::from_rgb(0x38, 0xBD, 0xF8),
        "classes" | "triggers" | "aura" => Color32::from_rgb(0x81, 0x8C, 0xF8),
        "lwc" | "components" | "ui" => Color32::from_rgb(0x34, 0xD3, 0x99),
        "flows" | "objects" | "layouts" | "permissionsets" => Color32::from_rgb(0xA7, 0x8B, 0xFA),
        "test" | "tests" | "__tests__" => Color32::from_rgb(0x4A, 0xDE, 0x80),
        _ if lower.starts_with('.') => p.on_surface_variant,
        _ => Color32::from_rgb(0xF5, 0x9E, 0x0B),
    };
    let (rect, _) = ui.allocate_exact_size(vec2(15.0, 12.0), Sense::hover());
    let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), if is_open { 52 } else { 32 });
    let tab = Rect::from_min_size(rect.min, vec2(6.0, 2.5));
    let body = Rect::from_min_size(rect.min + vec2(0.0, 2.5), vec2(15.0, 9.5));
    ui.painter().rect_filled(tab, 1.5, col);
    ui.painter().rect(body, 2.0, fill, Stroke::new(1.0_f32, col), egui::StrokeKind::Inside);
    if is_open {
        let flap = Rect::from_min_size(rect.min + vec2(1.5, 5.5), vec2(12.0, 5.5));
        ui.painter().rect_filled(flap, 1.5, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 85));
    }
}

/// Option A vertical Flow Preview connector arrow (12x16 downward arrow).
pub fn paint_down_arrow(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
    let cx = rect.center().x;
    let s = Stroke::new(1.4_f32, color);
    ui.painter().line_segment([Pos2::new(cx, rect.top() + 1.0), Pos2::new(cx, rect.bottom() - 2.0)], s);
    ui.painter().line_segment([Pos2::new(cx - 3.0, rect.bottom() - 5.0), Pos2::new(cx, rect.bottom() - 2.0)], s);
    ui.painter().line_segment([Pos2::new(cx + 3.0, rect.bottom() - 5.0), Pos2::new(cx, rect.bottom() - 2.0)], s);
}

/// Stitch `tabs-horizontal` underline tab with optional pill badge and crisp 2px bottom indicator.
pub fn render_underline_tab(
    ui: &mut egui::Ui,
    label: &str,
    badge: Option<(&str, Color32, Color32)>,
    active: bool,
    p: CobaltForgePalette,
) -> egui::Response {
    let text_col = if active { p.on_surface } else { p.on_surface_variant };
    let resp = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let btn = egui::Button::new(RichText::new(label).color(text_col).size(11.5).strong()).frame(false);
        let r = ui.add(btn);
        if let Some((b_txt, bg, fg)) = badge {
            egui::Frame::new()
                .fill(bg)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(5, 0))
                .show(ui, |ui| {
                    ui.monospace(RichText::new(b_txt).color(fg).strong().size(10.0));
                });
        }
        r
    });
    let full_rect = resp.response.rect.expand2(vec2(4.0, 2.0));
    if active {
        let bar = Rect::from_min_size(
            Pos2::new(full_rect.left(), full_rect.bottom() - 1.0),
            vec2(full_rect.width(), 2.0),
        );
        ui.painter().rect_filled(bar, 1.0, p.primary);
    }
    resp.inner
}

pub fn paint_activity_icon(painter: &egui::Painter, c: Pos2, icon: ActivityIcon, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    match icon {
        ActivityIcon::Explorer => {
            let body = Rect::from_center_size(c + vec2(0.0, 2.0), vec2(15.0, 11.0));
            let tab = Rect::from_min_size(Pos2::new(body.left(), body.top() - 3.0), vec2(6.5, 3.5));
            painter.rect_stroke(body, 2.0, s, egui::StrokeKind::Inside);
            painter.rect_stroke(tab, 1.0, s, egui::StrokeKind::Inside);
        }
        ActivityIcon::Search => {
            let lens_c = c + vec2(-2.0, -2.0);
            painter.circle_stroke(lens_c, 5.2, s);
            painter.line_segment([lens_c + vec2(3.8, 3.8), c + vec2(7.0, 7.0)], Stroke::new(1.8_f32, color));
        }
        ActivityIcon::Git => {
            let top = c + vec2(-4.0, -5.5);
            let bot = c + vec2(-4.0, 5.5);
            let br = c + vec2(4.5, -2.0);
            painter.line_segment([top, bot], s);
            painter.line_segment([bot + vec2(0.0, -2.5), br], s);
            painter.circle_filled(top, 2.2, color);
            painter.circle_filled(bot, 2.2, color);
            painter.circle_filled(br, 2.2, color);
        }
        ActivityIcon::Salesforce => {
            // Crisp cloud silhouette with subtle bolt mark
            painter.circle_stroke(c + vec2(-3.5, 1.0), 3.6, s);
            painter.circle_stroke(c + vec2(0.5, -1.8), 4.2, s);
            painter.circle_stroke(c + vec2(4.2, 1.2), 3.1, s);
            painter.line_segment([c + vec2(-4.0, 4.4), c + vec2(4.5, 4.4)], s);
        }
        ActivityIcon::SfDevTools => {
            // Clean wrench / devtools icon
            painter.circle_stroke(c + vec2(-3.2, -3.2), 3.1, s);
            painter.line_segment([c + vec2(-1.0, -1.0), c + vec2(5.8, 5.8)], Stroke::new(2.0_f32, color));
            painter.line_segment([c + vec2(2.5, 5.5), c + vec2(6.2, 2.2)], s);
        }
        ActivityIcon::Outline => {
            for (i, w) in [14.0_f32, 10.0, 12.0].iter().enumerate() {
                let y = c.y - 5.0 + (i as f32) * 5.0;
                painter.circle_filled(Pos2::new(c.x - 6.5, y), 1.4, color);
                painter.line_segment([Pos2::new(c.x - 3.0, y), Pos2::new(c.x - 3.0 + *w - 3.0, y)], s);
            }
        }
        ActivityIcon::Terminal => {
            let box_r = Rect::from_center_size(c, vec2(15.0, 12.0));
            painter.rect_stroke(box_r, 2.0, s, egui::StrokeKind::Inside);
            painter.line_segment([c + vec2(-4.5, -2.5), c + vec2(-1.5, 0.0)], s);
            painter.line_segment([c + vec2(-1.5, 0.0), c + vec2(-4.5, 2.5)], s);
            painter.line_segment([c + vec2(0.5, 2.5), c + vec2(4.5, 2.5)], s);
        }
        ActivityIcon::Agent => {
            // Sparkle star
            painter.line_segment([c + vec2(0.0, -7.0), c + vec2(0.0, 7.0)], s);
            painter.line_segment([c + vec2(-7.0, 0.0), c + vec2(7.0, 0.0)], s);
            painter.line_segment([c + vec2(-4.0, -4.0), c + vec2(4.0, 4.0)], Stroke::new(1.1_f32, color));
            painter.line_segment([c + vec2(-4.0, 4.0), c + vec2(4.0, -4.0)], Stroke::new(1.1_f32, color));
            painter.circle_filled(c, 2.0, color);
        }
        ActivityIcon::Zen => {
            // Four corner brackets
            let d = 6.0_f32;
            let l = 3.5_f32;
            painter.line_segment([c + vec2(-d, -d + l), c + vec2(-d, -d)], s);
            painter.line_segment([c + vec2(-d, -d), c + vec2(-d + l, -d)], s);
            painter.line_segment([c + vec2(d - l, -d), c + vec2(d, -d)], s);
            painter.line_segment([c + vec2(d, -d), c + vec2(d, -d + l)], s);
            painter.line_segment([c + vec2(-d, d - l), c + vec2(-d, d)], s);
            painter.line_segment([c + vec2(-d, d), c + vec2(-d + l, d)], s);
            painter.line_segment([c + vec2(d - l, d), c + vec2(d, d)], s);
            painter.line_segment([c + vec2(d, d), c + vec2(d, d - l)], s);
        }
        ActivityIcon::Theme => {
            painter.circle_stroke(c, 6.0, s);
            painter.circle_filled(c + vec2(-2.0, -1.5), 1.4, color);
            painter.circle_filled(c + vec2(2.0, -2.0), 1.4, color);
            painter.circle_filled(c + vec2(2.2, 2.0), 1.4, color);
        }
        ActivityIcon::Settings => {
            painter.circle_stroke(c, 3.2, s);
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = vec2(angle.cos(), angle.sin());
                painter.line_segment([c + dir * 4.4, c + dir * 6.8], s);
            }
        }
    }
}

/// Counts lines in `text` matching `str::lines().count()` via a single zero-allocation byte scan.
pub fn count_text_lines(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let newlines = text.as_bytes().iter().filter(|&&b| b == b'\n').count();
    if text.ends_with('\n') { newlines } else { newlines + 1 }
}

/// Maps a vertical pointer coordinate within the minimap rail to a 1-based line number.
pub fn minimap_line_from_y(pointer_y: f32, rect_top: f32, usable_h: f32, total_lines: usize) -> usize {
    let total = total_lines.max(1);
    let frac = ((pointer_y - (rect_top + 6.0)) / usable_h.max(1.0)).clamp(0.0, 1.0);
    ((frac * (total as f32)).floor() as usize + 1).clamp(1, total)
}

/// GPU-painted Code Minimap rail displaying scaled line bars, cursor marker, search hits,
/// bookmarks, breakpoints, git gutter changes, and diagnostics. Clicking jumps to that line.
#[allow(clippy::too_many_arguments)]
pub fn render_minimap(
    ui: &mut egui::Ui,
    text: &str,
    cursor_line: usize,
    search_hits: &[usize],
    bookmarks: &HashSet<usize>,
    breakpoints: &HashSet<usize>,
    git_gutter: &HashMap<usize, GutterKind>,
    diagnostics: &[DiagnosticItem],
    p: CobaltForgePalette,
) -> Option<usize> {
    let width = 46.0_f32;
    let height = ui.available_height().max(180.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.surface_lowest);
    painter.line_segment(
        [rect.left_top(), rect.left_bottom()],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(p.outline_variant.r(), p.outline_variant.g(), p.outline_variant.b(), 80)),
    );

    let total = count_text_lines(text).max(1);
    let usable_h = (rect.height() - 12.0).max(40.0);
    let row_step = (usable_h / total as f32).clamp(1.2, 5.0);
    let bar_h = (row_step * 0.65).clamp(1.0, 2.8);
    let comment_col = Color32::from_rgba_unmultiplied(p.on_surface_variant.r(), p.on_surface_variant.g(), p.on_surface_variant.b(), 65);
    let decl_col = Color32::from_rgba_unmultiplied(p.primary.r(), p.primary.g(), p.primary.b(), 145);
    let code_col = Color32::from_rgba_unmultiplied(p.on_surface.r(), p.on_surface.g(), p.on_surface.b(), 85);

    for (idx, line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let y = rect.top() + 6.0 + (idx as f32) * row_step;
        if y > rect.bottom() - 4.0 {
            break;
        }
        let trimmed = line.trim_start();
        if !trimmed.is_empty() {
            let lead = line.len().saturating_sub(trimmed.len()).min(24) as f32;
            let x_start = rect.left() + 8.0 + lead * 0.8;
            let max_w = (rect.right() - 10.0 - x_start).max(2.0);
            let bar_w = (trimmed.len() as f32 * 0.55).clamp(3.0, max_w);
            let bar_col = if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with("<!--") {
                comment_col
            } else if trimmed.starts_with("public ") || trimmed.starts_with("pub ") || trimmed.starts_with("export ") || trimmed.starts_with("fn ") {
                decl_col
            } else {
                code_col
            };
            painter.rect_filled(Rect::from_min_size(Pos2::new(x_start, y), vec2(bar_w, bar_h)), 0.5, bar_col);
        }

        if let Some(kind) = git_gutter.get(&line_no) {
            let c = if *kind == GutterKind::Added { p.success } else { p.warning };
            painter.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + 2.0, y), vec2(2.5, bar_h.max(2.0))), 0.5, c);
        }
        if breakpoints.contains(&line_no) {
            painter.circle_filled(Pos2::new(rect.right() - 5.0, y + bar_h * 0.5), 2.5, p.error);
        } else if bookmarks.contains(&line_no) {
            painter.rect_filled(Rect::from_min_size(Pos2::new(rect.right() - 8.0, y), vec2(5.5, 2.5)), 0.5, p.accent_cyan);
        }
    }

    // Search hits
    for &hit_line in search_hits {
        let y = rect.top() + 6.0 + ((hit_line.saturating_sub(1)) as f32 / total as f32) * usable_h;
        painter.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + 6.0, y), vec2(rect.width() - 12.0, 2.0)), 0.5, p.secondary);
    }

    // Diagnostics markers
    for d in diagnostics {
        let y = rect.top() + 6.0 + ((d.line.saturating_sub(1)) as f32 / total as f32) * usable_h;
        let col = if d.severity == "error" { p.error } else { p.warning };
        painter.rect_filled(Rect::from_min_size(Pos2::new(rect.right() - 12.0, y), vec2(10.0, 2.0)), 0.5, col);
    }

    // Active cursor marker (subtle wash + left accent tick)
    let cur_y = rect.top() + 6.0 + ((cursor_line.saturating_sub(1)) as f32 / total as f32) * usable_h;
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left() + 1.0, (cur_y - 4.0).max(rect.top())), vec2(rect.width() - 2.0, 9.0)),
        1.0,
        Color32::from_rgba_unmultiplied(p.primary.r(), p.primary.g(), p.primary.b(), 22),
    );
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(rect.left() + 1.0, (cur_y - 4.0).max(rect.top())), vec2(2.0, 9.0)),
        0.5,
        p.primary,
    );

    if (resp.clicked() || resp.dragged()) && let Some(pos) = resp.interact_pointer_pos() {
        return Some(minimap_line_from_y(pos.y, rect.top(), usable_h, total));
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffViewMode {
    Unified,
    SideBySide,
    Blame,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<String>,
}

pub fn parse_diff_hunks(diff_text: &str) -> (String, Vec<DiffHunk>) {
    let mut file_header = String::new();
    let mut hunks = Vec::new();
    let mut current: Option<DiffHunk> = None;

    for line in diff_text.lines() {
        if line.starts_with("@@") {
            if let Some(h) = current.take() {
                hunks.push(h);
            }
            current = Some(DiffHunk {
                header: line.to_string(),
                lines: Vec::new(),
            });
        } else if let Some(ref mut h) = current {
            h.lines.push(line.to_string());
        } else {
            file_header.push_str(line);
            file_header.push('\n');
        }
    }
    if let Some(h) = current.take() {
        hunks.push(h);
    }
    (file_header, hunks)
}

pub fn build_single_hunk_patch(file_header: &str, hunk: &DiffHunk) -> String {
    let mut out = String::new();
    out.push_str(file_header);
    if !file_header.ends_with('\n') && !file_header.is_empty() {
        out.push('\n');
    }
    out.push_str(&hunk.header);
    out.push('\n');
    for l in &hunk.lines {
        out.push_str(l);
        out.push('\n');
    }
    out
}

#[derive(Clone, Debug)]
struct SideDiffRow {
    left_no: String,
    left_text: String,
    left_removed: bool,
    right_no: String,
    right_text: String,
    right_added: bool,
    is_hunk: bool,
}

fn parse_side_by_side(diff_text: &str) -> Vec<SideDiffRow> {
    let mut rows = Vec::new();
    let mut old_ln = 0usize;
    let mut new_ln = 0usize;
    let mut pending_removed: Vec<(usize, String)> = Vec::new();
    let mut pending_added: Vec<(usize, String)> = Vec::new();

    let flush = |rows: &mut Vec<SideDiffRow>, rem: &mut Vec<(usize, String)>, add: &mut Vec<(usize, String)>| {
        let max_len = rem.len().max(add.len());
        for i in 0..max_len {
            let l = rem.get(i);
            let r = add.get(i);
            rows.push(SideDiffRow {
                left_no: l.map(|(n, _)| n.to_string()).unwrap_or_default(),
                left_text: l.map(|(_, t)| t.clone()).unwrap_or_default(),
                left_removed: l.is_some(),
                right_no: r.map(|(n, _)| n.to_string()).unwrap_or_default(),
                right_text: r.map(|(_, t)| t.clone()).unwrap_or_default(),
                right_added: r.is_some(),
                is_hunk: false,
            });
        }
        rem.clear();
        add.clear();
    };

    for line in diff_text.lines() {
        if line.starts_with("diff --git") || line.starts_with("index ") || line.starts_with("---") || line.starts_with("+++") {
            continue;
        }
        if line.starts_with("@@") {
            flush(&mut rows, &mut pending_removed, &mut pending_added);
            // Parse @@ -old,count +new,count @@
            for part in line.split_whitespace() {
                if let Some(rest) = part.strip_prefix('-') {
                    old_ln = rest.split(',').next().and_then(|v| v.parse().ok()).unwrap_or(1);
                } else if let Some(rest) = part.strip_prefix('+') {
                    new_ln = rest.split(',').next().and_then(|v| v.parse().ok()).unwrap_or(1);
                }
            }
            rows.push(SideDiffRow {
                left_no: String::new(),
                left_text: line.to_string(),
                left_removed: false,
                right_no: String::new(),
                right_text: String::new(),
                right_added: false,
                is_hunk: true,
            });
            continue;
        }
        if let Some(rem) = line.strip_prefix('-') {
            pending_removed.push((old_ln, rem.to_string()));
            old_ln += 1;
        } else if let Some(add) = line.strip_prefix('+') {
            pending_added.push((new_ln, add.to_string()));
            new_ln += 1;
        } else {
            flush(&mut rows, &mut pending_removed, &mut pending_added);
            let ctx = line.strip_prefix(' ').unwrap_or(line);
            rows.push(SideDiffRow {
                left_no: old_ln.to_string(),
                left_text: ctx.to_string(),
                left_removed: false,
                right_no: new_ln.to_string(),
                right_text: ctx.to_string(),
                right_added: false,
                is_hunk: false,
            });
            old_ln += 1;
            new_ln += 1;
        }
    }
    flush(&mut rows, &mut pending_removed, &mut pending_added);
    rows
}

pub enum DiffAction {
    None,
    Close,
    OpenFile,
    StageHunk(String),
    UnstageHunk(String),
    RequestBlame,
}

#[allow(clippy::too_many_arguments)]
pub fn render_diff_viewer(
    ui: &mut egui::Ui,
    diff_path: &str,
    diff_text: &str,
    staged: bool,
    blame_lines: Option<&[(String, String, String)]>,
    mode: &mut DiffViewMode,
    p: CobaltForgePalette,
) -> DiffAction {
    let mut action = DiffAction::None;
    let prev_mode = *mode;
    egui::Frame::new()
        .fill(p.surface_low)
        .inner_margin(Margin::symmetric(12, 6))
        .stroke(Stroke::new(1.0_f32, p.outline_variant))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if staged { "STAGED DIFF" } else { "DIFF" })
                        .color(if staged { p.success } else { p.accent_purple })
                        .strong()
                        .size(11.0),
                );
                ui.monospace(RichText::new(diff_path).color(p.primary).strong().size(12.0));
                ui.separator();
                ui.selectable_value(mode, DiffViewMode::Unified, "Unified");
                ui.selectable_value(mode, DiffViewMode::SideBySide, "Side-by-Side");
                ui.selectable_value(mode, DiffViewMode::Blame, "Blame");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Close Diff").clicked() {
                        action = DiffAction::Close;
                    }
                    if ui.small_button("Open File").clicked() {
                        action = DiffAction::OpenFile;
                    }
                });
            });
        });

    if *mode == DiffViewMode::Blame && prev_mode != DiffViewMode::Blame {
        action = DiffAction::RequestBlame;
    }

    let add_bg = Color32::from_rgba_unmultiplied(p.success.r(), p.success.g(), p.success.b(), 26);
    let rem_bg = Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 26);
    let hunk_bg = Color32::from_rgba_unmultiplied(p.primary.r(), p.primary.g(), p.primary.b(), 22);
    let conflict_bg = Color32::from_rgba_unmultiplied(p.warning.r(), p.warning.g(), p.warning.b(), 36);

    egui::ScrollArea::both().show(ui, |ui| {
        match *mode {
            DiffViewMode::Unified => {
                let (file_header, hunks) = parse_diff_hunks(diff_text);
                if hunks.is_empty() {
                    for line in diff_text.lines() {
                        let is_conflict = line.contains("<<<<<<<") || line.contains("=======") || line.contains(">>>>>>>");
                        let (bg, col) = if is_conflict {
                            (conflict_bg, p.warning)
                        } else if line.starts_with('+') && !line.starts_with("+++") {
                            (add_bg, p.success)
                        } else if line.starts_with('-') && !line.starts_with("---") {
                            (rem_bg, p.error)
                        } else {
                            (Color32::TRANSPARENT, p.on_surface_variant)
                        };
                        egui::Frame::new().fill(bg).inner_margin(Margin::symmetric(8, 1)).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.monospace(RichText::new(line).color(col).size(12.0));
                        });
                    }
                } else {
                    for hunk in &hunks {
                        egui::Frame::new().fill(hunk_bg).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.monospace(RichText::new(&hunk.header).color(p.primary).strong().size(11.5));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let btn_lbl = if staged { "Unstage Hunk" } else { "Stage Hunk" };
                                    if ui.small_button(RichText::new(btn_lbl).color(if staged { p.warning } else { p.success })).clicked() {
                                        let patch = build_single_hunk_patch(&file_header, hunk);
                                        action = if staged {
                                            DiffAction::UnstageHunk(patch)
                                        } else {
                                            DiffAction::StageHunk(patch)
                                        };
                                    }
                                });
                            });
                        });
                        for line in &hunk.lines {
                            let is_conflict = line.contains("<<<<<<<") || line.contains("=======") || line.contains(">>>>>>>");
                            let (bg, col) = if is_conflict {
                                (conflict_bg, p.warning)
                            } else if line.starts_with('+') {
                                (add_bg, p.success)
                            } else if line.starts_with('-') {
                                (rem_bg, p.error)
                            } else {
                                (Color32::TRANSPARENT, p.on_surface_variant)
                            };
                            egui::Frame::new().fill(bg).inner_margin(Margin::symmetric(8, 1)).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.monospace(RichText::new(line).color(col).size(12.0));
                            });
                        }
                    }
                }
            }
            DiffViewMode::SideBySide => {
                let rows = parse_side_by_side(diff_text);
                if rows.is_empty() {
                    ui.monospace(RichText::new(diff_text).color(p.on_surface_variant).size(12.0));
                } else {
                    for row in rows {
                        if row.is_hunk {
                            egui::Frame::new().fill(hunk_bg).inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.monospace(RichText::new(&row.left_text).color(p.primary).size(11.5));
                            });
                            continue;
                        }
                        let l_conflict = row.left_text.contains("<<<<<<<") || row.left_text.contains("=======") || row.left_text.contains(">>>>>>>");
                        let r_conflict = row.right_text.contains("<<<<<<<") || row.right_text.contains("=======") || row.right_text.contains(">>>>>>>");
                        ui.columns(2, |cols| {
                            let l_bg = if l_conflict {
                                conflict_bg
                            } else if row.left_removed {
                                rem_bg
                            } else {
                                Color32::TRANSPARENT
                            };
                            let l_col = if l_conflict {
                                p.warning
                            } else if row.left_removed {
                                p.error
                            } else {
                                p.on_surface_variant
                            };
                            egui::Frame::new().fill(l_bg).inner_margin(Margin::symmetric(6, 1)).show(&mut cols[0], |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.monospace(RichText::new(format!("{:>4}", row.left_no)).color(p.on_surface_variant).size(11.0));
                                    ui.monospace(RichText::new(&row.left_text).color(l_col).size(11.5));
                                });
                            });
                            let r_bg = if r_conflict {
                                conflict_bg
                            } else if row.right_added {
                                add_bg
                            } else {
                                Color32::TRANSPARENT
                            };
                            let r_col = if r_conflict {
                                p.warning
                            } else if row.right_added {
                                p.success
                            } else {
                                p.on_surface_variant
                            };
                            egui::Frame::new().fill(r_bg).inner_margin(Margin::symmetric(6, 1)).show(&mut cols[1], |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.monospace(RichText::new(format!("{:>4}", row.right_no)).color(p.on_surface_variant).size(11.0));
                                    ui.monospace(RichText::new(&row.right_text).color(r_col).size(11.5));
                                });
                            });
                        });
                    }
                }
            }
            DiffViewMode::Blame => {
                if let Some(lines) = blame_lines {
                    if lines.is_empty() {
                        ui.label(RichText::new("No blame data available for this file.").color(p.on_surface_variant));
                    } else {
                        for (idx, (hash, author, code)) in lines.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.monospace(RichText::new(format!("{:>4}", idx + 1)).color(p.on_surface_variant).size(10.8));
                                ui.monospace(RichText::new(format!("{hash:<9}")).color(p.accent_cyan).size(10.8));
                                ui.monospace(RichText::new(format!("{:<26}", author.chars().take(26).collect::<String>())).color(p.secondary).size(10.5));
                                ui.monospace(RichText::new(code).color(p.on_surface).size(11.5));
                            });
                        }
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Click to load git blame for this file.").color(p.on_surface_variant));
                        if ui.small_button("Load Blame").clicked() {
                            action = DiffAction::RequestBlame;
                        }
                    });
                }
            }
        }
    });

    action
}

pub enum WelcomeAction {
    None,
    NewProject,
    OpenPalette,
    OpenFolder,
    CloneRepo(String),
    NewScratchpad,
    GlobalSearch,
    OpenDeployWizard,
    RunTests,
    DispatchAgent,
    OpenRecent(String),
    OpenWorkspace(String),
    TogglePinWorkspace(String),
    RemoveWorkspace(String),
    SelectOrg(String),
    RefreshOrgs,
}

#[allow(clippy::too_many_arguments)]
pub fn render_welcome_dashboard(
    ui: &mut egui::Ui,
    workspace_name: &str,
    git_branch: &str,
    total_files: usize,
    apex_count: usize,
    lwc_count: usize,
    rust_count: usize,
    test_count: usize,
    recent_files: &[String],
    recent_workspaces: &[String],
    pinned_workspaces: &[String],
    orgs: &[(String, String, bool)],
    clone_url: &mut String,
    p: CobaltForgePalette,
) -> WelcomeAction {
    let mut action = WelcomeAction::None;

    let subtle = p.subtle_divider(true);
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(860.0);

            // Precision Futurism Hero Card
            egui::Frame::new()
                .fill(p.surface_low)
                .stroke(Stroke::new(1.0_f32, subtle))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Bille's IDE").color(p.primary).strong().size(24.0));
                            ui.label(
                                RichText::new("Precision Futurism · Multi-Language, AI-Native & Salesforce DX Studio")
                                    .color(p.on_surface_variant)
                                    .size(13.0),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::Frame::new()
                                .fill(p.surface_high)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.monospace(RichText::new(format!("{workspace_name} · {git_branch}")).color(p.accent_cyan).size(11.5));
                                });
                        });
                    });
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("New Project...").color(p.on_primary).strong()).fill(p.primary))
                            .clicked()
                        {
                            action = WelcomeAction::NewProject;
                        }
                        if ui
                            .add(egui::Button::new(RichText::new("Open Folder...").color(p.on_primary_container).strong()).fill(p.primary_container))
                            .clicked()
                        {
                            action = WelcomeAction::OpenFolder;
                        }
                        if ui.button("Command Palette (Ctrl+Shift+P)").clicked() {
                            action = WelcomeAction::OpenPalette;
                        }
                        if ui.button("Deployment Wizard").clicked() {
                            action = WelcomeAction::OpenDeployWizard;
                        }
                        ui.separator();
                        ui.add(
                            egui::TextEdit::singleline(clone_url)
                                .desired_width(240.0)
                                .hint_text("https://github.com/org/repo.git"),
                        );
                        if ui.add_enabled(!clone_url.trim().is_empty(), egui::Button::new("Clone Repo")).clicked() {
                            action = WelcomeAction::CloneRepo(clone_url.trim().to_string());
                        }
                    });
                    ui.add_space(12.0);
                    // Workspace Metric Chips
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, val, col) in [
                            ("Files", total_files.to_string(), p.on_surface),
                            ("Apex", apex_count.to_string(), p.accent_cyan),
                            ("LWC/JS", lwc_count.to_string(), p.warning),
                            ("Rust", rust_count.to_string(), p.secondary),
                            ("Unit Tests", test_count.to_string(), p.success),
                        ] {
                            egui::Frame::new()
                                .fill(p.surface_high)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(12, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(val).color(col).strong().size(14.0));
                                        ui.label(RichText::new(lbl).color(p.on_surface_variant).size(11.5));
                                    });
                                });
                        }
                    });
                });

            ui.add_space(14.0);

            // Quick Actions Grid
            ui.columns(3, |cols| {
                let cards = [
                    ("Open File / Command", "Ctrl+P", "Context-smart sf, test, deploy, @ symbols", p.primary, WelcomeAction::OpenPalette),
                    ("New Scratchpad", "Ctrl+N", "Instant Apex, SOQL, JSON, or Rust buffer", p.accent_cyan, WelcomeAction::NewScratchpad),
                    ("Global Search & Replace", "Ctrl+Shift+F", "Regex search & replace across workspace", p.secondary, WelcomeAction::GlobalSearch),
                ];
                for (i, (title, key, desc, col, act)) in cards.into_iter().enumerate() {
                    let resp = egui::Frame::new()
                        .fill(p.surface_container)
                        .stroke(Stroke::new(1.0_f32, p.outline_variant))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(12))
                        .show(&mut cols[i], |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(title).color(col).strong().size(13.0));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.monospace(RichText::new(key).color(p.on_surface_variant).size(10.5));
                                });
                            });
                            ui.add_space(4.0);
                            ui.label(RichText::new(desc).color(p.on_surface_variant).size(11.5));
                        })
                        .response
                        .interact(Sense::click());
                    if resp.clicked() {
                        action = act;
                    }
                }
            });
            ui.add_space(8.0);
            ui.columns(3, |cols| {
                let cards = [
                    ("Deployment Workflow", "4-Step", "Select → Review → Deploy → Result", p.accent_cyan, WelcomeAction::OpenDeployWizard),
                    ("Run Test Suite", "Explorer", "Apex, Jest/Vitest, LWC Jest & Cargo + Debug", p.success, WelcomeAction::RunTests),
                    ("Agent Chat", "Ask/Agent/Harness", "Timeline, diffs, approval gate & Bille's Agent Harness", p.secondary, WelcomeAction::DispatchAgent),
                ];
                for (i, (title, key, desc, col, act)) in cards.into_iter().enumerate() {
                    let resp = egui::Frame::new()
                        .fill(p.surface_container)
                        .stroke(Stroke::new(1.0_f32, p.outline_variant))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(12))
                        .show(&mut cols[i], |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(title).color(col).strong().size(13.0));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.monospace(RichText::new(key).color(p.on_surface_variant).size(10.5));
                                });
                            });
                            ui.add_space(4.0);
                            ui.label(RichText::new(desc).color(p.on_surface_variant).size(11.5));
                        })
                        .response
                        .interact(Sense::click());
                    if resp.clicked() {
                        action = act;
                    }
                }
            });

            ui.add_space(14.0);

            // Recent Projects + Salesforce Orgs Quick Access
            ui.columns(2, |cols| {
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(14))
                    .show(&mut cols[0], |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new("RECENT PROJECTS").color(p.on_surface_variant).strong().size(11.0));
                        ui.add_space(6.0);
                        if recent_workspaces.is_empty() {
                            ui.label(RichText::new("No recent workspaces yet.").color(p.on_surface_variant).size(11.5));
                        } else {
                            let mut ordered = recent_workspaces.to_vec();
                            ordered.sort_by_key(|w| !pinned_workspaces.contains(w));
                            for ws in ordered.iter().take(6) {
                                let is_pinned = pinned_workspaces.contains(ws);
                                let short = ws.rsplit(['\\', '/']).next().unwrap_or(ws);
                                ui.horizontal(|ui| {
                                    let pin_lbl = if is_pinned { "★" } else { "☆" };
                                    if ui.add(egui::Button::new(RichText::new(pin_lbl).color(if is_pinned { p.warning } else { p.outline })).frame(false)).on_hover_text("Pin/Unpin").clicked() {
                                        action = WelcomeAction::TogglePinWorkspace(ws.clone());
                                    }
                                    if ui.selectable_label(false, RichText::new(short).color(p.primary).strong().size(11.5)).on_hover_text(ws).clicked() {
                                        action = WelcomeAction::OpenWorkspace(ws.clone());
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.add(egui::Button::new(RichText::new("×").color(p.outline)).frame(false)).on_hover_text("Remove").clicked() {
                                            action = WelcomeAction::RemoveWorkspace(ws.clone());
                                        }
                                    });
                                });
                            }
                        }
                    });

                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(14))
                    .show(&mut cols[1], |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("SALESFORCE ORGS").color(p.accent_cyan).strong().size(11.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Refresh").clicked() {
                                    action = WelcomeAction::RefreshOrgs;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        if orgs.is_empty() {
                            ui.label(RichText::new("Click Refresh to discover authenticated Salesforce orgs.").color(p.on_surface_variant).size(11.5));
                        } else {
                            for (alias, org_type, is_prod) in orgs.iter().take(5) {
                                ui.horizontal(|ui| {
                                    let dot_col = if *is_prod { p.warning } else { p.success };
                                    ui.colored_label(dot_col, "●");
                                    if ui.selectable_label(false, RichText::new(alias).color(p.on_surface).monospace().size(11.5)).clicked() {
                                        action = WelcomeAction::SelectOrg(alias.clone());
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.monospace(RichText::new(if *is_prod { "PROD GUARD" } else { org_type.as_str() }).color(dot_col).size(10.0));
                                    });
                                });
                            }
                        }
                    });
            });

            ui.add_space(12.0);

            // Recent Files + Shortcuts Row
            ui.columns(2, |cols| {
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(14))
                    .show(&mut cols[0], |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new("RECENT FILES").color(p.on_surface_variant).strong().size(11.0));
                        ui.add_space(6.0);
                        if recent_files.is_empty() {
                            ui.label(RichText::new("No recent files yet — open one from Explorer or Ctrl+P.").color(p.on_surface_variant).size(11.5));
                        } else {
                            for rel in recent_files.iter().take(6) {
                                let name = rel.rsplit('/').next().unwrap_or(rel);
                                if ui
                                    .selectable_label(false, RichText::new(format!("{name}  ·  {rel}")).monospace().color(p.primary).size(11.5))
                                    .clicked()
                                {
                                    action = WelcomeAction::OpenRecent(rel.clone());
                                }
                            }
                        }
                    });

                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(14))
                    .show(&mut cols[1], |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new("KEYBOARD SHORTCUTS").color(p.on_surface_variant).strong().size(11.0));
                        ui.add_space(6.0);
                        for (k, v) in [
                            ("Ctrl+P / Ctrl+Shift+P", "Command Palette / Files"),
                            ("Ctrl+G / Ctrl+Shift+O", "Go to Line / Go to Symbol"),
                            ("Alt+Shift+F", "Format Document"),
                            ("F2 / F11", "Toggle Bookmark / Zen Mode"),
                            ("Ctrl+B / Ctrl+J / Ctrl+\\", "Sidebar / Dock / Split"),
                            ("Ctrl+,", "Settings"),
                        ] {
                            ui.horizontal(|ui| {
                                ui.monospace(RichText::new(format!("{k:<22}")).color(p.secondary).size(11.0));
                                ui.label(RichText::new(v).color(p.on_surface_variant).size(11.0));
                            });
                        }
                    });
            });
        });
        ui.add_space(24.0);
    });

    action
}

#[allow(dead_code)]
pub fn modal_window_frame(ctx: &egui::Context, p: CobaltForgePalette) -> egui::Frame {
    egui::Frame::window(&ctx.style())
        .fill(p.surface_container)
        .stroke(Stroke::new(1.0_f32, p.outline_variant))
        .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_LG))
        .inner_margin(Margin::same(12))
}

pub fn render_kbd_chip(ui: &mut egui::Ui, label: &str, p: CobaltForgePalette) {
    egui::Frame::new()
        .fill(p.surface_highest)
        .stroke(Stroke::new(0.75_f32, p.outline_variant))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.monospace(RichText::new(label).color(p.on_surface_variant).size(10.0));
        });
}

#[allow(dead_code)]
pub fn render_pill_badge(ui: &mut egui::Ui, label: &str, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_PILL))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).color(fg).strong().size(10.0));
        });
}

pub fn render_segmented_control<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    items: &[(T, &str)],
    p: CobaltForgePalette,
) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(p.surface_lowest)
        .stroke(Stroke::new(0.75_f32, p.outline_variant))
        .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_MD))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, label) in items {
                    let active = *current == val;
                    let fill = if active { p.surface_high } else { Color32::TRANSPARENT };
                    let text_col = if active { p.on_surface } else { p.on_surface_variant };
                    let btn = egui::Button::new(
                        RichText::new(label)
                            .color(text_col)
                            .size(11.0)
                            .strong(),
                    )
                    .fill(fill)
                    .stroke(if active {
                        Stroke::new(0.75_f32, p.outline_variant)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(6));
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !active
                    {
                        *current = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

#[allow(dead_code)]
pub fn render_tonal_card(
    ui: &mut egui::Ui,
    p: CobaltForgePalette,
    accent: Option<Color32>,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(p.surface_high)
        .stroke(Stroke::new(1.0_f32, p.outline_variant))
        .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_LG))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            if let Some(acc) = accent {
                ui.horizontal(|ui| {
                    let (bar_r, _) = ui.allocate_exact_size(vec2(3.0, 16.0), Sense::hover());
                    ui.painter().rect_filled(bar_r, 2.0, acc);
                    ui.vertical(|ui| add_contents(ui));
                });
            } else {
                add_contents(ui);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_diff_hunks_and_builds_single_hunk_patch() {
        let diff = "diff --git a/Foo.cls b/Foo.cls\nindex 111..222 100644\n--- a/Foo.cls\n+++ b/Foo.cls\n@@ -1,2 +1,3 @@\n line1\n+added1\n line2\n@@ -10,2 +11,2 @@\n-old\n+new\n";
        let (header, hunks) = parse_diff_hunks(diff);
        assert!(header.contains("diff --git a/Foo.cls b/Foo.cls"));
        assert_eq!(hunks.len(), 2);
        let patch = build_single_hunk_patch(&header, &hunks[0]);
        assert!(patch.contains("@@ -1,2 +1,3 @@"));
        assert!(patch.contains("+added1"));
        assert!(!patch.contains("+new"));
    }

    #[test]
    fn count_text_lines_matches_str_lines_count() {
        let samples = [
            "",
            "single",
            "single\n",
            "\n",
            "a\nb",
            "a\nb\n",
            "a\n\n",
            "a\r\nb\r\n",
            "a\r\nb",
            "héllo\nwörld 🌍\n",
        ];
        for s in samples {
            assert_eq!(count_text_lines(s), s.lines().count(), "mismatch for {s:?}");
        }
    }

    #[test]
    fn minimap_line_from_y_clamps_and_maps_linearly() {
        assert_eq!(minimap_line_from_y(0.0, 10.0, 100.0, 50), 1);
        assert_eq!(minimap_line_from_y(16.0, 10.0, 100.0, 50), 1);
        assert_eq!(minimap_line_from_y(66.0, 10.0, 100.0, 50), 26);
        assert_eq!(minimap_line_from_y(200.0, 10.0, 100.0, 50), 50);
        assert_eq!(minimap_line_from_y(50.0, 10.0, 100.0, 0), 1);
    }
}
