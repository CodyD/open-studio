# OpenStudio Plugin Development Guide

This guide shows how to build a plugin for an OpenStudio-based studio. A plugin adds tool
windows, documents, commands, menus, toolbar buttons, key bindings, status bar items,
settings and AI tools. Workspace profiles then turn plugins on and off and decide what AI
assistants may do with them.

> Every `rust` code block in this guide is compiled and run as a doctest of the `openstudio`
> crate (`cargo test -p openstudio --doc`), so the examples always match the API.

**Contents**

1. [Concepts](#1-concepts)
2. [Project setup](#2-project-setup)
3. [A complete minimal plugin](#3-a-complete-minimal-plugin)
4. [The manifest: declaring contributions](#4-the-manifest-declaring-contributions)
5. [Views: tool windows and documents](#5-views-tool-windows-and-documents)
6. [Talking to the studio: contexts and requests](#6-talking-to-the-studio-contexts-and-requests)
7. [Commands, menus, toolbar and key bindings](#7-commands-menus-toolbar-and-key-bindings)
8. [Settings](#8-settings)
9. [Events between plugins](#9-events-between-plugins)
10. [AI integration: tools and permissions](#10-ai-integration-tools-and-permissions)
11. [State: shared state, persistence and background work](#11-state-shared-state-persistence-and-background-work)
12. [Look and feel: theme tokens and widgets](#12-look-and-feel-theme-tokens-and-widgets)
13. [Registering the plugin in a host and in profiles](#13-registering-the-plugin-in-a-host-and-in-profiles)
14. [Testing plugins](#14-testing-plugins)
15. [Reference](#15-reference)
16. [Troubleshooting](#16-troubleshooting)

---

## 1. Concepts

| Concept | What it is |
|---|---|
| **Plugin** | A type implementing `Plugin`. The host registers it once at startup. It owns the plugin's long-lived state. |
| **Manifest** | Declarative data (`PluginManifest`) listing everything the plugin contributes. It contains no UI types. |
| **Pane** | Something that can sit in a dock tab, identified by `PaneRef`: a tool window instance (`Tool { id, instance }`), a document (`Document { doc_type, uri }`) or the studio's document well placeholder. |
| **View** | A type implementing `View` that draws one pane. The plugin creates it lazily the first time the pane is shown. |
| **Context** | `PluginCx` / `ViewCx` are passed to every callback. Through them you read settings and the theme, and send requests to the studio. |
| **Command** | A named action (`"sql.execute"`). Menu items, toolbar buttons and key bindings all execute commands. |
| **AI tool** | A function a plugin offers to AI assistants (read data or perform an action), classified as Read, Edit or Write and checked against the workspace AI permissions. |
| **Profile** | A workspace: enabled plugins, window layout, per-plugin settings, AI permissions, theme and saved view state. Switching profiles activates and deactivates plugins. |

### Lifecycle

```text
host builds Studio ──► Plugin::manifest()            (once, at registration)
profile enables it ─► Plugin::activate(cx)
pane becomes visible ► Plugin::create_view(pane, init, cx) ──► View::ui(ui, cx) every frame
command executed ───► View::on_command (focused view) ──► Plugin::execute
settings change ────► Plugin::settings_changed(settings, cx)
event published ────► Plugin::on_event / View::on_event
AI tool called ─────► (policy check) View::invoke_tool (most recent first) ──► Plugin::invoke_tool
profile disables it ► Plugin::deactivate(cx), views dropped (the plugin value itself is kept)
```

### Ground rules

- **Never mutate the studio directly.** Callbacks enqueue requests (`cx.open_document(..)`,
  `cx.execute(..)`, ...). The studio processes them after the frame, so nothing is borrowed
  twice.
- **Ids are namespaced.** Every contributed id must be `"<plugin-id>.<name>"`. The
  `openstudio.` namespace is reserved for built-ins.
- **Views are independent of where they are docked.** A view is not destroyed when it is
  moved, floated, auto-hidden, hidden (tool windows) or kept across a profile switch. It is
  destroyed when a document closes, when an extra tool window instance closes, or when its
  plugin is disabled.

---

## 2. Project setup

A plugin is an ordinary library crate. Depend on `openstudio` only. It re-exports `egui`,
`egui_extras` and `serde_json`, and those re-exports guarantee you build against the same
egui version as the studio.

```toml
[package]
name = "openstudio-plugin-notes"
version = "0.1.0"
edition = "2024"

[dependencies]
openstudio = { path = "../../crates/openstudio" }   # or a version from your registry
serde = { version = "1", features = ["derive"] }    # only if you deserialize typed settings/state
```

```rust
use openstudio::egui;                 // never add your own `egui` dependency
use openstudio::serde_json::{json, Value};
```

Naming conventions:

- Crate: `openstudio-plugin-<name>`.
- Plugin id: a short lowercase word without dots (`notes`, `sql`, `jira`).
- Contributed ids: `notes.pad`, `notes.clear`, `notes.note`, ...

---

## 3. A complete minimal plugin

This plugin adds a *Notepad* tool window, a *Notes* menu with a command bound to
`Ctrl+Shift+L`, and a setting. It also shows how a host registers it.

```rust
use openstudio::egui;
use openstudio::serde_json::{Value, json};
use openstudio::{
    CommandDescriptor, CommandId, DefaultDock, Handled, LayoutSnapshot, MenuDescriptor,
    MenuItem, PaneRef, Plugin, PluginCx, PluginManifest, Profile, SettingDescriptor, Studio,
    ToolWindowDescriptor, View, ViewCx, cmd, order,
};

pub const ID: &str = "notes";
pub const PAD: &str = "notes.pad";
const CLEAR: &str = "notes.clear";

#[derive(Default)]
pub struct NotesPlugin;

impl Plugin for NotesPlugin {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new(ID, "Notes", "0.1.0")
            .describe("A scratch pad that survives restarts.")
            .tool_window(
                ToolWindowDescriptor::new(PAD, "Notepad")
                    .icon("📝")
                    .dock(DefaultDock::Right)
                    .open_by_default(),
            )
            .command(CommandDescriptor::new(CLEAR, "Clear Notes").key("Ctrl+Shift+L"))
            .menu(MenuDescriptor::top("Notes", "Notes", order::PLUGIN))
            .menu_item(MenuItem::new("Notes", CLEAR))
            .menu_item(
                MenuItem::new("Notes", cmd::SHOW_TOOL)
                    .label("Notepad")
                    .args(json!({ "id": PAD })),
            )
            .setting(SettingDescriptor::int("font_size", "Font size", 13, Some(8), Some(32)))
    }

    fn create_view(
        &mut self,
        _pane: &PaneRef,
        init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        let text = init["text"].as_str().unwrap_or_default().to_owned();
        Some(Box::new(Pad { text }))
    }
}

struct Pad {
    text: String,
}

impl View for Pad {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        let size = cx.setting_i64("font_size").unwrap_or(13) as f32;
        ui.add_sized(
            ui.available_size(),
            egui::TextEdit::multiline(&mut self.text).font(egui::FontId::monospace(size)),
        );
    }

    fn on_command(&mut self, command: &CommandId, _args: &Value, _cx: &mut ViewCx<'_>) -> Handled {
        if command.as_str() == CLEAR {
            self.text.clear();
            return Handled::Yes;
        }
        Handled::No
    }

    fn save_state(&self) -> Option<Value> {
        Some(json!({ "text": self.text }))
    }

    fn scroll_bars(&self) -> [bool; 2] {
        [false, false]
    }
}

// Host side: register the plugin and a profile that enables it.
fn main() {
    let studio = Studio::builder("My Tool")
        .plugin(NotesPlugin)
        .profile(
            Profile::new("writing", "Writing")
                .enable([ID])
                .layout(LayoutSnapshot::builder().right([PaneRef::tool(PAD)]).build()),
        )
        .build()
        .expect("valid plugin set");
    assert!(studio.host().is_active(&ID.into()));
    // In an egui app call `studio.show(ui)` every frame.
}
```

Notes on this example:

- You don't add a *View > Notepad* entry. The studio lists every tool window in the View menu
  automatically. The entry in the *Notes* menu is optional.
- `Ctrl+Shift+L` runs `notes.clear`. Commands go to the **focused view** first, so the Pad
  handles it when it has focus. If no view handles it, `Plugin::execute` gets a turn. If that
  doesn't handle it either, the user sees "not available here".
- `save_state` makes the text survive restarts and profile switches. It comes back as `init`.

---

## 4. The manifest: declaring contributions

`manifest()` is called **once**, when the host registers the plugin. The studio validates
it: ids must be namespaced and unique, and setting keys must be unique. Registration fails
with a `CoreError` if they aren't.

```rust
use openstudio::serde_json::json;
use openstudio::{
    CommandDescriptor, DefaultDock, DocumentTypeDescriptor, KeyBinding, MenuDescriptor, MenuItem,
    PluginManifest, SettingDescriptor, StatusAlign, StatusItemDescriptor, ToolWindowDescriptor,
    ToolbarItem, ViewMenuPlacement, cmd, order,
};

fn manifest() -> PluginManifest {
    PluginManifest::new("db", "Database Tools", "1.2.0")
        .describe("Browse and query databases.")
        .author("Contoso")
        // .depends_on("auth")   // activated first, enabled automatically
        // Tool windows
        .tool_window(
            ToolWindowDescriptor::new("db.explorer", "Database Explorer")
                .icon("🗄")
                .dock(DefaultDock::Left)          // Left | Right | Top | Bottom | Document | Float
                .size(0.2)                        // fraction of the window
                .open_by_default()                // used when a profile has no layout yet
                .shortcut("Ctrl+Alt+D"),          // shows the window
        )
        .tool_window(
            ToolWindowDescriptor::new("db.console", "Console")
                .dock(DefaultDock::Bottom)
                .multi_instance()                 // several instances (see §5)
                .view_menu(ViewMenuPlacement::OtherWindows),
        )
        // Documents
        .document_type(DocumentTypeDescriptor::new("db.query", "Query").icon("📝"))
        // Commands
        .command(
            CommandDescriptor::new("db.run", "Run Query")
                .icon("▶")
                .category("Database")
                .key("F5")
                .describe("Runs the active query."),
        )
        .command(CommandDescriptor::new("db.newQuery", "New Query").key("Ctrl+N"))
        // Menus: declare top-level / sub menus, then place commands
        .menu(MenuDescriptor::top("Database", "Database", order::PLUGIN))
        .menu(MenuDescriptor::submenu("File/New", "New", "1_new", 0))
        .menu_item(MenuItem::new("File/New", "db.newQuery"))
        .menu_item(MenuItem::new("Database", "db.newQuery").at("1_edit", 0))
        .menu_item(MenuItem::new("Database", "db.run").at("2_run", 0))
        .menu_item(
            MenuItem::new("Database", cmd::NEW_TOOL_INSTANCE)
                .at("3_windows", 0)
                .label("New Console")
                .args(json!({ "id": "db.console" })),
        )
        // Toolbar
        .toolbar_item(ToolbarItem::new("db.newQuery").at("5_db", 0).with_label())
        .toolbar_item(ToolbarItem::new("db.run").at("5_db", 1))
        // Extra key bindings (in addition to command defaults)
        .keybinding(KeyBinding::new("Ctrl+Shift+N", "db.newQuery"))
        // Status bar
        .status_item(
            StatusItemDescriptor::new("db.connection")
                .align(StatusAlign::Left)
                .priority(10)
                .on_click(cmd::OPTIONS),
        )
        // Settings (rendered under Tools > Options)
        .setting(SettingDescriptor::text("server", "Server", "localhost"))
        .setting(SettingDescriptor::choice("dialect", "Dialect", &["postgres", "mssql"], "postgres"))
        .setting(SettingDescriptor::secret("password", "Password").describe("Stored in the profile file."))
}

assert!(manifest().validate().is_ok());
```

### Contribution reference

| Contribution | Builder | Notes |
|---|---|---|
| Tool window | `ToolWindowDescriptor::new(id, title)` | `.icon`, `.dock`, `.size`, `.multi_instance`, `.view_menu`, `.open_by_default`, `.shortcut`. Set the `can_float` field to `false` to forbid floating. |
| Document type | `DocumentTypeDescriptor::new(id, name)` | `.icon`; the `extensions` field is informational. |
| Command | `CommandDescriptor::new(id, title)` | `.icon`, `.category`, `.key`, `.describe`. |
| Menu / sub menu | `MenuDescriptor::top(path, label, order)` / `::submenu(path, label, group, order)` | Menus that items reference but nobody declares are created automatically. |
| Menu item | `MenuItem::new(menu_path, command)` | `.at(group, order)`, `.label`, `.args`. |
| Toolbar button | `ToolbarItem::new(command)` | `.at(group, order)`, `.with_label`, `.args`. |
| Key binding | `KeyBinding::new(chord, command)` | `.with_args`. |
| Status item | `StatusItemDescriptor::new(id)` | `.align`, `.priority` (higher is closer to the edge), `.on_click(command)`. You set the text at runtime. |
| Setting | `SettingDescriptor::{bool,int,float,text,multiline,secret,choice}` | `.describe`; see §8. |
| AI tool | `AiToolDescriptor::{read,edit,write}(id, title, description)` | `.parameters(json_schema)`, `.ambient()`; `.ai_tool(..)` / `.ai_tools([..])` on the manifest; see §10. |

### Menu placement rules

- Menu paths are `/`-separated: `"Database"`, `"File/New"`, `"View/Other Windows"`.
- Top-level menu order: `order::FILE` (100), `EDIT` (200), `VIEW` (300), `PLUGIN` (500,
  the default for plugin menus), `TOOLS` (800), `WINDOW` (900), `HELP` (1000). Use for example
  `order::PLUGIN + 10` to order several plugin menus.
- Inside a menu, entries sort by `(group, order, label)`. A separator goes between different
  groups. Use sortable group names like `"1_new"`, `"2_run"`, `"9_exit"`. The default group
  is `"5_default"`.
- Built-in menus you can add to: `File`, `Edit`, `View`, `View/Other Windows`, `View/Zoom`,
  `Tools`, `Tools/Theme`, `Window`, `Window/Workspaces`, `Help`. A menu with no visible
  commands is hidden.
- Items, toolbar buttons and key bindings of a plugin disappear when it is disabled.

---

## 5. Views: tool windows and documents

```rust
use openstudio::egui;
use openstudio::serde_json::{Value, json};
use openstudio::{CommandId, CommandState, Handled, View, ViewCx};

struct QueryView {
    title: String,
    text: String,
    saved: String,
}

impl View for QueryView {
    /// Tab title; `None` falls back to the tool window title / the document uri.
    fn title(&self) -> Option<String> {
        Some(self.title.clone())
    }

    /// Draw the contents. Called every frame while the tab is visible.
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        if cx.is_focused() {
            ui.label("I have keyboard focus");
        }
        ui.text_edit_multiline(&mut self.text);
    }

    /// Commands reach the focused view first.
    fn on_command(&mut self, command: &CommandId, _args: &Value, _cx: &mut ViewCx<'_>) -> Handled {
        (command.as_str() == "db.run").into()
    }

    /// Enable / check / hide commands while this view is focused (`None` = ask the plugin).
    fn command_state(&self, command: &CommandId, _args: &Value) -> Option<CommandState> {
        (command.as_str() == "db.run").then_some(if self.text.is_empty() {
            CommandState::DISABLED
        } else {
            CommandState::ENABLED
        })
    }

    /// Adds `*` to the tab title.
    fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    /// Persisted with the profile, handed back to `create_view` as `init`.
    fn save_state(&self) -> Option<Value> {
        Some(json!({ "text": self.text, "saved": self.saved }))
    }

    /// The studio wraps views in scroll areas unless you opt out (grids, editors).
    fn scroll_bars(&self) -> [bool; 2] {
        [false, false]
    }
}
```

Tool windows get `TOOL_PADDING` (8 points) of padding on the left and right, so text never
touches the window edge; don't add your own outer margin. A view drawn edge to edge (a
canvas, a terminal, a full-width list) opts out with `fn padded(&self) -> bool { false }`.
Documents are not padded.

For a toolbar above the rest of a view, use `openstudio::widgets::tool_strip` (it wraps
onto more rows when the pane is narrow) and draw the rest inside
`openstudio::widgets::fill_rest`. Don't use `egui::CentralPanel` inside a view: it replaces
the pane's clip with its own rect, so when a row of widgets is wider than the pane the view
paints over the neighbouring docks.

### Creating views

`Plugin::create_view(pane, init, cx)` is called the first time a pane is rendered. Match on
the pane:

```rust
use openstudio::serde_json::Value;
use openstudio::{PaneRef, PluginCx, View};

fn create_view(pane: &PaneRef, init: &Value, _cx: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
    match pane {
        PaneRef::Tool { id, instance } if id.as_str() == "db.console" => {
            let _n = instance.0; // 0 = first instance, 1.. = extra instances
            None // Some(Box::new(ConsoleView::new()))
        }
        PaneRef::Document { doc_type, uri } if doc_type.as_str() == "db.query" => {
            let _text = init["text"].as_str().unwrap_or("SELECT 1");
            let _ = uri; // uri identifies the document, e.g. "Query1.sql"
            None // Some(Box::new(QueryView { .. }))
        }
        _ => None, // the studio shows a placeholder
    }
}
```

`init` is one of:

1. the `init` value passed to `cx.open_document(doc_type, uri, init)`,
2. the value your view returned from `save_state` in an earlier session or before a profile
   switch, or
3. `Value::Null`.

### Documents

- Open with `cx.open_document("db.query", "Query1.sql", json!({ ... }))`.
- `(doc_type, uri)` is the identity. Opening the same uri again **focuses** the existing tab.
- The tab's close button closes the document and drops the view. If `is_dirty()` is true the
  title shows `*`. Implement saving yourself, for example with a toolbar button or command.

### Tool windows

- Show with `cx.show_tool("db.explorer")`. If it was closed, it reopens where it was. If it's
  auto-hidden, it slides out.
- Closing (× or *Hide*) hides the window and **keeps the view** for instance `0`.
- Multi-instance windows: run `cmd::NEW_TOOL_INSTANCE` with `{ "id": .. }` to get the next
  free instance, or `cx.show_tool_instance(id, n)` for a specific one. Closing an instance
  `> 0` destroys its view.
- Users can dock, tab, split, float, auto-hide (pin) and hide every tool window. Your view
  doesn't need to do anything to support this.

---

## 6. Talking to the studio: contexts and requests

Both contexts expose the same request API:

| Method | Effect |
|---|---|
| `cx.execute(command, args)` | Runs a command (yours, another plugin's or a built-in). |
| `cx.open_document(doc_type, uri, init)` | Opens or focuses a document (any plugin's type). |
| `cx.show_tool(id)` / `cx.show_tool_instance(id, n)` | Shows a tool window. |
| `cx.close(pane)` | Closes a document or hides a tool window. `ViewCx::close_self()` closes the calling view. |
| `cx.publish(topic, payload)` | Broadcasts an event (§9). |
| `cx.set_status(id, text)` | Sets one of your status bar items; `""` hides it. |
| `cx.notify(level, message)` | Shows a message in the status bar and the notification log. |
| `cx.update_settings(value)` | Replaces your settings in the active profile (§8). |
| `cx.invoke_ai_tools(calls, include_ambient)` | Calls AI tools of any plugin under the workspace AI policy; the answer arrives in `on_ai_tool_response` (§10). |
| `cx.request(HostRequest::..)` | The raw protocol, e.g. `SetStatus` with a tooltip. |

Read-only helpers: `plugin_id()`, `settings_value()`, `settings::<T>()`, `setting(key)`,
`setting_str/bool/i64/f64(key)`, `theme()`, `tokens()`. `ViewCx` also has `pane()` and
`is_focused()`.

```rust
use openstudio::egui;
use openstudio::serde_json::json;
use openstudio::{HostRequest, NotifyLevel, View, ViewCx, cmd};

struct Toolbox;

impl View for Toolbox {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        if ui.button("Open query").clicked() {
            cx.open_document("db.query", "Query1.sql", json!({ "text": "SELECT 1" }));
        }
        if ui.button("Show explorer").clicked() {
            cx.show_tool("db.explorer");
        }
        if ui.button("Switch theme").clicked() {
            cx.execute(cmd::SET_THEME, json!({ "id": "vs-light" }));
        }
        if ui.button("Connected").clicked() {
            cx.request(HostRequest::SetStatus {
                id: "db.connection".into(),
                text: "🟢 localhost".into(),
                tooltip: Some("Connected as sa".into()),
            });
            cx.notify(NotifyLevel::Success, "Connected");
        }
        if ui.button("Close me").clicked() {
            cx.close_self();
        }
    }
}
```

The studio processes requests **after** the current frame, in order. Requests your callbacks
enqueue while it does so (for example from `on_event`) are processed in the same pass.

---

## 7. Commands, menus, toolbar and key bindings

### Routing

When a command runs (menu, toolbar, key binding, `cx.execute`, `Studio::execute`):

1. The **focused view** gets `View::on_command`. If an auto-hidden window is slid out, that
   view counts as focused. `Handled::Yes` stops routing here.
2. Built-in `openstudio.*` commands are handled by the studio.
3. The **owning plugin** gets `Plugin::execute`. If it returns `Handled::No`, the user sees
   *"Command … is not available here"*.

Because of this order, the same command can act on "whatever is focused" and still have a
plugin-level fallback:

```rust
use openstudio::serde_json::Value;
use openstudio::{CommandId, CommandState, Handled, NotifyLevel, Plugin, PluginCx, PluginManifest, PaneRef, View};

struct Db;

impl Plugin for Db {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("db", "Db", "1.0.0")
    }

    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        None
    }

    fn execute(&mut self, command: &CommandId, args: &Value, cx: &mut PluginCx<'_>) -> Handled {
        match command.as_str() {
            "db.newQuery" => {
                cx.open_document("db.query", "Query1.sql", Value::Null);
                Handled::Yes
            }
            "db.run" => {
                // Only reached when no focused query view handled it.
                cx.notify(NotifyLevel::Info, "Open a query first.");
                Handled::Yes
            }
            "db.drop" => {
                let table = args["table"].as_str().unwrap_or("?");
                cx.notify(NotifyLevel::Warning, format!("Dropping {table}"));
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    /// Queried when a menu is opened or the toolbar is drawn.
    fn command_state(&self, command: &CommandId, _args: &Value) -> CommandState {
        match command.as_str() {
            "db.drop" => CommandState::DISABLED,
            _ => CommandState::ENABLED, // also: CommandState::checked(bool), CommandState::HIDDEN
        }
    }
}
```

### Arguments

Commands take a JSON `args` value. Menu items, toolbar items and key bindings carry fixed
args (`.args(json!(..))`); `cx.execute` passes any value. The same command can therefore
appear several times with different args, like the built-in `SHOW_TOOL`.

### Key chords

`"Ctrl+Shift+N"`, `"Alt+F1"`, `"F5"`, `"Ctrl+Plus"`, `"Ctrl+-"`, `"Shift+Escape"`.

- Modifiers: `Ctrl`, `Shift`, `Alt`, `Cmd`. `Ctrl` means ⌘ on macOS.
- Keys use egui names: `A`–`Z`, `0`–`9`, `F1`–`F35`, `Enter`, `Escape`, `Delete`, `Tab`,
  `Space`, arrows, `PageUp`, `Plus`, `Minus`, ...
- Shortcuts without Ctrl/Alt/Cmd are ignored while a text box has focus, except F-keys and
  Escape.
- When chords overlap, the binding with more modifiers wins.

### Built-in commands you can call

All are in `openstudio::cmd`. The ones marked *pane* take an optional `{ "pane": PaneRef }`
and default to the focused window.

| Command | Args | Effect |
|---|---|---|
| `SHOW_TOOL` | `{ id, instance?, toggle? }` | Show (or toggle) a tool window. |
| `NEW_TOOL_INSTANCE` | `{ id }` | Open the next instance of a multi-instance window. |
| `FLOAT` / `DOCK` / `AUTO_HIDE` / `HIDE` / `CLOSE` / `FOCUS` | *pane* | Window operations. |
| `AUTO_HIDE_ALL`, `CLOSE_ALL_DOCUMENTS { except? }`, `RESET_LAYOUT` | | Layout operations. |
| `SWITCH_PROFILE { id }`, `SAVE_PROFILE_AS`, `MANAGE_PROFILES`, `RESET_PROFILE { id? }` | | Workspaces. |
| `SET_THEME { id }` | `"vs2022-dark"`, `"vs-dark"`, `"vs-light"`, `"vs-blue"` | Theme. |
| `OPTIONS`, `PLUGINS`, `AI_PERMISSIONS`, `NOTIFICATIONS`, `ABOUT`, `EXIT` | | Dialogs and exit. |
| `TOGGLE_TOOLBAR`, `TOGGLE_STATUS_BAR`, `ZOOM_IN`, `ZOOM_OUT`, `ZOOM_RESET` | | View chrome. |
| `UNDO { steps? }`, `REDO { steps? }`, `HISTORY`, `CLEAR_HISTORY` | | Edit menu: undo history. |

To serialize a pane argument, use `json!({ "pane": pane })`. `PaneRef` implements `Serialize`.

---

## 8. Settings

Declare settings in the manifest. The studio:

- renders them under **Tools > Options > \<your plugin\>**,
- stores overrides **per workspace profile**,
- fills in defaults and coerces invalid values (clamps numbers, rejects unknown enum values),
- calls `Plugin::settings_changed` when the effective value changes, whether through Options,
  a profile switch or `cx.update_settings`.

| Constructor | Editor |
|---|---|
| `SettingDescriptor::bool(key, label, default)` | checkbox |
| `::int(key, label, default, min, max)` | drag value |
| `::float(key, label, default, min, max)` | slider (both bounds) or drag value |
| `::text(key, label, default)` / `::multiline(..)` | text box |
| `::secret(key, label)` | password box (stored in the profile JSON in plain text, so keep real secrets in the OS keychain) |
| `::choice(key, label, &[options], default)` | combo box |

Read settings untyped (`cx.setting_str("server")`) or typed:

```rust
use openstudio::serde_json::{Value, json};
use openstudio::{PaneRef, Plugin, PluginCx, PluginManifest, RequestQueue, SettingDescriptor, View};
use serde::Deserialize;

#[derive(Deserialize, Debug, PartialEq)]
struct DbSettings {
    server: String,
    timeout: i64,
}

struct Db {
    settings: Option<DbSettings>,
}

impl Plugin for Db {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("db", "Db", "1.0.0")
            .setting(SettingDescriptor::text("server", "Server", "localhost"))
            .setting(SettingDescriptor::int("timeout", "Timeout (s)", 30, Some(1), Some(600)))
    }

    fn activate(&mut self, cx: &mut PluginCx<'_>) -> Result<(), openstudio::PluginError> {
        self.settings = cx.settings::<DbSettings>();
        Ok(())
    }

    fn settings_changed(&mut self, _settings: &Value, cx: &mut PluginCx<'_>) {
        self.settings = cx.settings::<DbSettings>();
        cx.set_status("db.connection", format!("🟢 {}", cx.setting_str("server").unwrap_or("?")));
    }

    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        None
    }
}

// Exercising it outside a studio:
let theme = openstudio::theme::vs_dark();
let mut queue = RequestQueue::default();
let id = "db".into();
let settings = json!({ "server": "db01", "timeout": 30 });
let mut plugin = Db { settings: None };
plugin.activate(&mut PluginCx::new(&id, &settings, &theme, &mut queue)).unwrap();
assert_eq!(plugin.settings, Some(DbSettings { server: "db01".into(), timeout: 30 }));
```

To change your own settings from code, for example "remember last connection", call
`cx.update_settings(json!({ .. }))` with the **whole** settings object.

---

## 9. Events between plugins

Plugins never call each other directly. They publish events with a string topic and a JSON
payload. Every **active plugin** (including the sender) and every **live view** receives them.

```rust
use openstudio::egui;
use openstudio::serde_json::{Value, json};
use openstudio::{PaneRef, Plugin, PluginCx, PluginManifest, View, ViewCx};

// Publisher (e.g. a Jira board view)
struct Board;
impl View for Board {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        if ui.button("PROJ-104").clicked() {
            cx.publish("work-item.selected", json!({ "key": "PROJ-104", "title": "Rate-limit API" }));
        }
    }
}

// Subscriber (e.g. a pull request plugin)
#[derive(Default)]
struct Pulls {
    filter: Option<String>,
}
impl Plugin for Pulls {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("pulls", "Pulls", "1.0.0")
    }
    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        None
    }
    fn on_event(&mut self, topic: &str, payload: &Value, _cx: &mut PluginCx<'_>) {
        if topic == "work-item.selected" {
            self.filter = payload["key"].as_str().map(str::to_owned);
        }
    }
}
```

Conventions:

- Topics are `noun.verb-ed` in lowercase: `work-item.selected`, `query.executed`,
  `document.saved`.
- Document the topics you publish and their payloads in your crate docs. They are your
  public API.
- The sample plugins in this repository use `work-item.selected` with payload
  `{ key, title, pull_requests: [u32] }`.
- Open another plugin's document by type: `cx.open_document("github.pr", "#123", Value::Null)`.
  If that plugin is disabled in the current profile, the user gets a warning; nothing breaks.

---

## 10. AI integration: tools and permissions

Plugins don't talk to an AI model directly. They expose **AI tools**: named, described,
JSON-schema'd functions that return data or perform an action. These map one-to-one onto
the "tools" / "function calling" of LLM APIs. Any plugin that implements an assistant
(like the sample `ai-chat`) can call any plugin's tools through the studio. The studio
enforces the user's **AI permissions** on every call.

```text
assistant view ── cx.invoke_ai_tools(calls) ──► studio ── classify ── policy ──┬─ Allow ─► view.invoke_tool / plugin.invoke_tool
                                                                              ├─ Ask ───► approval dialog ─► (run | deny)
                                                                              └─ Deny ──► Denied
assistant view ◄── on_ai_tool_response(AiToolResponse) ◄──────── results (+ audit log entry)
```

### Access levels and the permission policy

Every call is classified as one of three access levels:

| Access | Meaning | Default permission |
|---|---|---|
| `ToolAccess::Read` | Looks at data: editor text, query results, schema, issues, pages. | **Allow** |
| `ToolAccess::Edit` | Changes content *inside* the studio, such as editor text or opened documents. | **Ask** |
| `ToolAccess::Write` | Side effects *outside* the studio: write queries, issue transitions, PR approvals. | **Deny** |

- The policy is stored per workspace profile (`Profile::ai`, an `AiPolicy`). It has a master
  switch, per-plugin `Allow / Ask / Deny` for each access level, and per-tool overrides.
- Users edit it under **Tools > Options > AI Permissions**. The *Always allow* button in the
  approval dialog adds a per-tool override.
- **Ask** shows a modal approval dialog with your `describe_tool_call` summary.
- Every call (ran, failed, denied) is written to the notification log (*View >
  Notifications*).
- The studio enforces the policy, so your tool code doesn't check permissions. It only runs
  when the call was allowed.

### Exposing tools from a plugin

Declare tools in the manifest. A tool's *declared* access is the most dangerous thing it can
do. Answer calls in a view, which knows the user's current state, or in the plugin, for data
that doesn't depend on a window:

```rust
use openstudio::egui;
use openstudio::serde_json::{Value, json};
use openstudio::{
    AiToolDescriptor, AiToolId, ContextItem, PaneRef, Plugin, PluginCx, PluginManifest,
    ToolAccess, ToolQuery, View, ViewCx,
};

struct Db;

impl Plugin for Db {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("db", "Database", "1.0.0").ai_tools([
            // Ambient read tools are sent automatically as context with every question.
            AiToolDescriptor::read("db.editor", "Active query", "SQL in the active editor.").ambient(),
            AiToolDescriptor::read("db.schema", "Schema", "Tables and columns.")
                .parameters(json!({ "type": "object", "properties": { "table": { "type": "string" } } })),
            // Declared as Write; individual calls may be classified as Read (see below).
            AiToolDescriptor::write("db.run", "Run SQL", "Executes a statement.")
                .parameters(json!({ "type": "object", "properties": { "sql": { "type": "string" } }, "required": ["sql"] })),
        ])
    }

    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        Some(Box::new(Editor { text: "SELECT 1".into() }))
    }

    /// Downgrade provably harmless calls. Be conservative: anything you can't prove
    /// read-only keeps the declared (more dangerous) level.
    fn classify_tool_call(&self, tool: &AiToolId, args: &Value) -> Option<ToolAccess> {
        let sql = args["sql"].as_str().unwrap_or_default().trim().to_lowercase();
        (tool.as_str() == "db.run" && sql.starts_with("select") && !sql.contains(';'))
            .then_some(ToolAccess::Read)
    }

    /// Shown in the approval dialog when the policy says Ask.
    fn describe_tool_call(&self, tool: &AiToolId, args: &Value) -> Option<String> {
        (tool.as_str() == "db.run").then(|| format!("Run:\n\n{}", args["sql"].as_str().unwrap_or("?")))
    }

    /// Answers calls that no view answered.
    fn invoke_tool(&mut self, tool: &AiToolId, args: &Value, _cx: &mut PluginCx<'_>) -> Result<Vec<ContextItem>, String> {
        match tool.as_str() {
            "db.schema" => Ok(vec![ContextItem::markdown("Schema", "- Customers: Id int, Name text")]),
            "db.run" => Ok(vec![ContextItem::table(
                "Result",
                vec!["Total".into()],
                vec![vec!["42".into()]],
                1,
            )]),
            "db.editor" => Err("No query window is open.".into()),
            _ => Err(format!("Unknown tool `{tool}` ({})", args)),
        }
    }
}

struct Editor {
    text: String,
}

impl View for Editor {
    fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
        ui.code_editor(&mut self.text);
    }

    /// Views are asked first, most recently focused first. `recency == 0` means "the
    /// editor the user worked in last", even while they are typing in the chat.
    fn invoke_tool(
        &mut self,
        tool: &AiToolId,
        _args: &Value,
        query: &ToolQuery,
        _cx: &mut ViewCx<'_>,
    ) -> Option<Result<Vec<ContextItem>, String>> {
        (tool.as_str() == "db.editor" && query.recency == 0)
            .then(|| Ok(vec![ContextItem::code("Active query", "sql", self.text.clone())]))
    }
}
```

Guidelines for tool authors:

- **Order of answering:** views of your plugin are asked in most-recently-focused order
  (`ToolQuery::recency` counts per document type or tool window). The first `Some` wins.
  Then `Plugin::invoke_tool` runs. Return `None` from a view to pass, and
  `Err("No … is open")` from the plugin when there is nothing to report. Assistants treat
  these errors as "no data", not as failures.
- **Return `ContextItem`s:** `text`, `markdown`, `code(language)`, `json` or `table`. Keep
  them small: truncate rows (`table` takes `total_rows` so the model knows), cap long
  text. `ContextItem::to_prompt_text(max_chars)` renders them for an LLM prompt.
- **Read tools must not have side effects.** The policy trusts your declared and
  classified access level. Classify conservatively. For example, the SQL sample treats
  `SELECT … INTO`, multiple statements and anything containing a write keyword as `Write`
  (`plugins/sql/src/ai.rs`).
- **Ambient tools** (`.ambient()`, read-only, no required arguments) are cheap snapshots of
  what the user is looking at. Assistants usually include them with every question.
- **Never return secrets** (tokens, passwords) from a tool.

### Building an assistant: consuming tools

An assistant view sends calls and receives the answer in `on_ai_tool_response`. The
response also lists every **available** tool with its effective permission. Turn that list
into the tool definitions of your LLM request:

```rust
use openstudio::egui;
use openstudio::serde_json::{Value, json};
use openstudio::{AiToolResponse, Permission, ToolCall, ToolOutcome, View, ViewCx};

#[derive(Default)]
struct Assistant {
    request: Option<u64>,
    transcript: Vec<String>,
}

impl View for Assistant {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        if ui.button("What am I working on?").clicked() {
            // Explicit calls plus every ambient read tool.
            let calls = vec![ToolCall::new("sql.schema", json!({ "table": "Orders" }))];
            self.request = Some(cx.invoke_ai_tools(calls, true));
        }
        for line in &self.transcript {
            ui.label(line);
        }
    }

    fn on_ai_tool_response(&mut self, response: &AiToolResponse, _cx: &mut ViewCx<'_>) {
        // Tool definitions for your LLM request (skip tools the user has blocked):
        let _tools: Vec<Value> = response
            .available
            .iter()
            .filter(|t| t.permission != Permission::Deny)
            .map(|t| json!({
                "name": t.descriptor.id,
                "description": t.descriptor.description,
                "input_schema": t.descriptor.parameters,
            }))
            .collect();

        if Some(response.request) != self.request {
            return;
        }
        for result in &response.results {
            match &result.outcome {
                ToolOutcome::Ok { items } => {
                    for item in items {
                        self.transcript.push(item.to_prompt_text(4000)); // → tool_result for the model
                    }
                }
                ToolOutcome::Denied { reason } => self.transcript.push(format!("denied: {reason}")),
                ToolOutcome::Error { message } => self.transcript.push(format!("no data: {message}")),
            }
        }
        // `pending > 0`: some calls wait for the user's approval; another response with
        // the same request id follows for each of them.
        if response.pending == 0 {
            self.request = None;
        }
    }
}
```

With a real model, run the loop as follows:

1. Send the user message, the ambient context and the tool definitions.
2. For each tool call the model returns, call `invoke_ai_tools`.
3. Feed the `ToolResult`s back as tool results, and repeat until the model answers.

A *Denied* result should go back to the model as an error result. The model can then
explain to the user why it couldn't act.

The sample AI chat does this with Claude Code as the model; see
`plugins/ai-chat/src/claude_code.rs` and `prompt.rs`:

- Each turn runs `claude -p --output-format stream-json` with the prompt on stdin.
  Follow-ups add `--resume <session id>`.
- The tool catalog, with each tool's access and permission, goes into
  `--append-system-prompt`.
- The model asks for tools with `<tool_call>{"tool": ..., "args": ...}</tool_call>` blocks.
- The chat runs those calls through `invoke_ai_tools` and sends the results back as the
  next turn.

### Asking the assistant from your plugin

The sample AI plugin exposes the `ai.ask` command. Any plugin can use it to open the chat
with a question and the context it wants attached. For example, the SQL editor's
*✨ Ask AI* button runs:

```rust
use openstudio::serde_json::json;
use openstudio::{View, ViewCx, egui};

struct QueryEditor;

impl View for QueryEditor {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        if ui.button("✨ Ask AI").clicked() {
            cx.execute(
                "ai.ask",
                json!({
                    "prompt": "Explain this query and its results.",
                    "tools": ["sql.editor", "sql.results", "sql.schema"],
                }),
            );
        }
    }
}
```

If the AI plugin isn't enabled in the workspace, the user gets a warning and nothing breaks.

### Seeding permissions in a profile

Hosts can ship workspaces with a stricter or looser policy:

```rust
use openstudio::{AiPolicy, AiToolId, Permission, PluginId, Profile, ToolAccess};

let mut policy = AiPolicy::default();                       // read: Allow, edit: Ask, write: Deny
let sql = policy.plugin_mut(&PluginId::new("sql"));
sql.write = Permission::Ask;                                // ask before any write query
sql.set_override(&AiToolId::new("sql.schema"), ToolAccess::Read, Some(Permission::Allow));
let profile = Profile::new("dba", "DBA Workflow").enable(["sql", "ai"]).ai_policy(policy);

assert_eq!(
    profile.ai.permission(&PluginId::new("sql"), &AiToolId::new("sql.run_query"), ToolAccess::Write),
    Permission::Ask
);
```

At runtime a host can call `Studio::ai_policy()` / `set_ai_policy()` / `set_ai_enabled()`.
It can also invoke tools itself with `Studio::request(HostRequest::InvokeAiTools { .. })`
and read the answers with `take_ai_tool_responses()`.

### Tools contributed by the sample plugins

| Plugin | Tool | Access |
|---|---|---|
| Studio | `openstudio.workspace` (ambient): profile, active document, open windows | Read |
| SQL | `sql.editor` (ambient), `sql.results` (ambient), `sql.schema`, `sql.history` | Read |
| SQL | `sql.run_query`: `Read` for provably read-only `SELECT`s, otherwise `Write` | Read / Write |
| SQL | `sql.set_editor_text` | Edit |
| Jira | `jira.current_issue` (ambient), `jira.search_issues` / `jira.transition_issue` | Read / Write |
| GitHub | `github.current_pr` (ambient), `github.list_prs` / `github.review_pr` | Read / Write |
| Confluence | `confluence.current_page` (ambient), `confluence.search_pages` | Read |

---

## 11. State: shared state, persistence and background work

### Plugin ↔ view shared state

A plugin and its views usually share data. Plugins and views live on the UI thread and don't
need to be `Send`, so `Rc<RefCell<..>>` works:

```rust
use std::cell::RefCell;
use std::rc::Rc;
use openstudio::egui;
use openstudio::serde_json::Value;
use openstudio::{PaneRef, Plugin, PluginCx, PluginManifest, View, ViewCx};

#[derive(Default)]
struct Shared {
    history: Vec<String>,
}

#[derive(Default)]
struct HistoryPlugin {
    shared: Rc<RefCell<Shared>>,
}

impl Plugin for HistoryPlugin {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("hist", "History", "1.0.0")
    }
    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        Some(Box::new(HistoryView { shared: self.shared.clone() }))
    }
}

struct HistoryView {
    shared: Rc<RefCell<Shared>>,
}

impl View for HistoryView {
    fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
        for entry in &self.shared.borrow().history {
            ui.label(entry);
        }
    }
}
```

Don't hold a `borrow_mut()` across calls that might re-enter the same `RefCell`.

### What persists

| Data | Where it lives | Lifetime |
|---|---|---|
| Plugin struct fields | memory | process lifetime, kept across activations |
| View fields | memory | until the document closes / the plugin is disabled |
| `View::save_state` | profile JSON (`view_states`) | across restarts and profile switches |
| Settings | profile JSON (`plugin_settings`) | per profile |
| Layout (where your windows are) | profile JSON (`layout`) | per profile, managed by the studio |
| Undo history (`push_history`) | project file (`history`), or profile JSON for workspaces without projects | saved with the project |

Profiles autosave every few seconds and on exit. Keep `save_state` small and deterministic.
It is compared to detect changes, so don't include timestamps that change every frame.

### Undo and redo

The studio keeps one linear undo history for the whole workspace (Edit > Undo `Ctrl+Z`,
Edit > Redo `Ctrl+Y` / `Ctrl+Shift+Z`, Edit > History... `Ctrl+Alt+Z`). The history belongs
to the studio; your plugin feeds it:

- `cx.push_history(label, data)` records an action. `label` is what the user did ("Add
  Event"; the menu shows "Undo Add Event"). `data` is whatever you need to reverse and
  repeat it, as plain JSON. A push discards the redo stack.
- `cx.pop_history()` removes your newest entry (to merge it into a new one, or because the
  action failed); `cx.dequeue_history()` removes your oldest; `cx.clear_history()` removes
  all of yours.
- `Plugin::undo(entry, cx)` / `Plugin::redo(entry, cx)` apply `entry.data`. Return `Err` to
  leave the entry where it is; the user sees the message.

History requests your plugin sends from inside `undo` / `redo` are dropped, so a plugin that
records changes by comparing its state with a baseline only needs to move the baseline in
`undo` / `redo`. The history is saved in the project file (`File > Save Project`) and
restored when the project is opened, so `data` must still make sense after a restart: store
values, not pointers or indices into memory that won't exist then. Workspaces without projects
keep the history in their profile. Edit > Undo is disabled while the next entry belongs to a
plugin that is turned off. A focused text field keeps `Ctrl+Z` for its own typing.

```rust
use openstudio::serde_json::{Value, json};
use openstudio::{
    CommandDescriptor, CommandId, Handled, HistoryEntry, PaneRef, Plugin, PluginCx,
    PluginManifest, View,
};

#[derive(Default)]
struct Counter {
    count: i64,
}

impl Plugin for Counter {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("counter", "Counter", "1.0.0")
            .command(CommandDescriptor::new("counter.add", "Add One"))
    }

    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        None
    }

    fn execute(&mut self, command: &CommandId, _args: &Value, cx: &mut PluginCx<'_>) -> Handled {
        if command.as_str() != "counter.add" {
            return Handled::No;
        }
        let before = self.count;
        self.count += 1;
        cx.push_history("Add One", json!({ "before": before, "after": self.count }));
        Handled::Yes
    }

    fn undo(&mut self, entry: &HistoryEntry, _cx: &mut PluginCx<'_>) -> Result<(), String> {
        self.count = entry.data["before"].as_i64().ok_or("bad history entry")?;
        Ok(())
    }

    fn redo(&mut self, entry: &HistoryEntry, _cx: &mut PluginCx<'_>) -> Result<(), String> {
        self.count = entry.data["after"].as_i64().ok_or("bad history entry")?;
        Ok(())
    }
}
# let _ = Counter::default();
```

Studio side, `Studio::history()`, `undo()`, `redo()`, `undo_steps(n)`, `redo_steps(n)` and
`clear_history()` drive the same history from host code and tests. The number of steps kept
is `Tools > Options > Environment > Undo history` (`StudioSettings::history_limit`, default
100, 0 = unlimited).

### Background work

Callbacks run on the UI thread and must return quickly. Do I/O on a worker thread and have
the view poll for results:

```rust
use std::sync::mpsc;
use openstudio::egui;
use openstudio::{View, ViewCx};

struct Loader {
    rx: Option<mpsc::Receiver<String>>,
    result: Option<String>,
}

impl View for Loader {
    fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
        if self.rx.is_none() && self.result.is_none() && ui.button("Load").clicked() {
            let (tx, rx) = mpsc::channel();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let data = "42 rows".to_owned(); // slow I/O here
                let _ = tx.send(data);
                ctx.request_repaint(); // wake the UI
            });
            self.rx = Some(rx);
        }
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(data) => {
                    self.result = Some(data);
                    self.rx = None;
                }
                Err(_) => {
                    ui.spinner();
                }
            }
        }
        if let Some(result) = &self.result {
            ui.label(result);
        }
    }
}
```

For animations or streaming output, call `ui.ctx().request_repaint()` (or
`request_repaint_after`) while there is work left. The AI sample streams its replies this way.

---

## 12. Look and feel: theme tokens and widgets

Always take colors from `cx.tokens()` (`ThemeTokens`) instead of hard-coding them. Your
view then matches every theme: Dark (VS 2022), Dark, Light and Blue. Commonly used tokens:

| Token | Use |
|---|---|
| `text`, `text_weak`, `text_disabled` | Text. |
| `tool_bg`, `document_bg` | Backgrounds of tool windows and documents. |
| `accent`, `link` | Highlights and links. |
| `selection_bg`, `selection_text`, `selection_inactive_bg` | Selected rows. |
| `border`, `separator` | Lines. |
| `input_bg`, `input_border` | Custom inputs. |
| `success`, `warning`, `error` | Status colors. |

`openstudio::widgets` has Visual Studio-styled building blocks:

```rust
use openstudio::egui;
use openstudio::widgets::{badge, data_grid, list_row, search_box, section_header, tool_button, tool_strip, tree_node};
use openstudio::{View, ViewCx};

struct Explorer {
    filter: String,
    selected: Option<usize>,
}

impl View for Explorer {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        let t = cx.tokens().clone();
        tool_strip(ui, &t, |ui| {
            if tool_button(ui, "⟳", true, false, &t).on_hover_text("Refresh").clicked() {}
            search_box(ui, &mut self.filter, "Search");
        });
        section_header(ui, &t, "Servers");
        tree_node(ui, "srv", &t, Some("🖥"), "localhost", true, |ui| {
            if list_row(ui, &t, self.selected == Some(0), Some("▦"), "dbo.Customers", Some("200 rows")).clicked() {
                self.selected = Some(0);
            }
        });
        badge(ui, "connected", t.success);
        let columns = vec!["Id".to_owned(), "Name".to_owned()];
        let rows = vec![vec!["1".to_owned(), "Ava".to_owned()]];
        data_grid(ui, "grid", &t, &columns, &rows, &mut self.selected); // virtualized rows
    }

    fn scroll_bars(&self) -> [bool; 2] {
        [false, false] // the grid scrolls itself
    }
}
```

Guidelines:

- **Icons** are single glyphs. On Windows the studio loads Segoe UI with Segoe UI Symbol as a
  fallback; elsewhere egui's bundled fonts (including emoji) are used. Prefer glyphs that
  exist in both, such as `▶ ⟳ ✔ ✖ 📝 📁 🗄 💬 📋 🔀`. A missing glyph renders as `□`.
- Labels are **not selectable** by default, so clickable cards and rows built from frames and
  labels work. Opt in with `egui::Label::new(..).selectable(true)` where users need to copy
  text.
- Give custom-painted interactive widgets an accessibility label:
  `response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Run"))`.
  Screen readers need it, and so do tests (§14).
- Views can contain `egui::Panel`s, `ScrollArea`s and so on. Use ids derived from the pane,
  for example `egui::Id::new(("results", &uri))`, so two documents of the same type don't
  clash.

---

## 13. Registering the plugin in a host and in profiles

The host application decides which plugins exist and seeds the profiles. Panes are referred
to with `PaneRef::tool(id)`, `PaneRef::tool_instance(id, n)` and
`PaneRef::document(doc_type, uri)`.

```rust
use openstudio::serde_json::{Value, json};
use openstudio::{
    DockEdge, DocumentTypeDescriptor, LayoutSnapshot, PaneRef, Plugin, PluginCx, PluginManifest,
    Profile, Storage, Studio, ToolWindowDescriptor, View,
};

// A stub plugin standing in for your real one.
struct DbPlugin;
impl Plugin for DbPlugin {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("db", "Db", "1.0.0")
            .tool_window(ToolWindowDescriptor::new("db.explorer", "Explorer"))
            .tool_window(ToolWindowDescriptor::new("db.console", "Console").multi_instance())
            .document_type(DocumentTypeDescriptor::new("db.query", "Query"))
    }
    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        None
    }
}

let studio = Studio::builder("Contoso Studio")
    .plugin(DbPlugin)
    .storage(Storage::Memory) // Storage::platform("com", "Contoso", "Studio") in a real app
    .profile(
        Profile::new("data", "Data Workflow")
            .describe("Query and explore databases.")
            .enable(["db"])
            .theme("vs-blue")
            .plugin_settings("db", json!({ "server": "db01" }))
            .layout(
                LayoutSnapshot::builder()
                    .documents([PaneRef::document("db.query", "Query1.sql")])
                    .left([PaneRef::tool("db.explorer")])
                    .size(DockEdge::Left, 0.22)
                    .bottom([PaneRef::tool_instance("db.console", 1)])
                    .auto_hide(DockEdge::Right, [PaneRef::tool("db.console")])
                    .build(),
            ),
    )
    .default_profile("data")
    .build()
    .expect("valid plugin set");
assert_eq!(studio.active_profile().name, "Data Workflow");
```

Layout builder:

- `.left/.right/.top/.bottom(tabs)` adds a tab group on that edge. Calling it again stacks
  another group.
- `.size(edge, fraction)` sets the size of an edge.
- `.documents(..)` fills the document well. Without it the well shows the Start Page.
- `.auto_hide(edge, tabs)` starts the tabs unpinned.
- `.float([x, y, w, h], tabs)` starts the tabs in a floating window.
- If a profile has **no** layout, the studio builds one from every enabled plugin's
  `open_by_default` tool windows at their `default_dock`.
- A **seed** profile (registered with `.profile(..)`) is written to storage on first start.
  *Window > Workspaces > Reset Workspace* restores it later. User changes are saved to the
  stored copy, not to the seed.
- Panes of plugins that aren't enabled are pruned from a layout when the profile loads. The
  same layout is therefore safe to use even if a plugin is missing.

---

## 14. Testing plugins

### Unit tests: no UI

Build a `PluginCx` by hand, call your callbacks and inspect the queued requests:

```rust
use openstudio::serde_json::{Value, json};
use openstudio::{CommandId, Handled, HostRequest, PaneRef, Plugin, PluginCx, PluginManifest, RequestQueue, View};

struct Db;
impl Plugin for Db {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("db", "Db", "1.0.0")
    }
    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        None
    }
    fn execute(&mut self, command: &CommandId, _: &Value, cx: &mut PluginCx<'_>) -> Handled {
        if command.as_str() == "db.newQuery" {
            cx.open_document("db.query", "Query1.sql", json!({ "text": "SELECT 1" }));
            return Handled::Yes;
        }
        Handled::No
    }
}

let theme = openstudio::theme::vs_dark();
let mut queue = RequestQueue::default();
let id = "db".into();
let settings = Value::Null;
let mut plugin = Db;
assert!(plugin.manifest().validate().is_ok());

let handled = plugin.execute(
    &"db.newQuery".into(),
    &Value::Null,
    &mut PluginCx::new(&id, &settings, &theme, &mut queue),
);
assert_eq!(handled, Handled::Yes);
let requests = queue.drain();
assert!(matches!(
    &requests[0].request,
    HostRequest::OpenDocument { uri, .. } if uri == "Query1.sql"
));
```

`ViewCx::new(plugin_id, pane, settings, theme, queue)` does the same for views.

### Integration tests: the real studio, headless

Use [`egui_kittest`](https://crates.io/crates/egui_kittest) (same version as egui) as a
dev-dependency. It drives the UI through AccessKit, so you can click menus, buttons, strip
tabs and your own widgets by label:

```rust
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use openstudio::egui;
use openstudio::serde_json::Value;
use openstudio::{LayoutSnapshot, PaneLocation, PaneRef, Plugin, PluginCx, PluginManifest, Profile, Studio, ToolWindowDescriptor, View, ViewCx};

struct Hello;
struct HelloView;
impl View for HelloView {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut ViewCx<'_>) {
        ui.label("hello from the plugin");
    }
}
impl Plugin for Hello {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("hello", "Hello", "1.0.0")
            .tool_window(ToolWindowDescriptor::new("hello.pane", "Hello Pane"))
    }
    fn create_view(&mut self, _: &PaneRef, _: &Value, _: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        Some(Box::new(HelloView))
    }
}

let studio = Studio::builder("Test")
    .system_fonts(false)   // deterministic, fast
    .window_title(false)
    .plugin(Hello)
    .profile(
        Profile::new("p", "P")
            .enable(["hello"])
            .layout(LayoutSnapshot::builder().left([PaneRef::tool("hello.pane")]).build()),
    )
    .build()
    .unwrap();

let mut harness = Harness::builder()
    .with_size(egui::vec2(1200.0, 800.0))
    .build_ui_state(|ui, studio: &mut Studio| studio.show(ui), studio);
harness.run_steps(4);

harness.get_by_label("hello from the plugin");          // the view rendered
harness.get_by_label("Auto Hide Hello Pane").click();   // the tab strip's pin button
harness.run_steps(4);
assert!(matches!(
    harness.state().dock().location(&PaneRef::tool("hello.pane")),
    PaneLocation::AutoHidden { .. }
));
```

Useful accessible labels the studio exposes:

- Menu bar titles (`"View"`) and menu rows (the command title).
- `"Auto Hide <title>"`, `"Hide <title>"` and `"Window Position <title>"` on tab strips.
- Auto-hide strip tabs (the title, including the icon).
- `"Dock <title>"` / `"Hide <title>"` on a slid-out window.
- Toolbar buttons (their text).

`Studio` also exposes `execute`, `dock()`, `host()`, `active_profile()`, `flyout_pane()` and
`last_message()` for assertions. For screenshots, enable egui_kittest's `wgpu` and `snapshot`
features and call `harness.render()`; see `apps/openstudio-demo/tests/gallery.rs`.

---

## 15. Reference

### `Plugin`

| Method | Default | Called when |
|---|---|---|
| `manifest(&self) -> PluginManifest` | required | Once, at registration. |
| `activate(&mut self, cx) -> Result<(), PluginError>` | `Ok` | A profile enabling the plugin becomes active. An `Err` keeps the plugin off and reports the error. |
| `deactivate(&mut self, cx)` | no-op | The plugin is disabled (profile switch, plugin manager, shutdown). |
| `create_view(&mut self, pane, init, cx) -> Option<Box<dyn View>>` | required | One of your panes is rendered for the first time. |
| `execute(&mut self, command, args, cx) -> Handled` | `No` | One of your commands runs and no focused view handled it. |
| `command_state(&self, command, args) -> CommandState` | `ENABLED` | Menus and the toolbar are drawn. |
| `on_event(&mut self, topic, payload, cx)` | no-op | Any event is published. |
| `settings_changed(&mut self, settings, cx)` | no-op | Your effective settings changed. |
| `classify_tool_call(&self, tool, args) -> Option<ToolAccess>` | declared access | Before every call of your AI tools. |
| `describe_tool_call(&self, tool, args) -> Option<String>` | args as JSON | The approval dialog is shown. |
| `invoke_tool(&mut self, tool, args, cx) -> Result<Vec<ContextItem>, String>` | `Err` | An allowed call of your tool that no view answered. |
| `on_ai_tool_response(&mut self, response, cx)` | no-op | Answer to `invoke_ai_tools` sent from a `PluginCx`. |
| `save_project` / `load_project` / `project_saved` / `project_dirty` | nothing stored | File > New / Open / Save Project. |
| `undo(&mut self, entry, cx) -> Result<(), String>` | `Err` | Edit > Undo reaches an entry you pushed. |
| `redo(&mut self, entry, cx) -> Result<(), String>` | `Err` | Edit > Redo reaches an entry you pushed. |

### `View`

| Method | Default |
|---|---|
| `title(&self) -> Option<String>` | `None` (descriptor title / uri) |
| `ui(&mut self, ui, cx)` | required |
| `on_command(&mut self, command, args, cx) -> Handled` | `No` |
| `command_state(&self, command, args) -> Option<CommandState>` | `None` |
| `on_event(&mut self, topic, payload, cx)` | no-op |
| `is_dirty(&self) -> bool` | `false` |
| `save_state(&self) -> Option<Value>` | `None` |
| `scroll_bars(&self) -> [bool; 2]` | `[true, true]` |
| `invoke_tool(&mut self, tool, args, query, cx) -> Option<Result<Vec<ContextItem>, String>>` | `None` |
| `on_ai_tool_response(&mut self, response, cx)` | no-op |

### `HostRequest` (the wire protocol)

`ExecuteCommand { command, args }`, `ShowToolWindow { id, instance }`,
`OpenDocument { doc_type, uri, init }`, `CloseView { pane }`, `Publish { topic, payload }`,
`SetStatus { id, text, tooltip }`, `Notify { level, message }`, `UpdateSettings { settings }`,
`InvokeAiTools { request_id, calls, include_ambient }` (answered with `AiToolResponse`),
`PushHistory { label, data }`, `PopHistory`, `DequeueHistory`, `ClearHistory`.

All of these are plain serde data. Together with the manifest they form the boundary that a
future WASM / out-of-process plugin loader will use. Only `View::ui`, which draws with egui,
is native-only. Keep your plugin logic in plain functions over this data so a later port is
mostly mechanical.

---

## 16. Troubleshooting

| Symptom | Cause / fix |
|---|---|
| `build()` fails with `invalid id: … must be prefixed with` | A contributed id is not `"<plugin-id>.<name>"`. |
| `duplicate id` | Two plugins share a plugin id, or one manifest repeats an id or setting key. |
| `depends on unknown plugin` / `dependency cycle` | Fix `depends_on`, or register the dependency in the host. |
| Status bar: *"Command … is not available here"* | `execute` returned `Handled::No`, and no focused view handled it. |
| Status bar: *"… belongs to a plugin that is not enabled"* | You opened another plugin's window or document and that plugin is off in this profile. |
| Menu item missing | Its command is hidden by `command_state`, the menu has no visible items, or the plugin is disabled. |
| Shortcut does nothing while typing | Shortcuts without modifiers are suppressed while a text box has focus. Add `Ctrl`/`Alt`. |
| Tab shows *"The plugin did not provide a view"* | `create_view` returned `None` for that pane. |
| Glyph shows as `□` | Not in the available fonts; pick another glyph (§12). |
| Two documents share scroll positions or panel sizes | Derive egui ids from the document uri (§12). |
| Widgets in a view stay dark in the Blue/Light theme | You hard-coded colors; use `cx.tokens()`. |
| `ui()` stutters | Blocking work in a callback; move it to a thread (§11). |
| AI tool result *Denied* | The workspace AI policy blocks that access level. Check Tools > Options > AI Permissions. Write defaults to Deny. |
| AI tool answers from the wrong editor | Answer only when `query.recency == 0`, or honor an explicit id/uri argument. |
| Assistant sees no tools | The response's `available` list only contains tools of **enabled** plugins. Wait for the first response before planning calls. |
