//! Iconos vectoriales nítidos y barra de progreso profesional pintados con `egui::Painter`.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
};

#[derive(Debug, Clone, Copy)]
pub enum VectorIcon {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    VolumeHigh,
    VolumeLow,
    VolumeMuted,
    MiniMode,
    ExpandMode,
    Pin,
    Voices,
    Theme,
    AutoRead,
}

/// Dibuja un botón vectorial limpio (circular o redondeado) sin depender de emojis del sistema.
pub fn icon_button(
    ui: &mut Ui,
    icon: VectorIcon,
    size: Vec2,
    fill: Color32,
    icon_color: Color32,
    corner: u8,
    enabled: bool,
    tooltip: &str,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let bg = if !enabled {
            fill.gamma_multiply(0.45)
        } else if resp.is_pointer_button_down_on() {
            fill.gamma_multiply(0.85)
        } else if resp.hovered() {
            brighten(fill, 16)
        } else {
            fill
        };
        let fg = if enabled {
            icon_color
        } else {
            icon_color.gamma_multiply(0.45)
        };

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(corner), bg);
        paint_icon(painter, rect.shrink(size.y * 0.27), icon, fg);
    }

    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

fn brighten(c: Color32, delta: i16) -> Color32 {
    let add = |v: u8| (v as i16 + delta).clamp(0, 255) as u8;
    Color32::from_rgba_unmultiplied(add(c.r()), add(c.g()), add(c.b()), c.a())
}

