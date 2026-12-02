//! Studio dialogs: Options, Plugins, Workspaces, Save As, Notifications, History and About.

use egui::{Context, RichText, Ui};
use serde_json::{Map, Value, json};

use crate::studio::{ApprovalDecision, Studio, cmd};
use crate::{
    CommandId, HostRequest, NotifyLevel, Permission, PluginId, Profile, ProfileId,
    SettingDescriptor, SettingKind, ToolAccess,
};

/// The page shown in Tools > Options.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum OptionsPage {
    #[default]
    Environment,
    Accessibility,
    AiPermissions,
    Plugin(PluginId),
}

#[derive(Debug, Default)]
pub(crate) struct Dialogs {
    pub options: bool,
    pub options_page: OptionsPage,
    pub plugins: bool,
    pub profiles: bool,
    pub selected_profile: Option<ProfileId>,
    pub save_as: Option<String>,
    pub new_profile: Option<String>,
    pub confirm_delete: Option<ProfileId>,
    pub about: bool,
    pub notifications: bool,
    /// Edit > History.
    pub history: bool,
    /// "Save changes?" before discarding the open project.
    pub unsaved: Option<crate::studio::project::ProjectAction>,
}

pub(crate) fn show(studio: &mut Studio, ctx: &Context) {
    if !studio.approvals.is_empty() {
        approval(studio, ctx);
    }
    if studio.dialogs.options {
        options(studio, ctx);
    }
    if studio.dialogs.plugins {
        plugins(studio, ctx);
    }
    if studio.dialogs.profiles {
        profiles(studio, ctx);
    }
    if studio.dialogs.save_as.is_some() {
        save_as(studio, ctx);
    }
    if studio.dialogs.new_profile.is_some() {
        new_profile(studio, ctx);
    }
    if studio.dialogs.notifications {
        notifications(studio, ctx);
    }
    if studio.dialogs.about {
        about(studio, ctx);
    }
    if studio.dialogs.history {
        history(studio, ctx);
    }
    if studio.dialogs.unsaved.is_some() {
        unsaved(studio, ctx);
    }
}

fn unsaved(studio: &mut Studio, ctx: &Context) {
    let name = studio
        .project_path()
        .and_then(std::path::Path::file_name)
        .map_or_else(
            || "Untitled".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
    let mut choice = None;
    let mut open = true;
    window("Unsaved Changes")
        .id(egui::Id::new("openstudio.unsaved"))
        .open(&mut open)
        .resizable(false)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.label(format!("Save changes to {name}?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(0);
                }
                if ui.button("Don't Save").clicked() {
                    choice = Some(1);
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(2);
                }
            });
        });
    if !open {
        choice = Some(2);
    }
    let Some(choice) = choice else { return };
    let Some(action) = studio.dialogs.unsaved.take() else {
        return;
    };
    match choice {
        0 => {
            if studio.save_project_command(false) {
                studio.perform_project_action(ctx, action);
            }
        }
        1 => studio.perform_project_action(ctx, action),
        _ => {}
    }
}

fn window<'a>(title: &str) -> egui::Window<'a> {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .pivot(egui::Align2::CENTER_CENTER)
}

fn run(studio: &mut Studio, command: &str, args: Value) {
    studio.queue.push(
        None,
        HostRequest::ExecuteCommand {
            command: CommandId::new(command),
            args,
        },
    );
}

fn options(studio: &mut Studio, ctx: &Context) {
    let mut open = true;
    let center = ctx.content_rect().center();
    window("Options")
        .id(egui::Id::new("openstudio.options"))
        .open(&mut open)
        .default_pos(center)
        .default_size([680.0, 440.0])
        .show(ctx, |ui| {
            egui::Panel::left("openstudio.options.nav")
                .resizable(false)
                .exact_size(180.0)
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    let selected = studio.dialogs.options_page.clone();
                    if ui
                        .selectable_label(selected == OptionsPage::Environment, "Environment")
                        .clicked()
                    {
                        studio.dialogs.options_page = OptionsPage::Environment;
                    }
                    if ui
                        .selectable_label(selected == OptionsPage::Accessibility, "Accessibility")
                        .clicked()
                    {
                        studio.dialogs.options_page = OptionsPage::Accessibility;
                    }
                    if ui
                        .selectable_label(selected == OptionsPage::AiPermissions, "AI Permissions")
                        .clicked()
                    {
                        studio.dialogs.options_page = OptionsPage::AiPermissions;
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("Plugins").small().weak());
                    let pages: Vec<(PluginId, String)> = studio
                        .host
                        .entries
                        .iter()
                        .filter(|e| e.active && !e.manifest.contributes.settings.is_empty())
                        .map(|e| (e.manifest.id.clone(), e.manifest.name.clone()))
                        .collect();
                    for (id, name) in pages {
                        let page = OptionsPage::Plugin(id);
                        if ui.selectable_label(selected == page, name).clicked() {
                            studio.dialogs.options_page = page;
                        }
                    }
                });
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    match studio.dialogs.options_page.clone() {
                        OptionsPage::Environment => environment_page(studio, ui),
                        OptionsPage::Accessibility => accessibility_page(studio, ui),
                        OptionsPage::AiPermissions => ai_permissions_page(studio, ui),
                        OptionsPage::Plugin(id) => plugin_page(studio, ui, &id),
                    }
                });
            });
        });
    studio.dialogs.options = open;
}

