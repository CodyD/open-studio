//! Built-in commands, menus and key bindings of the studio.

use serde_json::{Value, json};

use super::project::ProjectAction;
use super::{KeyEntry, Studio};
use crate::dock::PaneLocation;
use crate::plugin::ViewCx;
use crate::{
    CommandDescriptor, CommandId, CommandState, DefaultDock, Handled, KeyChord, MenuDescriptor,
    MenuItem, MenuModel, NotifyLevel, PaneRef, ProfileId, ThemeId, ToolWindowId, ViewMenuPlacement,
    order,
};

/// Ids of the built-in commands.
pub mod cmd {
    /// Start a blank project (asks to save changes first).
    pub const NEW_PROJECT: &str = "openstudio.file.newProject";
    /// Open a project. Args: `{ "path"?: file }` (default: show a file dialog).
    pub const OPEN_PROJECT: &str = "openstudio.file.openProject";
    /// Open a recent project. Args: `{ "path": file }`.
    pub const OPEN_RECENT_PROJECT: &str = "openstudio.file.openRecentProject";
    /// Save the project (asks for a file the first time).
    pub const SAVE_PROJECT: &str = "openstudio.file.saveProject";
    /// Save the project to a new file.
    pub const SAVE_PROJECT_AS: &str = "openstudio.file.saveProjectAs";
    /// Exit the application.
    pub const EXIT: &str = "openstudio.file.exit";
    /// Undo the newest action. Args: `{ "steps"?: n }` (default 1).
    pub const UNDO: &str = "openstudio.edit.undo";
    /// Redo the most recently undone action. Args: `{ "steps"?: n }` (default 1).
    pub const REDO: &str = "openstudio.edit.redo";
    /// Open the History dialog (every action that can be undone or redone).
    pub const HISTORY: &str = "openstudio.edit.history";
    /// Forget every undo and redo step.
    pub const CLEAR_HISTORY: &str = "openstudio.edit.clearHistory";
    /// Show a tool window. Args: `{ "id": tool id, "instance"?: n, "toggle"?: bool }`.
    pub const SHOW_TOOL: &str = "openstudio.view.tool";
    /// Open a new instance of a multi-instance tool window. Args: `{ "id": tool id }`.
    pub const NEW_TOOL_INSTANCE: &str = "openstudio.view.newInstance";
    /// Toggle the toolbar.
    pub const TOGGLE_TOOLBAR: &str = "openstudio.view.toolbar";
    /// Toggle the status bar.
    pub const TOGGLE_STATUS_BAR: &str = "openstudio.view.statusBar";
    /// Zoom in.
    pub const ZOOM_IN: &str = "openstudio.view.zoomIn";
    /// Zoom out.
    pub const ZOOM_OUT: &str = "openstudio.view.zoomOut";
    /// Reset zoom.
    pub const ZOOM_RESET: &str = "openstudio.view.zoomReset";
    /// Float a window. Args: `{ "pane"?: pane }` (default: focused window).
    pub const FLOAT: &str = "openstudio.window.float";
    /// Dock a floating window. Args: `{ "pane"?: pane }`.
    pub const DOCK: &str = "openstudio.window.dock";
    /// Toggle auto-hide (unpin / pin). Args: `{ "pane"?: pane }`.
    pub const AUTO_HIDE: &str = "openstudio.window.autoHide";
    /// Unpin every docked tool window.
    pub const AUTO_HIDE_ALL: &str = "openstudio.window.autoHideAll";
    /// Hide a tool window. Args: `{ "pane"?: pane }`.
    pub const HIDE: &str = "openstudio.window.hide";
    /// Close a document or hide a tool window. Args: `{ "pane"?: pane }`.
    pub const CLOSE: &str = "openstudio.window.close";
    /// Close every document. Args: `{ "except"?: pane }`.
    pub const CLOSE_ALL_DOCUMENTS: &str = "openstudio.window.closeAllDocuments";
    /// Focus a window. Args: `{ "pane": pane }`.
    pub const FOCUS: &str = "openstudio.window.focus";
    /// Restore the profile's original window layout.
    pub const RESET_LAYOUT: &str = "openstudio.window.resetLayout";
    /// Switch workspace profile. Args: `{ "id": profile id }`.
    pub const SWITCH_PROFILE: &str = "openstudio.profile.switch";
    /// Save the current workspace as a new profile.
    pub const SAVE_PROFILE_AS: &str = "openstudio.profile.saveAs";
    /// Open the profile manager.
    pub const MANAGE_PROFILES: &str = "openstudio.profile.manage";
    /// Reset a seeded profile. Args: `{ "id"?: profile id }`.
    pub const RESET_PROFILE: &str = "openstudio.profile.reset";
    /// Change theme. Args: `{ "id": theme id }`.
    pub const SET_THEME: &str = "openstudio.theme.set";
    /// Open Tools > Options. Args: `{ "plugin"?: plugin id }` opens that plugin's page.
    pub const OPTIONS: &str = "openstudio.tools.options";
    /// Open the plugin manager.
    pub const PLUGINS: &str = "openstudio.tools.plugins";
    /// Open Tools > Options > AI Permissions.
    pub const AI_PERMISSIONS: &str = "openstudio.tools.aiPermissions";
    /// Open Tools > Options > Accessibility.
    pub const ACCESSIBILITY: &str = "openstudio.tools.accessibility";
    /// Switch the High Contrast Dark theme on or off for every workspace.
    pub const TOGGLE_HIGH_CONTRAST: &str = "openstudio.tools.toggleHighContrast";
    /// Open the notification log.
    pub const NOTIFICATIONS: &str = "openstudio.view.notifications";
    /// About box.
    pub const ABOUT: &str = "openstudio.help.about";
}

