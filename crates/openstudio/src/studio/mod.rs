//! The studio shell: menu bar, toolbar, status bar, dock, auto-hide strips and dialogs.

pub(crate) mod accessibility;
pub(crate) mod ai;
pub(crate) mod builtin;
pub(crate) mod history;
pub(crate) mod project;
pub(crate) mod viewer;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use egui::{Rect, ViewportCommand};
use egui_dock::{AllowedSplits, DockArea};
use serde_json::Value;

use crate::chrome;
use crate::dialogs::{self, Dialogs};
use crate::dock::{DockEngine, ShowOutcome};
use crate::host::PluginHost;
use crate::persist::{ProfileStore, Storage};
use crate::plugin::{Plugin, PluginCx, RequestQueue, View, ViewCx};
use crate::theme::{self, Theme};
use crate::{
    CommandId, CoreError, DefaultDock, DocumentTypeId, HostRequest, InstanceId, LayoutSnapshot,
    MenuModel, NotifyLevel, PaneRef, PluginId, Profile, ProfileId, QueuedRequest, StatusItemId,
    ThemeId, ToolWindowId,
};

pub use ai::{ApprovalDecision, WORKSPACE_TOOL};
pub use builtin::cmd;
use viewer::StudioViewer;

/// Errors from [`StudioBuilder::build`].
#[derive(Debug, thiserror::Error)]
pub enum StudioError {
    /// A plugin manifest or the plugin set is invalid.
    #[error(transparent)]
    Plugin(#[from] CoreError),
}

/// Configures and creates a [`Studio`].
pub struct StudioBuilder {
    app_name: String,
    plugins: Vec<Box<dyn Plugin>>,
    profiles: Vec<Profile>,
    default_profile: Option<ProfileId>,
    themes: Vec<Theme>,
    storage: Storage,
    system_fonts: bool,
    window_title: bool,
}

impl StudioBuilder {
    /// Registers a plugin.
    pub fn plugin(mut self, plugin: impl Plugin) -> Self {
        self.plugins.push(Box::new(plugin));
        self
    }

    /// Registers a boxed plugin.
    pub fn boxed_plugin(mut self, plugin: Box<dyn Plugin>) -> Self {
        self.plugins.push(plugin);
        self
    }

    /// Adds a seed profile. Seed profiles are written to storage the first time and can be
    /// reset to their seeded state later.
    pub fn profile(mut self, profile: Profile) -> Self {
        self.profiles.push(profile);
        self
    }

    /// The profile used on first start (when no profile was active before).
    pub fn default_profile(mut self, id: impl Into<ProfileId>) -> Self {
        self.default_profile = Some(id.into());
        self
    }

    /// Adds or replaces a theme.
    pub fn theme(mut self, theme: Theme) -> Self {
        self.themes.push(theme);
        self
    }

    /// Where profiles are stored (default: in memory).
    pub fn storage(mut self, storage: Storage) -> Self {
        self.storage = storage;
        self
    }

    /// Load Segoe UI / Cascadia Mono from the system (default: on).
    pub fn system_fonts(mut self, enabled: bool) -> Self {
        self.system_fonts = enabled;
        self
    }

    /// Keep the native window title in sync with the active profile (default: on).
    pub fn window_title(mut self, enabled: bool) -> Self {
        self.window_title = enabled;
        self
    }