fn environment_page(studio: &mut Studio, ui: &mut Ui) {
    ui.heading("Environment");
    ui.label(RichText::new("These settings are stored in the active workspace profile.").weak());
    ui.add_space(8.0);
    egui::Grid::new("openstudio.options.env")
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            ui.label("Color theme");
            let current = studio.theme.id.clone();
            let mut chosen = None;
            egui::ComboBox::from_id_salt("openstudio.options.theme")
                .selected_text(studio.theme.name.clone())
                .width(200.0)
                .show_ui(ui, |ui| {
                    for theme in studio.themes() {
                        if ui
                            .selectable_label(theme.id == current, &theme.name)
                            .clicked()
                        {
                            chosen = Some(theme.id.clone());
                        }
                    }
                });
            if let Some(id) = chosen {
                studio.set_theme(&id);
            }
            ui.end_row();
            if studio.accessibility().theme.is_some() {
                ui.label("");
                ui.label(
                    RichText::new("Overridden by Accessibility > Theme for all workspaces.")
                        .small()
                        .weak(),
                );
                ui.end_row();
            }

            let settings = &mut studio.profile.studio;
            ui.label("Toolbar");
            ui.checkbox(&mut settings.show_toolbar, "Show the toolbar");
            ui.end_row();
            ui.label("Status bar");
            ui.checkbox(&mut settings.show_status_bar, "Show the status bar");
            ui.end_row();
            ui.label("Auto Hide");
            ui.checkbox(
                &mut settings.auto_hide_open_on_hover,
                "Open auto-hidden windows when hovering their tab",
            );
            ui.end_row();
            ui.label("");
            ui.add_enabled(
                settings.auto_hide_open_on_hover,
                egui::Slider::new(&mut settings.auto_hide_hover_delay_ms, 0..=2000).suffix(" ms"),
            );
            ui.end_row();
            ui.label("");
            ui.checkbox(
                &mut settings.auto_hide_whole_group,
                "Auto Hide button affects the whole tab group",
            );
            ui.end_row();
            ui.label("Undo history");
            ui.add(
                egui::DragValue::new(&mut settings.history_limit)
                    .range(0..=10_000)
                    .custom_formatter(|n, _| {
                        if n == 0.0 {
                            "Unlimited".to_owned()
                        } else {
                            format!("{n} steps")
                        }
                    }),
            )
            .on_hover_text("Most actions Edit > Undo can take back (0 = unlimited)");
            ui.end_row();
            ui.label("Zoom");
            if ui
                .add(egui::Slider::new(&mut settings.zoom, 0.5..=2.5).step_by(0.05))
                .changed()
            {
                studio.zoom_dirty = true;
            }
            ui.end_row();
        });
}