pub(crate) fn descriptors() -> Vec<CommandDescriptor> {
    vec![
        CommandDescriptor::new(cmd::NEW_PROJECT, "New Project")
            .category("File")
            .key("Ctrl+N"),
        CommandDescriptor::new(cmd::OPEN_PROJECT, "Open Project...")
            .category("File")
            .key("Ctrl+O"),
        CommandDescriptor::new(cmd::OPEN_RECENT_PROJECT, "Open Recent Project").category("File"),
        CommandDescriptor::new(cmd::SAVE_PROJECT, "Save Project")
            .category("File")
            .key("Ctrl+S"),
        CommandDescriptor::new(cmd::SAVE_PROJECT_AS, "Save Project As...")
            .category("File")
            .key("Ctrl+Shift+S"),
        CommandDescriptor::new(cmd::EXIT, "Exit").category("File"),
        CommandDescriptor::new(cmd::UNDO, "Undo")
            .category("Edit")
            .key("Ctrl+Z"),
        CommandDescriptor::new(cmd::REDO, "Redo")
            .category("Edit")
            .key("Ctrl+Y"),
        CommandDescriptor::new(cmd::HISTORY, "History...")
            .category("Edit")
            .key("Ctrl+Alt+Z"),
        CommandDescriptor::new(cmd::CLEAR_HISTORY, "Clear History").category("Edit"),
        CommandDescriptor::new(cmd::SHOW_TOOL, "Show Tool Window").category("View"),
        CommandDescriptor::new(cmd::NEW_TOOL_INSTANCE, "New Window").category("View"),
        CommandDescriptor::new(cmd::TOGGLE_TOOLBAR, "Toolbar").category("View"),
        CommandDescriptor::new(cmd::TOGGLE_STATUS_BAR, "Status Bar").category("View"),
        CommandDescriptor::new(cmd::ZOOM_IN, "Zoom In").category("View"),
        CommandDescriptor::new(cmd::ZOOM_OUT, "Zoom Out").category("View"),
        CommandDescriptor::new(cmd::ZOOM_RESET, "Reset Zoom").category("View"),
        CommandDescriptor::new(cmd::NOTIFICATIONS, "Notifications").category("View"),
        CommandDescriptor::new(cmd::FLOAT, "Float").category("Window"),
        CommandDescriptor::new(cmd::DOCK, "Dock").category("Window"),
        CommandDescriptor::new(cmd::AUTO_HIDE, "Auto Hide").category("Window"),
        CommandDescriptor::new(cmd::AUTO_HIDE_ALL, "Auto Hide All").category("Window"),
        CommandDescriptor::new(cmd::HIDE, "Hide")
            .category("Window")
            .key("Shift+Escape"),
        CommandDescriptor::new(cmd::CLOSE, "Close")
            .category("Window")
            .key("Ctrl+F4"),
        CommandDescriptor::new(cmd::CLOSE_ALL_DOCUMENTS, "Close All Documents").category("Window"),
        CommandDescriptor::new(cmd::FOCUS, "Activate Window").category("Window"),
        CommandDescriptor::new(cmd::RESET_LAYOUT, "Reset Window Layout").category("Window"),
        CommandDescriptor::new(cmd::SWITCH_PROFILE, "Switch Workspace").category("Window"),
        CommandDescriptor::new(cmd::SAVE_PROFILE_AS, "Save Workspace As...").category("Window"),
        CommandDescriptor::new(cmd::MANAGE_PROFILES, "Manage Workspaces...").category("Window"),
        CommandDescriptor::new(cmd::RESET_PROFILE, "Reset Workspace").category("Window"),
        CommandDescriptor::new(cmd::SET_THEME, "Theme").category("Tools"),
        CommandDescriptor::new(cmd::OPTIONS, "Options...").category("Tools"),
        CommandDescriptor::new(cmd::PLUGINS, "Plugins...")
            .category("Tools")
            .key("Ctrl+Shift+X"),
        CommandDescriptor::new(cmd::AI_PERMISSIONS, "AI Permissions...").category("Tools"),
        CommandDescriptor::new(cmd::ACCESSIBILITY, "Accessibility...").category("Tools"),
        CommandDescriptor::new(cmd::TOGGLE_HIGH_CONTRAST, "High Contrast")
            .category("Tools")
            .key("Ctrl+Alt+H"),
        CommandDescriptor::new(cmd::ABOUT, "About").category("Help"),
    ]
}

