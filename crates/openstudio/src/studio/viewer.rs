//! Bridges egui_dock tabs to plugin views.

use std::collections::HashMap;

use egui::{Id, RichText, Ui, WidgetText};
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::{NodePath, TabStyle, TabViewer};
use serde_json::{Value, json};

use super::builtin::{cmd, pane_args};
use crate::host::PluginHost;
use crate::plugin::{PluginCx, RequestQueue, View, ViewCx};
use crate::theme::Theme;
use crate::{CommandId, HostRequest, PaneRef};

pub(crate) struct StudioViewer<'a> {
    pub host: &'a mut PluginHost,
    pub views: &'a mut HashMap<PaneRef, Box<dyn View>>,
    pub pending_init: &'a mut HashMap<PaneRef, Value>,
    pub theme: &'a Theme,
    pub queue: &'a mut RequestQueue,
    pub focused: Option<PaneRef>,
    pub app_name: &'a str,
    pub profile_name: &'a str,
    /// The tab egui_dock is dragging this frame. egui_dock keeps its drag state private but
    /// asks [`TabViewer::allowed_in_windows`] about the dragged tab every drag frame.
    pub dragged: std::cell::RefCell<Option<PaneRef>>,
}

fn push_command(queue: &mut RequestQueue, command: &str, args: Value) {
    queue.push(
        None,
        HostRequest::ExecuteCommand {
            command: CommandId::new(command),
            args,
        },
    );
}

/// Title of a pane for tabs, strips and menus.
pub(crate) fn pane_title(
    host: &PluginHost,
    views: &HashMap<PaneRef, Box<dyn View>>,
    pane: &PaneRef,
) -> String {
    let view = views.get(pane);
    let dirty = view.is_some_and(|v| v.is_dirty());
    let base = view.and_then(|v| v.title()).unwrap_or_else(|| match pane {
        PaneRef::DocumentWell => "Start Page".to_owned(),
        PaneRef::Tool { id, instance } => {
            let title = host
                .tool_window(id)
                .map(|d| d.title.clone())
                .unwrap_or_else(|| id.to_string());
            if instance.0 > 0 {
                format!("{title} ({})", instance.0 + 1)
            } else {
                title
            }
        }
        PaneRef::Document { uri, .. } => uri.rsplit(['/', '\\']).next().unwrap_or(uri).to_owned(),
    });
    if dirty { format!("{base}*") } else { base }
}

/// Icon glyph of a pane, if its descriptor has one.
pub(crate) fn pane_icon(host: &PluginHost, pane: &PaneRef) -> Option<String> {
    match pane {
        PaneRef::Tool { id, .. } => host.tool_window(id).and_then(|d| d.icon.clone()),
        PaneRef::Document { doc_type, .. } => {
            host.document_type(doc_type).and_then(|d| d.icon.clone())
        }
        PaneRef::DocumentWell => None,
    }
}

/// Draws a pane's view, creating it on first use.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_pane(
    ui: &mut Ui,
    pane: &PaneRef,
    host: &mut PluginHost,
    views: &mut HashMap<PaneRef, Box<dyn View>>,
    pending_init: &mut HashMap<PaneRef, Value>,
    theme: &Theme,
    queue: &mut RequestQueue,
    focused: bool,
) {
    let Some(owner) = host.owner_index(pane) else {
        placeholder(ui, theme, "This window is not available.");
        return;
    };
    if !host.entries[owner].active {
        placeholder(
            ui,
            theme,
            &format!(
                "\"{}\" is disabled in this workspace.",
                host.entries[owner].manifest.name
            ),
        );
        return;
    }
    if !views.contains_key(pane) {
        let init = pending_init.remove(pane).unwrap_or(Value::Null);
        let entry = &mut host.entries[owner];
        let mut cx = PluginCx::new(&entry.manifest.id, &entry.settings, theme, queue);
        match entry.plugin.create_view(pane, &init, &mut cx) {
            Some(view) => {
                views.insert(pane.clone(), view);
            }
            None => {
                placeholder(
                    ui,
                    theme,
                    "The plugin did not provide a view for this window.",
                );
                return;
            }
        }
    }
    let entry = &host.entries[owner];
    if let Some(view) = views.get_mut(pane) {
        let mut cx = ViewCx {
            plugin_id: &entry.manifest.id,
            pane,
            settings: &entry.settings,
            theme,
            queue,
            focused,
        };
        if pane.is_tool() && view.padded() {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(crate::TOOL_PADDING, 0))
                .show(ui, |ui| view.ui(ui, &mut cx));
        } else {
            view.ui(ui, &mut cx);
        }
    }
}

fn placeholder(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(RichText::new(text).color(theme.tokens.text_weak));
    });
}