fn accessibility_page(studio: &mut Studio, ui: &mut Ui) {
    ui.heading("Accessibility");
    ui.label(RichText::new("These settings apply in every workspace.").weak());
    ui.add_space(8.0);
    let mut a = studio.accessibility().clone();
    egui::Grid::new("openstudio.options.a11y")
        .num_columns(2)
        .spacing([16.0, 10.0])
        .show(ui, |ui| {
            ui.label("Theme for all workspaces");
            let current = a
                .theme
                .as_ref()
                .and_then(|id| studio.themes().iter().find(|t| &t.id == id))
                .map_or_else(
                    || "Each workspace's own theme".to_owned(),
                    |t| t.name.clone(),
                );
            egui::ComboBox::from_id_salt("openstudio.options.a11y.theme")
                .selected_text(current)
                .width(240.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(a.theme.is_none(), "Each workspace's own theme")
                        .clicked()
                    {
                        a.theme = None;
                    }
                    // High contrast themes first.
                    let mut themes: Vec<_> = studio.themes().iter().collect();
                    themes.sort_by_key(|t| !t.high_contrast);
                    for theme in themes {
                        if ui
                            .selectable_label(a.theme.as_ref() == Some(&theme.id), &theme.name)
                            .clicked()
                        {
                            a.theme = Some(theme.id.clone());
                        }
                    }
                });
            ui.end_row();
            ui.label("");
            ui.label(
                RichText::new(format!(
                    "{} toggles High Contrast Dark.",
                    studio
                        .shortcut_text(
                            ui.ctx(),
                            &CommandId::new(cmd::TOGGLE_HIGH_CONTRAST),
                            &Value::Null
                        )
                        .unwrap_or_default()
                ))
                .small()
                .weak(),
            );
            ui.end_row();

            ui.label("Interface size");
            let mut pct = (a.scale() * 100.0).round() as u32;
            if ui
                .add(
                    egui::Slider::new(&mut pct, 100..=300)
                        .step_by(10.0)
                        .suffix(" %"),
                )
                .changed()
            {
                a.ui_scale = pct as f32 / 100.0;
            }
            ui.end_row();
            ui.label("");
            ui.label(
                RichText::new("Scales text and controls everywhere, on top of View > Zoom.")
                    .small()
                    .weak(),
            );
            ui.end_row();

            ui.label("Keyboard focus");
            ui.checkbox(
                &mut a.strong_focus,
                "Draw a thick outline around the focused control",
            );
            ui.end_row();
            ui.label("Menus");
            ui.checkbox(
                &mut a.always_underline_access_keys,
                "Always underline access keys (otherwise only while Alt is held)",
            );
            ui.end_row();
            ui.label("Scroll bars");
            ui.checkbox(&mut a.wide_scrollbars, "Wide scroll bars, always shown");
            ui.end_row();
            ui.label("Motion");
            ui.checkbox(&mut a.reduce_motion, "Turn off animations");
            ui.end_row();
        });
    ui.add_space(10.0);
    if ui.button("Restore defaults").clicked() {
        a = crate::AccessibilitySettings::default();
    }
    if a != *studio.accessibility() {
        studio.set_accessibility(a);
    }
}

fn permission_combo(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    current: Permission,
) -> Option<Permission> {
    let mut chosen = None;
    egui::ComboBox::from_id_salt(id)
        .selected_text(current.label())
        .width(90.0)
        .show_ui(ui, |ui| {
            for permission in Permission::ALL {
                if ui
                    .selectable_label(permission == current, permission.label())
                    .clicked()
                {
                    chosen = Some(permission);
                }
            }
        });
    chosen.filter(|p| *p != current)
}

fn ai_permissions_page(studio: &mut Studio, ui: &mut Ui) {
    let t = studio.theme.tokens.clone();
    ui.heading("AI Permissions");
    ui.label(
        RichText::new(
            "Decide what AI assistants may do with each plugin's tools. Read = look at data, \
             Edit = change content inside the studio, Write = change anything outside it \
             (run write queries, update issues, approve pull requests). Every call is \
             checked here first and logged under View > Notifications.",
        )
        .weak(),
    );
    ui.add_space(8.0);
    ui.checkbox(
        &mut studio.profile.ai.enabled,
        "Allow AI assistants to use plugin tools in this workspace",
    );
    ui.add_space(8.0);

    let mut groups: Vec<(PluginId, String, Vec<crate::AiToolDescriptor>)> = Vec::new();
    for info in studio.ai_tools() {
        let name = studio
            .host
            .manifest(&info.plugin)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "Studio".to_owned());
        match groups.iter_mut().find(|(id, _, _)| *id == info.plugin) {
            Some((_, _, tools)) => tools.push(info.descriptor),
            None => groups.push((info.plugin.clone(), name, vec![info.descriptor])),
        }
    }

    ui.add_enabled_ui(studio.profile.ai.enabled, |ui| {
        for (plugin, name, tools) in groups {
            crate::widgets::section_header(ui, &t, &name);
            let mut policy = studio.profile.ai.plugin(&plugin);
            let mut changed = false;
            egui::Grid::new(("openstudio.ai.levels", plugin.as_str()))
                .num_columns(6)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    for access in ToolAccess::ALL {
                        ui.label(access.label());
                        if let Some(permission) = permission_combo(
                            ui,
                            ("openstudio.ai.level", plugin.as_str(), access),
                            policy.for_access(access),
                        ) {
                            policy.set_access(access, permission);
                            changed = true;
                        }
                    }
                    ui.end_row();
                });
            egui::CollapsingHeader::new(format!(
                "{} tool{}",
                tools.len(),
                if tools.len() == 1 { "" } else { "s" }
            ))
            .id_salt(("openstudio.ai.tools", plugin.as_str()))
            .show(ui, |ui| {
                egui::Grid::new(("openstudio.ai.tool-grid", plugin.as_str()))
                    .num_columns(3)
                    .striped(true)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        for tool in &tools {
                            ui.label(&tool.title)
                                .on_hover_text(format!("{}\n\n{}", tool.id, tool.description));
                            let color = match tool.access {
                                ToolAccess::Read => t.success,
                                ToolAccess::Edit => t.warning,
                                ToolAccess::Write => t.error,
                            };
                            crate::widgets::badge(
                                ui,
                                &format!("up to {}", tool.access.label().to_lowercase()),
                                color,
                            );
                            let current = policy.override_for(&tool.id, tool.access);
                            let text = match current {
                                Some(permission) => permission.label().to_owned(),
                                None => {
                                    format!("Default ({})", policy.for_access(tool.access).label())
                                }
                            };
                            egui::ComboBox::from_id_salt((
                                "openstudio.ai.override",
                                tool.id.as_str(),
                            ))
                            .selected_text(text)
                            .width(130.0)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(current.is_none(), "Default").clicked() {
                                    policy.set_override(&tool.id, tool.access, None);
                                    changed = true;
                                }
                                for permission in Permission::ALL {
                                    if ui
                                        .selectable_label(
                                            current == Some(permission),
                                            permission.label(),
                                        )
                                        .clicked()
                                    {
                                        policy.set_override(
                                            &tool.id,
                                            tool.access,
                                            Some(permission),
                                        );
                                        changed = true;
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });
                let extra: Vec<_> = policy
                    .overrides
                    .iter()
                    .filter(|o| tools.iter().any(|t| t.id == o.tool && t.access != o.access))
                    .cloned()
                    .collect();
                for o in extra {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}: {} calls set to {}",
                                o.tool,
                                o.access.label().to_lowercase(),
                                o.permission.label()
                            ))
                            .small(),
                        );
                        if ui.small_button("Reset").clicked() {
                            policy.set_override(&o.tool, o.access, None);
                            changed = true;
                        }
                    });
                }
            });
            if changed {
                *studio.profile.ai.plugin_mut(&plugin) = policy;
            }
            ui.add_space(6.0);
        }
    });
}