    /// Creates the studio and activates the initial profile.
    pub fn build(self) -> Result<Studio, StudioError> {
        let mut host = PluginHost::default();
        for plugin in self.plugins {
            host.register(plugin)?;
        }
        host.validate_dependencies()?;

        let mut themes = theme::builtin_themes();
        for custom in self.themes {
            match themes.iter_mut().find(|t| t.id == custom.id) {
                Some(existing) => *existing = custom,
                None => themes.push(custom),
            }
        }

        let mut store = ProfileStore::open(&self.storage);
        let mut seeds: BTreeMap<ProfileId, Profile> = BTreeMap::new();
        let mut seed_order = Vec::new();
        for mut profile in self.profiles {
            profile.sanitize();
            seed_order.push(profile.id.clone());
            seeds.insert(profile.id.clone(), profile);
        }
        if seeds.is_empty() && store.is_empty() {
            let all: Vec<PluginId> = host.manifests().map(|m| m.id.clone()).collect();
            let profile = Profile::new("default", "Default").enable(all);
            seed_order.push(profile.id.clone());
            seeds.insert(profile.id.clone(), profile);
        }
        for id in &seed_order {
            if !store.contains(id) {
                let _ = store.save(&seeds[id]);
            }
        }
        let initial = store
            .last_profile()
            .filter(|id| store.contains(id))
            .cloned()
            .or_else(|| self.default_profile.filter(|id| store.contains(id)))
            .or_else(|| seed_order.first().cloned())
            .or_else(|| store.list().first().map(|p| p.id.clone()))
            .expect("at least one profile exists");
        let profile = store
            .get(&initial)
            .cloned()
            .unwrap_or_else(|| Profile::new(initial.clone(), initial.as_str()));

        let theme = themes[0].clone();
        let problems = store.take_problems();
        let mut studio = Studio {
            app_name: self.app_name,
            host,
            dock: DockEngine::default(),
            views: HashMap::new(),
            pending_init: HashMap::new(),
            themes,
            theme,
            store,
            seeds,
            profile: Profile::new("", ""),
            queue: RequestQueue::default(),
            menu: MenuModel::default(),
            menu_dirty: true,
            keymap: Vec::new(),
            status: BTreeMap::new(),
            message: None,
            log: Vec::new(),
            flyout: Flyout::default(),
            dialogs: Dialogs::default(),
            style_dirty: true,
            fonts_installed: false,
            system_fonts: self.system_fonts,
            window_title: self.window_title,
            title_dirty: true,
            zoom_dirty: true,
            last_persisted: None,
            last_persist_check: 0.0,
            dock_rect: Rect::NOTHING,
            exit_requested: false,
            strip_rects: Vec::new(),
            mru: Vec::new(),
            approvals: VecDeque::new(),
            host_ai_responses: Vec::new(),
            project: None,
            last_title: String::new(),
            history: crate::History::default(),
        };
        studio.activate_profile(profile);
        for problem in problems {
            studio.notify(NotifyLevel::Warning, problem);
        }
        Ok(studio)
    }
}

pub(crate) struct KeyEntry {
    pub shortcut: egui::KeyboardShortcut,
    pub command: CommandId,
    pub args: Value,
}

#[derive(Clone, Debug)]
pub(crate) struct StatusText {
    pub text: String,
    pub tooltip: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Message {
    pub level: NotifyLevel,
    pub text: String,
    pub shown_at: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Flyout {
    pub open: Option<PaneRef>,
    pub by_hover: bool,
    pub opened_at: f64,
    pub hover: Option<(PaneRef, f64)>,
    pub away_since: Option<f64>,
    pub rect: Option<Rect>,
}

/// A Visual Studio-style tooling studio.
///
/// Create one with [`Studio::builder`], then call [`Studio::show`] every frame with the
/// root `Ui` of your egui application.
pub struct Studio {
    pub(crate) app_name: String,
    pub(crate) host: PluginHost,
    pub(crate) dock: DockEngine,
    pub(crate) views: HashMap<PaneRef, Box<dyn View>>,
    pub(crate) pending_init: HashMap<PaneRef, Value>,
    pub(crate) themes: Vec<Theme>,
    pub(crate) theme: Theme,
    pub(crate) store: ProfileStore,
    pub(crate) seeds: BTreeMap<ProfileId, Profile>,
    pub(crate) profile: Profile,
    pub(crate) queue: RequestQueue,
    pub(crate) menu: MenuModel,
    pub(crate) menu_dirty: bool,
    pub(crate) keymap: Vec<KeyEntry>,
    pub(crate) status: BTreeMap<StatusItemId, StatusText>,
    pub(crate) message: Option<Message>,
    pub(crate) log: Vec<Message>,
    pub(crate) flyout: Flyout,
    pub(crate) dialogs: Dialogs,
    pub(crate) style_dirty: bool,
    pub(crate) fonts_installed: bool,
    pub(crate) system_fonts: bool,
    pub(crate) window_title: bool,
    pub(crate) title_dirty: bool,
    pub(crate) zoom_dirty: bool,
    pub(crate) last_persisted: Option<Profile>,
    pub(crate) last_persist_check: f64,
    pub(crate) dock_rect: Rect,
    pub(crate) exit_requested: bool,
    pub(crate) strip_rects: Vec<(PaneRef, Rect)>,
    pub(crate) mru: Vec<PaneRef>,
    pub(crate) approvals: VecDeque<ai::Approval>,
    pub(crate) host_ai_responses: Vec<crate::AiToolResponse>,
    /// The open project file.
    pub(crate) project: Option<std::path::PathBuf>,
    pub(crate) last_title: String,
    /// Undo / redo history of the workspace (or of the open project).
    pub(crate) history: crate::History,
}

impl Studio {
    /// Starts configuring a studio.
    pub fn builder(app_name: impl Into<String>) -> StudioBuilder {
        StudioBuilder {
            app_name: app_name.into(),
            plugins: Vec::new(),
            profiles: Vec::new(),
            default_profile: None,
            themes: Vec::new(),
            storage: Storage::Memory,
            system_fonts: true,
            window_title: true,
        }
    }

    /// Draws the whole studio into `ui` (normally the root `Ui` of the window).
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.prepare_frame(&ctx);
        self.handle_shortcuts(&ctx);

        chrome::menu_bar::show(self, ui);
        if self.profile.studio.show_toolbar {
            chrome::toolbar::show(self, ui);
        }
        if self.profile.studio.show_status_bar {
            chrome::status_bar::show(self, ui);
        }
        chrome::autohide::strips(self, ui);
        self.show_dock(ui);
        self.track_focus();
        self.tick_plugins(&ctx);
        chrome::autohide::flyout(self, &ctx);
        dialogs::show(self, &ctx);
        self.paint_focus_ring(&ctx);

        self.process_requests(&ctx);
        self.dock.ensure_document_well();
        self.autosave(&ctx);
    }

    fn show_dock(&mut self, ui: &mut egui::Ui) {
        let fill = self.theme.tokens.ide_bg;
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(fill))
            .show(ui, |ui| {
                self.dock_rect = ui.max_rect();
                let style = self.theme.dock_style(ui.style());
                let focused = if self.flyout.open.is_some() {
                    None
                } else {
                    self.dock.focused_pane()
                };
                let mut viewer = StudioViewer {
                    host: &mut self.host,
                    views: &mut self.views,
                    pending_init: &mut self.pending_init,
                    theme: &self.theme,
                    queue: &mut self.queue,
                    focused,
                    app_name: &self.app_name,
                    profile_name: &self.profile.name,
                    dragged: Default::default(),
                };
                DockArea::new(&mut self.dock.state)
                    .id(egui::Id::new("openstudio.dock"))
                    .style(style)
                    .show_add_buttons(false)
                    .show_close_buttons(true)
                    .show_leaf_close_all_buttons(false)
                    .show_leaf_collapse_buttons(false)
                    .hidable_tab_bars(false)
                    .draggable_tabs(true)
                    .tab_context_menus(true)
                    .allowed_splits(AllowedSplits::All)
                    .show_inside(ui, &mut viewer);
                let dragged = viewer.dragged.into_inner();
                chrome::dock_guides::show(ui, self.dock_rect, dragged, &mut self.dock, &self.theme);
                chrome::tab_buttons::show(ui, &self.dock, &self.host, &self.theme, &mut self.queue);
            });
    }