fn menus() -> Vec<MenuDescriptor> {
    vec![
        MenuDescriptor::top("File", "File", order::FILE),
        MenuDescriptor::top("Edit", "Edit", order::EDIT),
        MenuDescriptor::top("View", "View", order::VIEW),
        MenuDescriptor::submenu("View/Other Windows", "Other Windows", "2_other", 0),
        MenuDescriptor::submenu("View/Zoom", "Zoom", "8_zoom", 0),
        MenuDescriptor::top("Tools", "Tools", order::TOOLS),
        MenuDescriptor::submenu("Tools/Theme", "Theme", "1_theme", 0),
        MenuDescriptor::top("Window", "Window", order::WINDOW),
        MenuDescriptor::submenu("Window/Workspaces", "Workspaces", "3_profiles", 0),
        MenuDescriptor::top("Help", "Help", order::HELP),
    ]
}

fn static_items() -> Vec<MenuItem> {
    vec![
        MenuItem::new("File", cmd::NEW_PROJECT).at("1_project", 0),
        MenuItem::new("File", cmd::OPEN_PROJECT).at("1_project", 1),
        MenuItem::new("File", cmd::SAVE_PROJECT).at("1_project", 2),
        MenuItem::new("File", cmd::SAVE_PROJECT_AS)
            .label("Save Project &As...")
            .at("1_project", 3),
        MenuItem::new("File", cmd::EXIT)
            .label("E&xit")
            .at("9_exit", 0),
        MenuItem::new("Edit", cmd::HISTORY)
            .label("&History...")
            .at("1_undo", 2),
        MenuItem::new("Edit", cmd::CLEAR_HISTORY).at("1_undo", 3),
        MenuItem::new("View", cmd::TOGGLE_TOOLBAR).at("7_bars", 0),
        MenuItem::new("View", cmd::TOGGLE_STATUS_BAR).at("7_bars", 1),
        MenuItem::new("View", cmd::NOTIFICATIONS).at("7_bars", 2),
        MenuItem::new("View/Zoom", cmd::ZOOM_IN).at("1", 0),
        MenuItem::new("View/Zoom", cmd::ZOOM_OUT).at("1", 1),
        MenuItem::new("View/Zoom", cmd::ZOOM_RESET).at("1", 2),
        MenuItem::new("Tools", cmd::PLUGINS).at("8_ext", 0),
        MenuItem::new("Tools", cmd::AI_PERMISSIONS).at("8_ext", 1),
        MenuItem::new("Tools", cmd::ACCESSIBILITY).at("9_options", 1),
        MenuItem::new("Tools", cmd::TOGGLE_HIGH_CONTRAST).at("9_options", 2),
        MenuItem::new("Tools", cmd::OPTIONS).at("9_options", 0),
        MenuItem::new("Window", cmd::FLOAT).at("1_window", 0),
        MenuItem::new("Window", cmd::DOCK).at("1_window", 1),
        MenuItem::new("Window", cmd::AUTO_HIDE).at("1_window", 2),
        MenuItem::new("Window", cmd::HIDE).at("1_window", 3),
        MenuItem::new("Window", cmd::AUTO_HIDE_ALL).at("2_layout", 0),
        MenuItem::new("Window", cmd::CLOSE_ALL_DOCUMENTS).at("2_layout", 1),
        MenuItem::new("Window", cmd::RESET_LAYOUT).at("2_layout", 2),
        MenuItem::new("Window/Workspaces", cmd::SAVE_PROFILE_AS).at("8_manage", 0),
        MenuItem::new("Window/Workspaces", cmd::MANAGE_PROFILES).at("8_manage", 1),
        MenuItem::new("Window/Workspaces", cmd::RESET_PROFILE).at("8_manage", 2),
        MenuItem::new("Help", cmd::ABOUT).at("9_about", 0),
    ]
}