fn approval(studio: &mut Studio, ctx: &Context) {
    let Some(request) = studio.approvals.front().cloned() else {
        return;
    };
    let t = studio.theme.tokens.clone();
    let mut decision = None;
    let response = egui::Modal::new(egui::Id::new("openstudio.ai.approval")).show(ctx, |ui| {
        ui.set_width(480.0);
        ui.heading("Allow this AI action?");
        ui.add_space(4.0);
        ui.label(format!(
            "{} wants to use \"{}\" from {}.",
            request.requester, request.tool_title, request.plugin_name
        ));
        ui.horizontal(|ui| {
            let color = match request.access {
                ToolAccess::Read => t.success,
                ToolAccess::Edit => t.warning,
                ToolAccess::Write => t.error,
            };
            crate::widgets::badge(ui, &format!("{} access", request.access.label()), color);
            ui.label(RichText::new(request.call.tool.as_str()).monospace().weak());
        });
        ui.add_space(6.0);
        egui::Frame::NONE
            .fill(t.document_bg)
            .stroke(egui::Stroke::new(1.0, t.border))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(&request.summary).monospace());
                    });
            });
        if studio.approvals.len() > 1 {
            ui.label(
                RichText::new(format!(
                    "{} more requests waiting",
                    studio.approvals.len() - 1
                ))
                .small()
                .weak(),
            );
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Allow once").clicked() {
                decision = Some(ApprovalDecision::AllowOnce);
            }
            if ui
                .button("Always allow")
                .on_hover_text(format!(
                    "Allow {} calls of this tool in this workspace from now on",
                    request.access.label().to_lowercase()
                ))
                .clicked()
            {
                decision = Some(ApprovalDecision::AlwaysAllow);
            }
            if ui.button("Deny").clicked() {
                decision = Some(ApprovalDecision::Deny);
            }
        });
    });
    if response.should_close() && decision.is_none() {
        decision = Some(ApprovalDecision::Deny);
    }
    if let Some(decision) = decision {
        studio.resolve_ai_approval(decision);
    }
}

