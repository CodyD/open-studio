//! Menu access keys and keyboard navigation, and the accessibility preferences.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use openstudio::egui::{self, Event, Key, Modifiers};
use openstudio::serde_json::{Value, json};
use openstudio::{
    AccessibilitySettings, LayoutSnapshot, PaneRef, Plugin, PluginCx, PluginManifest, Profile,
    Storage, Studio, ThemeId, ToolWindowDescriptor, View, ViewCx, cmd, theme,
};

struct Pad;

struct PadView;

impl View for PadView {
    fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
        ui.label("pad body");
        let _ = ui.button("pad button");
    }
}

impl Plugin for Pad {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("pad", "Pad", "1.0.0")
            .tool_window(ToolWindowDescriptor::new("pad.main", "Pad"))
    }

    fn create_view(
        &mut self,
        _pane: &PaneRef,
        _init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        Some(Box::new(PadView))
    }
}

fn studio(storage: Storage) -> Studio {
    Studio::builder("Keys Studio")
        .system_fonts(false)
        .window_title(false)
        .storage(storage)
        .plugin(Pad)
        .profile(
            Profile::new("one", "One").enable(["pad"]).layout(
                LayoutSnapshot::builder()
                    .left([PaneRef::tool("pad.main")])
                    .build(),
            ),
        )
        .profile(Profile::new("two", "Two").enable(["pad"]))
        .default_profile("one")
        .build()
        .expect("valid studio")
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 700.0))
        .build_ui_state(|ui, s: &mut Studio| s.show(ui), studio);
    h.run_steps(4);
    h
}

fn press(h: &mut Harness<'_, Studio>, key: Key) {
    h.key_press(key);
    h.run_steps(3);
}

fn alt(h: &mut Harness<'_, Studio>, key: Key) {
    h.key_press_modifiers(Modifiers::ALT, key);
    h.run_steps(3);
}

#[test]
fn alt_f_then_x_exits() {
    let mut h = harness(studio(Storage::Memory));
    alt(&mut h, Key::F);
    h.get_by_label("Exit");
    press(&mut h, Key::X);
    assert!(h.state().exit_requested());
}

#[test]
fn letters_open_sub_menus_and_run_items() {
    let mut h = harness(studio(Storage::Memory));
    // Tools > Theme > Blue: T opens Tools, T the Theme sub menu, B the Blue theme.
    alt(&mut h, Key::T);
    press(&mut h, Key::T);
    h.get_by_label("Blue");
    press(&mut h, Key::B);
    h.run_steps(2);
    assert_eq!(h.state().theme().id, ThemeId::new(theme::VS_BLUE));
}

#[test]
fn alt_tap_then_letter_and_arrows_with_enter() {
    let mut h = harness(studio(Storage::Memory));
    // Alt on its own highlights the bar; H then opens Help.
    h.event(Event::ModifiersChanged(Modifiers::ALT));
    h.run_steps(2);
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(2);
    press(&mut h, Key::H);
    h.get_by_label("About");
    // The first item has keyboard focus: Enter runs it.
    press(&mut h, Key::Enter);
    h.run_steps(2);
    h.get_by_label(&format!(
        "Built with OpenStudio {}",
        env!("CARGO_PKG_VERSION")
    ));
}

#[test]
fn arrows_move_between_menus_and_items() {
    let mut h = harness(studio(Storage::Memory));
    alt(&mut h, Key::H);
    h.get_by_label("About");
    // Left from Help (the last menu) wraps to... the previous one: Window.
    press(&mut h, Key::ArrowLeft);
    h.get_by_label("Reset Window Layout");
    assert!(h.query_by_label("About").is_none());
    // Up from the first item wraps to the last one; Escape closes the menu.
    press(&mut h, Key::ArrowUp);
    press(&mut h, Key::Escape);
    assert!(h.query_by_label("Reset Window Layout").is_none());
}

#[test]
fn high_contrast_applies_everywhere_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut h = harness(studio(Storage::Directory(dir.path().to_path_buf())));
        h.state_mut().set_accessibility(AccessibilitySettings {
            theme: Some(ThemeId::new(theme::HIGH_CONTRAST_DARK)),
            ui_scale: 1.5,
            strong_focus: true,
            ..Default::default()
        });
        h.run_steps(3);
        assert!(h.state().theme().high_contrast);
        assert!((h.ctx.zoom_factor() - 1.5).abs() < 1e-4);
        // Another workspace keeps the accessibility theme.
        h.state_mut()
            .execute(cmd::SWITCH_PROFILE, json!({ "id": "two" }));
        h.run_steps(3);
        assert_eq!(
            h.state().theme().id,
            ThemeId::new(theme::HIGH_CONTRAST_DARK)
        );
        // The workspace zoom is not polluted by the accessibility scale.
        assert!((h.state().active_profile().studio.zoom - 1.0).abs() < 1e-4);
        h.state_mut().shutdown();
    }
    let mut h = harness(studio(Storage::Directory(dir.path().to_path_buf())));
    h.run_steps(2);
    assert!(
        h.state().theme().high_contrast,
        "stored outside the profiles"
    );
    assert_eq!(h.state().accessibility().scale(), 1.5);

    // Ctrl+Alt+H toggles high contrast off and on.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::H);
    h.run_steps(3);
    assert!(!h.state().theme().high_contrast);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::H);
    h.run_steps(3);
    assert!(h.state().theme().high_contrast);
}

#[test]
fn options_has_an_accessibility_page() {
    let mut h = harness(studio(Storage::Memory));
    h.state_mut().execute(cmd::ACCESSIBILITY, Value::Null);
    h.run_steps(4);
    h.get_by_label("Draw a thick outline around the focused control");
    h.get_by_label("Always underline access keys (otherwise only while Alt is held)")
        .click();
    h.run_steps(3);
    assert!(h.state().accessibility().always_underline_access_keys);
}

#[test]
fn down_enter_runs_the_next_item_and_right_left_walk_sub_menus() {
    let mut h = harness(studio(Storage::Memory));
    // Tools: Theme (focused) > Right opens it, Left closes it again.
    alt(&mut h, Key::T);
    press(&mut h, Key::ArrowRight);
    h.get_by_label("Blue");
    press(&mut h, Key::ArrowLeft);
    assert!(h.query_by_label("Blue").is_none(), "sub menu closed");
    h.get_by_label("Plugins...");
    // Down moves from Theme to Plugins...; Enter runs it.
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    h.run_steps(2);
    assert!(h.query_by_label("Plugins...").is_none(), "menu closed");
    h.get_by_label("Plugins");
}
