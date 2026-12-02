//! Headless end-to-end tests: the real studio UI driven through AccessKit by egui_kittest.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use openstudio::egui;
use openstudio::egui::accesskit::Role;
use openstudio::serde_json::{Value, json};
use openstudio::{
    CommandDescriptor, CommandId, DefaultDock, DockEdge, DocumentTypeDescriptor, Handled,
    LayoutSnapshot, MenuItem, PaneLocation, PaneRef, Plugin, PluginCx, PluginManifest, Profile,
    ProfileId, Studio, ToolWindowDescriptor, View, ViewCx, cmd,
};

struct TestPlugin;

struct Label(&'static str);

impl View for Label {
    fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
        ui.label(self.0);
    }
}

struct Doc(String);

impl View for Doc {
    fn title(&self) -> Option<String> {
        Some(self.0.clone())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
        ui.label(format!("contents of {}", self.0));
    }
}

impl Plugin for TestPlugin {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("test", "Test", "1.0.0")
            .tool_window(
                ToolWindowDescriptor::new("test.explorer", "Test Explorer").dock(DefaultDock::Left),
            )
            .tool_window(
                ToolWindowDescriptor::new("test.output", "Test Output").dock(DefaultDock::Bottom),
            )
            .document_type(DocumentTypeDescriptor::new("test.doc", "Test Doc"))
            .command(CommandDescriptor::new("test.open", "Open Test Document"))
            .menu_item(MenuItem::new("Test", "test.open"))
    }

    fn create_view(
        &mut self,
        pane: &PaneRef,
        _init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        match pane {
            PaneRef::Tool { id, .. } if id.as_str() == "test.explorer" => {
                Some(Box::new(Label("explorer body")))
            }
            PaneRef::Tool { .. } => Some(Box::new(Label("output body"))),
            PaneRef::Document { uri, .. } => Some(Box::new(Doc(uri.clone()))),
            PaneRef::DocumentWell => None,
        }
    }

    fn execute(&mut self, command: &CommandId, _args: &Value, cx: &mut PluginCx<'_>) -> Handled {
        if command.as_str() == "test.open" {
            cx.open_document("test.doc", "first.txt", Value::Null);
            return Handled::Yes;
        }
        Handled::No
    }
}

struct Other;

impl Plugin for Other {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("other", "Other", "1.0.0").tool_window(
            ToolWindowDescriptor::new("other.panel", "Other Panel").dock(DefaultDock::Right),
        )
    }

    fn create_view(
        &mut self,
        _pane: &PaneRef,
        _init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        Some(Box::new(Label("other body")))
    }
}

fn explorer() -> PaneRef {
    PaneRef::tool("test.explorer")
}

fn studio() -> Studio {
    Studio::builder("Test Studio")
        .system_fonts(false)
        .window_title(false)
        .plugin(TestPlugin)
        .plugin(Other)
        .profile(
            Profile::new("one", "One")
                .enable(["test"])
                .layout(LayoutSnapshot::builder().left([explorer()]).build()),
        )
        .profile(
            Profile::new("two", "Two").enable(["other"]).layout(
                LayoutSnapshot::builder()
                    .right([PaneRef::tool("other.panel")])
                    .build(),
            ),
        )
        .default_profile("one")
        .build()
        .expect("valid studio")
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, studio: &mut Studio| studio.show(ui), studio);
    harness.run_steps(4);
    harness
}

#[test]
fn renders_chrome_and_docked_views() {
    let harness = harness(studio());
    for label in ["File", "View", "Window", "Tools", "Help", "Test"] {
        harness.get_by_label(label);
    }
    harness.get_by_label("explorer body");
    harness.get_by_label("Ready");
}

#[test]
fn pin_button_unpins_and_flyout_pins_back() {
    let mut harness = harness(studio());
    harness.get_by_label("Auto Hide Test Explorer").click();
    harness.run_steps(4);
    assert!(matches!(
        harness.state().dock().location(&explorer()),
        PaneLocation::AutoHidden { .. }
    ));
    assert_eq!(harness.state().dock().auto_hidden[0].edge, DockEdge::Left);
    assert!(harness.query_by_label("explorer body").is_none());

    harness
        .get_by_role_and_label(Role::Button, "Test Explorer")
        .click();
    harness.run_steps(20);
    assert_eq!(harness.state().flyout_pane(), Some(&explorer()));
    harness.get_by_label("explorer body");

    harness.get_by_label("Dock Test Explorer").click();
    harness.run_steps(4);
    assert!(matches!(
        harness.state().dock().location(&explorer()),
        PaneLocation::Docked {
            floating: false,
            ..
        }
    ));
    assert_eq!(harness.state().flyout_pane(), None);
}