fn plugin_page(studio: &mut Studio, ui: &mut Ui, id: &PluginId) {
    let Some(manifest) = studio.host.manifest(id).cloned() else {
        return;
    };
    let mut values = studio.host.settings(id).cloned().unwrap_or(Value::Null);
    ui.heading(&manifest.name);
    if !manifest.description.is_empty() {
        ui.label(RichText::new(&manifest.description).weak());
    }
    ui.add_space(8.0);
    let mut changed = false;
    egui::Grid::new(("openstudio.options.plugin", id.as_str()))
        .num_columns(2)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            for descriptor in &manifest.contributes.settings {
                let label = ui.label(&descriptor.label);
                if !descriptor.description.is_empty() {
                    label.on_hover_text(&descriptor.description);
                }
                if let Value::Object(map) = &mut values {
                    changed |= setting_editor(ui, descriptor, map);
                }
                ui.end_row();
            }
        });
    ui.add_space(12.0);
    if ui.button("Reset to Defaults").clicked() {
        studio.set_plugin_settings(id, Value::Null);
        return;
    }
    if changed {
        studio.set_plugin_settings(id, values);
    }
}

fn setting_editor(
    ui: &mut Ui,
    descriptor: &SettingDescriptor,
    map: &mut Map<String, Value>,
) -> bool {
    let value = map
        .entry(descriptor.key.clone())
        .or_insert_with(|| descriptor.default.clone());
    match &descriptor.kind {
        SettingKind::Bool => {
            let mut v = value.as_bool().unwrap_or(false);
            let changed = ui.checkbox(&mut v, "").changed();
            *value = Value::Bool(v);
            changed
        }
        SettingKind::Int { min, max } => {
            let mut v = value.as_i64().unwrap_or(0);
            let mut drag = egui::DragValue::new(&mut v);
            if let (Some(min), Some(max)) = (min, max) {
                drag = drag.range(*min..=*max);
            }
            let changed = ui.add(drag).changed();
            *value = Value::from(v);
            changed
        }
        SettingKind::Float { min, max } => {
            let mut v = value.as_f64().unwrap_or(0.0);
            let changed = match (min, max) {
                (Some(min), Some(max)) => ui.add(egui::Slider::new(&mut v, *min..=*max)).changed(),
                _ => ui.add(egui::DragValue::new(&mut v).speed(0.01)).changed(),
            };
            *value = Value::from(v);
            changed
        }
        SettingKind::Text | SettingKind::Secret => {
            let mut v = value.as_str().unwrap_or_default().to_owned();
            let edit = egui::TextEdit::singleline(&mut v)
                .desired_width(260.0)
                .password(matches!(descriptor.kind, SettingKind::Secret));
            let changed = ui.add(edit).changed();
            *value = Value::from(v);
            changed
        }
        SettingKind::MultilineText => {
            let mut v = value.as_str().unwrap_or_default().to_owned();
            let changed = ui
                .add(
                    egui::TextEdit::multiline(&mut v)
                        .desired_rows(3)
                        .desired_width(260.0),
                )
                .changed();
            *value = Value::from(v);
            changed
        }
        SettingKind::Enum { options } => {
            let current = value.as_str().unwrap_or_default().to_owned();
            let mut chosen = None;
            egui::ComboBox::from_id_salt(("openstudio.setting", descriptor.key.as_str()))
                .selected_text(current.clone())
                .width(200.0)
                .show_ui(ui, |ui| {
                    for option in options {
                        if ui.selectable_label(*option == current, option).clicked() {
                            chosen = Some(option.clone());
                        }
                    }
                });
            match chosen {
                Some(option) if option != current => {
                    *value = Value::from(option);
                    true
                }
                _ => false,
            }
        }
    }
}

fn plugins(studio: &mut Studio, ctx: &Context) {
    let mut open = true;
    let mut changed = false;
    window("Plugins")
        .id(egui::Id::new("openstudio.plugins"))
        .open(&mut open)
        .default_pos(ctx.content_rect().center())
        .default_size([620.0, 380.0])
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!(
                    "Plugins enabled in the \"{}\" workspace. Changes apply immediately.",
                    studio.profile.name
                ))
                .weak(),
            );
            ui.add_space(6.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                let manifests: Vec<_> = studio.host.manifests().cloned().collect();
                for manifest in manifests {
                    let id = manifest.id.clone();
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let mut enabled = studio.profile.enabled_plugins.contains(&id);
                            if ui.checkbox(&mut enabled, "").changed() {
                                if enabled {
                                    studio.profile.enabled_plugins.insert(id.clone());
                                } else {
                                    studio.profile.enabled_plugins.remove(&id);
                                }
                                changed = true;
                            }
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&manifest.name).strong());
                                    ui.label(
                                        RichText::new(format!("v{}", manifest.version)).weak(),
                                    );
                                    let (status, color) =
                                        if let Some(error) = studio.host.failure(&id) {
                                            (format!("failed: {error}"), studio.theme.tokens.error)
                                        } else if studio.host.is_active(&id) {
                                            ("active".to_owned(), studio.theme.tokens.success)
                                        } else {
                                            ("off".to_owned(), studio.theme.tokens.text_weak)
                                        };
                                    ui.label(RichText::new(status).color(color).small());
                                });
                                if !manifest.description.is_empty() {
                                    ui.label(&manifest.description);
                                }
                                let c = &manifest.contributes;
                                let mut summary = format!(
                                    "{} tool windows · {} document types · {} commands · {} AI tools",
                                    c.tool_windows.len(),
                                    c.document_types.len(),
                                    c.commands.len(),
                                    c.ai_tools.len()
                                );
                                if !manifest.dependencies.is_empty() {
                                    let deps: Vec<String> = manifest
                                        .dependencies
                                        .iter()
                                        .map(ToString::to_string)
                                        .collect();
                                    summary.push_str(&format!(" · requires {}", deps.join(", ")));
                                }
                                ui.label(RichText::new(summary).small().weak());
                            });
                        });
                    });
                }
            });
        });
    studio.dialogs.plugins = open;
    if changed {
        studio.reapply_plugins();
    }
}

