//! Small vector glyphs drawn with the painter so they look crisp at every zoom level.

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};

use crate::theme::ThemeTokens;

/// Glyphs used on window buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// ×
    Close,
    /// Pin pointing down (window is docked).
    PinDocked,
    /// Pin pointing left (window is auto-hidden).
    PinAutoHide,
    /// ▾
    ChevronDown,
    /// ⏵
    ChevronRight,
    /// ✓
    Check,
}

/// Paints `glyph` centered in `rect`.
pub fn paint(painter: &Painter, rect: Rect, glyph: Glyph, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.2, color);
    match glyph {
        Glyph::Close => {
            let r = 3.5;
            painter.line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
            painter.line_segment([c + vec2(-r, r), c + vec2(r, -r)], stroke);
        }
        Glyph::PinDocked => {
            let head = Rect::from_center_size(c + vec2(0.0, -2.5), vec2(5.0, 6.0));
            painter.rect_stroke(head, 0.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([c + vec2(-4.5, 0.5), c + vec2(4.5, 0.5)], stroke);
            painter.line_segment([c + vec2(0.0, 0.5), c + vec2(0.0, 5.0)], stroke);
        }
        Glyph::PinAutoHide => {
            let head = Rect::from_center_size(c + vec2(2.5, 0.0), vec2(6.0, 5.0));
            painter.rect_stroke(head, 0.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([c + vec2(-0.5, -4.5), c + vec2(-0.5, 4.5)], stroke);
            painter.line_segment([c + vec2(-0.5, 0.0), c + vec2(-5.0, 0.0)], stroke);
        }
        Glyph::ChevronDown => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-3.5, -1.5),
                    c + vec2(3.5, -1.5),
                    c + vec2(0.0, 2.5),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Glyph::ChevronRight => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-1.5, -3.5),
                    c + vec2(2.5, 0.0),
                    c + vec2(-1.5, 3.5),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Glyph::Check => {
            let s = Stroke::new(1.6, color);
            let points: [Pos2; 3] = [
                c + vec2(-4.0, 0.0),
                c + vec2(-1.5, 3.0),
                c + vec2(4.0, -3.5),
            ];
            painter.line_segment([points[0], points[1]], s);
            painter.line_segment([points[1], points[2]], s);
        }
    }
}

/// A small frameless button showing a glyph, in the style of VS window buttons.
#[allow(clippy::too_many_arguments)]
pub fn glyph_button(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    glyph: Glyph,
    label: &str,
    tokens: &ThemeTokens,
    on_accent: bool,
) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let (bg, fg) = if response.is_pointer_button_down_on() {
        (Some(tokens.button_pressed_bg), tokens.button_pressed_text)
    } else if response.hovered() {
        (
            Some(if on_accent {
                Color32::from_white_alpha(48)
            } else {
                tokens.menu_hover_bg
            }),
            if on_accent {
                tokens.caption_active_text
            } else {
                tokens.text
            },
        )
    } else {
        (
            None,
            if on_accent {
                tokens.caption_active_text
            } else {
                tokens.text_weak
            },
        )
    };
    if let Some(bg) = bg {
        ui.painter().rect_filled(rect, 0.0, bg);
    }
    paint(ui.painter(), rect, glyph, fg);
    response
}

/// Size of window buttons.
pub const BUTTON_SIZE: Vec2 = vec2(18.0, 18.0);

/// Lays out buttons right-to-left inside `bar`, returning their rects.
pub fn right_aligned(bar: Rect, count: usize, margin: f32) -> Vec<Rect> {
    (0..count)
        .map(|i| {
            let right = bar.right() - margin - i as f32 * (BUTTON_SIZE.x + 2.0);
            Rect::from_min_size(
                pos2(right - BUTTON_SIZE.x, bar.center().y - BUTTON_SIZE.y / 2.0),
                BUTTON_SIZE,
            )
        })
        .collect()
}
