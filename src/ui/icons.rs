use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};

/// Crisp 14–16px Lucide-inspired vector icons painted directly on `egui::Painter`.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiIcon {
    Search,
    Folder,
    File,
    GitBranch,
    Play,
    Bug,
    Settings,
    Sparkles,
    Terminal,
    Check,
    AlertTriangle,
    X,
    Plus,
    Refresh,
    ChevronRight,
    ChevronDown,
    Cloud,
    Database,
    Layers,
    Shield,
    Code,
    Eye,
    Copy,
    Trash,
    Pin,
    BookOpen,
    Split,
    PanelBottom,
    Rocket,
    Xml,
    Braces,
    Bolt,
    Js,
    Html,
    Css,
}

/// Allocates a square icon slot and paints `icon` at `size` (typically 14.0–16.0 px).
pub fn icon(ui: &mut egui::Ui, icon: UiIcon, size: f32, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    paint_icon_in_rect(ui.painter(), rect, icon, color);
    resp
}

/// Paints `icon` centered inside `rect` at `size`.
pub fn paint_icon(painter: &egui::Painter, center: Pos2, size: f32, icon: UiIcon, color: Color32) {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    paint_icon_in_rect(painter, rect, icon, color);
}

pub fn paint_icon_in_rect(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 16.0;
    let sw = (1.35 * s).max(1.1);
    let st = Stroke::new(sw, color);

    match icon {
        UiIcon::Search => {
            let ring_c = pos2(c.x - 1.5 * s, c.y - 1.5 * s);
            painter.circle_stroke(ring_c, 4.2 * s, st);
            painter.line_segment(
                [pos2(c.x + 1.6 * s, c.y + 1.6 * s), pos2(c.x + 5.5 * s, c.y + 5.5 * s)],
                st,
            );
        }
        UiIcon::Folder => {
            let r = Rect::from_min_max(
                pos2(c.x - 6.0 * s, c.y - 3.5 * s),
                pos2(c.x + 6.0 * s, c.y + 5.0 * s),
            );
            painter.rect_stroke(r, 1.5 * s, st, egui::StrokeKind::Inside);
            painter.line_segment(
                [pos2(c.x - 5.5 * s, c.y - 3.5 * s), pos2(c.x - 3.8 * s, c.y - 5.5 * s)],
                st,
            );
            painter.line_segment(
                [pos2(c.x - 3.8 * s, c.y - 5.5 * s), pos2(c.x - 0.5 * s, c.y - 5.5 * s)],
                st,
            );
            painter.line_segment(
                [pos2(c.x - 0.5 * s, c.y - 5.5 * s), pos2(c.x + 1.0 * s, c.y - 3.5 * s)],
                st,
            );
        }
        UiIcon::File => {
            let r = Rect::from_min_max(
                pos2(c.x - 4.5 * s, c.y - 5.8 * s),
                pos2(c.x + 4.5 * s, c.y + 5.8 * s),
            );
            painter.rect_stroke(r, 1.2 * s, st, egui::StrokeKind::Inside);
            painter.line_segment(
                [pos2(c.x - 2.2 * s, c.y - 1.5 * s), pos2(c.x + 2.2 * s, c.y - 1.5 * s)],
                st,
            );
            painter.line_segment(
                [pos2(c.x - 2.2 * s, c.y + 1.8 * s), pos2(c.x + 2.2 * s, c.y + 1.8 * s)],
                st,
            );
        }
        UiIcon::GitBranch => {
            painter.circle_stroke(pos2(c.x - 3.2 * s, c.y - 4.2 * s), 1.6 * s, st);
            painter.circle_stroke(pos2(c.x - 3.2 * s, c.y + 4.2 * s), 1.6 * s, st);
            painter.circle_stroke(pos2(c.x + 3.5 * s, c.y - 1.5 * s), 1.6 * s, st);
            painter.line_segment(
                [pos2(c.x - 3.2 * s, c.y - 2.6 * s), pos2(c.x - 3.2 * s, c.y + 2.6 * s)],
                st,
            );
            painter.line_segment(
                [pos2(c.x - 3.2 * s, c.y + 1.2 * s), pos2(c.x + 2.0 * s, c.y - 0.8 * s)],
                st,
            );
        }
        UiIcon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x - 3.5 * s, c.y - 5.0 * s),
                    pos2(c.x + 5.0 * s, c.y),
                    pos2(c.x - 3.5 * s, c.y + 5.0 * s),
                ],
                color,
                Stroke::NONE,
            ));
        }
        UiIcon::Bug => {
            let body = Rect::from_center_size(pos2(c.x, c.y + 0.8 * s), vec2(6.5 * s, 8.0 * s));
            painter.rect_stroke(body, 3.0 * s, st, egui::StrokeKind::Inside);
            painter.line_segment([pos2(c.x - 5.2 * s, c.y - 1.0 * s), pos2(c.x - 3.2 * s, c.y - 1.0 * s)], st);
            painter.line_segment([pos2(c.x + 3.2 * s, c.y - 1.0 * s), pos2(c.x + 5.2 * s, c.y - 1.0 * s)], st);
            painter.line_segment([pos2(c.x - 5.2 * s, c.y + 2.5 * s), pos2(c.x - 3.2 * s, c.y + 2.5 * s)], st);
            painter.line_segment([pos2(c.x + 3.2 * s, c.y + 2.5 * s), pos2(c.x + 5.2 * s, c.y + 2.5 * s)], st);
            painter.line_segment([pos2(c.x - 2.0 * s, c.y - 5.2 * s), pos2(c.x - 1.0 * s, c.y - 3.2 * s)], st);
            painter.line_segment([pos2(c.x + 2.0 * s, c.y - 5.2 * s), pos2(c.x + 1.0 * s, c.y - 3.2 * s)], st);
        }
        UiIcon::Settings => {
            painter.circle_stroke(c, 4.4 * s, st);
            painter.circle_stroke(c, 1.8 * s, st);
            for i in 0..4 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dx = ang.cos() * 6.0 * s;
                let dy = ang.sin() * 6.0 * s;
                painter.line_segment([pos2(c.x - dx, c.y - dy), pos2(c.x + dx, c.y + dy)], Stroke::new(1.0 * s, color));
            }
        }
        UiIcon::Sparkles => {
            // 4-point star + small accent dot
            let pts = [
                pos2(c.x, c.y - 5.8 * s),
                pos2(c.x + 1.5 * s, c.y - 1.5 * s),
                pos2(c.x + 5.8 * s, c.y),
                pos2(c.x + 1.5 * s, c.y + 1.5 * s),
                pos2(c.x, c.y + 5.8 * s),
                pos2(c.x - 1.5 * s, c.y + 1.5 * s),
                pos2(c.x - 5.8 * s, c.y),
                pos2(c.x - 1.5 * s, c.y - 1.5 * s),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], st);
            }
            painter.circle_filled(pos2(c.x + 4.4 * s, c.y - 4.4 * s), 1.1 * s, color);
        }
        UiIcon::Terminal => {
            let r = Rect::from_center_size(c, vec2(12.0 * s, 9.5 * s));
            painter.rect_stroke(r, 1.8 * s, st, egui::StrokeKind::Inside);
            painter.line_segment([pos2(c.x - 3.8 * s, c.y - 2.0 * s), pos2(c.x - 1.5 * s, c.y)], st);
            painter.line_segment([pos2(c.x - 1.5 * s, c.y), pos2(c.x - 3.8 * s, c.y + 2.0 * s)], st);
            painter.line_segment([pos2(c.x - 0.2 * s, c.y + 2.2 * s), pos2(c.x + 3.5 * s, c.y + 2.2 * s)], st);
        }
        UiIcon::Check => {
            painter.line_segment([pos2(c.x - 4.5 * s, c.y + 0.2 * s), pos2(c.x - 1.2 * s, c.y + 3.6 * s)], st);
            painter.line_segment([pos2(c.x - 1.2 * s, c.y + 3.6 * s), pos2(c.x + 4.8 * s, c.y - 3.4 * s)], st);
        }
        UiIcon::AlertTriangle => {
            let top = pos2(c.x, c.y - 5.2 * s);
            let bl = pos2(c.x - 5.5 * s, c.y + 4.5 * s);
            let br = pos2(c.x + 5.5 * s, c.y + 4.5 * s);
            painter.line_segment([top, bl], st);
            painter.line_segment([bl, br], st);
            painter.line_segment([br, top], st);
            painter.line_segment([pos2(c.x, c.y - 1.8 * s), pos2(c.x, c.y + 1.2 * s)], st);
            painter.circle_filled(pos2(c.x, c.y + 2.9 * s), 0.9 * s, color);
        }
        UiIcon::X => {
            painter.line_segment([pos2(c.x - 3.8 * s, c.y - 3.8 * s), pos2(c.x + 3.8 * s, c.y + 3.8 * s)], st);
            painter.line_segment([pos2(c.x + 3.8 * s, c.y - 3.8 * s), pos2(c.x - 3.8 * s, c.y + 3.8 * s)], st);
        }
        UiIcon::Plus => {
            painter.line_segment([pos2(c.x - 4.5 * s, c.y), pos2(c.x + 4.5 * s, c.y)], st);
            painter.line_segment([pos2(c.x, c.y - 4.5 * s), pos2(c.x, c.y + 4.5 * s)], st);
        }
        UiIcon::Refresh => {
            painter.circle_stroke(c, 4.4 * s, st);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(c.x + 2.5 * s, c.y - 5.2 * s),
                    pos2(c.x + 5.5 * s, c.y - 2.4 * s),
                    pos2(c.x + 1.5 * s, c.y - 1.6 * s),
                ],
                color,
                Stroke::NONE,
            ));
        }
        UiIcon::ChevronRight => {
            painter.line_segment([pos2(c.x - 1.8 * s, c.y - 3.6 * s), pos2(c.x + 2.2 * s, c.y)], st);
            painter.line_segment([pos2(c.x + 2.2 * s, c.y), pos2(c.x - 1.8 * s, c.y + 3.6 * s)], st);
        }
        UiIcon::ChevronDown => {
            painter.line_segment([pos2(c.x - 3.6 * s, c.y - 1.8 * s), pos2(c.x, c.y + 2.2 * s)], st);
            painter.line_segment([pos2(c.x, c.y + 2.2 * s), pos2(c.x + 3.6 * s, c.y - 1.8 * s)], st);
        }
        UiIcon::Cloud => {
            painter.circle_stroke(pos2(c.x - 1.5 * s, c.y - 1.0 * s), 3.4 * s, st);
            painter.circle_stroke(pos2(c.x + 2.4 * s, c.y + 0.5 * s), 2.5 * s, st);
            painter.line_segment([pos2(c.x - 4.2 * s, c.y + 3.0 * s), pos2(c.x + 4.4 * s, c.y + 3.0 * s)], st);
        }
        UiIcon::Database => {
            let r = Rect::from_center_size(c, vec2(9.0 * s, 10.5 * s));
            painter.rect_stroke(r, 2.5 * s, st, egui::StrokeKind::Inside);
            painter.line_segment([pos2(c.x - 4.2 * s, c.y - 1.5 * s), pos2(c.x + 4.2 * s, c.y - 1.5 * s)], st);
            painter.line_segment([pos2(c.x - 4.2 * s, c.y + 1.8 * s), pos2(c.x + 4.2 * s, c.y + 1.8 * s)], st);
        }
        UiIcon::Layers => {
            painter.line_segment([pos2(c.x, c.y - 5.0 * s), pos2(c.x + 5.2 * s, c.y - 2.0 * s)], st);
            painter.line_segment([pos2(c.x + 5.2 * s, c.y - 2.0 * s), pos2(c.x, c.y + 1.0 * s)], st);
            painter.line_segment([pos2(c.x, c.y + 1.0 * s), pos2(c.x - 5.2 * s, c.y - 2.0 * s)], st);
            painter.line_segment([pos2(c.x - 5.2 * s, c.y - 2.0 * s), pos2(c.x, c.y - 5.0 * s)], st);
            painter.line_segment([pos2(c.x - 5.0 * s, c.y + 1.5 * s), pos2(c.x, c.y + 4.5 * s)], st);
            painter.line_segment([pos2(c.x, c.y + 4.5 * s), pos2(c.x + 5.0 * s, c.y + 1.5 * s)], st);
        }
        UiIcon::Shield => {
            let pts = [
                pos2(c.x, c.y - 5.5 * s),
                pos2(c.x + 4.8 * s, c.y - 3.5 * s),
                pos2(c.x + 4.2 * s, c.y + 1.5 * s),
                pos2(c.x, c.y + 5.5 * s),
                pos2(c.x - 4.2 * s, c.y + 1.5 * s),
                pos2(c.x - 4.8 * s, c.y - 3.5 * s),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], st);
            }
        }
        UiIcon::Code => {
            painter.line_segment([pos2(c.x - 2.5 * s, c.y - 3.5 * s), pos2(c.x - 5.5 * s, c.y)], st);
            painter.line_segment([pos2(c.x - 5.5 * s, c.y), pos2(c.x - 2.5 * s, c.y + 3.5 * s)], st);
            painter.line_segment([pos2(c.x + 2.5 * s, c.y - 3.5 * s), pos2(c.x + 5.5 * s, c.y)], st);
            painter.line_segment([pos2(c.x + 5.5 * s, c.y), pos2(c.x + 2.5 * s, c.y + 3.5 * s)], st);
            painter.line_segment([pos2(c.x + 1.2 * s, c.y - 4.2 * s), pos2(c.x - 1.2 * s, c.y + 4.2 * s)], st);
        }
        UiIcon::Eye => {
            painter.circle_stroke(c, 2.0 * s, st);
            painter.line_segment([pos2(c.x - 5.5 * s, c.y), pos2(c.x, c.y - 3.5 * s)], st);
            painter.line_segment([pos2(c.x, c.y - 3.5 * s), pos2(c.x + 5.5 * s, c.y)], st);
            painter.line_segment([pos2(c.x - 5.5 * s, c.y), pos2(c.x, c.y + 3.5 * s)], st);
            painter.line_segment([pos2(c.x, c.y + 3.5 * s), pos2(c.x + 5.5 * s, c.y)], st);
        }
        UiIcon::Copy => {
            let r1 = Rect::from_min_max(pos2(c.x - 4.5 * s, c.y - 4.5 * s), pos2(c.x + 2.0 * s, c.y + 2.5 * s));
            let r2 = Rect::from_min_max(pos2(c.x - 2.0 * s, c.y - 2.0 * s), pos2(c.x + 4.5 * s, c.y + 5.0 * s));
            painter.rect_stroke(r1, 1.0 * s, st, egui::StrokeKind::Inside);
            painter.rect_stroke(r2, 1.0 * s, st, egui::StrokeKind::Inside);
        }
        UiIcon::Trash => {
            painter.line_segment([pos2(c.x - 5.0 * s, c.y - 3.2 * s), pos2(c.x + 5.0 * s, c.y - 3.2 * s)], st);
            let r = Rect::from_min_max(pos2(c.x - 3.5 * s, c.y - 3.2 * s), pos2(c.x + 3.5 * s, c.y + 5.0 * s));
            painter.rect_stroke(r, 1.0 * s, st, egui::StrokeKind::Inside);
            painter.line_segment([pos2(c.x - 1.8 * s, c.y - 5.0 * s), pos2(c.x + 1.8 * s, c.y - 5.0 * s)], st);
        }
        UiIcon::Pin => {
            painter.circle_stroke(pos2(c.x + 1.5 * s, c.y - 2.5 * s), 2.5 * s, st);
            painter.line_segment([pos2(c.x - 0.5 * s, c.y - 0.5 * s), pos2(c.x - 4.5 * s, c.y + 4.5 * s)], st);
        }
        UiIcon::BookOpen => {
            let l = Rect::from_min_max(pos2(c.x - 5.5 * s, c.y - 4.2 * s), pos2(c.x, c.y + 4.2 * s));
            let r = Rect::from_min_max(pos2(c.x, c.y - 4.2 * s), pos2(c.x + 5.5 * s, c.y + 4.2 * s));
            painter.rect_stroke(l, 1.0 * s, st, egui::StrokeKind::Inside);
            painter.rect_stroke(r, 1.0 * s, st, egui::StrokeKind::Inside);
        }
        UiIcon::Split => {
            let r = Rect::from_center_size(c, vec2(11.5 * s, 9.5 * s));
            painter.rect_stroke(r, 1.5 * s, st, egui::StrokeKind::Inside);
            painter.line_segment([pos2(c.x, r.top()), pos2(c.x, r.bottom())], st);
        }
        UiIcon::PanelBottom => {
            let r = Rect::from_center_size(c, vec2(11.5 * s, 9.5 * s));
            painter.rect_stroke(r, 1.5 * s, st, egui::StrokeKind::Inside);
            painter.line_segment([pos2(r.left(), c.y + 1.2 * s), pos2(r.right(), c.y + 1.2 * s)], st);
        }
        UiIcon::Rocket => {
            painter.line_segment([pos2(c.x - 3.0 * s, c.y + 3.0 * s), pos2(c.x + 4.5 * s, c.y - 4.5 * s)], st);
            painter.circle_stroke(pos2(c.x + 1.0 * s, c.y - 1.0 * s), 3.0 * s, st);
            painter.line_segment([pos2(c.x - 4.8 * s, c.y + 4.8 * s), pos2(c.x - 2.2 * s, c.y + 2.2 * s)], st);
        }
        UiIcon::Xml => {
            // Crisp `< />` angle brackets + slash for XML / -meta.xml files
            painter.line_segment([pos2(c.x - 2.8 * s, c.y - 3.2 * s), pos2(c.x - 5.8 * s, c.y)], st);
            painter.line_segment([pos2(c.x - 5.8 * s, c.y), pos2(c.x - 2.8 * s, c.y + 3.2 * s)], st);
            painter.line_segment([pos2(c.x + 2.8 * s, c.y - 3.2 * s), pos2(c.x + 5.8 * s, c.y)], st);
            painter.line_segment([pos2(c.x + 5.8 * s, c.y), pos2(c.x + 2.8 * s, c.y + 3.2 * s)], st);
            painter.line_segment([pos2(c.x + 1.2 * s, c.y - 4.2 * s), pos2(c.x - 1.2 * s, c.y + 4.2 * s)], st);
        }
        UiIcon::Braces => {
            // Crisp `{ }` curly braces for JSON files
            painter.line_segment([pos2(c.x - 1.8 * s, c.y - 5.0 * s), pos2(c.x - 3.5 * s, c.y - 3.8 * s)], st);
            painter.line_segment([pos2(c.x - 3.5 * s, c.y - 3.8 * s), pos2(c.x - 3.5 * s, c.y - 1.0 * s)], st);
            painter.line_segment([pos2(c.x - 3.5 * s, c.y - 1.0 * s), pos2(c.x - 5.0 * s, c.y)], st);
            painter.line_segment([pos2(c.x - 5.0 * s, c.y), pos2(c.x - 3.5 * s, c.y + 1.0 * s)], st);
            painter.line_segment([pos2(c.x - 3.5 * s, c.y + 1.0 * s), pos2(c.x - 3.5 * s, c.y + 3.8 * s)], st);
            painter.line_segment([pos2(c.x - 3.5 * s, c.y + 3.8 * s), pos2(c.x - 1.8 * s, c.y + 5.0 * s)], st);

            painter.line_segment([pos2(c.x + 1.8 * s, c.y - 5.0 * s), pos2(c.x + 3.5 * s, c.y - 3.8 * s)], st);
            painter.line_segment([pos2(c.x + 3.5 * s, c.y - 3.8 * s), pos2(c.x + 3.5 * s, c.y - 1.0 * s)], st);
            painter.line_segment([pos2(c.x + 3.5 * s, c.y - 1.0 * s), pos2(c.x + 5.0 * s, c.y)], st);
            painter.line_segment([pos2(c.x + 5.0 * s, c.y), pos2(c.x + 3.5 * s, c.y + 1.0 * s)], st);
            painter.line_segment([pos2(c.x + 3.5 * s, c.y + 1.0 * s), pos2(c.x + 3.5 * s, c.y + 3.8 * s)], st);
            painter.line_segment([pos2(c.x + 3.5 * s, c.y + 3.8 * s), pos2(c.x + 1.8 * s, c.y + 5.0 * s)], st);
        }
        UiIcon::Bolt => {
            // Crisp lightning bolt for Apex Triggers & Anonymous Apex scripts
            let pts = [
                pos2(c.x + 1.0 * s, c.y - 5.5 * s),
                pos2(c.x - 4.2 * s, c.y + 0.5 * s),
                pos2(c.x - 0.2 * s, c.y + 0.5 * s),
                pos2(c.x - 1.2 * s, c.y + 5.5 * s),
                pos2(c.x + 4.2 * s, c.y - 0.5 * s),
                pos2(c.x + 0.2 * s, c.y - 0.5 * s),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], st);
            }
        }
        UiIcon::Js => {
            // Rounded square badge with crisp vector `J` and `S` strokes
            let r = Rect::from_center_size(c, vec2(12.0 * s, 12.0 * s));
            painter.rect_stroke(r, 2.2 * s, st, egui::StrokeKind::Inside);
            // J
            painter.line_segment([pos2(c.x - 1.5 * s, c.y - 2.5 * s), pos2(c.x - 1.5 * s, c.y + 2.2 * s)], st);
            painter.line_segment([pos2(c.x - 1.5 * s, c.y + 2.2 * s), pos2(c.x - 3.3 * s, c.y + 3.0 * s)], st);
            painter.line_segment([pos2(c.x - 3.3 * s, c.y + 3.0 * s), pos2(c.x - 4.0 * s, c.y + 1.8 * s)], st);
            // S
            painter.line_segment([pos2(c.x + 4.0 * s, c.y - 2.2 * s), pos2(c.x + 1.4 * s, c.y - 2.2 * s)], st);
            painter.line_segment([pos2(c.x + 1.4 * s, c.y - 2.2 * s), pos2(c.x + 1.4 * s, c.y + 0.2 * s)], st);
            painter.line_segment([pos2(c.x + 1.4 * s, c.y + 0.2 * s), pos2(c.x + 4.0 * s, c.y + 0.2 * s)], st);
            painter.line_segment([pos2(c.x + 4.0 * s, c.y + 0.2 * s), pos2(c.x + 4.0 * s, c.y + 2.8 * s)], st);
            painter.line_segment([pos2(c.x + 4.0 * s, c.y + 2.8 * s), pos2(c.x + 1.2 * s, c.y + 2.8 * s)], st);
        }
        UiIcon::Html => {
            // Classic HTML5 shield outline with `< >` strokes inside
            let pts = [
                pos2(c.x - 5.2 * s, c.y - 5.5 * s),
                pos2(c.x + 5.2 * s, c.y - 5.5 * s),
                pos2(c.x + 4.2 * s, c.y + 3.2 * s),
                pos2(c.x, c.y + 5.8 * s),
                pos2(c.x - 4.2 * s, c.y + 3.2 * s),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], st);
            }
            painter.line_segment([pos2(c.x - 0.8 * s, c.y - 2.2 * s), pos2(c.x - 2.8 * s, c.y - 0.2 * s)], st);
            painter.line_segment([pos2(c.x - 2.8 * s, c.y - 0.2 * s), pos2(c.x - 0.8 * s, c.y + 1.8 * s)], st);
            painter.line_segment([pos2(c.x + 0.8 * s, c.y - 2.2 * s), pos2(c.x + 2.8 * s, c.y - 0.2 * s)], st);
            painter.line_segment([pos2(c.x + 2.8 * s, c.y - 0.2 * s), pos2(c.x + 0.8 * s, c.y + 1.8 * s)], st);
        }
        UiIcon::Css => {
            // Crisp CSS `#` selector hash icon
            painter.line_segment([pos2(c.x - 1.4 * s, c.y - 5.0 * s), pos2(c.x - 2.6 * s, c.y + 5.0 * s)], st);
            painter.line_segment([pos2(c.x + 2.6 * s, c.y - 5.0 * s), pos2(c.x + 1.4 * s, c.y + 5.0 * s)], st);
            painter.line_segment([pos2(c.x - 5.0 * s, c.y - 1.8 * s), pos2(c.x + 5.0 * s, c.y - 1.8 * s)], st);
            painter.line_segment([pos2(c.x - 5.0 * s, c.y + 1.8 * s), pos2(c.x + 5.0 * s, c.y + 1.8 * s)], st);
        }
    }
}
