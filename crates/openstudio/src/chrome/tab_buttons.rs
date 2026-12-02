//! Window buttons (▾, pin, ×) drawn at the right end of every tab strip, like the buttons
//! on Visual Studio tool window captions and the document well's window list.

use egui::{Id, Rect, Ui, vec2};
use serde_json::{Value, json};

use super::icons::{self, Glyph};
use crate::dock::DockEngine;
use crate::host::PluginHost;
use crate::plugin::RequestQueue;
use crate::studio::cmd;
use crate::studio::viewer::pane_title;
use crate::theme::{TAB_BAR_HEIGHT, Theme};
use crate::{CommandId, HostRequest, PaneRef};

pub(crate) fn show(
    ui: &mut Ui,
    dock: &DockEngine,
    host: &PluginHost,
    theme: &Theme,
    queue: &mut RequestQueue,
) {
    let t = &theme.tokens;
    let no_views = std::collections::HashMap::new();
    let mut commands: Vec<(&'static str, Value)> = Vec::new();
    for (path, leaf) in dock.state.iter_leaves() {
        if !path.surface.is_main() {
            continue;
        }
        let rect = leaf.rect;
        if !rect.is_finite() || rect.width() < 100.0 || rect.height() < TAB_BAR_HEIGHT {
            continue;
        }
        let Some(active) = leaf.tabs.get(leaf.active.0) else {
            continue;
        };
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_BAR_HEIGHT));
        let base = Id::new(("openstudio.tabbuttons", path.node.0));
        let title = pane_title(host, &no_views, active);
        if active.is_tool() {
            let rects = icons::right_aligned(bar, 3, 4.0);
            if icons::glyph_button(
                ui,
                rects[0],
                base.with("close"),
                Glyph::Close,
                &format!("Hide {title}"),
                t,
                false,
            )
            .on_hover_text("Hide")
            .clicked()
            {
                commands.push((cmd::HIDE, json!({ "pane": active })));
            }
            if icons::glyph_button(
                ui,
                rects[1],
                base.with("pin"),
                Glyph::PinDocked,
                &format!("Auto Hide {title}"),
                t,
                false,
            )
            .on_hover_text("Auto Hide")
            .clicked()
            {
                commands.push((cmd::AUTO_HIDE, json!({ "pane": active })));
            }
            let menu = icons::glyph_button(
                ui,
                rects[2],
                base.with("menu"),
                Glyph::ChevronDown,
                &format!("Window Position {title}"),
                t,
                false,
            )
            .on_hover_text("Window Position");
            egui::Popup::menu(&menu).show(|ui| {
                for (label, command) in [
                    ("Float", cmd::FLOAT),
                    ("Auto Hide", cmd::AUTO_HIDE),
                    ("Hide", cmd::HIDE),
                ] {
                    if ui.button(label).clicked() {
                        commands.push((command, json!({ "pane": active })));
                    }
                }
            });
        } else {
            let rects = icons::right_aligned(bar, 1, 4.0);
            let menu = icons::glyph_button(
                ui,
                rects[0],
                base.with("docs"),
                Glyph::ChevronDown,
                "Open Windows",
                t,
                false,
            )
            .on_hover_text("Open Windows");
            egui::Popup::menu(&menu).show(|ui| {
                for (index, pane) in leaf.tabs.iter().enumerate() {
                    let title = pane_title(host, &no_views, pane);
                    if ui.selectable_label(index == leaf.active.0, title).clicked() {
                        commands.push((cmd::FOCUS, json!({ "pane": pane })));
                    }
                }
                if leaf.tabs.iter().any(PaneRef::is_document) {
                    ui.separator();
                    if ui.button("Close All Documents").clicked() {
                        commands.push((cmd::CLOSE_ALL_DOCUMENTS, Value::Null));
                    }
                }
            });
        }
    }
    for (command, args) in commands {
        queue.push(
            None,
            HostRequest::ExecuteCommand {
                command: CommandId::new(command),
                args,
            },
        );
    }
}
