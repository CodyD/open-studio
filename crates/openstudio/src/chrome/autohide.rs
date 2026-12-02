//! Auto-hide (unpinned) tool windows: the tab strips on the window edges and the slide-out
//! panel that shows the selected window.

use std::f32::consts::FRAC_PI_2;

use egui::epaint::TextShape;
use egui::{
    CursorIcon, Frame, Id, Order, Rect, Sense, Stroke, TextStyle, TextWrapMode, Ui, UiBuilder,
    WidgetText, pos2, vec2,
};
use serde_json::{Value, json};

use super::icons::{self, Glyph};
use crate::studio::viewer::{pane_icon, pane_title, render_pane};
use crate::studio::{Studio, cmd};
use crate::theme::{AUTOHIDE_STRIP_SIZE, TAB_BAR_HEIGHT};
use crate::{CommandId, DockEdge, HostRequest, PaneRef};

const SLIDE_SECONDS: f64 = 0.15;
const HOVER_CLOSE_SECONDS: f64 = 0.6;

enum StripEvent {
    Clicked(PaneRef),
    Hovered(PaneRef),
}

pub(crate) fn strips(studio: &mut Studio, ui: &mut Ui) {
    studio.strip_rects.clear();
    let mut events = Vec::new();
    for edge in [
        DockEdge::Left,
        DockEdge::Right,
        DockEdge::Bottom,
        DockEdge::Top,
    ] {
        let groups: Vec<usize> = studio
            .dock
            .auto_hidden
            .iter()
            .enumerate()
            .filter(|(_, g)| g.edge == edge)
            .map(|(i, _)| i)
            .collect();
        if groups.is_empty() {
            continue;
        }
        let id = Id::new(("openstudio.autohide", edge as u8));
        let panel = match edge {
            DockEdge::Left => egui::Panel::left(id),
            DockEdge::Right => egui::Panel::right(id),
            DockEdge::Top => egui::Panel::top(id),
            DockEdge::Bottom => egui::Panel::bottom(id),
        };
        let fill = studio.theme.tokens.ide_bg;
        panel
            .exact_size(AUTOHIDE_STRIP_SIZE)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(fill))
            .show(ui, |ui| draw_strip(studio, ui, edge, &groups, &mut events));
    }

    let now = ui.input(|i| i.time);
    let mut hovered_any = false;
    for event in events {
        match event {
            StripEvent::Clicked(pane) => {
                if studio.flyout.open.as_ref() == Some(&pane) && !studio.flyout.by_hover {
                    studio.close_flyout();
                } else {
                    studio.open_flyout(pane, false);
                }
            }
            StripEvent::Hovered(pane) => {
                hovered_any = true;
                if !studio.profile.studio.auto_hide_open_on_hover
                    || studio.flyout.open.as_ref() == Some(&pane)
                {
                    continue;
                }
                let delay = studio.profile.studio.auto_hide_hover_delay_ms as f64 / 1000.0;
                match &studio.flyout.hover {
                    Some((hovered, since)) if *hovered == pane => {
                        if now - since >= delay {
                            studio.open_flyout(pane, true);
                        } else {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_secs_f64(
                                    delay - (now - since) + 0.01,
                                ));
                        }
                    }
                    _ => {
                        studio.flyout.hover = Some((pane, now));
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_secs_f64(
                                delay + 0.01,
                            ));
                    }
                }
            }
        }
    }
    if !hovered_any {
        studio.flyout.hover = None;
    }
}

