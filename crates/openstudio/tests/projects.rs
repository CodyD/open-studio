//! File > New / Open / Save Project: the studio writes the envelope, plugins their data,
//! and the workspace's project type decides which workspace opens a file.

use std::cell::RefCell;
use std::rc::Rc;

use openstudio::serde_json::{Value, json};
use openstudio::{
    CommandId, LayoutSnapshot, PaneRef, Plugin, PluginCx, PluginManifest, Profile, ProfileId,
    ProjectCx, ProjectFile, ProjectType, Storage, Studio, ToolWindowDescriptor, cmd,
};

/// Plugin state: a counter and a file path, so relative path storage is exercised.
#[derive(Default)]
struct State {
    count: i64,
    file: Option<std::path::PathBuf>,
    saved: Option<(i64, Option<std::path::PathBuf>)>,
    loads: Vec<Option<Value>>,
}

struct Counter(Rc<RefCell<State>>);

impl Plugin for Counter {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("counter", "Counter", "1.0.0")
            .tool_window(ToolWindowDescriptor::new("counter.pad", "Counter"))
    }

    fn create_view(
        &mut self,
        _pane: &PaneRef,
        _init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn openstudio::View>> {
        None
    }

    fn save_project(&self, project: &ProjectCx<'_>) -> Option<Value> {
        let s = self.0.borrow();
        Some(json!({
            "count": s.count,
            "file": s.file.as_ref().map(|f| project.relative(f)),
        }))
    }

    fn project_saved(&mut self, project: &ProjectCx<'_>) {
        let mut s = self.0.borrow_mut();
        s.saved = Some((s.count, project.path.map(Into::into)));
    }

    fn load_project(
        &mut self,
        state: Option<&Value>,
        project: &ProjectCx<'_>,
        _cx: &mut PluginCx<'_>,
    ) {
        let mut s = self.0.borrow_mut();
        s.loads.push(state.cloned());
        s.count = state.and_then(|v| v["count"].as_i64()).unwrap_or(0);
        s.file = state
            .and_then(|v| v["file"].as_str())
            .map(|f| project.resolve(f));
        s.saved = Some((s.count, project.path.map(Into::into)));
    }

    fn project_dirty(&self) -> bool {
        let s = self.0.borrow();
        s.saved
            .as_ref()
            .map_or(s.count != 0, |(c, _)| *c != s.count)
    }
}

fn build(dir: &std::path::Path, state: Rc<RefCell<State>>) -> Studio {
    Studio::builder("Projects")
        .system_fonts(false)
        .window_title(false)
        .storage(Storage::Directory(dir.join("profiles")))
        .plugin(Counter(state))
        .profile(
            Profile::new("alpha", "Alpha")
                .enable(["counter"])
                .project_type(ProjectType::new("Alpha Project", ["alpha"]))
                .layout(
                    LayoutSnapshot::builder()
                        .left([PaneRef::tool("counter.pad")])
                        .build(),
                ),
        )
        .profile(
            Profile::new("beta", "Beta")
                .enable(["counter"])
                .project_type(ProjectType::new("Beta Project", [".BETA", "beta2"])),
        )
        .profile(Profile::new("plain", "Plain").enable(["counter"]))
        .default_profile("alpha")
        .build()
        .expect("valid studio")
}

fn frame(studio: &mut Studio, ctx: &openstudio::egui::Context) {
    let mut output = ctx.run_ui(Default::default(), |ui| studio.show(ui));
    output.textures_delta.clear();
}

