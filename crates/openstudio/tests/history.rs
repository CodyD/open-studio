//! Edit > Undo / Redo / History: plugins push entries, the studio hands them back for undo
//! and redo, and the history is saved with the project (or the profile without projects).

use std::cell::RefCell;
use std::rc::Rc;

use openstudio::serde_json::{Value, json};
use openstudio::{
    CommandId, HistoryEntry, PaneRef, Plugin, PluginCx, PluginManifest, Profile, ProfileId,
    ProjectCx, ProjectFile, ProjectType, Storage, Studio, cmd,
};

/// A counter; every `add` command is one undo step.
#[derive(Default)]
struct State {
    count: i64,
    /// Push a history entry from inside `undo` (the studio must ignore it).
    push_while_undoing: bool,
}

struct Counter(Rc<RefCell<State>>);

impl Plugin for Counter {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("counter", "Counter", "1.0.0")
            .command(openstudio::CommandDescriptor::new("counter.add", "Add"))
            .command(openstudio::CommandDescriptor::new("counter.pop", "Pop"))
    }

    fn create_view(
        &mut self,
        _pane: &PaneRef,
        _init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn openstudio::View>> {
        None
    }

    fn execute(
        &mut self,
        command: &CommandId,
        args: &Value,
        cx: &mut PluginCx<'_>,
    ) -> openstudio::Handled {
        match command.as_str() {
            "counter.add" => {
                let n = args["n"].as_i64().unwrap_or(1);
                self.0.borrow_mut().count += n;
                cx.push_history(format!("Add {n}"), json!({ "n": n }));
            }
            "counter.pop" => cx.pop_history(),
            _ => return openstudio::Handled::No,
        }
        openstudio::Handled::Yes
    }

    fn undo(&mut self, entry: &HistoryEntry, cx: &mut PluginCx<'_>) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.count -= entry.data["n"].as_i64().ok_or("bad data")?;
        if s.push_while_undoing {
            cx.push_history("Echo", Value::Null);
        }
        Ok(())
    }

    fn redo(&mut self, entry: &HistoryEntry, _cx: &mut PluginCx<'_>) -> Result<(), String> {
        self.0.borrow_mut().count += entry.data["n"].as_i64().ok_or("bad data")?;
        Ok(())
    }

    fn save_project(&self, _project: &ProjectCx<'_>) -> Option<Value> {
        Some(json!({ "count": self.0.borrow().count }))
    }

    fn load_project(
        &mut self,
        state: Option<&Value>,
        _project: &ProjectCx<'_>,
        cx: &mut PluginCx<'_>,
    ) {
        self.0.borrow_mut().count = state.and_then(|v| v["count"].as_i64()).unwrap_or(0);
        // Must not wipe the history the project brings.
        cx.clear_history();
    }
}

fn build(storage: Storage, state: Rc<RefCell<State>>) -> Studio {
    Studio::builder("History")
        .system_fonts(false)
        .window_title(false)
        .storage(storage)
        .plugin(Counter(state))
        .profile(
            Profile::new("proj", "Projects")
                .enable(["counter"])
                .project_type(ProjectType::new("Counter Project", ["counter"])),
        )
        .profile(Profile::new("plain", "Plain").enable(["counter"]))
        .default_profile("proj")
        .build()
        .expect("valid studio")
}

fn frame(studio: &mut Studio, ctx: &openstudio::egui::Context) {
    let mut output = ctx.run_ui(Default::default(), |ui| studio.show(ui));
    output.textures_delta.clear();
}

fn run(studio: &mut Studio, ctx: &openstudio::egui::Context, command: &str, args: Value) {
    studio.execute(command, args);
    frame(studio, ctx);
}

fn labels(entries: &[HistoryEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.label.as_str()).collect()
}

#[test]
fn undo_redo_through_edit_commands() {
    let state = Rc::new(RefCell::new(State::default()));
    let mut studio = build(Storage::Memory, state.clone());
    let ctx = openstudio::egui::Context::default();
    frame(&mut studio, &ctx);
    assert!(
        !studio
            .command_state(&CommandId::new(cmd::UNDO), &Value::Null)
            .enabled
    );

    run(&mut studio, &ctx, "counter.add", json!({ "n": 2 }));
    run(&mut studio, &ctx, "counter.add", json!({ "n": 5 }));
    assert_eq!(state.borrow().count, 7);
    assert_eq!(labels(&studio.history().undo), ["Add 2", "Add 5"]);
    assert!(
        studio
            .command_state(&CommandId::new(cmd::UNDO), &Value::Null)
            .enabled
    );

    run(&mut studio, &ctx, cmd::UNDO, Value::Null);
    assert_eq!(state.borrow().count, 2);
    assert_eq!(labels(&studio.history().redo), ["Add 5"]);
    assert!(
        studio
            .command_state(&CommandId::new(cmd::REDO), &Value::Null)
            .enabled
    );

    run(&mut studio, &ctx, cmd::REDO, Value::Null);
    assert_eq!(state.borrow().count, 7);

    run(&mut studio, &ctx, cmd::UNDO, json!({ "steps": 2 }));
    assert_eq!(state.borrow().count, 0);
    assert_eq!(studio.history().undo.len(), 0);

    // A new action discards what was undone.
    run(&mut studio, &ctx, "counter.add", json!({ "n": 1 }));
    assert_eq!(labels(&studio.history().undo), ["Add 1"]);
    assert!(studio.history().redo.is_empty());

    run(&mut studio, &ctx, cmd::CLEAR_HISTORY, Value::Null);
    assert!(studio.history().is_empty());
    assert_eq!(state.borrow().count, 1, "clearing keeps the current state");
}

