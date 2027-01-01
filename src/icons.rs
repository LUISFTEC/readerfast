//! Sistema de iconos vectoriales de alta precisión y controles estilizados (estilo moderno Studio Pro)
//! pintados con curvas suaves en `egui::Painter`.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    VolumeHigh,
    VolumeLow,
    VolumeMuted,
    FolderOpen,
    Clipboard,
    Selection,
    Sparkles,
    Trash,
    Voices,
    MiniMode,
    ExpandMode,
    Theme,
    AutoCopy,
    Plug,
}

#[derive(Debug, Clone, Copy)]
pub struct ButtonStyle {
    pub bg: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,
    pub border: Color32,
    pub border_hover: Color32,
    pub fg: Color32,
    pub glow: Option<Color32>,
}

/// Dibuja un botón circular premium (ideal para Play/Pause, Prev, Next, Stop, Mini, etc.).
pub fn circle_icon_button(
    ui: &mut Ui,
    icon: IconKind,
    diameter: f32,
    style: ButtonStyle,
    enabled: bool,
    tooltip: &str,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(diameter), sense);
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = rect.center();
        let radius = diameter * 0.5;

        let (bg, border, fg) = if !enabled {
            (
                style.bg.gamma_multiply(0.45),
                style.border.gamma_multiply(0.40),
                style.fg.gamma_multiply(0.38),
            )
        } else if resp.is_pointer_button_down_on() {
            (style.bg_active, style.border_hover, style.fg)
        } else if resp.hovered() {
            (style.bg_hover, style.border_hover, style.fg)
        } else {
            (style.bg, style.border, style.fg)
        };

        // Halo sutil en el botón principal (Play/Pause)
        if enabled {
            if let Some(glow) = style.glow {
                let glow_r = if resp.hovered() {
                    radius + 3.5
                } else {
                    radius + 2.0
                };
                painter.circle_filled(center, glow_r, glow);
            }
        }

        if bg.a() > 0 {
            painter.circle_filled(center, radius, bg);
        }
        if border.a() > 0 {
            painter.circle_stroke(center, radius - 0.5, Stroke::new(1.0_f32, border));
        }

        let icon_box = Rect::from_center_size(center, Vec2::splat(diameter * 0.44));
        paint_icon(painter, icon_box, icon, fg);
    }

    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

/// Dibuja un botón pill moderno con icono vectorial nítido + etiqueta opcional.
pub fn pill_button(
    ui: &mut Ui,
    icon: Option<IconKind>,
    label: &str,
    height: f32,
    style: ButtonStyle,
    enabled: bool,
    tooltip: &str,
) -> Response {
    let font = FontId::proportional(12.5);
    let galley = if !label.is_empty() {
        Some(ui.painter().layout_no_wrap(label.to_string(), font, style.fg))
    } else {
        None
    };

    let pad_x = if label.is_empty() { 8.0 } else { 11.0 };
    let icon_sz = 14.0_f32;
    let gap = if icon.is_some() && !label.is_empty() {
        6.0
    } else {
        0.0
    };
    let text_w = galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
    let width = pad_x * 2.0 + if icon.is_some() { icon_sz } else { 0.0 } + gap + text_w;

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(height), height), sense);
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = CornerRadius::same((height * 0.34).round() as u8);

        let (bg, border, fg) = if !enabled {
            (
                style.bg.gamma_multiply(0.42),
                style.border.gamma_multiply(0.35),
                style.fg.gamma_multiply(0.38),
            )
        } else if resp.is_pointer_button_down_on() {
            (style.bg_active, style.border_hover, style.fg)
        } else if resp.hovered() {
            (style.bg_hover, style.border_hover, style.fg)
        } else {
            (style.bg, style.border, style.fg)
        };

        if enabled {
            if let Some(glow) = style.glow {
                painter.rect_filled(rect.expand(1.5), CornerRadius::same((height * 0.38) as u8), glow);
            }
        }
        if bg.a() > 0 {
            painter.rect_filled(rect, radius, bg);
        }
        if border.a() > 0 {
            painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        }

        let mut cursor_x = rect.left() + pad_x;
        if let Some(kind) = icon {
            let icon_rect = Rect::from_center_size(
                Pos2::new(cursor_x + icon_sz * 0.5, rect.center().y),
                Vec2::splat(icon_sz),
            );
            paint_icon(painter, icon_rect, kind, fg);
            cursor_x += icon_sz + gap;
        }
        if !label.is_empty() {
            let g = painter.layout_no_wrap(label.to_string(), FontId::proportional(12.5), fg);
            let pos = Pos2::new(cursor_x, rect.center().y - g.size().y * 0.5);
            painter.galley(pos, g, fg);
        }
    }

    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