    fn tick_plugins(&mut self, ctx: &egui::Context) {
        for entry in self.host.entries.iter_mut().filter(|e| e.active) {
            let mut cx = PluginCx::new(
                &entry.manifest.id,
                &entry.settings,
                &self.theme,
                &mut self.queue,
            );
            entry.plugin.tick(ctx, &mut cx);
        }
    }

    fn prepare_frame(&mut self, ctx: &egui::Context) {
        if self.system_fonts && !self.fonts_installed {
            theme::install_system_fonts(ctx);
        }
        self.fonts_installed = true;
        if self.style_dirty {
            self.theme.apply(ctx);
            self.apply_accessibility_style(ctx);
            self.style_dirty = false;
        }
        if self.zoom_dirty {
            ctx.set_zoom_factor(self.effective_zoom());
            self.zoom_dirty = false;
        }
        if self.window_title {
            // Re-checked every frame: the project's dirty marker changes without notice.
            let title = self.window_title_text();
            if self.title_dirty || title != self.last_title {
                ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
                self.last_title = title;
                self.title_dirty = false;
            }
        }
        if self.menu_dirty {
            self.rebuild_menu();
            self.rebuild_keymap();
            self.menu_dirty = false;
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let text_focused = ctx.text_edit_focused();
        let mut fired = Vec::new();
        ctx.input_mut(|input| {
            for entry in &self.keymap {
                let modifiers = entry.shortcut.modifiers;
                let plain =
                    !(modifiers.ctrl || modifiers.alt || modifiers.command || modifiers.mac_cmd);
                if text_focused && plain && !is_function_key(entry.shortcut.logical_key) {
                    continue;
                }
                // A focused text field undoes its own typing.
                if text_focused && matches!(entry.command.as_str(), cmd::UNDO | cmd::REDO) {
                    continue;
                }
                // ... and keeps its own select all, cut, copy and paste.
                if text_focused && is_text_edit_chord(&entry.shortcut) {
                    continue;
                }
                if input.consume_shortcut(&entry.shortcut) {
                    fired.push((entry.command.clone(), entry.args.clone()));
                }
            }
        });
        for (command, args) in fired {
            self.queue
                .push(None, HostRequest::ExecuteCommand { command, args });
        }
    }

    /// Processes queued requests (runs after the frame's UI so nothing is mutably borrowed).
    fn process_requests(&mut self, ctx: &egui::Context) {
        for _ in 0..32 {
            let mut batch = self.queue.drain();
            if batch.is_empty() {
                break;
            }
            // History pushed this frame records edits the user already made; it must land
            // before an Undo / Redo chosen in the same frame (a plugin that records once
            // the mouse is released pushes in the very frame the Undo menu item is clicked).
            batch.sort_by_key(|q| !history::is_history_request(&q.request));
            for request in batch {
                self.handle_request(request, ctx);
            }
        }
    }

    fn handle_request(&mut self, queued: QueuedRequest, ctx: &egui::Context) {
        match queued.request {
            HostRequest::ExecuteCommand { command, args } => {
                self.execute_command(ctx, &command, &args);
            }
            HostRequest::ShowToolWindow { id, instance } => self.show_tool(&id, instance),
            HostRequest::OpenDocument {
                doc_type,
                uri,
                init,
            } => self.open_document(&doc_type, uri, init),
            HostRequest::CloseView { pane } => self.close_pane(&pane),
            HostRequest::Publish { topic, payload } => self.publish(&topic, &payload),
            HostRequest::SetStatus { id, text, tooltip } => {
                if text.is_empty() {
                    self.status.remove(&id);
                } else {
                    self.status.insert(id, StatusText { text, tooltip });
                }
            }
            HostRequest::Notify { level, message } => self.notify(level, message),
            HostRequest::UpdateSettings { settings } => {
                if let Some(plugin) = queued.source {
                    self.set_plugin_settings(&plugin, settings);
                }
            }
            request @ (HostRequest::PushHistory { .. }
            | HostRequest::PopHistory
            | HostRequest::DequeueHistory
            | HostRequest::ClearHistory) => self.handle_history_request(queued.source, request),
            HostRequest::InvokeAiTools {
                request_id,
                calls,
                include_ambient,
            } => {
                let origin = ai::Origin {
                    plugin: queued.source,
                    pane: queued.pane,
                };
                self.handle_invoke_ai_tools(origin, request_id, calls, include_ambient);
            }
        }
    }

    /// Queues a command as if it was chosen from a menu.
    pub fn execute(&mut self, command: impl Into<CommandId>, args: Value) {
        self.queue.push(
            None,
            HostRequest::ExecuteCommand {
                command: command.into(),
                args,
            },
        );
    }

    /// Queues a request on behalf of the host application.
    pub fn request(&mut self, request: HostRequest) {
        self.queue.push(None, request);
    }

    /// Shows a message in the status bar and the notification log.
    pub fn notify(&mut self, level: NotifyLevel, text: impl Into<String>) {
        let message = Message {
            level,
            text: text.into(),
            shown_at: None,
        };
        self.log.push(message.clone());
        if self.log.len() > 200 {
            self.log.remove(0);
        }
        self.message = Some(message);
    }

    /// Whether the user chose File > Exit.
    pub fn exit_requested(&self) -> bool {
        self.exit_requested
    }

    /// The auto-hidden window currently slid out, if any.
    pub fn flyout_pane(&self) -> Option<&PaneRef> {
        self.flyout.open.as_ref()
    }

    /// The most recent status bar message.
    pub fn last_message(&self) -> Option<&str> {
        self.log.last().map(|m| m.text.as_str())
    }

    /// The active workspace profile (layout as of the last save).
    pub fn active_profile(&self) -> &Profile {
        &self.profile
    }

    /// All stored profiles sorted by name.
    pub fn profiles(&self) -> Vec<&Profile> {
        self.store.list()
    }

    /// The plugin host.
    pub fn host(&self) -> &PluginHost {
        &self.host
    }

    /// The dock layout.
    pub fn dock(&self) -> &DockEngine {
        &self.dock
    }

    /// The active theme.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Available themes.
    pub fn themes(&self) -> &[Theme] {
        &self.themes
    }

    /// Saves the active profile now. Call from `eframe::App::save` / on exit.
    pub fn save(&mut self) {
        let captured = self.captured_profile();
        if self.last_persisted.as_ref() != Some(&captured) {
            if let Err(error) = self.store.save(&captured) {
                self.notify(
                    NotifyLevel::Error,
                    format!("Could not save profile: {error}"),
                );
            }
            self.last_persisted = Some(captured);
        }
    }

    /// Saves and deactivates every plugin. Call once when the application closes.
    pub fn shutdown(&mut self) {
        self.save();
        self.views.clear();
        let theme = self.theme.clone();
        self.host.deactivate_all(&theme, &mut self.queue);
    }

    fn autosave(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if now - self.last_persist_check < 2.0 {
            return;
        }
        self.last_persist_check = now;
        // egui's zoom includes the accessibility scale (Ctrl +/- change it directly).
        let zoom = ctx.zoom_factor() / self.accessibility().scale();
        if (zoom - self.profile.studio.zoom).abs() > 1e-4 {
            self.profile.studio.zoom = zoom;
        }
        self.save();
    }

    /// The active profile with the live layout and view states.
    pub(crate) fn captured_profile(&self) -> Profile {
        let mut profile = self.profile.clone();
        profile.layout = self.dock.snapshot();
        profile.view_states = self.view_states();
        // With projects the history is saved in the project file instead.
        profile.history = if profile.project.is_none() {
            self.history.clone()
        } else {
            crate::History::default()
        };
        profile
    }

    /// Switches to another stored profile.
    pub fn switch_profile(&mut self, id: &ProfileId) {
        if *id == self.profile.id {
            return;
        }
        let captured = self.captured_profile();
        let _ = self.store.save(&captured);
        let Some(target) = self.store.get(id).cloned() else {
            self.notify(NotifyLevel::Error, format!("Profile `{id}` does not exist"));
            return;
        };
        self.activate_profile(target);
        // The open project (and its history) belonged to the previous workspace.
        self.project = None;
        if self.profile.project.is_some() {
            self.set_history(crate::History::default());
        }
        self.notify(
            NotifyLevel::Info,
            format!("Switched to workspace \"{}\"", self.profile.name),
        );
    }

    pub(crate) fn activate_profile(&mut self, mut profile: Profile) {
        self.deny_all_approvals();
        profile.sanitize();
        // Built-in workspaces take their project type from the application, so stored
        // profiles from older versions pick up new or changed file types.
        if let Some(seed) = self.seeds.get(&profile.id) {
            profile.project = seed.project.clone();
        }
        let override_theme = self
            .store
            .accessibility()
            .theme
            .clone()
            .filter(|id| self.themes.iter().any(|t| &t.id == id));
        let wanted = override_theme.unwrap_or_else(|| profile.theme.clone());
        let theme_index = self.themes.iter().position(|t| t.id == wanted).unwrap_or(0);
        self.theme = self.themes[theme_index].clone();
        self.style_dirty = true;

        let settings = profile.plugin_settings.clone();
        let report = self.host.apply_enabled(
            &profile.enabled_plugins,
            &|id| settings.get(id).cloned().unwrap_or(Value::Null),
            &self.theme,
            &mut self.queue,
        );
        for (plugin, error) in &report.failed {
            self.notify(
                NotifyLevel::Error,
                format!("Plugin `{plugin}` failed to start: {error}"),
            );
        }
        for plugin in &report.implied {
            profile.enabled_plugins.insert(plugin.clone());
        }

        let host = &self.host;
        self.views.retain(|pane, _| host.pane_available(pane));
        self.pending_init
            .retain(|pane, _| host.pane_available(pane));
        self.status
            .retain(|id, _| host.is_active(&PluginId::new(id.namespace())));

        let layout = if profile.layout.is_empty() {
            self.default_layout(&profile)
        } else {
            profile.layout.clone()
        };
        let host = &self.host;
        self.dock = DockEngine::from_snapshot(&layout).retained(|pane| match pane {
            PaneRef::DocumentWell => true,
            PaneRef::Tool { id, .. } => host.tool_window(id).is_some() && host.pane_available(pane),
            PaneRef::Document { doc_type, .. } => {
                host.document_type(doc_type).is_some() && host.pane_available(pane)
            }
        });
        for state in &profile.view_states {
            if !self.views.contains_key(&state.pane) {
                self.pending_init
                    .entry(state.pane.clone())
                    .or_insert_with(|| state.state.clone());
            }
        }

        let _ = self.store.set_last_profile(&profile.id);
        // A workspace without projects keeps its history in the profile; with projects the
        // history belongs to the open project and survives re-activation.
        let history = std::mem::take(&mut profile.history);
        let has_projects = profile.project.is_some();
        self.profile = profile;
        if !has_projects {
            self.set_history(history);
        }
        self.flyout = Flyout::default();
        self.menu_dirty = true;
        self.title_dirty = true;
        self.zoom_dirty = true;
        self.last_persisted = None;
    }

    /// The layout used when a profile has none: every enabled plugin's
    /// `open_by_default` tool windows at their default positions.
    pub(crate) fn default_layout(&self, profile: &Profile) -> LayoutSnapshot {
        let mut builder = LayoutSnapshot::builder();
        let mut groups: BTreeMap<u8, Vec<PaneRef>> = BTreeMap::new();
        let mut documents = Vec::new();
        let mut floating = Vec::new();
        for manifest in self.host.manifests() {
            if !profile.enabled_plugins.contains(&manifest.id) {
                continue;
            }
            for tool in &manifest.contributes.tool_windows {
                if !tool.open_by_default {
                    continue;
                }
                let pane = PaneRef::tool(tool.id.clone());
                match tool.default_dock {
                    DefaultDock::Left => groups.entry(0).or_default().push(pane),
                    DefaultDock::Right => groups.entry(1).or_default().push(pane),
                    DefaultDock::Top => groups.entry(2).or_default().push(pane),
                    DefaultDock::Bottom => groups.entry(3).or_default().push(pane),
                    DefaultDock::Document => documents.push(pane),
                    DefaultDock::Float => floating.push(pane),
                }
            }
        }
        builder = builder.documents(documents);
        for (slot, panes) in groups {
            let edge = [
                crate::DockEdge::Left,
                crate::DockEdge::Right,
                crate::DockEdge::Top,
                crate::DockEdge::Bottom,
            ][slot as usize];
            builder = builder.dock(edge, panes);
        }
        for (i, pane) in floating.into_iter().enumerate() {
            let offset = 30.0 * i as f32;
            builder = builder.float([200.0 + offset, 140.0 + offset, 420.0, 320.0], [pane]);
        }
        builder.build()
    }

    /// Re-applies the active profile's enabled plugins (after the plugin manager changed
    /// them) without touching the rest of the layout.
    pub(crate) fn reapply_plugins(&mut self) {
        let profile = self.captured_profile();
        self.activate_profile(profile);
    }

    pub(crate) fn set_theme(&mut self, id: &ThemeId) {
        if self.themes.iter().any(|t| &t.id == id) {
            self.profile.theme = id.clone();
            self.apply_effective_theme();
        }
    }

    /// Replaces a plugin's settings overrides in the active profile and notifies the plugin.
    pub fn set_plugin_settings(&mut self, plugin: &PluginId, settings: Value) {
        self.profile
            .plugin_settings
            .insert(plugin.clone(), settings.clone());
        let theme = self.theme.clone();
        self.host
            .set_settings(plugin, &settings, &theme, &mut self.queue);
    }

    pub(crate) fn tool_pane(&self, id: &ToolWindowId, instance: Option<InstanceId>) -> PaneRef {
        match instance {
            Some(instance) => PaneRef::Tool {
                id: id.clone(),
                instance,
            },
            None => self
                .dock
                .visible_panes()
                .into_iter()
                .find(|pane| pane.tool_id() == Some(id))
                .unwrap_or_else(|| PaneRef::tool(id.clone())),
        }
    }

    pub(crate) fn show_tool(&mut self, id: &ToolWindowId, instance: Option<InstanceId>) {
        let Some(descriptor) = self.host.tool_window(id).cloned() else {
            self.notify(NotifyLevel::Error, format!("Unknown tool window `{id}`"));
            return;
        };
        let pane = self.tool_pane(id, instance);
        if !self.host.pane_available(&pane) {
            self.notify(
                NotifyLevel::Warning,
                format!(
                    "`{}` belongs to a plugin that is not enabled",
                    descriptor.title
                ),
            );
            return;
        }
        match self
            .dock
            .show_tool(&pane, descriptor.default_dock, descriptor.default_size)
        {
            ShowOutcome::OpenFlyout => self.open_flyout(pane, false),
            ShowOutcome::Focused | ShowOutcome::Placed => self.close_flyout(),
        }
    }

    pub(crate) fn new_tool_instance(&mut self, id: &ToolWindowId) {
        let used: BTreeSet<u32> = self
            .dock
            .visible_panes()
            .into_iter()
            .chain(self.dock.hidden.iter().map(|h| h.pane.clone()))
            .filter_map(|pane| match pane {
                PaneRef::Tool { id: tool, instance } if &tool == id => Some(instance.0),
                _ => None,
            })
            .collect();
        let next = (0..).find(|n| !used.contains(n)).unwrap_or(0);
        self.show_tool(id, Some(InstanceId(next)));
    }

    pub(crate) fn open_document(&mut self, doc_type: &DocumentTypeId, uri: String, init: Value) {
        if self.host.document_type(doc_type).is_none() {
            self.notify(
                NotifyLevel::Error,
                format!("Unknown document type `{doc_type}`"),
            );
            return;
        }
        let pane = PaneRef::document(doc_type.clone(), uri);
        if !self.host.pane_available(&pane) {
            self.notify(
                NotifyLevel::Warning,
                "That document type belongs to a plugin that is not enabled",
            );
            return;
        }
        if !self.views.contains_key(&pane) && !init.is_null() {
            self.pending_init.insert(pane.clone(), init);
        }
        self.close_flyout();
        self.dock.open_document(&pane);
    }

    pub(crate) fn close_pane(&mut self, pane: &PaneRef) {
        match pane {
            PaneRef::Tool { instance, .. } => {
                if instance.0 > 0 {
                    self.dock.remove(pane);
                    self.views.remove(pane);
                } else {
                    self.dock.hide(pane);
                }
                if self.flyout.open.as_ref() == Some(pane) {
                    self.close_flyout();
                }
            }
            PaneRef::Document { .. } => {
                self.dock.remove(pane);
                self.views.remove(pane);
                self.pending_init.remove(pane);
            }
            PaneRef::DocumentWell => {}
        }
    }

    pub(crate) fn publish(&mut self, topic: &str, payload: &Value) {
        for entry in self.host.entries.iter_mut().filter(|e| e.active) {
            let mut cx = PluginCx::new(
                &entry.manifest.id,
                &entry.settings,
                &self.theme,
                &mut self.queue,
            );
            entry.plugin.on_event(topic, payload, &mut cx);
        }
        let panes: Vec<PaneRef> = self.views.keys().cloned().collect();
        for pane in panes {
            let Some(owner) = self.host.owner_index(&pane) else {
                continue;
            };
            let entry = &self.host.entries[owner];
            if let Some(view) = self.views.get_mut(&pane) {
                let mut cx = ViewCx {
                    plugin_id: &entry.manifest.id,
                    pane: &pane,
                    settings: &entry.settings,
                    theme: &self.theme,
                    queue: &mut self.queue,
                    focused: false,
                };
                view.on_event(topic, payload, &mut cx);
            }
        }
    }

    pub(crate) fn open_flyout(&mut self, pane: PaneRef, by_hover: bool) {
        if self.flyout.open.as_ref() != Some(&pane) {
            self.flyout = Flyout {
                open: Some(pane),
                by_hover,
                opened_at: f64::NAN,
                ..Default::default()
            };
        } else if !by_hover {
            self.flyout.by_hover = false;
        }
    }

    pub(crate) fn close_flyout(&mut self) {
        self.flyout = Flyout::default();
    }

    /// The pane commands are routed to: the open flyout, else the focused tab.
    pub(crate) fn command_target(&self) -> Option<PaneRef> {
        self.flyout
            .open
            .clone()
            .or_else(|| self.dock.focused_pane())
    }
}

/// Ctrl+A / X / C / V: a focused text field selects, cuts, copies and pastes its own text.
fn is_text_edit_chord(shortcut: &egui::KeyboardShortcut) -> bool {
    let m = shortcut.modifiers;
    (m.command || m.ctrl)
        && !m.alt
        && !m.shift
        && matches!(
            shortcut.logical_key,
            egui::Key::A | egui::Key::X | egui::Key::C | egui::Key::V
        )
}

fn is_function_key(key: egui::Key) -> bool {
    use egui::Key::*;
    matches!(
        key,
        F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12 | Escape
    )
}