#[test]
fn hide_button_and_view_menu_toggle() {
    let mut harness = harness(studio());
    harness.get_by_label("Hide Test Explorer").click();
    harness.run_steps(4);
    assert_eq!(
        harness.state().dock().location(&explorer()),
        PaneLocation::Hidden
    );

    harness.get_by_label("View").click();
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::Button, "Test Explorer")
        .click();
    harness.run_steps(4);
    assert!(matches!(
        harness.state().dock().location(&explorer()),
        PaneLocation::Docked { .. }
    ));

    harness.get_by_label("View").click();
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::Button, "Test Output")
        .click();
    harness.run_steps(4);
    assert!(
        harness
            .state()
            .dock()
            .is_visible(&PaneRef::tool("test.output"))
    );
}

#[test]
fn plugin_menu_command_opens_document() {
    let mut harness = harness(studio());
    harness.get_by_label("Test").click();
    harness.run_steps(2);
    harness.get_by_label("Open Test Document").click();
    harness.run_steps(4);
    let doc = PaneRef::document("test.doc", "first.txt");
    assert!(harness.state().dock().find(&doc).is_some());
    harness.get_by_label("contents of first.txt");
    assert!(
        harness
            .state()
            .dock()
            .find(&PaneRef::DocumentWell)
            .is_none()
    );

    harness
        .state_mut()
        .execute(cmd::CLOSE, json!({ "pane": doc }));
    harness.run_steps(4);
    assert!(
        harness
            .state()
            .dock()
            .find(&PaneRef::DocumentWell)
            .is_some()
    );
}

#[test]
fn switching_profiles_swaps_plugins_and_layout() {
    let mut harness = harness(studio());
    harness
        .state_mut()
        .execute(cmd::SWITCH_PROFILE, json!({ "id": "two" }));
    harness.run_steps(4);
    let studio = harness.state();
    assert_eq!(studio.active_profile().id, ProfileId::new("two"));
    assert!(!studio.host().is_active(&"test".into()));
    assert!(studio.host().is_active(&"other".into()));
    assert!(studio.dock().find(&explorer()).is_none());
    harness.get_by_label("other body");
    assert!(
        harness.query_by_label("Test").is_none(),
        "plugin menu disappears"
    );

    harness
        .state_mut()
        .execute(cmd::SWITCH_PROFILE, json!({ "id": "one" }));
    harness.run_steps(4);
    assert!(harness.state().dock().find(&explorer()).is_some());
    harness.get_by_label("explorer body");
}

#[test]
fn profile_layout_changes_survive_switching() {
    let mut harness = harness(studio());
    harness.get_by_label("Auto Hide Test Explorer").click();
    harness.run_steps(4);
    harness
        .state_mut()
        .execute(cmd::SWITCH_PROFILE, json!({ "id": "two" }));
    harness.run_steps(4);
    harness
        .state_mut()
        .execute(cmd::SWITCH_PROFILE, json!({ "id": "one" }));
    harness.run_steps(4);
    assert!(matches!(
        harness.state().dock().location(&explorer()),
        PaneLocation::AutoHidden { .. }
    ));
}

#[test]
fn options_dialog_opens() {
    let mut harness = harness(studio());
    harness.state_mut().execute(cmd::OPTIONS, Value::Null);
    harness.run_steps(4);
    assert!(harness.query_all_by_label("Environment").next().is_some());
    harness.get_by_label("Color theme");
}

#[test]
fn keyboard_shortcut_runs_command() {
    let mut harness = harness(studio());
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::X,
    );
    harness.run_steps(4);
    assert!(harness.query_all_by_label("Plugins").next().is_some());
    assert!(harness.query_all_by_label("Other").next().is_some());
}

