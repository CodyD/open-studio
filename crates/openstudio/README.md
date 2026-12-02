# openstudio

Embeddable Visual Studio 2022-style tooling studio for [egui](https://github.com/emilk/egui).

- Menu bar, toolbar and status bar in the Visual Studio look (Dark 2022, Dark, Light, Blue).
- Dockable tool windows (via [`egui_dock`](https://github.com/Adanos020/egui_dock)): tab, split,
  drag, float, show/hide from the View menu, and **pin / unpin** (auto-hide) to the window
  edges with slide-out panels.
- A document well with document tabs.
- Plugins contribute tool windows, documents, commands, menus, toolbar buttons, key bindings,
  status bar items and settings.
- Workspace **profiles** store which plugins are enabled, the window layout, plugin settings
  and the theme; switch profiles at runtime.

```rust,no_run
use openstudio::{Studio, Profile, LayoutSnapshot, PaneRef};

fn build() -> Studio {
    Studio::builder("My Tool")
        // .plugin(MyPlugin::default())
        .profile(Profile::new("default", "Default").layout(
            LayoutSnapshot::builder().build(),
        ))
        .build()
        .expect("valid plugin set")
}

// In your egui app:
// fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) { self.studio.show(ui); }
```