#[test]
fn history_pushed_while_undoing_is_ignored_and_pop_removes() {
    let state = Rc::new(RefCell::new(State {
        push_while_undoing: true,
        ..State::default()
    }));
    let mut studio = build(Storage::Memory, state.clone());
    let ctx = openstudio::egui::Context::default();
    frame(&mut studio, &ctx);

    run(&mut studio, &ctx, "counter.add", json!({ "n": 1 }));
    run(&mut studio, &ctx, "counter.add", json!({ "n": 3 }));
    run(&mut studio, &ctx, cmd::UNDO, Value::Null);
    assert_eq!(labels(&studio.history().undo), ["Add 1"]);
    assert_eq!(labels(&studio.history().redo), ["Add 3"]);

    run(&mut studio, &ctx, "counter.pop", Value::Null);
    assert!(studio.history().undo.is_empty());
}

#[test]
fn history_is_saved_with_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let state = Rc::new(RefCell::new(State::default()));
    let mut studio = build(Storage::Directory(dir.path().join("p")), state.clone());
    let ctx = openstudio::egui::Context::default();
    frame(&mut studio, &ctx);

    run(&mut studio, &ctx, "counter.add", json!({ "n": 4 }));
    run(&mut studio, &ctx, "counter.add", json!({ "n": 6 }));
    run(&mut studio, &ctx, cmd::UNDO, Value::Null);
    let path = dir.path().join("a.counter");
    studio.save_project(&path).unwrap();

    let file = ProjectFile::load(&path).unwrap();
    assert_eq!(labels(&file.history.undo), ["Add 4"]);
    assert_eq!(labels(&file.history.redo), ["Add 6"]);

    studio.new_project();
    assert!(studio.history().is_empty());
    assert_eq!(state.borrow().count, 0);

    studio.open_project(&path).unwrap();
    frame(&mut studio, &ctx);
    assert_eq!(state.borrow().count, 4);
    assert_eq!(labels(&studio.history().redo), ["Add 6"]);
    run(&mut studio, &ctx, cmd::REDO, Value::Null);
    assert_eq!(state.borrow().count, 10);
    run(&mut studio, &ctx, cmd::UNDO, json!({ "steps": 2 }));
    assert_eq!(state.borrow().count, 0);
}

#[test]
fn workspace_without_projects_keeps_history_in_its_profile() {
    let dir = tempfile::tempdir().unwrap();
    let storage = Storage::Directory(dir.path().join("p"));
    let state = Rc::new(RefCell::new(State::default()));
    {
        let mut studio = build(storage.clone(), state.clone());
        let ctx = openstudio::egui::Context::default();
        frame(&mut studio, &ctx);
        studio.switch_profile(&ProfileId::new("plain"));
        run(&mut studio, &ctx, "counter.add", json!({ "n": 2 }));
        assert_eq!(studio.history().undo.len(), 1);

        // Another workspace has its own (empty) history; coming back restores this one.
        studio.switch_profile(&ProfileId::new("proj"));
        assert!(studio.history().is_empty());
        studio.switch_profile(&ProfileId::new("plain"));
        assert_eq!(labels(&studio.history().undo), ["Add 2"]);
        studio.shutdown();
    }
    let mut studio = build(storage, state.clone());
    assert_eq!(studio.active_profile().id.as_str(), "plain");
    assert_eq!(labels(&studio.history().undo), ["Add 2"]);
    let ctx = openstudio::egui::Context::default();
    frame(&mut studio, &ctx);
    run(&mut studio, &ctx, cmd::UNDO, Value::Null);
    assert_eq!(state.borrow().count, 0);
}

#[test]
fn edit_menu_and_history_dialog() {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use openstudio::egui::{self, Key, Modifiers};

    let state = Rc::new(RefCell::new(State::default()));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 700.0))
        .build_ui_state(
            |ui, s: &mut Studio| s.show(ui),
            build(Storage::Memory, state.clone()),
        );
    h.run_steps(3);
    h.state_mut().execute("counter.add", json!({ "n": 9 }));
    h.run_steps(2);
    h.state_mut().execute("counter.add", json!({ "n": 1 }));
    h.run_steps(3);

    // Alt+E opens Edit; Undo names the action. H opens the History dialog.
    h.key_press_modifiers(Modifiers::ALT, Key::E);
    h.run_steps(3);
    h.get_by_label("Undo Add 1");
    h.get_by_label("Redo");
    h.key_press(Key::H);
    h.run_steps(3);
    h.get_by_label_contains("Current state");

    // Clicking the older action undoes it and everything after it.
    h.get_by_label("Add 9").click();
    h.run_steps(3);
    assert_eq!(state.borrow().count, 0);
    assert_eq!(labels(&h.state().history().redo), ["Add 1", "Add 9"]);

    // Clicking an undone action redoes up to it; Escape closes the dialog.
    h.get_by_label("Add 9").click();
    h.run_steps(3);
    assert_eq!(state.borrow().count, 9);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label_contains("Current state").is_none());
}