fn profiles(studio: &mut Studio, ctx: &Context) {
    let mut open = true;
    window("Workspaces")
        .id(egui::Id::new("openstudio.profiles"))
        .open(&mut open)
        .default_pos(ctx.content_rect().center())
        .default_size([620.0, 380.0])
        .show(ctx, |ui| {
            egui::Panel::left("openstudio.profiles.list")
                .resizable(false)
                .exact_size(200.0)
                .show(ui, |ui| {
                    let list: Vec<(ProfileId, String)> = studio
                        .store
                        .list()
                        .iter()
                        .map(|p| (p.id.clone(), p.name.clone()))
                        .collect();
                    for (id, name) in list {
                        let label = if id == studio.profile.id {
                            format!("{name}  (active)")
                        } else {
                            name
                        };
                        let selected = studio.dialogs.selected_profile.as_ref() == Some(&id);
                        if ui.selectable_label(selected, label).clicked() {
                            studio.dialogs.selected_profile = Some(id);
                        }
                    }
                    ui.add_space(8.0);
                    if ui.button("New Workspace...").clicked() {
                        studio.dialogs.new_profile = Some("New Workspace".to_owned());
                    }
                });
            egui::CentralPanel::default().show(ui, |ui| profile_details(studio, ui));
        });
    studio.dialogs.profiles = open;
}

fn profile_details(studio: &mut Studio, ui: &mut Ui) {
    let Some(selected) = studio.dialogs.selected_profile.clone() else {
        ui.label("Select a workspace.");
        return;
    };
    let is_active = selected == studio.profile.id;
    let Some(mut profile) = (if is_active {
        Some(studio.profile.clone())
    } else {
        studio.store.get(&selected).cloned()
    }) else {
        studio.dialogs.selected_profile = None;
        return;
    };
    let mut edited = false;
    egui::Grid::new("openstudio.profiles.details")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Name");
            edited |= ui.text_edit_singleline(&mut profile.name).changed();
            ui.end_row();
            ui.label("Description");
            edited |= ui
                .add(egui::TextEdit::multiline(&mut profile.description).desired_rows(2))
                .changed();
            ui.end_row();
            ui.label("Theme");
            let theme = studio
                .themes()
                .iter()
                .find(|t| t.id == profile.theme)
                .map(|t| t.name.clone())
                .unwrap_or_else(|| profile.theme.to_string());
            ui.label(theme);
            ui.end_row();
            ui.label("Plugins");
            let names: Vec<String> = profile
                .enabled_plugins
                .iter()
                .map(|id| {
                    studio
                        .host
                        .manifest(id)
                        .map(|m| m.name.clone())
                        .unwrap_or_else(|| id.to_string())
                })
                .collect();
            ui.label(if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            });
            ui.end_row();
            ui.label("Windows");
            ui.label(format!("{} open", profile.layout.visible_panes().len()));
            ui.end_row();
        });
    if edited {
        if is_active {
            studio.profile.name = profile.name.clone();
            studio.profile.description = profile.description.clone();
            studio.title_dirty = true;
        } else {
            let _ = studio.store.save(&profile);
        }
        studio.menu_dirty = true;
    }

    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!is_active, egui::Button::new("Switch To"))
            .clicked()
        {
            run(studio, cmd::SWITCH_PROFILE, json!({ "id": selected }));
        }
        if ui.button("Duplicate").clicked() {
            let source = if is_active {
                studio.captured_profile()
            } else {
                profile.clone()
            };
            let name = format!("{} (copy)", source.name);
            let mut copy = source;
            copy.id = studio.store.unique_id(&name);
            copy.name = name;
            let _ = studio.store.save(&copy);
            studio.dialogs.selected_profile = Some(copy.id.clone());
            studio.menu_dirty = true;
        }
        if studio.seeds.contains_key(&selected) && ui.button("Reset to Defaults").clicked() {
            run(studio, cmd::RESET_PROFILE, json!({ "id": selected }));
        }
        let can_delete = !is_active && studio.store.len() > 1;
        if ui
            .add_enabled(can_delete, egui::Button::new("Delete"))
            .on_disabled_hover_text("The active workspace cannot be deleted")
            .clicked()
        {
            studio.dialogs.confirm_delete = Some(selected.clone());
        }
    });
    if studio.dialogs.confirm_delete.as_ref() == Some(&selected) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Delete \"{}\" permanently?", profile.name))
                    .color(studio.theme.tokens.warning),
            );
            if ui.button("Delete").clicked() {
                let _ = studio.store.delete(&selected);
                studio.dialogs.confirm_delete = None;
                studio.dialogs.selected_profile = Some(studio.profile.id.clone());
                studio.menu_dirty = true;
            }
            if ui.button("Cancel").clicked() {
                studio.dialogs.confirm_delete = None;
            }
        });
    }
}

