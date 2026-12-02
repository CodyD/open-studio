use egui::{Align, Frame, Layout, Margin, RichText, Sense, Ui};
use serde_json::{Value, json};

use crate::studio::{Studio, cmd};
use crate::theme::STATUS_BAR_HEIGHT;
use crate::{CommandId, HostRequest, NotifyLevel, StatusAlign, StatusItemDescriptor};

const MESSAGE_SECONDS: f64 = 8.0;

pub(crate) fn show(studio: &mut Studio, ui: &mut Ui) {
    let t = studio.theme.tokens.clone();
    let now = ui.input(|i| i.time);
    if let Some(message) = &mut studio.message {
        let shown = *message.shown_at.get_or_insert(now);
        if now - shown > MESSAGE_SECONDS {
            studio.message = None;
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(
                    MESSAGE_SECONDS - (now - shown) + 0.05,
                ));
        }
    }

    let mut descriptors: Vec<StatusItemDescriptor> = studio
        .host
        .entries
        .iter()
        .filter(|e| e.active)
        .flat_map(|e| e.manifest.contributes.status_items.iter().cloned())
        .collect();
    descriptors.sort_by_key(|d| std::cmp::Reverse(d.priority));
    let mut clicked: Option<(CommandId, Value)> = None;

    egui::Panel::bottom("openstudio.statusbar")
        .exact_size(STATUS_BAR_HEIGHT)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(t.status_bg)
                .inner_margin(Margin::symmetric(8, 0)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let (text, prefix) = match &studio.message {
                    Some(message) => (
                        message.text.clone(),
                        match message.level {
                            NotifyLevel::Info => "",
                            NotifyLevel::Success => "✔ ",
                            NotifyLevel::Warning => "⚠ ",
                            NotifyLevel::Error => "⛔ ",
                        },
                    ),
                    None => ("Ready".to_owned(), ""),
                };
                let response = ui.add(
                    egui::Label::new(RichText::new(format!("{prefix}{text}")).color(t.status_text))
                        .truncate()
                        .sense(Sense::click()),
                );
                if response.clicked() {
                    clicked = Some((CommandId::new(cmd::NOTIFICATIONS), Value::Null));
                }
                for descriptor in descriptors.iter().filter(|d| d.align == StatusAlign::Left) {
                    status_item(ui, studio, descriptor, &mut clicked, t.status_text);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let response = ui
                        .add(
                            egui::Label::new(
                                RichText::new(format!("🗂 {}", studio.profile.name))
                                    .color(t.status_text),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_text("Workspace profile — click to switch");
                    egui::Popup::menu(&response).show(|ui| {
                        for profile in studio.store.list() {
                            let active = profile.id == studio.profile.id;
                            if ui.selectable_label(active, &profile.name).clicked() && !active {
                                clicked = Some((
                                    CommandId::new(cmd::SWITCH_PROFILE),
                                    json!({ "id": profile.id }),
                                ));
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui.button("Manage Workspaces...").clicked() {
                            clicked = Some((CommandId::new(cmd::MANAGE_PROFILES), Value::Null));
                            ui.close();
                        }
                    });
                    for descriptor in descriptors.iter().filter(|d| d.align == StatusAlign::Right) {
                        status_item(ui, studio, descriptor, &mut clicked, t.status_text);
                    }
                });
            });
        });
    if let Some((command, args)) = clicked {
        studio
            .queue
            .push(None, HostRequest::ExecuteCommand { command, args });
    }
}

fn status_item(
    ui: &mut Ui,
    studio: &Studio,
    descriptor: &StatusItemDescriptor,
    clicked: &mut Option<(CommandId, Value)>,
    color: egui::Color32,
) {
    let Some(entry) = studio.status.get(&descriptor.id) else {
        return;
    };
    let sense = if descriptor.command.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let mut response =
        ui.add(egui::Label::new(RichText::new(&entry.text).color(color)).sense(sense));
    if let Some(tooltip) = &entry.tooltip {
        response = response.on_hover_text(tooltip);
    }
    if response.clicked()
        && let Some(command) = &descriptor.command
    {
        *clicked = Some((command.clone(), Value::Null));
    }
}
