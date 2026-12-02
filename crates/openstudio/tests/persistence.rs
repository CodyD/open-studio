//! Profiles survive restarts: layout, active profile, settings and view state.

use openstudio::serde_json::{Value, json};
use openstudio::{
    DefaultDock, LayoutSnapshot, PaneLocation, PaneRef, Plugin, PluginCx, PluginId, PluginManifest,
    Profile, ProfileId, SettingDescriptor, Storage, Studio, ToolWindowDescriptor, View, ViewCx,
    cmd,
};

struct Notes;

struct NotesView {
    text: String,
}

impl View for NotesView {
    fn ui(&mut self, ui: &mut openstudio::egui::Ui, _cx: &mut ViewCx<'_>) {
        ui.label(&self.text);
    }

    fn save_state(&self) -> Option<Value> {
        Some(json!({ "text": self.text }))
    }
}

impl Plugin for Notes {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("notes", "Notes", "1.0.0")
            .tool_window(ToolWindowDescriptor::new("notes.pad", "Notepad").dock(DefaultDock::Left))
            .setting(SettingDescriptor::int(
                "font",
                "Font size",
                12,
                Some(8),
                Some(40),
            ))
    }

    fn create_view(
        &mut self,
        _pane: &PaneRef,
        init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        let text = init["text"].as_str().unwrap_or("fresh").to_owned();
        Some(Box::new(NotesView { text }))
    }
}

fn pad() -> PaneRef {
    PaneRef::tool("notes.pad")
}

fn build(dir: &std::path::Path) -> Studio {
    Studio::builder("Persist")
        .system_fonts(false)
        .window_title(false)
        .storage(Storage::Directory(dir.to_path_buf()))
        .plugin(Notes)
        .profile(
            Profile::new("a", "A")
                .enable(["notes"])
                .layout(LayoutSnapshot::builder().left([pad()]).build()),
        )
        .profile(Profile::new("b", "B").enable(["notes"]))
        .default_profile("a")
        .build()
        .expect("valid studio")
}

fn frame(studio: &mut Studio, ctx: &openstudio::egui::Context) {
    let mut output = ctx.run_ui(Default::default(), |ui| studio.show(ui));
    output.textures_delta.clear();
}

#[test]
fn layout_profile_and_view_state_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = openstudio::egui::Context::default();
    {
        let mut studio = build(dir.path());
        frame(&mut studio, &ctx);
        studio.execute(cmd::AUTO_HIDE, json!({ "pane": pad() }));
        studio.execute(cmd::SWITCH_PROFILE, json!({ "id": "b" }));
        frame(&mut studio, &ctx);
        studio.execute(cmd::SWITCH_PROFILE, json!({ "id": "a" }));
        frame(&mut studio, &ctx);
        assert!(matches!(
            studio.dock().location(&pad()),
            PaneLocation::AutoHidden { .. }
        ));
        studio.shutdown();
    }

    let studio = build(dir.path());
    assert_eq!(studio.active_profile().id, ProfileId::new("a"));
    assert!(matches!(
        studio.dock().location(&pad()),
        PaneLocation::AutoHidden { .. }
    ));
    assert_eq!(studio.profiles().len(), 2);
    let saved = studio.active_profile();
    assert_eq!(saved.view_states.len(), 1);
    assert_eq!(saved.view_states[0].state, json!({ "text": "fresh" }));
}

#[test]
fn last_active_profile_is_restored() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = openstudio::egui::Context::default();
    {
        let mut studio = build(dir.path());
        frame(&mut studio, &ctx);
        studio.execute(cmd::SWITCH_PROFILE, json!({ "id": "b" }));
        frame(&mut studio, &ctx);
        studio.shutdown();
    }
    let studio = build(dir.path());
    assert_eq!(studio.active_profile().id, ProfileId::new("b"));
    assert!(studio.host().is_active(&PluginId::new("notes")));
}

#[test]
fn corrupt_profile_falls_back_to_seed() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut studio = build(dir.path());
        studio.save();
    }
    std::fs::write(dir.path().join("profiles").join("a.json"), "{ broken").unwrap();
    let studio = build(dir.path());
    assert_eq!(studio.active_profile().id, ProfileId::new("a"));
    assert!(dir.path().join("profiles").join("a.json.bad").exists());
    assert!(studio.dock().find(&pad()).is_some(), "seed layout restored");
    assert!(
        studio
            .last_message()
            .is_some_and(|m| m.contains("could not be read")),
        "the user is told about the broken file"
    );
}