fn name_prompt(ctx: &Context, title: &str, prompt: &str, name: &mut String) -> Option<bool> {
    let mut result = None;
    let mut open = true;
    egui::Window::new(title)
        .id(egui::Id::new(("openstudio.prompt", title)))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .default_pos(ctx.content_rect().center())
        .pivot(egui::Align2::CENTER_CENTER)
        .show(ctx, |ui| {
            ui.label(prompt);
            let response = ui.add(egui::TextEdit::singleline(name).desired_width(280.0));
            response.request_focus();
            let submit = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!name.trim().is_empty(), egui::Button::new("OK"))
                    .clicked()
                    || (submit && !name.trim().is_empty())
                {
                    result = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    result = Some(false);
                }
            });
        });
    if !open {
        result = Some(false);
    }
    result
}

fn save_as(studio: &mut Studio, ctx: &Context) {
    let mut name = studio.dialogs.save_as.clone().unwrap_or_default();
    let result = name_prompt(
        ctx,
        "Save Workspace As",
        "Name of the new workspace:",
        &mut name,
    );
    studio.dialogs.save_as = Some(name.clone());
    match result {
        Some(true) => {
            studio.dialogs.save_as = None;
            let mut profile = studio.captured_profile();
            profile.id = studio.store.unique_id(&name);
            profile.name = name.trim().to_owned();
            let _ = studio.store.save(&profile);
            let id = profile.id.clone();
            studio.menu_dirty = true;
            run(studio, cmd::SWITCH_PROFILE, json!({ "id": id }));
        }
        Some(false) => studio.dialogs.save_as = None,
        None => {}
    }
}

fn new_profile(studio: &mut Studio, ctx: &Context) {
    let mut name = studio.dialogs.new_profile.clone().unwrap_or_default();
    let result = name_prompt(
        ctx,
        "New Workspace",
        "Name of the new workspace (all plugins enabled, default layout):",
        &mut name,
    );
    studio.dialogs.new_profile = Some(name.clone());
    match result {
        Some(true) => {
            studio.dialogs.new_profile = None;
            let all: Vec<PluginId> = studio.host.manifests().map(|m| m.id.clone()).collect();
            let profile = Profile::new(studio.store.unique_id(&name), name.trim())
                .enable(all)
                .theme(studio.theme.id.clone());
            let _ = studio.store.save(&profile);
            studio.dialogs.selected_profile = Some(profile.id.clone());
            studio.menu_dirty = true;
        }
        Some(false) => studio.dialogs.new_profile = None,
        None => {}
    }
}

fn notifications(studio: &mut Studio, ctx: &Context) {
    let mut open = true;
    let t = studio.theme.tokens.clone();
    let mut clear = false;
    window("Notifications")
        .id(egui::Id::new("openstudio.notifications"))
        .open(&mut open)
        .default_pos(ctx.content_rect().center())
        .default_size([520.0, 300.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Clear").clicked() {
                    clear = true;
                }
                if ui
                    .add_enabled(!studio.log.is_empty(), egui::Button::new("Copy all"))
                    .clicked()
                {
                    let all: Vec<&str> = studio.log.iter().rev().map(|m| m.text.as_str()).collect();
                    ui.ctx().copy_text(all.join("\n"));
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if studio.log.is_empty() {
                        ui.label(RichText::new("No notifications.").weak());
                    }
                    for message in studio.log.iter().rev() {
                        let color = match message.level {
                            NotifyLevel::Info => t.text,
                            NotifyLevel::Success => t.success,
                            NotifyLevel::Warning => t.warning,
                            NotifyLevel::Error => t.error,
                        };
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("📋").on_hover_text("Copy").clicked() {
                                ui.ctx().copy_text(message.text.clone());
                            }
                            ui.add(
                                egui::Label::new(RichText::new(&message.text).color(color))
                                    .selectable(true),
                            );
                        });
                    }
                });
        });
    if clear {
        studio.log.clear();
        studio.message = None;
    }
    studio.dialogs.notifications = open;
}