fn draw_strip(
    studio: &mut Studio,
    ui: &mut Ui,
    edge: DockEdge,
    groups: &[usize],
    events: &mut Vec<StripEvent>,
) {
    let t = studio.theme.tokens.clone();
    let rect = ui.max_rect();
    let vertical = edge.is_vertical_strip();
    let mut cursor = if vertical {
        rect.top() + 2.0
    } else {
        rect.left() + 2.0
    };
    for &group in groups {
        let tabs = studio.dock.auto_hidden[group].tabs.clone();
        for pane in tabs {
            let mut title = pane_title(&studio.host, &studio.views, &pane);
            if let Some(icon) = pane_icon(&studio.host, &pane) {
                title = format!("{icon}  {title}");
            }
            let galley = WidgetText::from(title).into_galley(
                ui,
                Some(TextWrapMode::Extend),
                f32::INFINITY,
                TextStyle::Button,
            );
            let length = galley.size().x + 22.0;
            let tab_rect = if vertical {
                Rect::from_min_size(pos2(rect.left(), cursor), vec2(rect.width(), length))
            } else {
                Rect::from_min_size(pos2(cursor, rect.top()), vec2(length, rect.height()))
            };
            cursor += length + 3.0;

            let response = ui.interact(
                tab_rect,
                Id::new(("openstudio.autohide.tab", &pane)),
                Sense::click(),
            );
            let label = galley.text().to_owned();
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
            let open = studio.flyout.open.as_ref() == Some(&pane);
            let hot = response.hovered() || open;
            let painter = ui.painter();
            painter.rect_filled(tab_rect, 0.0, t.autohide_tab_bg);
            let bar_color = if hot {
                t.autohide_tab_hover
            } else {
                t.autohide_tab_border
            };
            let bar = match edge {
                DockEdge::Left => {
                    Rect::from_min_max(tab_rect.min, pos2(tab_rect.left() + 5.0, tab_rect.bottom()))
                }
                DockEdge::Right => {
                    Rect::from_min_max(pos2(tab_rect.right() - 5.0, tab_rect.top()), tab_rect.max)
                }
                DockEdge::Top => {
                    Rect::from_min_max(tab_rect.min, pos2(tab_rect.right(), tab_rect.top() + 5.0))
                }
                DockEdge::Bottom => {
                    Rect::from_min_max(pos2(tab_rect.left(), tab_rect.bottom() - 5.0), tab_rect.max)
                }
            };
            painter.rect_filled(bar, 0.0, bar_color);
            let text_color = if hot {
                t.autohide_tab_hover
            } else {
                t.autohide_tab_text
            };
            if vertical {
                let x = match edge {
                    DockEdge::Left => tab_rect.center().x + 2.5,
                    _ => tab_rect.center().x - 2.5,
                } + galley.size().y / 2.0;
                let pos = pos2(x, tab_rect.top() + 11.0);
                painter.add(TextShape::new(pos, galley, text_color).with_angle(FRAC_PI_2));
            } else {
                let y = match edge {
                    DockEdge::Top => tab_rect.center().y + 2.5,
                    _ => tab_rect.center().y - 2.5,
                } - galley.size().y / 2.0;
                painter.galley(pos2(tab_rect.left() + 11.0, y), galley, text_color);
            }
            if response.clicked() {
                events.push(StripEvent::Clicked(pane.clone()));
            } else if response.hovered() {
                events.push(StripEvent::Hovered(pane.clone()));
            }
            studio.strip_rects.push((pane, tab_rect));
        }
        cursor += 10.0;
    }
}