fn start_page(ui: &mut Ui, viewer: &mut StudioViewer<'_>) {
    let t = &viewer.theme.tokens;
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(36, 28))
        .show(ui, |ui| {
            ui.label(
                RichText::new(viewer.app_name)
                    .size(30.0)
                    .color(t.text)
                    .strong(),
            );
            ui.label(
                RichText::new(format!("Workspace: {}", viewer.profile_name))
                    .size(15.0)
                    .color(t.accent),
            );
            ui.add_space(18.0);
            ui.label(RichText::new("Tool windows").size(14.0).color(t.text));
            ui.add_space(4.0);
            let mut tools: Vec<(String, String)> = viewer
                .host
                .entries
                .iter()
                .filter(|e| e.active)
                .flat_map(|e| e.manifest.contributes.tool_windows.iter())
                .filter(|d| d.view_menu != crate::ViewMenuPlacement::Hidden)
                .map(|d| (d.title.clone(), d.id.to_string()))
                .collect();
            tools.sort();
            if tools.is_empty() {
                ui.label(
                    RichText::new("No plugins are enabled. Use Tools > Plugins to enable some.")
                        .color(t.text_weak),
                );
            }
            for (title, id) in tools {
                if ui
                    .add(
                        egui::Label::new(RichText::new(&title).color(t.link))
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    push_command(viewer.queue, cmd::SHOW_TOOL, json!({ "id": id }));
                }
            }
            ui.add_space(18.0);
            ui.label(RichText::new("Tips").size(14.0).color(t.text));
            ui.add_space(4.0);
            for tip in [
                "Drag a tab onto the dock guides to split, stack or float it.",
                "Click the pin on a tool window to auto-hide it on the window edge.",
                "Right-click a tab for Float, Dock, Auto Hide and Close commands.",
                "Window > Workspaces switches between workspace profiles.",
            ] {
                ui.label(RichText::new(format!("•  {tip}")).color(t.text_weak));
            }
        });
}

impl TabViewer for StudioViewer<'_> {
    type Tab = PaneRef;

    fn id(&mut self, tab: &mut PaneRef) -> Id {
        Id::new(("openstudio.pane", &*tab))
    }

    fn title(&mut self, tab: &mut PaneRef) -> WidgetText {
        let title = pane_title(self.host, self.views, tab);
        match pane_icon(self.host, tab) {
            Some(icon) => format!("{icon}  {title}").into(),
            None => title.into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut PaneRef) {
        if *tab == PaneRef::DocumentWell {
            start_page(ui, self);
            return;
        }
        let focused = self.focused.as_ref() == Some(tab);
        render_pane(
            ui,
            tab,
            self.host,
            self.views,
            self.pending_init,
            self.theme,
            self.queue,
            focused,
        );
    }

    fn context_menu(&mut self, ui: &mut Ui, tab: &mut PaneRef, path: NodePath) {
        let pane = tab.clone();
        let mut item = |ui: &mut Ui, label: &str, command: &str, args: Value| {
            if ui.button(label).clicked() {
                push_command(self.queue, command, args);
                ui.close();
            }
        };
        match &pane {
            PaneRef::Tool { .. } => {
                if path.surface.is_main() {
                    item(ui, "Auto Hide", cmd::AUTO_HIDE, pane_args(&pane));
                } else {
                    item(ui, "Dock", cmd::DOCK, pane_args(&pane));
                }
                item(ui, "Hide", cmd::HIDE, pane_args(&pane));
            }
            PaneRef::Document { .. } => {
                item(
                    ui,
                    "Close All But This",
                    cmd::CLOSE_ALL_DOCUMENTS,
                    json!({ "except": pane }),
                );
                item(
                    ui,
                    "Close All Documents",
                    cmd::CLOSE_ALL_DOCUMENTS,
                    Value::Null,
                );
                if !path.surface.is_main() {
                    item(ui, "Dock", cmd::DOCK, pane_args(&pane));
                }
            }
            PaneRef::DocumentWell => {}
        }
    }

    fn on_tab_button(&mut self, tab: &mut PaneRef, response: &egui::Response) {
        if response.double_clicked() && *tab != PaneRef::DocumentWell {
            push_command(
                self.queue,
                cmd::FLOAT,
                json!({ "pane": tab, "toggle": true }),
            );
        }
    }

    fn on_close(&mut self, tab: &mut PaneRef) -> OnCloseResponse {
        push_command(self.queue, cmd::CLOSE, pane_args(tab));
        OnCloseResponse::Ignore
    }

    fn is_closeable(&self, tab: &PaneRef) -> bool {
        tab.is_document()
    }

    fn allowed_in_windows(&self, tab: &mut PaneRef) -> bool {
        *self.dragged.borrow_mut() = Some(tab.clone());
        match tab {
            PaneRef::Tool { id, .. } => self.host.tool_window(id).is_none_or(|d| d.can_float),
            PaneRef::Document { .. } => true,
            PaneRef::DocumentWell => false,
        }
    }

    fn tab_style_override(&self, tab: &PaneRef, global_style: &TabStyle) -> Option<TabStyle> {
        tab.is_tool()
            .then(|| self.theme.tool_tab_style(global_style))
    }

    fn scroll_bars(&self, tab: &PaneRef) -> [bool; 2] {
        match tab {
            PaneRef::DocumentWell => [false, true],
            _ => self
                .views
                .get(tab)
                .map(|view| view.scroll_bars())
                .unwrap_or([false, false]),
        }
    }
}