fn pane_arg(args: &Value, key: &str) -> Option<PaneRef> {
    args.get(key)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

/// Arguments addressing a pane.
pub(crate) fn pane_args(pane: &PaneRef) -> Value {
    json!({ "pane": pane })
}

impl Studio {
    pub(crate) fn rebuild_menu(&mut self) {
        let mut descriptors = menus();
        let mut items = static_items();
        for entry in self.host.entries.iter().filter(|e| e.active) {
            descriptors.extend(entry.manifest.contributes.menus.iter().cloned());
            items.extend(entry.manifest.contributes.menu_items.iter().cloned());
        }

        for entry in self.host.entries.iter().filter(|e| e.active) {
            for tool in &entry.manifest.contributes.tool_windows {
                let path = match tool.view_menu {
                    ViewMenuPlacement::Main => "View",
                    ViewMenuPlacement::OtherWindows => "View/Other Windows",
                    ViewMenuPlacement::Hidden => continue,
                };
                items.push(
                    MenuItem::new(path, cmd::SHOW_TOOL)
                        .at("1_tools", 0)
                        .label(&tool.title)
                        .args(json!({ "id": tool.id, "toggle": true })),
                );
            }
        }
        // Undo / Redo name the action they apply to.
        let undo = self.history.next_undo().map(|e| e.label.replace('&', "&&"));
        let redo = self.history.next_redo().map(|e| e.label.replace('&', "&&"));
        items.push(
            MenuItem::new("Edit", cmd::UNDO)
                .label(&undo.map_or_else(|| "&Undo".to_owned(), |l| format!("&Undo {l}")))
                .at("1_undo", 0),
        );
        items.push(
            MenuItem::new("Edit", cmd::REDO)
                .label(&redo.map_or_else(|| "&Redo".to_owned(), |l| format!("&Redo {l}")))
                .at("1_undo", 1),
        );
        for theme in &self.themes {
            items.push(
                MenuItem::new("Tools/Theme", cmd::SET_THEME)
                    .label(&theme.name)
                    .args(json!({ "id": theme.id })),
            );
        }
        if self.profile.project.is_some() && !self.profile.recent_projects.is_empty() {
            descriptors.push(MenuDescriptor::submenu(
                "File/Recent Projects",
                "Recent Projects",
                "1_project",
                10,
            ));
            for (index, path) in self.profile.recent_projects.iter().enumerate() {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                items.push(
                    MenuItem::new("File/Recent Projects", cmd::OPEN_RECENT_PROJECT)
                        .at("1_list", index as i32)
                        .label(&format!("{} {name}", index + 1))
                        .args(json!({ "path": path })),
                );
            }
        }
        for (index, profile) in self.store.list().iter().enumerate() {
            items.push(
                MenuItem::new("Window/Workspaces", cmd::SWITCH_PROFILE)
                    .at("1_list", index as i32)
                    .label(&profile.name)
                    .args(json!({ "id": profile.id })),
            );
        }
        let mut items: Vec<MenuItem> = items
            .into_iter()
            .map(|mut item| {
                if item.label.is_none() {
                    item.label = Some(self.command_title(&item.command));
                }
                item
            })
            .collect();
        items.sort_by(|a, b| a.label.cmp(&b.label));
        self.menu = MenuModel::build(&descriptors, &items);
    }

    pub(crate) fn rebuild_keymap(&mut self) {
        let mut bindings: Vec<(KeyChord, CommandId, Value)> = Vec::new();
        for descriptor in descriptors() {
            if let Some(key) = descriptor.default_key {
                bindings.push((key, descriptor.id, Value::Null));
            }
        }
        // Second redo binding (Visual Studio and most editors accept both).
        bindings.push((
            KeyChord::new("Ctrl+Shift+Z"),
            CommandId::new(cmd::REDO),
            Value::Null,
        ));
        for entry in self.host.entries.iter().filter(|e| e.active) {
            let c = &entry.manifest.contributes;
            for command in &c.commands {
                if let Some(key) = &command.default_key {
                    bindings.push((key.clone(), command.id.clone(), Value::Null));
                }
            }
            for binding in &c.keybindings {
                bindings.push((
                    binding.chord.clone(),
                    binding.command.clone(),
                    binding.args.clone(),
                ));
            }
            for tool in &c.tool_windows {
                if let Some(key) = &tool.shortcut {
                    bindings.push((
                        key.clone(),
                        CommandId::new(cmd::SHOW_TOOL),
                        json!({ "id": tool.id }),
                    ));
                }
            }
        }
        self.keymap = bindings
            .into_iter()
            .filter_map(|(chord, command, args)| {
                let parsed = chord.parse().ok()?;
                let key = egui::Key::from_name(&parsed.key)?;
                let modifiers = egui::Modifiers {
                    alt: parsed.alt,
                    ctrl: false,
                    shift: parsed.shift,
                    mac_cmd: false,
                    command: parsed.ctrl || parsed.cmd,
                };
                Some(KeyEntry {
                    shortcut: egui::KeyboardShortcut::new(modifiers, key),
                    command,
                    args,
                })
            })
            .collect();
        self.keymap.sort_by_key(|entry| {
            std::cmp::Reverse(
                entry.shortcut.modifiers.shift as u8
                    + entry.shortcut.modifiers.alt as u8
                    + entry.shortcut.modifiers.command as u8,
            )
        });
    }

    pub(crate) fn shortcut_text(
        &self,
        ctx: &egui::Context,
        command: &CommandId,
        args: &Value,
    ) -> Option<String> {
        self.keymap
            .iter()
            .find(|entry| {
                &entry.command == command
                    && (entry.args == *args || entry.args.is_null() && args.get("toggle").is_none())
            })
            .or_else(|| {
                self.keymap.iter().find(|entry| {
                    &entry.command == command
                        && entry.args.get("id").is_some()
                        && entry.args.get("id") == args.get("id")
                })
            })
            .map(|entry| ctx.format_shortcut(&entry.shortcut))
    }

    pub(crate) fn command_title(&self, command: &CommandId) -> String {
        if let Some(descriptor) = self.host.command(command) {
            return descriptor.title.clone();
        }
        descriptors()
            .into_iter()
            .find(|d| &d.id == command)
            .map(|d| d.title)
            .unwrap_or_else(|| command.to_string())
    }

    pub(crate) fn command_icon(&self, command: &CommandId) -> Option<String> {
        self.host.command(command).and_then(|d| d.icon.clone())
    }

    fn target(&self, args: &Value) -> Option<PaneRef> {
        pane_arg(args, "pane").or_else(|| self.command_target())
    }

    /// Enabled / checked / visible state of a command (as the menus show it).
    pub fn command_state(&self, command: &CommandId, args: &Value) -> CommandState {
        if command.is_in_namespace(crate::BUILTIN_PREFIX) {
            return self.builtin_state(command, args);
        }
        if let Some(pane) = self.command_target()
            && let Some(view) = self.views.get(&pane)
            && let Some(state) = view.command_state(command, args)
        {
            return state;
        }
        match self.host.command_owner_index(command) {
            Some(index) if self.host.entries[index].active => {
                self.host.entries[index].plugin.command_state(command, args)
            }
            _ => CommandState::HIDDEN,
        }
    }

    fn builtin_state(&self, command: &CommandId, args: &Value) -> CommandState {
        let target = self.target(args);
        let location = target.as_ref().map(|pane| self.dock.location(pane));
        match command.as_str() {
            cmd::NEW_PROJECT
            | cmd::OPEN_PROJECT
            | cmd::OPEN_RECENT_PROJECT
            | cmd::SAVE_PROJECT
            | cmd::SAVE_PROJECT_AS
                if self.profile.project.is_none() =>
            {
                CommandState::HIDDEN
            }
            cmd::SHOW_TOOL => {
                let id: Option<ToolWindowId> = args
                    .get("id")
                    .and_then(|v| serde_json::from_value(v.clone()).ok());
                let visible = id.is_some_and(|id| {
                    self.dock
                        .visible_panes()
                        .iter()
                        .any(|pane| pane.tool_id() == Some(&id))
                });
                CommandState::checked(visible)
            }
            cmd::UNDO => enabled(self.can_undo()),
            cmd::REDO => enabled(self.can_redo()),
            cmd::CLEAR_HISTORY => enabled(!self.history.is_empty()),
            cmd::TOGGLE_TOOLBAR => CommandState::checked(self.profile.studio.show_toolbar),
            cmd::TOGGLE_STATUS_BAR => CommandState::checked(self.profile.studio.show_status_bar),
            cmd::FLOAT => enabled(
                target.as_ref().is_some_and(|p| *p != PaneRef::DocumentWell)
                    && matches!(
                        location,
                        Some(PaneLocation::Docked {
                            floating: false,
                            ..
                        })
                    ),
            ),
            cmd::DOCK => enabled(matches!(
                location,
                Some(PaneLocation::Docked { floating: true, .. })
            )),
            cmd::AUTO_HIDE => {
                let is_tool = target.as_ref().is_some_and(PaneRef::is_tool);
                match location {
                    Some(PaneLocation::AutoHidden { .. }) => CommandState::checked(true),
                    Some(PaneLocation::Docked {
                        floating: false, ..
                    }) if is_tool => CommandState::checked(false),
                    _ => CommandState {
                        enabled: false,
                        checked: Some(false),
                        visible: true,
                    },
                }
            }
            cmd::HIDE => enabled(
                target.as_ref().is_some_and(PaneRef::is_tool)
                    && matches!(
                        location,
                        Some(PaneLocation::Docked { .. } | PaneLocation::AutoHidden { .. })
                    ),
            ),
            cmd::CLOSE => enabled(target.as_ref().is_some_and(|p| *p != PaneRef::DocumentWell)),
            cmd::CLOSE_ALL_DOCUMENTS => {
                enabled(self.dock.visible_panes().iter().any(PaneRef::is_document))
            }
            cmd::AUTO_HIDE_ALL => enabled(self.dock.visible_panes().iter().any(|pane| {
                pane.is_tool()
                    && matches!(
                        self.dock.location(pane),
                        PaneLocation::Docked {
                            floating: false,
                            ..
                        }
                    )
            })),
            cmd::SWITCH_PROFILE => {
                let id = args.get("id").and_then(Value::as_str);
                CommandState::checked(id == Some(self.profile.id.as_str()))
            }
            cmd::RESET_PROFILE => enabled(self.seeds.contains_key(&self.profile.id)),
            cmd::SET_THEME => {
                let id = args.get("id").and_then(Value::as_str);
                CommandState::checked(id == Some(self.theme.id.as_str()))
            }
            cmd::TOGGLE_HIGH_CONTRAST => CommandState::checked(self.theme.high_contrast),
            _ => CommandState::ENABLED,
        }
    }

    /// Routes a command: focused view first, then the studio, then the owning plugin.
    pub(crate) fn execute_command(
        &mut self,
        ctx: &egui::Context,
        command: &CommandId,
        args: &Value,
    ) {
        if let Some(pane) = self.command_target()
            && let Some(owner) = self.host.owner_index(&pane)
            && self.host.entries[owner].active
            && let Some(view) = self.views.get_mut(&pane)
        {
            let entry = &self.host.entries[owner];
            let mut cx = ViewCx {
                plugin_id: &entry.manifest.id,
                pane: &pane,
                settings: &entry.settings,
                theme: &self.theme,
                queue: &mut self.queue,
                focused: true,
            };
            if view.on_command(command, args, &mut cx).is_handled() {
                return;
            }
        }
        if command.is_in_namespace(crate::BUILTIN_PREFIX) {
            self.execute_builtin(ctx, command, args);
            return;
        }
        match self.host.command_owner_index(command) {
            Some(index) if self.host.entries[index].active => {
                let entry = &mut self.host.entries[index];
                let mut cx = crate::plugin::PluginCx::new(
                    &entry.manifest.id,
                    &entry.settings,
                    &self.theme,
                    &mut self.queue,
                );
                if entry.plugin.execute(command, args, &mut cx) == Handled::No {
                    self.notify(
                        NotifyLevel::Warning,
                        format!("Command `{command}` is not available here"),
                    );
                }
            }
            Some(_) => self.notify(
                NotifyLevel::Warning,
                format!("Command `{command}` belongs to a disabled plugin"),
            ),
            None => self.notify(NotifyLevel::Error, format!("Unknown command `{command}`")),
        }
    }

    fn execute_builtin(&mut self, ctx: &egui::Context, command: &CommandId, args: &Value) {
        let target = self.target(args);
        match command.as_str() {
            cmd::EXIT => self.guard_project(ctx, ProjectAction::Exit),
            cmd::NEW_PROJECT => self.guard_project(ctx, ProjectAction::New),
            cmd::OPEN_PROJECT | cmd::OPEN_RECENT_PROJECT => {
                let path = args
                    .get("path")
                    .and_then(Value::as_str)
                    .map(std::path::PathBuf::from);
                self.guard_project(ctx, ProjectAction::Open(path));
            }
            cmd::SAVE_PROJECT => {
                self.save_project_command(false);
            }
            cmd::SAVE_PROJECT_AS => {
                self.save_project_command(true);
            }
            cmd::UNDO | cmd::REDO => {
                let steps = args.get("steps").and_then(Value::as_u64).unwrap_or(1) as usize;
                let (done, can) = if command.as_str() == cmd::UNDO {
                    (self.undo_steps(steps), self.history.next_undo().is_some())
                } else {
                    (self.redo_steps(steps), self.history.next_redo().is_some())
                };
                if done == 0 && !can {
                    let what = if command.as_str() == cmd::UNDO {
                        "undo"
                    } else {
                        "redo"
                    };
                    self.notify(NotifyLevel::Info, format!("Nothing to {what}"));
                }
            }
            cmd::HISTORY => self.dialogs.history = true,
            cmd::CLEAR_HISTORY => {
                self.clear_history();
                self.notify(NotifyLevel::Info, "History cleared");
            }
            cmd::SHOW_TOOL => {
                let Some(id) = args
                    .get("id")
                    .and_then(|v| serde_json::from_value::<ToolWindowId>(v.clone()).ok())
                else {
                    return;
                };
                let instance = args
                    .get("instance")
                    .and_then(Value::as_u64)
                    .map(|n| crate::InstanceId(n as u32));
                let toggle = args.get("toggle").and_then(Value::as_bool).unwrap_or(false);
                let visible: Vec<PaneRef> = self
                    .dock
                    .visible_panes()
                    .into_iter()
                    .filter(|pane| pane.tool_id() == Some(&id))
                    .collect();
                if toggle && !visible.is_empty() {
                    for pane in visible {
                        self.close_pane(&pane);
                    }
                } else {
                    self.show_tool(&id, instance);
                }
            }
            cmd::NEW_TOOL_INSTANCE => {
                if let Some(id) = args
                    .get("id")
                    .and_then(|v| serde_json::from_value::<ToolWindowId>(v.clone()).ok())
                {
                    self.new_tool_instance(&id);
                }
            }
            cmd::TOGGLE_TOOLBAR => {
                self.profile.studio.show_toolbar = !self.profile.studio.show_toolbar;
            }
            cmd::TOGGLE_STATUS_BAR => {
                self.profile.studio.show_status_bar = !self.profile.studio.show_status_bar;
            }
            cmd::ZOOM_IN | cmd::ZOOM_OUT | cmd::ZOOM_RESET => {
                let zoom = match command.as_str() {
                    cmd::ZOOM_IN => (self.profile.studio.zoom + 0.1).min(3.0),
                    cmd::ZOOM_OUT => (self.profile.studio.zoom - 0.1).max(0.5),
                    _ => 1.0,
                };
                self.profile.studio.zoom = zoom;
                self.zoom_dirty = true;
            }
            cmd::NOTIFICATIONS => self.dialogs.notifications = true,
            cmd::FLOAT => {
                if let Some(pane) = target {
                    self.close_flyout();
                    let toggle = args.get("toggle").and_then(Value::as_bool).unwrap_or(false);
                    let floating = matches!(
                        self.dock.location(&pane),
                        PaneLocation::Docked { floating: true, .. }
                    );
                    if toggle && floating {
                        let (dock, size) = self.default_dock(&pane);
                        self.dock.dock(&pane, dock, size);
                    } else if !self.dock.float(&pane) {
                        self.notify(NotifyLevel::Info, "Only docked windows can be floated");
                    }
                }
            }
            cmd::DOCK => {
                if let Some(pane) = target {
                    let (dock, size) = self.default_dock(&pane);
                    self.dock.dock(&pane, dock, size);
                }
            }
            cmd::AUTO_HIDE => {
                if let Some(pane) = target {
                    match self.dock.location(&pane) {
                        PaneLocation::AutoHidden { .. } => {
                            self.dock.pin(&pane);
                            self.close_flyout();
                        }
                        PaneLocation::Docked {
                            floating: false, ..
                        } if pane.is_tool() => {
                            let whole = self.profile.studio.auto_hide_whole_group;
                            self.dock.auto_hide(&pane, whole);
                            self.close_flyout();
                        }
                        _ => self.notify(
                            NotifyLevel::Info,
                            "Only tool windows docked in the main window can be auto-hidden",
                        ),
                    }
                }
            }
            cmd::AUTO_HIDE_ALL => {
                let panes: Vec<PaneRef> = self
                    .dock
                    .visible_panes()
                    .into_iter()
                    .filter(|pane| {
                        pane.is_tool()
                            && matches!(
                                self.dock.location(pane),
                                PaneLocation::Docked {
                                    floating: false,
                                    ..
                                }
                            )
                    })
                    .collect();
                for pane in panes {
                    if self.dock.find(&pane).is_some() {
                        self.dock.auto_hide(&pane, true);
                    }
                }
                self.close_flyout();
            }
            cmd::HIDE => {
                if let Some(pane) = target.filter(PaneRef::is_tool) {
                    self.close_pane(&pane);
                }
            }
            cmd::CLOSE => {
                if let Some(pane) = target {
                    self.close_pane(&pane);
                }
            }
            cmd::CLOSE_ALL_DOCUMENTS => {
                let except = pane_arg(args, "except");
                let documents: Vec<PaneRef> = self
                    .dock
                    .visible_panes()
                    .into_iter()
                    .filter(|pane| pane.is_document() && Some(pane) != except.as_ref())
                    .collect();
                for pane in documents {
                    self.close_pane(&pane);
                }
            }
            cmd::FOCUS => {
                if let Some(pane) = pane_arg(args, "pane") {
                    match self.dock.location(&pane) {
                        PaneLocation::AutoHidden { .. } => self.open_flyout(pane, false),
                        _ => {
                            self.dock.focus(&pane);
                        }
                    }
                }
            }
            cmd::RESET_LAYOUT => {
                let layout = self
                    .seeds
                    .get(&self.profile.id)
                    .map(|seed| seed.layout.clone())
                    .filter(|layout| !layout.is_empty())
                    .unwrap_or_else(|| self.default_layout(&self.profile));
                let mut profile = self.captured_profile();
                profile.layout = layout;
                self.activate_profile(profile);
                self.notify(NotifyLevel::Info, "Window layout reset");
            }
            cmd::SWITCH_PROFILE => {
                if let Some(id) = args.get("id").and_then(Value::as_str) {
                    self.switch_profile(&ProfileId::new(id));
                }
            }
            cmd::SAVE_PROFILE_AS => {
                self.dialogs.save_as = Some(format!("{} (copy)", self.profile.name));
            }
            cmd::MANAGE_PROFILES => {
                self.dialogs.profiles = true;
                self.dialogs.selected_profile = Some(self.profile.id.clone());
            }
            cmd::RESET_PROFILE => {
                let id = args
                    .get("id")
                    .and_then(Value::as_str)
                    .map(ProfileId::new)
                    .unwrap_or_else(|| self.profile.id.clone());
                self.reset_profile(&id);
            }
            cmd::SET_THEME => {
                if let Some(id) = args.get("id").and_then(Value::as_str) {
                    self.set_theme(&ThemeId::new(id));
                }
            }
            cmd::OPTIONS => {
                self.dialogs.options = true;
                if let Some(plugin) = args.get("plugin").and_then(Value::as_str) {
                    self.dialogs.options_page =
                        crate::dialogs::OptionsPage::Plugin(crate::PluginId::new(plugin));
                }
            }
            cmd::ACCESSIBILITY => {
                self.dialogs.options = true;
                self.dialogs.options_page = crate::dialogs::OptionsPage::Accessibility;
            }
            cmd::TOGGLE_HIGH_CONTRAST => {
                let mut a = self.accessibility().clone();
                let hc = self.theme.high_contrast;
                a.theme = if hc {
                    None
                } else {
                    Some(crate::ThemeId::new(crate::theme::HIGH_CONTRAST_DARK))
                };
                self.set_accessibility(a);
                self.notify(
                    NotifyLevel::Info,
                    if hc {
                        "High contrast off"
                    } else {
                        "High contrast on"
                    },
                );
            }
            cmd::AI_PERMISSIONS => {
                self.dialogs.options = true;
                self.dialogs.options_page = crate::dialogs::OptionsPage::AiPermissions;
            }
            cmd::PLUGINS => self.dialogs.plugins = true,
            cmd::ABOUT => self.dialogs.about = true,
            _ => self.notify(NotifyLevel::Error, format!("Unknown command `{command}`")),
        }
    }

    pub(crate) fn reset_profile(&mut self, id: &ProfileId) {
        let Some(seed) = self.seeds.get(id).cloned() else {
            self.notify(
                NotifyLevel::Warning,
                "Only built-in workspaces can be reset",
            );
            return;
        };
        let _ = self.store.save(&seed);
        if *id == self.profile.id {
            self.views.clear();
            self.pending_init.clear();
            self.activate_profile(seed);
        }
        self.menu_dirty = true;
        self.notify(NotifyLevel::Info, "Workspace reset to its defaults");
    }

    pub(crate) fn default_dock(&self, pane: &PaneRef) -> (DefaultDock, f32) {
        pane.tool_id()
            .and_then(|id| self.host.tool_window(id))
            .map(|d| (d.default_dock, d.default_size))
            .unwrap_or((DefaultDock::Document, 0.5))
    }
}

fn enabled(enabled: bool) -> CommandState {
    if enabled {
        CommandState::ENABLED
    } else {
        CommandState::DISABLED
    }
}
