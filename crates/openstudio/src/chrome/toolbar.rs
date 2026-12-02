use egui::{
    Align, Frame, Layout, Margin, Response, Sense, Stroke, TextStyle, TextWrapMode, Ui, WidgetText,
    pos2, vec2,
};
use serde_json::{Value, json};

use crate::studio::{Studio, cmd};
use crate::theme::{TOOLBAR_HEIGHT, ThemeTokens};
use crate::{CommandId, HostRequest, ToolbarItem};

pub(crate) fn show(studio: &mut Studio, ui: &mut Ui) {
    let t = studio.theme.tokens.clone();
    let mut items: Vec<ToolbarItem> = studio
        .host
        .entries
        .iter()
        .filter(|e| e.active)
        .flat_map(|e| e.manifest.contributes.toolbar.iter().cloned())
        .collect();
    items.sort_by(|a, b| (&a.group, a.order).cmp(&(&b.group, b.order)));
    let mut clicked: Option<(CommandId, Value)> = None;

    egui::Panel::top("openstudio.toolbar")
        .exact_size(TOOLBAR_HEIGHT)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(t.chrome_bg)
                .inner_margin(Margin::symmetric(6, 0)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                gripper(ui, &t);
                let ctx = ui.ctx().clone();
                let mut last_group: Option<String> = None;
                for item in &items {
                    let state = studio.command_state(&item.command, &item.args);
                    if !state.visible {
                        continue;
                    }
                    if last_group.as_ref().is_some_and(|g| g != &item.group) {
                        vertical_separator(ui, &t);
                    }
                    last_group = Some(item.group.clone());
                    let title = studio.command_title(&item.command);
                    let icon = studio.command_icon(&item.command);
                    let text = match (&icon, item.show_label) {
                        (Some(icon), true) => format!("{icon} {title}"),
                        (Some(icon), false) => icon.clone(),
                        (None, _) => title.clone(),
                    };
                    let tooltip = match studio.shortcut_text(&ctx, &item.command, &item.args) {
                        Some(shortcut) => format!("{title} ({shortcut})"),
                        None => title.clone(),
                    };
                    let response =
                        tool_button(ui, &text, state.enabled, state.checked == Some(true), &t)
                            .on_hover_text(tooltip);
                    if state.enabled && response.clicked() {
                        clicked = Some((item.command.clone(), item.args.clone()));
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let profiles: Vec<(String, String)> = studio
                        .store
                        .list()
                        .iter()
                        .map(|p| (p.id.to_string(), p.name.clone()))
                        .collect();
                    let active = studio.profile.id.to_string();
                    let active_name = studio.profile.name.clone();
                    egui::ComboBox::from_id_salt("openstudio.toolbar.profile")
                        .selected_text(active_name)
                        .width(190.0)
                        .show_ui(ui, |ui| {
                            for (id, name) in &profiles {
                                if ui.selectable_label(*id == active, name).clicked()
                                    && *id != active
                                {
                                    clicked = Some((
                                        CommandId::new(cmd::SWITCH_PROFILE),
                                        json!({ "id": id }),
                                    ));
                                }
                            }
                            ui.separator();
                            if ui.selectable_label(false, "Save Workspace As...").clicked() {
                                clicked = Some((CommandId::new(cmd::SAVE_PROFILE_AS), Value::Null));
                            }
                            if ui.selectable_label(false, "Manage Workspaces...").clicked() {
                                clicked = Some((CommandId::new(cmd::MANAGE_PROFILES), Value::Null));
                            }
                        });
                    ui.label(egui::RichText::new("Workspace").color(t.text_weak));
                });
            });
        });
    if let Some((command, args)) = clicked {
        studio
            .queue
            .push(None, HostRequest::ExecuteCommand { command, args });
    }
}

fn gripper(ui: &mut Ui, t: &ThemeTokens) {
    let (rect, _) = ui.allocate_exact_size(vec2(6.0, 18.0), Sense::hover());
    for i in 0..5 {
        let y = rect.top() + 2.0 + i as f32 * 3.5;
        ui.painter()
            .circle_filled(pos2(rect.center().x, y), 0.8, t.text_disabled);
    }
    ui.add_space(4.0);
}

fn vertical_separator(ui: &mut Ui, t: &ThemeTokens) {
    ui.add_space(3.0);
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 18.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        Stroke::new(1.0, t.separator),
    );
    ui.add_space(3.0);
}

/// A flat toolbar button in the Visual Studio style.
pub fn tool_button(
    ui: &mut Ui,
    text: &str,
    enabled: bool,
    checked: bool,
    t: &ThemeTokens,
) -> Response {
    let galley = WidgetText::from(text).into_galley(
        ui,
        Some(TextWrapMode::Extend),
        f32::INFINITY,
        TextStyle::Button,
    );
    let size = vec2((galley.size().x + 10.0).max(22.0), 22.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));
    let painter = ui.painter();
    if enabled && response.is_pointer_button_down_on() {
        painter.rect_filled(rect, 0.0, t.button_pressed_bg);
    } else if enabled && response.hovered() {
        painter.rect_filled(rect, 0.0, t.menu_hover_bg);
    } else if checked {
        painter.rect_filled(rect, 0.0, t.selection_inactive_bg);
    }
    if checked {
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    let color = if enabled { t.text } else { t.text_disabled };
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    response
}
