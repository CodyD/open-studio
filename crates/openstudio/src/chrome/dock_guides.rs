//! Visual Studio style outer docking guides.
//!
//! egui_dock draws a compass over the hovered tab group (split it left/right/above/below or
//! tab into it). It has no way to dock a window along a whole edge of the main window, so
//! a tool window that was torn out of a full-width bottom group could never go back there.
//! While a tool window tab is dragged this draws four guides at the edges of the dock area;
//! releasing over one docks the tool window in a new full-length group on that edge.

use egui::{Color32, CornerRadius, Id, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Ui, vec2};

use crate::dock::DockEngine;
use crate::theme::Theme;
use crate::{DockEdge, PaneRef, default_edge_size};

const EDGES: [DockEdge; 4] = [
    DockEdge::Left,
    DockEdge::Right,
    DockEdge::Top,
    DockEdge::Bottom,
];
/// Guide button edge length.
const SIZE: f32 = 36.0;
/// Distance from the dock area edge to the guide centre.
const INSET: f32 = 28.0;

fn memory_id() -> Id {
    Id::new("openstudio.dock_guides.dragged")
}

/// Guide button rect for `edge` inside `area`.
pub(crate) fn guide_rect(area: Rect, edge: DockEdge) -> Rect {
    let c = area.center();
    let center = match edge {
        DockEdge::Left => Pos2::new(area.left() + INSET, c.y),
        DockEdge::Right => Pos2::new(area.right() - INSET, c.y),
        DockEdge::Top => Pos2::new(c.x, area.top() + INSET),
        DockEdge::Bottom => Pos2::new(c.x, area.bottom() - INSET),
    };
    Rect::from_center_size(center, vec2(SIZE, SIZE))
}

/// Where a tool window docked on `edge` of `area` would end up.
pub(crate) fn preview_rect(area: Rect, edge: DockEdge) -> Rect {
    let f = default_edge_size(edge);
    let (w, h) = (area.width() * f, area.height() * f);
    match edge {
        DockEdge::Left => Rect::from_min_max(area.min, Pos2::new(area.left() + w, area.bottom())),
        DockEdge::Right => Rect::from_min_max(Pos2::new(area.right() - w, area.top()), area.max),
        DockEdge::Top => Rect::from_min_max(area.min, Pos2::new(area.right(), area.top() + h)),
        DockEdge::Bottom => Rect::from_min_max(Pos2::new(area.left(), area.bottom() - h), area.max),
    }
}

/// The guide under `pointer`, if any.
pub(crate) fn hit(area: Rect, pointer: Pos2) -> Option<DockEdge> {
    EDGES
        .into_iter()
        .find(|&e| guide_rect(area, e).expand(2.0).contains(pointer))
}

/// Draws the guides while a tool window tab is being dragged, and docks it on release.
///
/// `dragged` is the tab egui_dock reported as dragged this frame (see
/// `StudioViewer::dragged`).
pub(crate) fn show(
    ui: &Ui,
    area: Rect,
    dragged: Option<PaneRef>,
    dock: &mut DockEngine,
    theme: &Theme,
) {
    let ctx = ui.ctx().clone();
    let (down, released, pointer) = ctx.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.primary_released(),
            i.pointer.latest_pos(),
        )
    });
    // egui_dock also asks about a tab when its context menu opens: only a held (or just
    // released) primary button means a drag. Remember the pane across frames so the release
    // frame still knows it even if egui_dock already cleared its drag.
    let pane = match dragged.filter(|_| down || released) {
        Some(p) => {
            ctx.data_mut(|d| d.insert_temp(memory_id(), p.clone()));
            Some(p)
        }
        None if released => ctx.data_mut(|d| d.get_temp::<PaneRef>(memory_id())),
        None if !down => {
            ctx.data_mut(|d| d.remove::<PaneRef>(memory_id()));
            None
        }
        None => ctx.data_mut(|d| d.get_temp::<PaneRef>(memory_id())),
    };
    if released {
        ctx.data_mut(|d| d.remove::<PaneRef>(memory_id()));
    }
    let Some(pane) = pane.filter(PaneRef::is_tool) else {
        return;
    };
    if !area.is_positive() {
        return;
    }
    let hovered = pointer.and_then(|p| hit(area, p));

    if released {
        if let Some(edge) = hovered {
            dock.dock_to_edge(&pane, edge);
        }
        return;
    }

    let t = &theme.tokens;
    let painter = ctx.layer_painter(LayerId::new(
        Order::Tooltip,
        Id::new("openstudio.dock_guides"),
    ));
    if let Some(edge) = hovered {
        let r = preview_rect(area, edge);
        painter.rect(
            r,
            CornerRadius::ZERO,
            t.dock_preview.gamma_multiply(0.35),
            Stroke::new(1.0, t.dock_preview),
            StrokeKind::Inside,
        );
    }
    for edge in EDGES {
        let r = guide_rect(area, edge);
        let on = hovered == Some(edge);
        let bg = if on {
            t.dock_preview.gamma_multiply(0.6)
        } else {
            t.dock_target_bg
        };
        painter.rect(
            r,
            CornerRadius::same(3),
            bg,
            Stroke::new(1.0, t.dock_target_border),
            StrokeKind::Inside,
        );
        glyph(&painter, r, edge, t.dock_target_border, t.dock_preview);
    }
    ctx.request_repaint();
}

/// A window outline with the docked part filled, like the VS guide glyphs.
fn glyph(painter: &egui::Painter, r: Rect, edge: DockEdge, frame: Color32, fill: Color32) {
    let w = Rect::from_center_size(r.center(), vec2(22.0, 20.0));
    painter.rect_stroke(
        w,
        CornerRadius::ZERO,
        Stroke::new(1.0, frame),
        StrokeKind::Inside,
    );
    let bar = Rect::from_min_size(w.min, vec2(w.width(), 3.0));
    painter.rect_filled(bar, CornerRadius::ZERO, frame);
    let body = Rect::from_min_max(w.min + vec2(1.0, 4.0), w.max - vec2(1.0, 1.0));
    let part = match edge {
        DockEdge::Left => Rect::from_min_size(body.min, vec2(body.width() * 0.38, body.height())),
        DockEdge::Right => Rect::from_min_max(
            Pos2::new(body.right() - body.width() * 0.38, body.top()),
            body.max,
        ),
        DockEdge::Top => Rect::from_min_size(body.min, vec2(body.width(), body.height() * 0.42)),
        DockEdge::Bottom => Rect::from_min_max(
            Pos2::new(body.left(), body.bottom() - body.height() * 0.42),
            body.max,
        ),
    };
    painter.rect_filled(part, CornerRadius::ZERO, fill);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guides_sit_on_their_edges_and_hit_test() {
        let area = Rect::from_min_size(Pos2::new(0.0, 30.0), vec2(1000.0, 600.0));
        for edge in EDGES {
            let g = guide_rect(area, edge);
            assert!(area.contains_rect(g));
            assert_eq!(hit(area, g.center()), Some(edge));
        }
        assert_eq!(hit(area, area.center()), None);
        let b = preview_rect(area, DockEdge::Bottom);
        assert_eq!(b.width(), 1000.0);
        assert_eq!(b.bottom(), area.bottom());
    }
}