/// What the user picked in the History dialog.
enum HistoryPick {
    Undo(usize),
    Redo(usize),
    Clear,
}

/// Edit > History: every action of the workspace, newest first. Undone actions are shown
/// dimmed above the current position; clicking a row moves the history to just after it.
fn history(studio: &mut Studio, ctx: &Context) {
    let t = studio.theme.tokens.clone();
    let now = crate::studio::history::now();
    let mut pick = None;
    let mut close = false;
    let response = egui::Modal::new(egui::Id::new("openstudio.history")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.heading("History");
        ui.label(
            RichText::new("Click an action to undo or redo everything up to it.")
                .small()
                .weak(),
        );
        ui.add_space(6.0);
        let h = &studio.history;
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if h.is_empty() {
                    ui.label(RichText::new("Nothing to undo or redo yet.").weak());
                    return;
                }
                let row = |ui: &mut Ui, entry: &crate::HistoryEntry, undone: bool| {
                    let plugin = studio.history_plugin_name(entry);
                    let active = studio.host.is_active(&entry.plugin);
                    let color = if undone || !active {
                        t.text_weak
                    } else {
                        t.text
                    };
                    let mut label = RichText::new(&entry.label).color(color);
                    if undone {
                        label = label.italics();
                    }
                    let mut clicked = false;
                    ui.horizontal(|ui| {
                        let r = ui
                            .add_enabled(active, egui::Button::selectable(false, label))
                            .on_hover_text(if undone {
                                "Redo up to here"
                            } else {
                                "Undo back to before this action"
                            });
                        if !active {
                            r.on_disabled_hover_text(format!("\"{plugin}\" is not enabled"));
                        } else if r.clicked() {
                            clicked = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let when = crate::studio::history::ago(entry.time, now);
                            ui.label(RichText::new(when).small().weak());
                            ui.label(RichText::new(plugin).small().color(t.text_weak));
                        });
                    });
                    clicked
                };
                // redo[0] is the newest undone action.
                for entry in &h.redo {
                    if row(ui, entry, true) {
                        pick = h.redo_steps_to(entry.id).map(HistoryPick::Redo);
                    }
                }
                ui.label(
                    RichText::new("\u{25b6} Current state")
                        .small()
                        .strong()
                        .color(t.accent),
                );
                for entry in h.undo.iter().rev() {
                    if row(ui, entry, false) {
                        pick = h.undo_steps_to(entry.id).map(HistoryPick::Undo);
                    }
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(studio.can_undo(), egui::Button::new("Undo"))
                .clicked()
            {
                pick = Some(HistoryPick::Undo(1));
            }
            if ui
                .add_enabled(studio.can_redo(), egui::Button::new("Redo"))
                .clicked()
            {
                pick = Some(HistoryPick::Redo(1));
            }
            if ui
                .add_enabled(
                    !studio.history.is_empty(),
                    egui::Button::new("Clear History"),
                )
                .on_hover_text("Forget every step (the current state stays)")
                .clicked()
            {
                pick = Some(HistoryPick::Clear);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
    });
    match pick {
        Some(HistoryPick::Undo(n)) => {
            studio.undo_steps(n);
        }
        Some(HistoryPick::Redo(n)) => {
            studio.redo_steps(n);
        }
        Some(HistoryPick::Clear) => studio.clear_history(),
        None => {}
    }
    if close || response.should_close() {
        studio.dialogs.history = false;
    }
}

fn about(studio: &mut Studio, ctx: &Context) {
    let mut open = true;
    window("About")
        .id(egui::Id::new("openstudio.about"))
        .open(&mut open)
        .resizable(false)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.heading(&studio.app_name);
            ui.label(format!(
                "Built with OpenStudio {}",
                env!("CARGO_PKG_VERSION")
            ));
            ui.add_space(8.0);
            ui.label(format!(
                "{} plugins registered, {} active",
                studio.host.manifests().count(),
                studio.host.active_ids().len()
            ));
            ui.label(format!("{} workspace profiles", studio.store.len()));
            if let Some(dir) = studio.store.directory() {
                ui.label(
                    RichText::new(format!("Profiles: {}", dir.display()))
                        .small()
                        .weak(),
                );
            }
        });
    studio.dialogs.about = open;
}
