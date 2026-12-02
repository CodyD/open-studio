//! Visual Studio-styled building blocks for plugin views.

use egui::{
    Color32, CornerRadius, Frame, Id, Margin, Response, RichText, Sense, Stroke, TextStyle,
    TextWrapMode, Ui, WidgetText, pos2, vec2,
};

use crate::theme::ThemeTokens;

pub use crate::chrome::toolbar::tool_button;

/// A tool window toolbar: a strip at the top of a view holding small buttons and inputs.
pub fn tool_strip<R>(
    ui: &mut Ui,
    tokens: &ThemeTokens,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let response = Frame::NONE
        .fill(tokens.tool_bg)
        .inner_margin(Margin::symmetric(4, 2))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Wraps onto more rows when the pane is too narrow, instead of running past it.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                add_contents(ui)
            })
            .inner
        });
    let rect = response.response.rect;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1.0, tokens.separator),
    );
    response.inner
}

/// Gives the rest of the view (below a toolbar, say) to `add_contents`, kept inside the pane:
/// use it instead of `egui::CentralPanel`, whose clip replaces the pane's, so anything that
/// widens the view (a long row of widgets) would let it paint over neighbouring docks.
pub fn fill_rest<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let rect = ui.available_rect_before_wrap().intersect(ui.clip_rect());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(rect);
    let inner = add_contents(&mut child);
    ui.advance_cursor_after_rect(rect);
    inner
}

/// A search box with a hint and a clear button.
pub fn search_box(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 24.0).max(60.0);
        let response = ui.add(
            egui::TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(width),
        );
        if !text.is_empty() && ui.small_button("✕").on_hover_text("Clear").clicked() {
            text.clear();
        }
        response
    })
    .inner
}

/// A full-width row that can be selected, as in Solution Explorer or a list view.
pub fn list_row(
    ui: &mut Ui,
    tokens: &ThemeTokens,
    selected: bool,
    icon: Option<&str>,
    text: &str,
    secondary: Option<&str>,
) -> Response {
    let height = 22.0;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, text)
    });
    let painter = ui.painter();
    let focused = ui.memory(|m| m.has_focus(response.id)) || response.has_focus();
    if selected {
        painter.rect_filled(
            rect,
            0.0,
            if focused || ui.ctx().memory(|m| m.focused().is_none()) {
                tokens.selection_bg
            } else {
                tokens.selection_inactive_bg
            },
        );
    } else if response.hovered() {
        painter.rect_filled(rect, 0.0, tokens.menu_hover_bg.gamma_multiply(0.6));
    }
    let color = if selected {
        tokens.selection_text
    } else {
        tokens.text
    };
    let mut x = rect.left() + 6.0;
    if let Some(icon) = icon {
        let galley = layout(ui, icon);
        painter.galley(
            pos2(x, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        x += 20.0;
    }
    let galley = layout(ui, text);
    let text_width = galley.size().x;
    painter.galley(
        pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    if let Some(secondary) = secondary {
        let galley = layout(ui, secondary);
        let weak = if selected {
            tokens.selection_text
        } else {
            tokens.text_weak
        };
        let pos = pos2(
            (x + text_width + 12.0).max(rect.right() - galley.size().x - 8.0),
            rect.center().y - galley.size().y / 2.0,
        );
        painter.galley(pos, galley, weak);
    }
    response
}

fn layout(ui: &Ui, text: &str) -> std::sync::Arc<egui::text::Galley> {
    WidgetText::from(text).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        f32::INFINITY,
        TextStyle::Body,
    )
}

/// An expandable tree node with a VS-style triangle.
pub fn tree_node<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    tokens: &ThemeTokens,
    icon: Option<&str>,
    label: &str,
    default_open: bool,
    add_children: impl FnOnce(&mut Ui) -> R,
) -> (Response, Option<R>) {
    let id = Id::new(id);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let header = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (rect, toggle) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::click());
        let openness = state.openness(ui.ctx());
        let color = if toggle.hovered() {
            tokens.accent
        } else {
            tokens.text_weak
        };
        let c = rect.center();
        let points = if openness > 0.5 {
            vec![
                c + vec2(-3.5, -1.5),
                c + vec2(3.5, -1.5),
                c + vec2(0.0, 2.5),
            ]
        } else {
            vec![
                c + vec2(-1.5, -3.5),
                c + vec2(2.5, 0.0),
                c + vec2(-1.5, 3.5),
            ]
        };
        ui.painter()
            .add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
        if toggle.clicked() {
            state.toggle(ui);
        }
        let text = match icon {
            Some(icon) => format!("{icon} {label}"),
            None => label.to_owned(),
        };
        let response = ui.add(
            egui::Label::new(text)
                .sense(Sense::click())
                .selectable(false),
        );
        if response.double_clicked() {
            state.toggle(ui);
        }
        response
    });
    let response = header.inner;
    let body = state.show_body_indented(&header.response, ui, add_children);
    (response, body.map(|b| b.inner))
}

/// A small colored pill, e.g. for statuses and labels.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    Frame::NONE
        .fill(color.gamma_multiply(0.22))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.7)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(6, 0))
        .show(ui, |ui| ui.label(RichText::new(text).small().color(color)))
        .response
}

/// A section caption like the group headers in Visual Studio property pages.
pub fn section_header(ui: &mut Ui, tokens: &ThemeTokens, text: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).strong().color(tokens.text));
        let rect = ui.available_rect_before_wrap();
        ui.painter().hline(
            rect.left() + 4.0..=rect.right(),
            rect.center().y,
            Stroke::new(1.0, tokens.separator),
        );
    });
    ui.add_space(2.0);
}

/// A read-only grid with resizable columns, striped rows and a VS-style header.
///
/// Rows are virtualized, so large result sets are cheap to show.
pub fn data_grid(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    tokens: &ThemeTokens,
    columns: &[String],
    rows: &[Vec<String>],
    selected_row: &mut Option<usize>,
) {
    use egui_extras::{Column, TableBuilder};
    if columns.is_empty() {
        return;
    }
    ui.push_id(Id::new(id), |ui| {
        let mut table = TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(44.0));
        for _ in columns {
            table = table.column(Column::initial(140.0).at_least(40.0).clip(true));
        }
        table
            .auto_shrink([false, false])
            .header(22.0, |mut header| {
                header.col(|ui| {
                    ui.painter()
                        .rect_filled(ui.max_rect(), 0.0, tokens.chrome_bg);
                });
                for column in columns {
                    header.col(|ui| {
                        ui.painter()
                            .rect_filled(ui.max_rect(), 0.0, tokens.chrome_bg);
                        ui.label(RichText::new(column).strong());
                    });
                }
            })
            .body(|body| {
                body.rows(20.0, rows.len(), |mut row| {
                    let index = row.index();
                    row.set_selected(*selected_row == Some(index));
                    row.col(|ui| {
                        ui.label(RichText::new((index + 1).to_string()).color(tokens.text_weak));
                    });
                    for cell in &rows[index] {
                        row.col(|ui| {
                            let text = if cell == "NULL" {
                                RichText::new(cell).italics().color(tokens.text_weak)
                            } else {
                                RichText::new(cell)
                            };
                            ui.add(egui::Label::new(text).truncate().selectable(false));
                        });
                    }
                    if row.response().clicked() {
                        *selected_row = Some(index);
                    }
                });
            });
    });
}
