# OpenStudio

A Visual Studio 2022-style **tooling studio framework for Rust**, built on
[egui](https://github.com/emilk/egui) and [egui_dock](https://github.com/Adanos020/egui_dock).
Embed it in your application and extend it with plugins. Workspace profiles store your
plugin, layout and theme combinations, for example an *AI workflow*, a *SQL workflow* or a
*Jira / Confluence / GitHub PR* workflow.

```
cargo run -p openstudio-demo
```

## Features

- **Visual Studio look.** The menu bar has a check/icon column and shortcut hints. There is a
  toolbar with a workspace switcher and a colored status bar. Tool windows and documents use
  different tab styles, and there are VS-style ▾ / pin / × window buttons. Four themes are
  included: **Dark (VS 2022)** with a purple accent, **Dark (Classic)**, **Light** and **Blue**.
  On Windows the studio uses Segoe UI and Cascadia Mono.
- **Docking.** Tool windows can be docked left, right, top, bottom or in the document well. You
  can tab, split, drag (with drop guides) and float them.
  - **Pin and unpin (auto-hide).** An unpinned tab group collapses to a strip on the window
    edge. Hovering or clicking a strip tab slides the window out; it can be resized. Pinning
    restores the group to the exact place it came from.
  - **Hide and show.** A closed tool window remembers its location. View-menu items are
    toggles.
- **Plugins.** A plugin contributes tool windows (single or multi-instance), document types,
  commands, menus and sub-menus, toolbar buttons, key bindings, status bar items and
  settings. Settings get an auto-generated *Tools > Options* page.
- **Workspace profiles.** A profile is a named set of enabled plugins, layout, per-plugin
  settings, theme and open view state.
  - You can switch profiles at runtime. Only the plugins that differ are activated or
    deactivated, and views of plugins that stay enabled keep their state.
  - Profiles are saved as JSON with atomic writes. A corrupt file is quarantined as `*.bad`
    and the profile falls back to its seed.
  - *Window > Workspaces* lets you save the current workspace as a new profile, manage
    profiles, or reset a profile.
- **AI integration with permissions.** Plugins expose *AI tools*: LLM-style functions with
  a JSON schema, for example "active SQL query", "last results", "schema" or "run SQL". An
  assistant plugin calls them through the studio.
  - The studio classifies every call as **Read / Edit / Write**. The plugin can classify a
    single call, so a `SELECT` counts as Read and a `DELETE` as Write.
  - The studio enforces the workspace's **AI Permissions** on every call. You set Allow /
    Ask / Deny per plugin and per tool. The defaults are Read=Allow, Edit=Ask and Write=Deny.
  - When a call is set to Ask, the user gets an approval dialog. Every call is written to
    the notification log.
  - In the demo, the AI chat can see the active query, what was run, the results and the
    schema. It can run read queries but is blocked from write queries unless you allow
    them.
- **Command routing like VS.** A command goes to the focused view first, then to the studio,
  then to the plugin that owns it. For example, F5 runs the query in the active SQL document.

## Workspace layout

| Crate | Purpose |
|---|---|
| `crates/openstudio-core` | Data model with no UI dependency: ids, manifests, contributions, menus, key chords, settings schema, `LayoutSnapshot`, `Profile`, the `HostRequest` protocol. This is the future WASM/out-of-process boundary. |
| `crates/openstudio` | The framework: `Studio`, the `Plugin`/`View` traits, `DockEngine` (layout operations and auto-hide on top of egui_dock), chrome, dialogs, themes, persistence and widgets. |
| `plugins/*` | Sample plugins backed by mock data: `ai-chat`, `sql` (generated database, mini SQL engine), `jira`, `confluence`, `github`. |
| `apps/openstudio-demo` | eframe host with three seeded profiles. |
| `tools/openstudio-mcp` | MCP server that helps AI agents write, validate, scaffold and test plugins (see its README). |
| `tools/hot-reload` | `openstudio-hot`: rebuilds an app on source changes and swaps it in, keeping its workspace. |
| `tools/version-bump` | `openstudio-bump`: bumps the version of every crate with changes (run by the pre-commit hook). |

## Embedding the studio

```rust
use openstudio::{LayoutSnapshot, PaneRef, Profile, Storage, Studio, DockEdge};

let mut studio = Studio::builder("My Tool")
    .plugin(MyPlugin::default())
    .storage(Storage::platform("com", "Contoso", "MyTool"))
    .profile(
        Profile::new("default", "Default")
            .enable(["my"])
            .theme("vs2022-dark")
            .layout(
                LayoutSnapshot::builder()
                    .left([PaneRef::tool("my.explorer")])
                    .auto_hide(DockEdge::Bottom, [PaneRef::tool("my.output")])
                    .build(),
            ),
    )
    .build()?;

// Every frame, from your egui app (e.g. eframe::App::ui):
studio.show(ui);
// On save / exit:
studio.save();
studio.shutdown();
```

`Studio` only needs an `egui::Ui`, so it works with eframe or any other egui integration.

## Writing a plugin

The full guide is **[docs/plugin-development.md](docs/plugin-development.md)**. It covers
manifests, views, commands, settings, events, AI tools and permissions, testing and a
reference. All of its code examples are compiled as doctests.

```rust
use openstudio::*;
use openstudio::serde_json::{json, Value};

#[derive(Default)]
struct Notes;

impl Plugin for Notes {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("notes", "Notes", "1.0.0")
            .tool_window(ToolWindowDescriptor::new("notes.pad", "Notepad").icon("📝").dock(DefaultDock::Right))
            .command(CommandDescriptor::new("notes.clear", "Clear Notes").key("Ctrl+Shift+L"))
            .menu(MenuDescriptor::top("Notes", "Notes", order::PLUGIN))
            .menu_item(MenuItem::new("Notes", "notes.clear"))
            .menu_item(MenuItem::new("Notes", cmd::SHOW_TOOL).label("Notepad").args(json!({ "id": "notes.pad" })))
            .setting(SettingDescriptor::int("font_size", "Font size", 13, Some(8), Some(32)))
    }

    fn create_view(&mut self, _pane: &PaneRef, init: &Value, _cx: &mut PluginCx<'_>) -> Option<Box<dyn View>> {
        Some(Box::new(Pad { text: init["text"].as_str().unwrap_or_default().to_owned() }))
    }
}

struct Pad { text: String }

impl View for Pad {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        ui.text_edit_multiline(&mut self.text);
        if ui.button("Tell everyone").clicked() {
            cx.publish("notes.changed", json!({ "len": self.text.len() }));
        }
    }
    fn on_command(&mut self, command: &CommandId, _args: &Value, _cx: &mut ViewCx<'_>) -> Handled {
        (command.as_str() == "notes.clear").then(|| self.text.clear()).is_some().into()
    }
    fn save_state(&self) -> Option<Value> { Some(json!({ "text": self.text })) }
}
```

Rules of the road:

- Every contributed id is namespaced by the plugin id (`"notes.pad"`). Manifests are
  validated at registration.
- Plugins and views never mutate the studio directly. They queue requests through their
  context, such as `execute`, `open_document`, `show_tool`, `publish`, `set_status`,
  `notify` and `update_settings`. Requests are processed after the frame.
- Views live outside the dock, so moving, hiding, auto-hiding or switching profiles never
  loses their state. `save_state` also persists state across restarts.
- Plugins talk to each other with string-topic events (`publish` / `on_event`). In the demo,
  selecting a Jira issue filters the GitHub PR list and gives the AI chat context.
- `openstudio::widgets` provides VS-styled building blocks: `tool_strip`, `search_box`,
  `list_row`, `tree_node`, `data_grid` (virtualized), `badge`, `section_header` and
  `tool_button`.

## Built-in commands

The commands are in `openstudio::cmd`. They include `SHOW_TOOL {id, toggle?}`,
`NEW_TOOL_INSTANCE {id}`, `FLOAT`, `DOCK`, `AUTO_HIDE`, `HIDE`, `CLOSE` and `FOCUS`, which
take `{pane?}` and default to the focused window. The rest are `AUTO_HIDE_ALL`,
`CLOSE_ALL_DOCUMENTS {except?}`, `RESET_LAYOUT`, `SWITCH_PROFILE {id}`, `SAVE_PROFILE_AS`,
`MANAGE_PROFILES`, `RESET_PROFILE`, `SET_THEME {id}`, `OPTIONS`, `PLUGINS`,
`AI_PERMISSIONS`, `NOTIFICATIONS`,
the zoom commands, `ABOUT` and `EXIT`.

## Development

### Hot reload

```
cargo hot                       # the default app (OPENSTUDIO_HOT_APP in .cargo/config.toml: marketing-studio)
cargo hot duplo-studio          # or dev-studio, midi-master-studio, spx-studio, sd-studio, ...
cargo hot -r                    # release build
```

`cargo hot` is an alias for `cargo run -p openstudio-hot --` (`.cargo/config.toml`). Change
`OPENSTUDIO_HOT_APP` there to pick the default app.

The launcher builds the app, runs a copy and watches `crates/`, `plugins/`, `apps/` and
`tools/`. When you save a change it rebuilds; if the binary changed, the running app saves its
workspace (layout, open documents, undo history) and closes, and the new build opens in the same
window position with the same documents. A failed build leaves the running app alone. Apps opt
in with `openstudio::HotReload` (two lines in `main.rs`; all apps in this repo have it).

### Versions

Every crate carries its own version, and plugins report `env!("CARGO_PKG_VERSION")` in their
manifests. `openstudio-bump` bumps (patch) every crate whose files changed since `HEAD` and whose
version did not move yet, and keeps `[workspace.dependencies]` and `Cargo.lock` in step:

```
cargo run -p openstudio-bump -- check                  # list crates that need a bump (exit 1 if any)
cargo run -p openstudio-bump -- apply [--minor|--major]
git config core.hooksPath .githooks                    # once: bump automatically on every commit
```

The pre-commit hook (`.githooks/pre-commit`) runs `apply --staged --git-add`, so a commit that
changes a crate always carries its new version.

## Testing

```
cargo test --workspace                                         # unit + headless UI + persistence tests
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p openstudio-demo --test gallery -- --ignored      # renders target/gallery/*.png offscreen (wgpu)
```

- The headless UI tests drive the real studio through AccessKit with `egui_kittest`. They
  cover clicking a pin, opening the auto-hide flyout, pinning back, View-menu toggles,
  plugin menus, keyboard shortcuts and profile switches.
- The dock engine has unit tests for snapshot round-trips, auto-hide and restore anchors,
  hide/show, float/dock and document-well behaviour.

## Known limitations and roadmap

- The sample AI chat answers through your local **Claude Code** install, using your normal
  Claude Code login (a Claude subscription works, no API key needed). Pick the model in the
  chat toolbar (Sonnet, Opus, Haiku, Fable, your Claude Code default, or the offline *Mock*).
  *AI > Connect Claude Code* checks the install and shows the signed-in account. Set a custom
  executable path in *Tools > Options > AI Assistant*.
  - Each turn is one headless `claude -p` run with the prompt on stdin. Follow-ups pass
    `--resume <session>`, so Claude Code keeps the conversation.
  - The studio gathers workspace context through the AI tool broker and puts it in the
    prompt. The model can ask for more with `<tool_call>` blocks. Every call still goes
    through the workspace's AI permissions.
  - The run is isolated from your machine and personal setup. It starts in an empty temp
    directory, skips CLAUDE.md files and user settings (hooks, plugins), and has all
    built-in Claude Code tools turned off.
  - The code is in `plugins/ai-chat/src/claude_code.rs` and `prompt.rs`. The mock model is
    in `model.rs`.
- Tool classification is plugin code. Native plugins are trusted, so the policy protects
  you from the *assistant*, not from a malicious plugin.

- egui_dock only supports binary splits, so three-way layouts are nested splits.
- Floating windows are egui windows inside the main viewport, not separate OS windows.
- Tool windows show their tabs on top, egui_dock's style. They have no Visual Studio caption
  bar with tabs at the bottom. The ▾ / pin / × buttons sit at the right end of each tab strip.
- The VS 2022 dark palette is an approximation. Calibrate it against a real VS 2022 screenshot
  if you need it pixel-exact.
- **WASM plugins (planned).** The manifest, ids, commands, settings, events and `HostRequest`
  are already egui-free serializable data. A wasmtime/WIT adapter only needs a declarative
  UI model for views.
- egui is pinned to 0.36 until egui_dock supports 0.37.