pub(crate) fn flyout(studio: &mut Studio, ctx: &egui::Context) {
    let Some(pane) = studio.flyout.open.clone() else {
        return;
    };
    let Some(group_index) = studio
        .dock
        .auto_hidden
        .iter()
        .position(|g| g.tabs.contains(&pane))
    else {
        studio.close_flyout();
        return;
    };
    let dock_rect = studio.dock_rect;
    if !dock_rect.is_finite() || !dock_rect.is_positive() {
        return;
    }
    let edge = studio.dock.auto_hidden[group_index].edge;
    let now = ctx.input(|i| i.time);
    if studio.flyout.opened_at.is_nan() {
        studio.flyout.opened_at = now;
    }
    let progress = ((now - studio.flyout.opened_at) / SLIDE_SECONDS).clamp(0.0, 1.0) as f32;
    if progress < 1.0 {
        ctx.request_repaint();
    }
    let ease = 1.0 - (1.0 - progress).powi(3);

    let available = if edge.is_vertical_strip() {
        dock_rect.width()
    } else {
        dock_rect.height()
    };
    let size = studio.dock.auto_hidden[group_index]
        .flyout_size
        .clamp(120.0, (available - 40.0).max(120.0));
    let full = match edge {
        DockEdge::Left => Rect::from_min_size(dock_rect.min, vec2(size, dock_rect.height())),
        DockEdge::Right => Rect::from_min_max(
            pos2(dock_rect.right() - size, dock_rect.top()),
            dock_rect.max,
        ),
        DockEdge::Top => Rect::from_min_size(dock_rect.min, vec2(dock_rect.width(), size)),
        DockEdge::Bottom => Rect::from_min_max(
            pos2(dock_rect.left(), dock_rect.bottom() - size),
            dock_rect.max,
        ),
    };
    let offset = (1.0 - ease) * size;
    let rect = full.translate(match edge {
        DockEdge::Left => vec2(-offset, 0.0),
        DockEdge::Right => vec2(offset, 0.0),
        DockEdge::Top => vec2(0.0, -offset),
        DockEdge::Bottom => vec2(0.0, offset),
    });
    studio.flyout.rect = Some(full);

    let t = studio.theme.tokens.clone();
    let mut command: Option<(&'static str, Value)> = None;
    let mut resize: Option<f32> = None;
    let mut clicked_inside = false;
    let title = pane_title(&studio.host, &studio.views, &pane);

    egui::Area::new(Id::new("openstudio.flyout"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(dock_rect);
            let (outer, background) = ui.allocate_exact_size(rect.size(), Sense::click());
            clicked_inside = background.clicked() || background.is_pointer_button_down_on();
            let painter = ui.painter().clone();
            painter.rect_filled(outer, 0.0, t.tool_bg);

            let caption = Rect::from_min_size(outer.min, vec2(outer.width(), TAB_BAR_HEIGHT));
            painter.rect_filled(caption, 0.0, t.caption_active_bg);
            let galley = WidgetText::from(title.as_str()).into_galley(
                ui,
                Some(TextWrapMode::Truncate),
                caption.width() - 80.0,
                TextStyle::Button,
            );
            painter.galley(
                pos2(
                    caption.left() + 8.0,
                    caption.center().y - galley.size().y / 2.0,
                ),
                galley,
                t.caption_active_text,
            );
            let buttons = icons::right_aligned(caption, 3, 4.0);
            if icons::glyph_button(
                ui,
                buttons[0],
                Id::new("openstudio.flyout.close"),
                Glyph::Close,
                &format!("Hide {title}"),
                &t,
                true,
            )
            .on_hover_text("Hide")
            .clicked()
            {
                command = Some((cmd::HIDE, json!({ "pane": pane })));
            }
            if icons::glyph_button(
                ui,
                buttons[1],
                Id::new("openstudio.flyout.pin"),
                Glyph::PinAutoHide,
                &format!("Dock {title}"),
                &t,
                true,
            )
            .on_hover_text("Dock (pin)")
            .clicked()
            {
                command = Some((cmd::AUTO_HIDE, json!({ "pane": pane })));
            }
            let menu = icons::glyph_button(
                ui,
                buttons[2],
                Id::new("openstudio.flyout.menu"),
                Glyph::ChevronDown,
                &format!("Window Position {title}"),
                &t,
                true,
            )
            .on_hover_text("Window Position");
            egui::Popup::menu(&menu).show(|ui| {
                if ui.button("Float").clicked() {
                    command = Some((cmd::FLOAT, json!({ "pane": pane })));
                }
                if ui.button("Dock").clicked() {
                    command = Some((cmd::AUTO_HIDE, json!({ "pane": pane })));
                }
                if ui.button("Hide").clicked() {
                    command = Some((cmd::HIDE, json!({ "pane": pane })));
                }
            });

            let body = Rect::from_min_max(pos2(outer.left(), caption.bottom()), outer.max);
            let scroll = studio
                .views
                .get(&pane)
                .map(|view| view.scroll_bars())
                .unwrap_or([false, false]);
            let mut body_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(body)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            body_ui.set_clip_rect(body.intersect(dock_rect));
            let mut draw = |ui: &mut Ui| {
                render_pane(
                    ui,
                    &pane,
                    &mut studio.host,
                    &mut studio.views,
                    &mut studio.pending_init,
                    &studio.theme,
                    &mut studio.queue,
                    true,
                );
            };
            if scroll[0] || scroll[1] {
                egui::ScrollArea::new(scroll)
                    .id_salt(("openstudio.flyout.scroll", &pane))
                    .auto_shrink([false, false])
                    .show(&mut body_ui, |ui| draw(ui));
            } else {
                draw(&mut body_ui);
            }

            let grip = match edge {
                DockEdge::Left => {
                    Rect::from_min_max(pos2(outer.right() - 4.0, outer.top()), outer.max)
                }
                DockEdge::Right => {
                    Rect::from_min_max(outer.min, pos2(outer.left() + 4.0, outer.bottom()))
                }
                DockEdge::Top => {
                    Rect::from_min_max(pos2(outer.left(), outer.bottom() - 4.0), outer.max)
                }
                DockEdge::Bottom => {
                    Rect::from_min_max(outer.min, pos2(outer.right(), outer.top() + 4.0))
                }
            };
            let grip_response = ui.interact(grip, Id::new("openstudio.flyout.grip"), Sense::drag());
            if grip_response.hovered() || grip_response.dragged() {
                ctx.set_cursor_icon(if edge.is_vertical_strip() {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::ResizeVertical
                });
            }
            if grip_response.dragged() {
                let delta = grip_response.drag_delta();
                let change = match edge {
                    DockEdge::Left => delta.x,
                    DockEdge::Right => -delta.x,
                    DockEdge::Top => delta.y,
                    DockEdge::Bottom => -delta.y,
                };
                resize = Some(size + change);
            }
            painter.rect_stroke(
                outer,
                0.0,
                Stroke::new(1.0, t.border),
                egui::StrokeKind::Inside,
            );
        });

    if let Some(new_size) = resize {
        studio.dock.auto_hidden[group_index].flyout_size = new_size.clamp(120.0, available - 40.0);
    }
    if clicked_inside {
        studio.flyout.by_hover = false;
    }
    if let Some((name, args)) = command {
        studio.queue.push(
            None,
            HostRequest::ExecuteCommand {
                command: CommandId::new(name),
                args,
            },
        );
    }

    let over_strip = |pos: egui::Pos2| studio.strip_rects.iter().any(|(_, r)| r.contains(pos));
    let pointer = ctx.input(|i| i.pointer.interact_pos());
    let pressed = ctx.input(|i| i.pointer.any_pressed());
    let popup_open = egui::Popup::is_any_open(ctx);
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !popup_open {
        studio.close_flyout();
        return;
    }
    let on_background = |pos: egui::Pos2| {
        ctx.layer_id_at(pos)
            .is_none_or(|layer| layer.order == Order::Background)
    };
    if pressed
        && !popup_open
        && let Some(pos) = pointer
        && !full.contains(pos)
        && !over_strip(pos)
        && on_background(pos)
    {
        studio.close_flyout();
        return;
    }
    if studio.flyout.by_hover {
        let hover = ctx.input(|i| i.pointer.hover_pos());
        let inside = hover.is_some_and(|pos| full.contains(pos) || over_strip(pos));
        if inside {
            studio.flyout.away_since = None;
        } else {
            let since = *studio.flyout.away_since.get_or_insert(now);
            if now - since > HOVER_CLOSE_SECONDS {
                studio.close_flyout();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(HOVER_CLOSE_SECONDS));
            }
        }
    }
}