#[test]
fn save_new_open_roundtrip_restores_plugin_state() {
    let dir = tempfile::tempdir().unwrap();
    let state = Rc::new(RefCell::new(State::default()));
    let mut studio = build(dir.path(), state.clone());
    let ctx = openstudio::egui::Context::default();
    frame(&mut studio, &ctx);

    let proj_dir = dir.path().join("work");
    let path = proj_dir.join("one.alpha");
    {
        let mut s = state.borrow_mut();
        s.count = 7;
        s.file = Some(proj_dir.join("data").join("in.wav"));
    }
    assert!(studio.project_dirty());
    studio.save_project(&path).unwrap();
    assert!(!studio.project_dirty());
    assert_eq!(studio.project_path(), Some(path.as_path()));

    // The file holds the envelope and the plugin's data, paths relative to the project.
    let file = ProjectFile::load(&path).unwrap();
    assert_eq!(file.workspace, ProfileId::new("alpha"));
    assert_eq!(
        file.plugins[&openstudio::PluginId::new("counter")],
        json!({ "count": 7, "file": "data/in.wav" })
    );
    assert!(file.layout.contains(&PaneRef::tool("counter.pad")));

    studio.new_project();
    assert_eq!(studio.project_path(), None);
    assert_eq!(state.borrow().count, 0);
    assert_eq!(state.borrow().loads.last(), Some(&None));

    // Moving the project folder keeps the relative path working.
    let moved = dir.path().join("moved");
    std::fs::rename(&proj_dir, &moved).unwrap();
    studio.open_project(&moved.join("one.alpha")).unwrap();
    assert_eq!(state.borrow().count, 7);
    assert_eq!(state.borrow().file, Some(moved.join("data").join("in.wav")));
    assert!(!studio.project_dirty());
    assert_eq!(
        studio
            .active_profile()
            .recent_projects
            .first()
            .map(|p| p.ends_with("one.alpha")),
        Some(true)
    );
}

#[test]
fn extension_picks_the_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let state = Rc::new(RefCell::new(State::default()));
    let mut studio = build(dir.path(), state.clone());
    let ctx = openstudio::egui::Context::default();
    frame(&mut studio, &ctx);

    // Saved from "alpha" but named .beta: the extension's workspace opens it.
    state.borrow_mut().count = 3;
    let path = dir.path().join("x.BETA");
    studio.save_project(&path).unwrap();
    assert_eq!(
        studio.workspace_for_project(&path, Some(&ProfileId::new("alpha"))),
        Some(ProfileId::new("beta"))
    );
    state.borrow_mut().count = 0;
    studio.open_project(&path).unwrap();
    assert_eq!(studio.active_profile().id, ProfileId::new("beta"));
    assert_eq!(state.borrow().count, 3);

    // Unclaimed extension: the workspace recorded in the file.
    let other = dir.path().join("x.json");
    std::fs::copy(&path, &other).unwrap();
    assert_eq!(
        studio.workspace_for_project(&other, Some(&ProfileId::new("alpha"))),
        Some(ProfileId::new("alpha"))
    );
    studio.open_project(&other).unwrap();
    assert_eq!(studio.active_profile().id, ProfileId::new("alpha"));

    // Garbage is rejected without touching the session.
    let bad = dir.path().join("bad.alpha");
    std::fs::write(&bad, "{ nope").unwrap();
    assert!(studio.open_project(&bad).is_err());
    assert_eq!(state.borrow().count, 3);
}

#[test]
fn project_commands_follow_the_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let state = Rc::new(RefCell::new(State::default()));
    let mut studio = build(dir.path(), state);
    let ctx = openstudio::egui::Context::default();
    frame(&mut studio, &ctx);
    let visible = |s: &Studio| {
        s.command_state(&CommandId::new(cmd::SAVE_PROJECT), &Value::Null)
            .visible
    };
    assert!(visible(&studio));

    studio.execute(cmd::SWITCH_PROFILE, json!({ "id": "plain" }));
    frame(&mut studio, &ctx);
    assert!(
        !visible(&studio),
        "a workspace without projects hides the commands"
    );
    assert!(studio.save_project(&dir.path().join("p.alpha")).is_err());
}

#[test]
fn opening_a_recent_project_by_command() {
    let dir = tempfile::tempdir().unwrap();
    let state = Rc::new(RefCell::new(State::default()));
    let mut studio = build(dir.path(), state.clone());
    let ctx = openstudio::egui::Context::default();
    frame(&mut studio, &ctx);
    state.borrow_mut().count = 5;
    let path = dir.path().join("r.alpha");
    studio.save_project(&path).unwrap();
    studio.new_project();
    // Not dirty (count reset), so no "save changes?" prompt stands in the way.
    studio.execute(cmd::OPEN_PROJECT, json!({ "path": path }));
    frame(&mut studio, &ctx);
    assert_eq!(state.borrow().count, 5);
    assert_eq!(studio.project_path(), Some(path.as_path()));
}