#[test]
fn pin_click_while_hover_flyout_is_open_targets_the_clicked_window() {
    let studio = Studio::builder("Test Studio")
        .system_fonts(false)
        .window_title(false)
        .plugin(TestPlugin)
        .profile(
            Profile::new("one", "One").enable(["test"]).layout(
                LayoutSnapshot::builder()
                    .left([explorer()])
                    .auto_hide(DockEdge::Bottom, [PaneRef::tool("test.output")])
                    .build(),
            ),
        )
        .build()
        .expect("valid studio");
    let mut harness = harness(studio);
    harness
        .get_by_role_and_label(Role::Button, "Test Output")
        .hover();
    harness.run_steps(40);
    assert_eq!(
        harness.state().flyout_pane(),
        Some(&PaneRef::tool("test.output")),
        "hovering the strip tab slides the window out"
    );
    harness.get_by_label("Auto Hide Test Explorer").click();
    harness.run_steps(6);
    let dock = harness.state().dock();
    assert!(matches!(
        dock.location(&explorer()),
        PaneLocation::AutoHidden { .. }
    ));
    assert!(matches!(
        dock.location(&PaneRef::tool("test.output")),
        PaneLocation::AutoHidden { .. }
    ));
}

/// A tool window with one label that may opt out of the studio's padding.
struct Edge(bool);

impl Plugin for Edge {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("edge", "Edge", "1.0.0").tool_window(
            ToolWindowDescriptor::new("edge.panel", "Edge Panel").dock(DefaultDock::Left),
        )
    }

    fn create_view(
        &mut self,
        _pane: &PaneRef,
        _init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        struct V(bool);
        impl View for V {
            fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
                ui.label("edge body");
            }
            fn padded(&self) -> bool {
                self.0
            }
        }
        Some(Box::new(V(self.0)))
    }
}

fn edge_label_left(padded: bool) -> f32 {
    let studio = Studio::builder("Test Studio")
        .system_fonts(false)
        .window_title(false)
        .plugin(Edge(padded))
        .profile(
            Profile::new("one", "One").enable(["edge"]).layout(
                LayoutSnapshot::builder()
                    .left([PaneRef::tool("edge.panel")])
                    .build(),
            ),
        )
        .build()
        .expect("valid studio");
    harness(studio).get_by_label("edge body").rect().left()
}

#[test]
fn tool_windows_pad_their_content() {
    let (padded, flush) = (edge_label_left(true), edge_label_left(false));
    assert_eq!(padded - flush, f32::from(openstudio::TOOL_PADDING));
}

type Seen = std::rc::Rc<std::cell::Cell<Option<egui::Rect>>>;

/// A document with a row wider than any pane above the rest of the view; records where the
/// rest may paint.
struct Wide(Seen);

impl Plugin for Wide {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("wide", "Wide", "1.0.0")
            .document_type(DocumentTypeDescriptor::new("wide.doc", "Wide Doc"))
            .tool_window(
                ToolWindowDescriptor::new("wide.side", "Wide Side").dock(DefaultDock::Right),
            )
    }

    fn create_view(
        &mut self,
        pane: &PaneRef,
        _init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        struct V(Seen);
        impl View for V {
            fn scroll_bars(&self) -> [bool; 2] {
                [false, false]
            }
            fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
                ui.horizontal(|ui| ui.add_sized([5000.0, 20.0], egui::Label::new("wide")));
                openstudio::widgets::fill_rest(ui, |ui| self.0.set(Some(ui.clip_rect())));
            }
        }
        match pane {
            PaneRef::Document { .. } => Some(Box::new(V(self.0.clone()))),
            _ => Some(Box::new(Label("side body"))),
        }
    }
}

#[test]
fn the_rest_of_a_view_stays_inside_its_pane() {
    let seen = Seen::default();
    let studio = Studio::builder("Test Studio")
        .system_fonts(false)
        .window_title(false)
        .plugin(Wide(seen.clone()))
        .profile(
            Profile::new("one", "One").enable(["wide"]).layout(
                LayoutSnapshot::builder()
                    .documents([PaneRef::document("wide.doc", "a")])
                    .right([PaneRef::tool("wide.side")])
                    .build(),
            ),
        )
        .build()
        .expect("valid studio");
    let harness = harness(studio);
    let side = harness.get_by_label("side body").rect();
    let clip = seen.get().expect("document drawn");
    assert!(
        clip.max.x <= side.min.x,
        "the document may paint to x = {} over the right dock at {}",
        clip.max.x,
        side.min.x
    );
}