/// Pinta un arco suave entre dos ángulos (en radianes) con polilínea de alta resolución.
fn paint_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    start_rad: f32,
    end_rad: f32,
    stroke: Stroke,
) {
    let steps = 14usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = start_rad + (end_rad - start_rad) * t;
        pts.push(Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin()));
    }
    painter.add(egui::Shape::line(pts, stroke));
}

pub fn paint_icon(painter: &egui::Painter, r: Rect, icon: IconKind, color: Color32) {
    let c = r.center();
    let w = r.width();
    let h = r.height();
    let sw = (h * 0.115).clamp(1.35, 2.2);
    let stroke = Stroke::new(sw, color);

    match icon {
        IconKind::Play => {
            // Desplazamiento óptico +8% a la derecha para centrado perfecto
            let ox = w * 0.08;
            let pts = vec![
                Pos2::new(r.left() + w * 0.14 + ox, r.top() + h * 0.06),
                Pos2::new(r.right() - w * 0.06 + ox, c.y),
                Pos2::new(r.left() + w * 0.14 + ox, r.bottom() - h * 0.06),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Pause => {
            let bar_w = (w * 0.27).max(2.6);
            let gap = w * 0.18;
            let left = Rect::from_center_size(
                Pos2::new(c.x - (bar_w + gap) * 0.5, c.y),
                Vec2::new(bar_w, h * 0.82),
            );
            let right = Rect::from_center_size(
                Pos2::new(c.x + (bar_w + gap) * 0.5, c.y),
                Vec2::new(bar_w, h * 0.82),
            );
            painter.rect_filled(left, CornerRadius::same(2), color);
            painter.rect_filled(right, CornerRadius::same(2), color);
        }
        IconKind::Stop => {
            let sq = Rect::from_center_size(c, Vec2::splat(h * 0.68));
            painter.rect_filled(sq, CornerRadius::same(3), color);
        }
        IconKind::Prev => {
            let bar_w = (w * 0.15).max(1.8);
            let bar = Rect::from_min_max(
                Pos2::new(r.left() + w * 0.12, r.top() + h * 0.16),
                Pos2::new(r.left() + w * 0.12 + bar_w, r.bottom() - h * 0.16),
            );
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let pts = vec![
                Pos2::new(r.right() - w * 0.10, r.top() + h * 0.15),
                Pos2::new(r.left() + w * 0.30, c.y),
                Pos2::new(r.right() - w * 0.10, r.bottom() - h * 0.15),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Next => {
            let bar_w = (w * 0.15).max(1.8);
            let bar = Rect::from_min_max(
                Pos2::new(r.right() - w * 0.12 - bar_w, r.top() + h * 0.16),
                Pos2::new(r.right() - w * 0.12, r.bottom() - h * 0.16),
            );
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let pts = vec![
                Pos2::new(r.left() + w * 0.10, r.top() + h * 0.15),
                Pos2::new(r.right() - w * 0.30, c.y),
                Pos2::new(r.left() + w * 0.10, r.bottom() - h * 0.15),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::VolumeHigh | IconKind::VolumeLow | IconKind::VolumeMuted => {
            // Altavoz estilizado
            let body = Rect::from_min_max(
                Pos2::new(r.left() + w * 0.04, c.y - h * 0.19),
                Pos2::new(r.left() + w * 0.28, c.y + h * 0.19),
            );
            painter.rect_filled(body, CornerRadius::same(2), color);
            let cone = vec![
                Pos2::new(r.left() + w * 0.22, c.y - h * 0.19),
                Pos2::new(r.left() + w * 0.54, r.top() + h * 0.12),
                Pos2::new(r.left() + w * 0.54, r.bottom() - h * 0.12),
                Pos2::new(r.left() + w * 0.22, c.y + h * 0.19),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));

            let wave_origin = Pos2::new(r.left() + w * 0.52, c.y);
            match icon {
                IconKind::VolumeMuted => {
                    let x0 = r.left() + w * 0.66;
                    let x1 = r.right() - w * 0.04;
                    let y0 = c.y - h * 0.20;
                    let y1 = c.y + h * 0.20;
                    painter.line_segment([Pos2::new(x0, y0), Pos2::new(x1, y1)], stroke);
                    painter.line_segment([Pos2::new(x0, y1), Pos2::new(x1, y0)], stroke);
                }
                IconKind::VolumeLow => {
                    paint_arc(painter, wave_origin, w * 0.22, -PI * 0.30, PI * 0.30, stroke);
                }
                IconKind::VolumeHigh => {
                    paint_arc(painter, wave_origin, w * 0.21, -PI * 0.28, PI * 0.28, stroke);
                    paint_arc(painter, wave_origin, w * 0.39, -PI * 0.32, PI * 0.32, stroke);
                }
                _ => {}
            }
        }
        IconKind::FolderOpen => {
            // Carpeta minimalista de trazo fino
            let pts = vec![
                Pos2::new(r.left() + w * 0.08, r.top() + h * 0.22),
                Pos2::new(r.left() + w * 0.42, r.top() + h * 0.22),
                Pos2::new(r.left() + w * 0.52, r.top() + h * 0.34),
                Pos2::new(r.right() - w * 0.08, r.top() + h * 0.34),
                Pos2::new(r.right() - w * 0.08, r.bottom() - h * 0.14),
                Pos2::new(r.left() + w * 0.08, r.bottom() - h * 0.14),
                Pos2::new(r.left() + w * 0.08, r.top() + h * 0.22),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        IconKind::Clipboard => {
            let board = Rect::from_min_max(
                Pos2::new(r.left() + w * 0.18, r.top() + h * 0.20),
                Pos2::new(r.right() - w * 0.18, r.bottom() - h * 0.08),
            );
            painter.rect_stroke(board, CornerRadius::same(2), stroke, StrokeKind::Middle);
            let clip = Rect::from_center_size(
                Pos2::new(c.x, r.top() + h * 0.18),
                Vec2::new(w * 0.34, h * 0.16),
            );
            painter.rect_filled(clip, CornerRadius::same(2), color);
        }
        IconKind::Selection => {
            // Líneas de texto + cursor de selección
            for y_frac in [0.24, 0.50, 0.76] {
                let x_end = if y_frac > 0.6 { 0.64 } else { 0.88 };
                painter.line_segment(
                    [
                        Pos2::new(r.left() + w * 0.12, r.top() + h * y_frac),
                        Pos2::new(r.left() + w * x_end, r.top() + h * y_frac),
                    ],
                    stroke,
                );
            }
            painter.circle_filled(Pos2::new(r.right() - w * 0.16, r.bottom() - h * 0.22), w * 0.11, color);
        }
        IconKind::Sparkles => {
            // Estrella limpia de 4 puntas (limpieza)
            let pts = vec![
                Pos2::new(c.x, r.top() + h * 0.06),
                Pos2::new(c.x + w * 0.15, c.y - h * 0.15),
                Pos2::new(r.right() - w * 0.06, c.y),
                Pos2::new(c.x + w * 0.15, c.y + h * 0.15),
                Pos2::new(c.x, r.bottom() - h * 0.06),
                Pos2::new(c.x - w * 0.15, c.y + h * 0.15),
                Pos2::new(r.left() + w * 0.06, c.y),
                Pos2::new(c.x - w * 0.15, c.y - h * 0.15),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Trash => {
            painter.line_segment(
                [
                    Pos2::new(r.left() + w * 0.14, r.top() + h * 0.26),
                    Pos2::new(r.right() - w * 0.14, r.top() + h * 0.26),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - w * 0.14, r.top() + h * 0.14),
                    Pos2::new(c.x + w * 0.14, r.top() + h * 0.14),
                ],
                stroke,
            );
            let bin = Rect::from_min_max(
                Pos2::new(r.left() + w * 0.22, r.top() + h * 0.28),
                Pos2::new(r.right() - w * 0.22, r.bottom() - h * 0.10),
            );
            painter.rect_stroke(bin, CornerRadius::same(2), stroke, StrokeKind::Middle);
        }
        IconKind::Voices | IconKind::AutoCopy => {
            // Ondas ecualizador suaves con extremos redondeados
            for (x_f, h_f) in [(0.16, 0.22), (0.39, 0.42), (0.62, 0.34), (0.84, 0.20)] {
                let x = r.left() + w * x_f;
                let bar = Rect::from_center_size(Pos2::new(x, c.y), Vec2::new(sw * 1.15, h * h_f * 2.0));
                painter.rect_filled(bar, CornerRadius::same(2), color);
            }
        }
        IconKind::MiniMode => {
            // Picture-in-picture limpio
            painter.rect_stroke(
                r.shrink(1.0),
                CornerRadius::same(3),
                stroke,
                StrokeKind::Inside,
            );
            let pip = Rect::from_min_max(
                Pos2::new(c.x + w * 0.02, c.y + h * 0.02),
                Pos2::new(r.right() - w * 0.16, r.bottom() - h * 0.16),
            );
            painter.rect_filled(pip, CornerRadius::same(2), color);
        }
        IconKind::ExpandMode => {
            painter.rect_stroke(
                r.shrink(1.0),
                CornerRadius::same(3),
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    Pos2::new(r.left() + w * 0.26, r.bottom() - h * 0.26),
                    Pos2::new(r.right() - w * 0.26, r.top() + h * 0.26),
                ],
                stroke,
            );
        }
        IconKind::Theme => {
            // Media luna / contraste limpia
            painter.circle_stroke(c, h * 0.38, stroke);
            let mut pts = Vec::with_capacity(14);
            for i in 0..=12 {
                let a = -PI * 0.5 + (i as f32 / 12.0) * PI;
                pts.push(Pos2::new(c.x + (h * 0.36) * a.cos(), c.y + (h * 0.36) * a.sin()));
            }
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        IconKind::Plug => {
            // Rayo / integración rápida
            let pts = vec![
                Pos2::new(c.x + w * 0.06, r.top() + h * 0.06),
                Pos2::new(r.left() + w * 0.18, c.y + h * 0.04),
                Pos2::new(c.x - w * 0.02, c.y + h * 0.04),
                Pos2::new(c.x - w * 0.08, r.bottom() - h * 0.06),
                Pos2::new(r.right() - w * 0.18, c.y - h * 0.04),
                Pos2::new(c.x + w * 0.02, c.y - h * 0.04),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
    }
}

/// Barra de progreso estilo Spotify/Apple Music: pista fina elegante, cero punto azul en 0%,
/// y tirador circular suave al pasar el ratón cuando es clicable.
pub fn studio_progress_bar(
    ui: &mut Ui,
    fraction: f32,
    left_label: &str,
    right_label: &str,
    accent: Color32,
    track_bg: Color32,
    text_color: Color32,
    seekable: bool,
) -> Option<f32> {
    let frac = fraction.clamp(0.0, 1.0);
    let avail_w = ui.available_width().max(80.0);
    let sense = if seekable {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, 26.0), sense);
    let resp = if seekable {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };

    let hovered = seekable && (resp.hovered() || resp.dragged());
    let bar_h = if hovered { 7.0_f32 } else { 5.0_f32 };
    let bar_cy = rect.bottom() - 5.0;
    let bar_rect = Rect::from_min_max(
        Pos2::new(rect.left(), bar_cy - bar_h * 0.5),
        Pos2::new(rect.right(), bar_cy + bar_h * 0.5),
    );

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.text(
            Pos2::new(rect.left(), rect.top()),
            Align2::LEFT_TOP,
            left_label,
            FontId::proportional(11.5),
            text_color,
        );
        if !right_label.is_empty() {
            painter.text(
                Pos2::new(rect.right(), rect.top()),
                Align2::RIGHT_TOP,
                right_label,
                FontId::proportional(11.5),
                text_color,
            );
        }

        let rad = CornerRadius::same((bar_h * 0.5).ceil() as u8);
        painter.rect_filled(bar_rect, rad, track_bg);

        if frac > 0.001 {
            let fill_w = (bar_rect.width() * frac).max(bar_h);
            let fill_rect = Rect::from_min_size(
                bar_rect.min,
                Vec2::new(fill_w.min(bar_rect.width()), bar_h),
            );
            painter.rect_filled(fill_rect, rad, accent);

            if hovered {
                let knob_x = (bar_rect.left() + bar_rect.width() * frac)
                    .clamp(bar_rect.left() + 5.0, bar_rect.right() - 5.0);
                let knob_pos = Pos2::new(knob_x, bar_cy);
                painter.circle_filled(knob_pos, 6.5, Color32::WHITE);
                painter.circle_stroke(knob_pos, 6.5, Stroke::new(2.0_f32, accent));
            }
        }
    }

    if seekable && (resp.clicked() || resp.drag_stopped()) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let clicked_frac =
                ((pos.x - bar_rect.left()) / bar_rect.width().max(1.0)).clamp(0.0, 1.0);
            return Some(clicked_frac);
        }
    }
    None
}

/// Control deslizante de volumen moderno (pista fina con relleno de acento y perilla limpia).
pub fn studio_volume_slider(
    ui: &mut Ui,
    value: &mut f32,
    width: f32,
    accent: Color32,
    track_bg: Color32,
    knob_fill: Color32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click_and_drag());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let pad = 6.0_f32;
    let track_l = rect.left() + pad;
    let track_r = rect.right() - pad;
    let track_w = (track_r - track_l).max(1.0);
    let cy = rect.center().y;

    let mut changed = false;
    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let new_val = ((pos.x - track_l) / track_w).clamp(0.0, 1.0);
            let snapped = (new_val * 20.0).round() / 20.0;
            if (snapped - *value).abs() > 0.001 {
                *value = snapped;
                changed = true;
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let val = value.clamp(0.0, 1.0);
        let h = 4.5_f32;
        let track_rect = Rect::from_min_max(
            Pos2::new(track_l, cy - h * 0.5),
            Pos2::new(track_r, cy + h * 0.5),
        );
        painter.rect_filled(track_rect, CornerRadius::same(3), track_bg);

        if val > 0.001 {
            let fill_rect = Rect::from_min_max(
                Pos2::new(track_l, cy - h * 0.5),
                Pos2::new(track_l + track_w * val, cy + h * 0.5),
            );
            painter.rect_filled(fill_rect, CornerRadius::same(3), accent);
        }

        let knob_x = track_l + track_w * val;
        let knob_r = if resp.hovered() || resp.dragged() {
            6.5
        } else {
            5.5
        };
        painter.circle_filled(Pos2::new(knob_x, cy), knob_r, knob_fill);
        painter.circle_stroke(Pos2::new(knob_x, cy), knob_r, Stroke::new(1.5_f32, accent));
    }

    changed
}