pub fn paint_icon(painter: &egui::Painter, r: Rect, icon: VectorIcon, color: Color32) {
    let c = r.center();
    let w = r.width();
    let h = r.height();
    let stroke = Stroke::new((h * 0.13).max(1.5), color);

    match icon {
        VectorIcon::Play => {
            let pts = vec![
                Pos2::new(r.left() + w * 0.16, r.top() + h * 0.06),
                Pos2::new(r.right() - w * 0.04, c.y),
                Pos2::new(r.left() + w * 0.16, r.bottom() - h * 0.06),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        VectorIcon::Pause => {
            let bar_w = (w * 0.26).max(2.5);
            let left = Rect::from_min_max(
                Pos2::new(r.left() + w * 0.16, r.top() + h * 0.08),
                Pos2::new(r.left() + w * 0.16 + bar_w, r.bottom() - h * 0.08),
            );
            let right = Rect::from_min_max(
                Pos2::new(r.right() - w * 0.16 - bar_w, r.top() + h * 0.08),
                Pos2::new(r.right() - w * 0.16, r.bottom() - h * 0.08),
            );
            painter.rect_filled(left, CornerRadius::same(2), color);
            painter.rect_filled(right, CornerRadius::same(2), color);
        }
        VectorIcon::Stop => {
            let sq = r.shrink(h * 0.12);
            painter.rect_filled(sq, CornerRadius::same(2), color);
        }
        VectorIcon::Prev => {
            let bar_w = (w * 0.16).max(2.0);
            let bar = Rect::from_min_max(
                Pos2::new(r.left() + w * 0.10, r.top() + h * 0.12),
                Pos2::new(r.left() + w * 0.10 + bar_w, r.bottom() - h * 0.12),
            );
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let pts = vec![
                Pos2::new(r.right() - w * 0.08, r.top() + h * 0.12),
                Pos2::new(r.left() + w * 0.30, c.y),
                Pos2::new(r.right() - w * 0.08, r.bottom() - h * 0.12),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        VectorIcon::Next => {
            let bar_w = (w * 0.16).max(2.0);
            let bar = Rect::from_min_max(
                Pos2::new(r.right() - w * 0.10 - bar_w, r.top() + h * 0.12),
                Pos2::new(r.right() - w * 0.10, r.bottom() - h * 0.12),
            );
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let pts = vec![
                Pos2::new(r.left() + w * 0.08, r.top() + h * 0.12),
                Pos2::new(r.right() - w * 0.30, c.y),
                Pos2::new(r.left() + w * 0.08, r.bottom() - h * 0.12),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        VectorIcon::VolumeHigh | VectorIcon::VolumeLow | VectorIcon::VolumeMuted => {
            // Cuerpo del altavoz
            let body = Rect::from_min_max(
                Pos2::new(r.left() + w * 0.05, c.y - h * 0.20),
                Pos2::new(r.left() + w * 0.28, c.y + h * 0.20),
            );
            painter.rect_filled(body, CornerRadius::same(1), color);
            let cone = vec![
                Pos2::new(r.left() + w * 0.24, c.y - h * 0.20),
                Pos2::new(r.left() + w * 0.54, r.top() + h * 0.12),
                Pos2::new(r.left() + w * 0.54, r.bottom() - h * 0.12),
                Pos2::new(r.left() + w * 0.24, c.y + h * 0.20),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));

            match icon {
                VectorIcon::VolumeMuted => {
                    let x0 = r.left() + w * 0.66;
                    let x1 = r.right() - w * 0.04;
                    let y0 = c.y - h * 0.22;
                    let y1 = c.y + h * 0.22;
                    painter.line_segment([Pos2::new(x0, y0), Pos2::new(x1, y1)], stroke);
                    painter.line_segment([Pos2::new(x0, y1), Pos2::new(x1, y0)], stroke);
                }
                VectorIcon::VolumeLow => {
                    let x = r.left() + w * 0.72;
                    painter.line_segment(
                        [Pos2::new(x, c.y - h * 0.18), Pos2::new(x, c.y + h * 0.18)],
                        stroke,
                    );
                }
                VectorIcon::VolumeHigh => {
                    let x1 = r.left() + w * 0.70;
                    let x2 = r.left() + w * 0.88;
                    painter.line_segment(
                        [Pos2::new(x1, c.y - h * 0.18), Pos2::new(x1, c.y + h * 0.18)],
                        stroke,
                    );
                    painter.line_segment(
                        [Pos2::new(x2, c.y - h * 0.34), Pos2::new(x2, c.y + h * 0.34)],
                        stroke,
                    );
                }
                _ => {}
            }
        }
        VectorIcon::MiniMode => {
            painter.rect_stroke(r.shrink(1.0), CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            let sub = Rect::from_min_max(
                Pos2::new(c.x, c.y),
                Pos2::new(r.right() - 2.5, r.bottom() - 2.5),
            );
            painter.rect_filled(sub, CornerRadius::same(1), color);
        }
        VectorIcon::ExpandMode => {
            painter.rect_stroke(r.shrink(1.0), CornerRadius::same(2), stroke, egui::StrokeKind::Inside);
            painter.line_segment([Pos2::new(r.left() + w * 0.25, r.bottom() - h * 0.25), Pos2::new(r.right() - w * 0.25, r.top() + h * 0.25)], stroke);
        }
        VectorIcon::Pin => {
            painter.circle_stroke(Pos2::new(c.x, r.top() + h * 0.32), h * 0.22, stroke);
            painter.line_segment(
                [Pos2::new(c.x, r.top() + h * 0.54), Pos2::new(c.x, r.bottom() - h * 0.08)],
                stroke,
            );
        }
        VectorIcon::Voices | VectorIcon::AutoRead => {
            for (i, amp) in [(0.15, 0.22), (0.40, 0.42), (0.65, 0.30), (0.88, 0.18)] {
                let x = r.left() + w * i;
                painter.line_segment(
                    [Pos2::new(x, c.y - h * amp), Pos2::new(x, c.y + h * amp)],
                    stroke,
                );
            }
        }
        VectorIcon::Theme => {
            painter.circle_stroke(c, h * 0.38, stroke);
            let half = Rect::from_min_max(
                Pos2::new(c.x, c.y - h * 0.36),
                Pos2::new(c.x + h * 0.36, c.y + h * 0.36),
            );
            painter.rect_filled(half, CornerRadius::same(4), color);
        }
    }
}

/// Barra de progreso profesional sin artefacto circular en 0% y con soporte de clic para saltar.
/// Devuelve `Some(frac)` si el usuario hizo clic en la barra cuando `seekable` es `true`.
pub fn pro_progress_bar(
    ui: &mut Ui,
    fraction: f32,
    label: &str,
    accent: Color32,
    track_bg: Color32,
    text_color: Color32,
    seekable: bool,
) -> Option<f32> {
    let frac = fraction.clamp(0.0, 1.0);
    let avail_w = ui.available_width().max(80.0);
    let sense = if seekable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, 22.0), sense);

    let bar_h = 8.0_f32;
    let bar_rect = Rect::from_min_size(
        Pos2::new(rect.left(), rect.bottom() - bar_h - 1.0),
        Vec2::new(rect.width(), bar_h),
    );

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        // Etiqueta superior limpia (nunca chocando con el relleno)
        painter.text(
            Pos2::new(rect.left() + 2.0, rect.top() + 1.0),
            Align2::LEFT_TOP,
            label,
            FontId::proportional(11.5),
            text_color,
        );

        // Pista de fondo
        painter.rect_filled(bar_rect, CornerRadius::same(4), track_bg);

        // Relleno solo si frac > 0 (elimina el punto azul en 0%)
        if frac > 0.002 {
            let fill_w = (bar_rect.width() * frac).max(bar_h);
            let fill_rect = Rect::from_min_size(
                bar_rect.min,
                Vec2::new(fill_w.min(bar_rect.width()), bar_h),
            );
            painter.rect_filled(fill_rect, CornerRadius::same(4), accent);
        }
    }

    if seekable && resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let clicked_frac = ((pos.x - bar_rect.left()) / bar_rect.width().max(1.0)).clamp(0.0, 1.0);
            return Some(clicked_frac);
        }
    }
    None
}
