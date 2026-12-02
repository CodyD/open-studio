//! The menu bar, with Windows-style keyboard access.
//!
//! - Alt (tap) or F10 highlights the menu bar; Left/Right move, Down/Enter open, a letter
//!   opens the menu with that access key, Escape leaves.
//! - Alt+letter opens a top-level menu directly.
//! - In an open menu: a letter runs the item (or opens the sub menu) with that access key;
//!   Up/Down move, Enter runs, Right opens a sub menu (or the next menu), Left closes a sub
//!   menu (or goes to the previous menu), Escape closes.
//!
//! Access keys are underlined while Alt is held, while the menus are driven from the
//! keyboard, or always (Tools > Options > Accessibility).

use std::sync::Arc;

use egui::containers::menu::{MenuBar, MenuButton, MenuState, SubMenu};
use egui::text::{CCursor, Galley, LayoutJob, TextFormat};
use egui::{
    Color32, EventFilter, Frame, Id, Key, Margin, Modifiers, Popup, Rect, Response, Sense, Stroke,
    TextStyle, TextWrapMode, Ui, WidgetText, pos2, vec2,
};
use serde_json::Value;

use super::icons::{self, Glyph};
use super::mnemonic::{self, Mnemonic};
use crate::studio::Studio;
use crate::theme::{MENU_BAR_HEIGHT, ThemeTokens};
use crate::{CommandId, HostRequest, MenuEntry};

const ROW_HEIGHT: f32 = 22.0;
const ICON_COLUMN: f32 = 28.0;

/// Keyboard state of the menu bar, kept in egui memory between frames.
#[derive(Clone, Debug, Default)]
struct KeyState {
    /// Alt was down last frame.
    alt_down: bool,
    /// Nothing else was pressed while Alt was down (an Alt "tap").
    alt_clean: bool,
    /// The bar is highlighted (after Alt or F10) with this top menu selected.
    armed: Option<usize>,
    /// Menus are being driven from the keyboard (shows access keys).
    keyboard: bool,
    /// Focus the first item of the next menu that opens.
    focus_first: bool,
    /// Open this top menu next frame.
    open_top: Option<usize>,
    /// The top menu shown last frame.
    shown_top: Option<usize>,
    /// Move to the previous (-1) or next (+1) top menu next frame.
    switch_top: i32,
}

fn state_id() -> Id {
    Id::new("openstudio.menubar.keys")
}

fn load(ctx: &egui::Context) -> KeyState {
    ctx.data(|d| d.get_temp(state_id())).unwrap_or_default()
}

fn store(ctx: &egui::Context, s: KeyState) {
    ctx.data_mut(|d| d.insert_temp(state_id(), s));
}

pub(crate) fn show(studio: &mut Studio, ui: &mut Ui) {
    let t = studio.theme.tokens.clone();
    let ctx = ui.ctx().clone();
    let menus = studio.menu.menus.clone();
    let tops = mnemonic::assign(&menus.iter().map(|m| m.label.as_str()).collect::<Vec<_>>());
    let mut keys = load(&ctx);
    top_level_keys(&ctx, &mut keys, &tops);
    let show_keys = studio.accessibility().always_underline_access_keys
        || keys.alt_down
        || keys.armed.is_some()
        || keys.keyboard;
    store(&ctx, keys.clone());

    let frame = Frame::NONE
        .fill(t.chrome_bg)
        .inner_margin(Margin::symmetric(4, 0));
    let mut clicked: Option<(CommandId, Value)> = None;
    let mut shown_top = None;
    let mut armed_rect = None;
    egui::Panel::top("openstudio.menubar")
        .exact_size(MENU_BAR_HEIGHT)
        .resizable(false)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            let bar_tokens = t.clone();
            let style = move |style: &mut egui::Style| {
                egui::containers::menu::menu_style(style);
                let w = &mut style.visuals.widgets;
                for visuals in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                    visuals.bg_stroke = Stroke::NONE;
                    visuals.corner_radius = egui::CornerRadius::ZERO;
                }
                w.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                w.inactive.fg_stroke = Stroke::new(1.0, bar_tokens.text);
                w.hovered.weak_bg_fill = bar_tokens.menu_hover_bg;
                w.hovered.fg_stroke = Stroke::new(1.0, bar_tokens.menu_hover_text);
                w.active.weak_bg_fill = bar_tokens.popup_bg;
                w.active.fg_stroke = Stroke::new(1.0, bar_tokens.text);
                w.open.weak_bg_fill = bar_tokens.popup_bg;
                w.open.fg_stroke = Stroke::new(1.0, bar_tokens.text);
                style.spacing.button_padding = vec2(7.0, 3.0);
                style.spacing.item_spacing.x = 0.0;
            };
            MenuBar::new().style(style).ui(ui, |ui| {
                for (index, menu) in menus.iter().enumerate() {
                    let label = top_label(ui, &tops[index], show_keys, t.text);
                    let (response, inner) = MenuButton::new(label).ui(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let cx = MenuCx {
                            studio,
                            t: &t,
                            show_keys,
                            parent: None,
                        };
                        menu_contents(ui, &cx, &menu.entries)
                    });
                    if keys.open_top == Some(index) {
                        Popup::open_id(ui.ctx(), Popup::default_response_id(&response));
                    }
                    if keys.armed == Some(index) {
                        armed_rect = Some(response.rect);
                    }
                    if let Some(inner) = inner {
                        shown_top = Some(index);
                        if let Some(command) = inner.inner {
                            clicked = Some(command);
                        }
                    }
                }
            });
        });
    if let Some(rect) = armed_rect {
        ui.painter_at(rect.expand(2.0)).rect_stroke(
            rect.shrink(1.0),
            0.0,
            Stroke::new(1.5, t.accent),
            egui::StrokeKind::Inside,
        );
    }

    // Menu contents may have asked for focus or a switch through the shared state.
    let mut keys = load(&ctx);
    let requested = keys.open_top.take();
    if keys.switch_top != 0 && !menus.is_empty() {
        if let Some(current) = shown_top.or(keys.shown_top) {
            let n = menus.len() as i32;
            let next = (current as i32 + keys.switch_top).rem_euclid(n) as usize;
            keys.open_top = Some(next);
            keys.focus_first = true;
        }
        keys.switch_top = 0;
    }
    keys.shown_top = shown_top;
    if shown_top.is_none() && requested.is_none() && keys.open_top.is_none() && keys.armed.is_none()
    {
        keys.keyboard = false;
        keys.focus_first = false;
    }
    if shown_top.is_some() {
        keys.armed = None;
    }
    store(&ctx, keys);

    if let Some((command, args)) = clicked {
        studio
            .queue
            .push(None, HostRequest::ExecuteCommand { command, args });
    }
}

/// Alt / F10 / Alt+letter handling for the bar itself.
fn top_level_keys(ctx: &egui::Context, keys: &mut KeyState, tops: &[Mnemonic]) {
    let (alt, pressed, pointer) = ctx.input(|i| {
        let pressed: Vec<(Key, Modifiers)> = i
            .events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect();
        (i.modifiers.alt, pressed, i.pointer.any_pressed())
    });
    let menu_open = keys.shown_top.is_some();
    let n = tops.len();
    let open = |keys: &mut KeyState, index: usize| {
        keys.open_top = Some(index);
        keys.armed = None;
        keys.keyboard = true;
        keys.focus_first = true;
    };

    // Alt tap toggles the highlighted bar.
    if alt && !keys.alt_down {
        keys.alt_clean = true;
    }
    if alt && (!pressed.is_empty() || pointer) {
        keys.alt_clean = false;
    }
    if !alt && keys.alt_down && keys.alt_clean {
        if keys.armed.is_some() || menu_open {
            keys.armed = None;
            Popup::close_all(ctx);
        } else if n > 0 {
            keys.armed = Some(0);
            keys.keyboard = true;
        }
    }
    keys.alt_down = alt;
    if pointer && keys.armed.is_some() {
        keys.armed = None;
    }

    for (key, modifiers) in pressed {
        // Alt+letter (not AltGr, which arrives as Ctrl+Alt) opens a top menu.
        if modifiers.alt && !modifiers.ctrl && !modifiers.command && !modifiers.shift {
            if let Some(c) = mnemonic::key_to_char(key)
                && let Some(index) = tops.iter().position(|m| m.key_char() == Some(c))
            {
                ctx.input_mut(|i| i.consume_key(modifiers, key));
                open(keys, index);
            }
            continue;
        }
        if key == Key::F10 && modifiers.is_none() {
            ctx.input_mut(|i| i.consume_key(modifiers, key));
            if keys.armed.is_some() || menu_open {
                keys.armed = None;
                Popup::close_all(ctx);
            } else if n > 0 {
                keys.armed = Some(0);
                keys.keyboard = true;
            }
            continue;
        }
        let Some(armed) = keys.armed else { continue };
        if !modifiers.is_none() {
            continue;
        }
        let consume = |ctx: &egui::Context| ctx.input_mut(|i| i.consume_key(modifiers, key));
        match key {
            Key::Escape => {
                consume(ctx);
                keys.armed = None;
                keys.keyboard = false;
            }
            Key::ArrowLeft => {
                consume(ctx);
                keys.armed = Some((armed + n - 1) % n.max(1));
            }
            Key::ArrowRight => {
                consume(ctx);
                keys.armed = Some((armed + 1) % n.max(1));
            }
            Key::ArrowDown | Key::Enter | Key::Space => {
                consume(ctx);
                open(keys, armed);
            }
            _ => {
                if let Some(c) = mnemonic::key_to_char(key)
                    && let Some(index) = tops.iter().position(|m| m.key_char() == Some(c))
                {
                    consume(ctx);
                    open(keys, index);
                }
            }
        }
    }
}

fn top_label(ui: &Ui, m: &Mnemonic, show_keys: bool, underline: Color32) -> WidgetText {
    let font = egui::FontSelection::Style(TextStyle::Button).resolve(ui.style());
    let mut job = LayoutJob::default();
    for (i, c) in m.text.chars().enumerate() {
        let mut format = TextFormat::simple(font.clone(), Color32::PLACEHOLDER);
        if show_keys && m.key == Some(i) {
            format.underline = Stroke::new(1.0, underline);
        }
        job.append(&c.to_string(), 0.0, format);
    }
    WidgetText::LayoutJob(job.into())
}

struct MenuCx<'a> {
    studio: &'a Studio,
    t: &'a ThemeTokens,
    show_keys: bool,
    /// The parent menu's root id and the row that opened this sub menu.
    parent: Option<(Id, Id)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Command,
    Submenu,
}

struct Row {
    label: Arc<Galley>,
    key: Option<usize>,
    key_char: Option<char>,
    shortcut: Option<Arc<Galley>>,
    icon: Option<Arc<Galley>>,
    checked: bool,
    enabled: bool,
    kind: Kind,
}

fn galley(ui: &Ui, text: &str) -> Arc<Galley> {
    WidgetText::from(text).into_galley(
        ui,
        Some(TextWrapMode::Extend),
        f32::INFINITY,
        TextStyle::Button,
    )
}

fn rows_id(root: Id) -> Id {
    root.with("openstudio.menu.rows")
}

fn menu_contents(
    ui: &mut Ui,
    cx: &MenuCx<'_>,
    entries: &[MenuEntry],
) -> Option<(CommandId, Value)> {
    let ctx = ui.ctx().clone();
    let studio = cx.studio;

    // Visible entries and their labels, then access keys over the visible ones.
    let mut raw: Vec<Option<(String, Kind)>> = Vec::with_capacity(entries.len());
    for entry in entries {
        raw.push(match entry {
            MenuEntry::Command(item) => {
                let state = studio.command_state(&item.command, &item.args);
                state.visible.then(|| {
                    let label = item
                        .label
                        .clone()
                        .unwrap_or_else(|| studio.command_title(&item.command));
                    (label, Kind::Command)
                })
            }
            MenuEntry::Submenu(node) => Some((node.label.clone(), Kind::Submenu)),
            MenuEntry::Separator => None,
        });
    }
    let labels: Vec<&str> = raw.iter().flatten().map(|(l, _)| l.as_str()).collect();
    let mut keys_iter = mnemonic::assign(&labels).into_iter();

    let mut rows: Vec<Option<Row>> = Vec::with_capacity(entries.len());
    let mut width: f32 = 200.0;
    for (entry, raw) in entries.iter().zip(&raw) {
        let Some((_, kind)) = raw else {
            rows.push(None);
            continue;
        };
        let m = keys_iter.next().expect("one mnemonic per visible row");
        let row = match entry {
            MenuEntry::Command(item) => {
                let state = studio.command_state(&item.command, &item.args);
                let shortcut = studio.shortcut_text(&ctx, &item.command, &item.args);
                Row {
                    label: galley(ui, &m.text),
                    key: m.key,
                    key_char: m.key_char(),
                    shortcut: shortcut.map(|s| galley(ui, &s)),
                    icon: studio.command_icon(&item.command).map(|i| galley(ui, &i)),
                    checked: state.checked == Some(true),
                    enabled: state.enabled,
                    kind: *kind,
                }
            }
            _ => Row {
                label: galley(ui, &m.text),
                key: m.key,
                key_char: m.key_char(),
                shortcut: None,
                icon: None,
                checked: false,
                enabled: true,
                kind: *kind,
            },
        };
        let w = ICON_COLUMN
            + row.label.size().x
            + row.shortcut.as_ref().map_or(0.0, |s| s.size().x + 32.0)
            + 36.0;
        width = width.max(w);
        rows.push(Some(row));
    }

    // Keyboard: only the deepest open menu reacts. A sub menu that was open last frame
    // keeps `open_item` set; egui clears it when the sub menu stopped showing.
    let root = egui::containers::menu::find_menu_root(ui).id;
    let deepest = MenuState::from_ui(ui, |s, _| s.open_item.is_none());
    let row_ids: Vec<Id> = ctx.data(|d| d.get_temp(rows_id(root))).unwrap_or_default();
    let visible: Vec<&Row> = rows.iter().flatten().collect();
    let mut result = None;
    let mut open_sub: Option<Id> = None;
    if deepest && row_ids.len() == visible.len() {
        result = menu_keys(ui, cx, entries, &rows, &visible, &row_ids, &mut open_sub);
    }
    if let Some(row) = open_sub {
        // Opened before the sub menu is drawn, so it shows this frame. egui forgets an
        // open sub menu that was never shown, so mark it shown first (as egui does).
        let sub = SubMenu::id_from_widget_id(row);
        MenuState::mark_shown(&ctx, sub);
        MenuState::from_ui(ui, |s, _| s.open_item = Some(sub));
    }

    let mut previous_was_item = false;
    let mut ids = Vec::with_capacity(visible.len());
    let mut responses = Vec::with_capacity(visible.len());
    for (entry, row) in entries.iter().zip(&rows) {
        match (entry, row) {
            (MenuEntry::Separator, _) => {
                if previous_was_item {
                    separator(ui, width, cx.t);
                }
                previous_was_item = false;
            }
            (MenuEntry::Command(item), Some(row)) => {
                let response = paint_row(ui, width, row, false, cx);
                lock_arrows(ui, &response);
                if row.enabled && response.clicked() {
                    result = Some((item.command.clone(), item.args.clone()));
                    ui.close();
                }
                ids.push(response.id);
                responses.push((response, row.enabled));
                previous_was_item = true;
            }
            (MenuEntry::Submenu(node), Some(row)) => {
                let response = paint_row(ui, width, row, true, cx);
                lock_arrows(ui, &response);
                if response.clicked() && !response.clicked_by(egui::PointerButton::Primary) {
                    with_keys(&ctx, |k| k.focus_first = true);
                }
                let child = MenuCx {
                    studio,
                    t: cx.t,
                    show_keys: cx.show_keys,
                    parent: Some((root, response.id)),
                };
                if let Some(inner) = SubMenu::new().show(ui, &response, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    menu_contents(ui, &child, &node.entries)
                }) && let Some(command) = inner.inner
                {
                    result = Some(command);
                }
                ids.push(response.id);
                responses.push((response, row.enabled));
                previous_was_item = true;
            }
            _ => {}
        }
    }
    ctx.data_mut(|d| d.insert_temp(rows_id(root), ids));

    // A menu just opened from the keyboard: focus its first item.
    let still_deepest = MenuState::from_ui(ui, |s, _| s.open_item.is_none());
    if still_deepest && load(&ctx).focus_first {
        if let Some((response, _)) = responses.iter().find(|(_, enabled)| *enabled) {
            response.request_focus();
        }
        with_keys(&ctx, |k| k.focus_first = false);
    }
    result
}

/// Arrow keys move between menu rows, not geometrically across the window.
fn lock_arrows(ui: &Ui, response: &Response) {
    if response.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    tab: true,
                    escape: false,
                },
            );
        });
    }
}

fn with_keys(ctx: &egui::Context, f: impl FnOnce(&mut KeyState)) {
    let mut k = load(ctx);
    f(&mut k);
    store(ctx, k);
}

/// Letters, arrows and Left/Right for the deepest open menu. `row_ids` are last frame's
/// row widget ids (stable between frames).
fn menu_keys(
    ui: &Ui,
    cx: &MenuCx<'_>,
    entries: &[MenuEntry],
    rows: &[Option<Row>],
    visible: &[&Row],
    row_ids: &[Id],
    open_sub: &mut Option<Id>,
) -> Option<(CommandId, Value)> {
    let ctx = ui.ctx();
    let pressed: Vec<Key> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.is_none() || *modifiers == Modifiers::ALT => Some(*key),
                _ => None,
            })
            .collect()
    });
    if pressed.is_empty() {
        return None;
    }
    let focused = ctx.memory(|m| m.focused());
    let at = focused.and_then(|f| row_ids.iter().position(|id| *id == f));
    let enabled: Vec<usize> = (0..visible.len()).filter(|&i| visible[i].enabled).collect();
    // Visible row index -> entry, for running commands.
    let entry_of = |vi: usize| {
        entries
            .iter()
            .zip(rows)
            .filter(|(_, r)| r.is_some())
            .nth(vi)
            .map(|(e, _)| e)
    };
    let consume = |key: Key| {
        ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, key) || i.consume_key(Modifiers::ALT, key)
        });
    };
    with_keys(ctx, |k| k.keyboard = true);
    for key in pressed {
        match key {
            Key::ArrowDown | Key::ArrowUp if !enabled.is_empty() => {
                consume(key);
                let pos = at.and_then(|a| enabled.iter().position(|&e| e == a));
                let next = match (key, pos) {
                    (Key::ArrowDown, Some(p)) => enabled[(p + 1) % enabled.len()],
                    (Key::ArrowUp, Some(p)) => enabled[(p + enabled.len() - 1) % enabled.len()],
                    (Key::ArrowDown, None) => enabled[0],
                    _ => enabled[enabled.len() - 1],
                };
                ctx.memory_mut(|m| m.request_focus(row_ids[next]));
            }
            Key::ArrowRight => {
                consume(key);
                match at {
                    Some(a) if visible[a].kind == Kind::Submenu => {
                        *open_sub = Some(row_ids[a]);
                        with_keys(ctx, |k| k.focus_first = true);
                    }
                    _ => with_keys(ctx, |k| k.switch_top = 1),
                }
            }
            Key::ArrowLeft => {
                consume(key);
                match cx.parent {
                    Some((parent_root, parent_row)) => {
                        MenuState::from_id(ctx, parent_root, |s| s.open_item = None);
                        ctx.memory_mut(|m| m.request_focus(parent_row));
                    }
                    None => with_keys(ctx, |k| k.switch_top = -1),
                }
            }
            _ => {
                let Some(c) = mnemonic::key_to_char(key) else {
                    continue;
                };
                let Some(vi) = (0..visible.len())
                    .find(|&i| visible[i].enabled && visible[i].key_char == Some(c))
                else {
                    continue;
                };
                consume(key);
                match (visible[vi].kind, entry_of(vi)) {
                    (Kind::Command, Some(MenuEntry::Command(item))) => {
                        ui.close();
                        return Some((item.command.clone(), item.args.clone()));
                    }
                    (Kind::Submenu, _) => {
                        *open_sub = Some(row_ids[vi]);
                        ctx.memory_mut(|m| m.request_focus(row_ids[vi]));
                        with_keys(ctx, |k| k.focus_first = true);
                    }
                    _ => {}
                }
            }
        }
    }
    None
}

fn separator(ui: &mut Ui, width: f32, t: &ThemeTokens) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 7.0), Sense::hover());
    ui.painter().hline(
        (rect.left() + ICON_COLUMN)..=rect.right() - 2.0,
        rect.center().y,
        Stroke::new(1.0, t.separator),
    );
}

fn paint_row(ui: &mut Ui, width: f32, row: &Row, submenu: bool, cx: &MenuCx<'_>) -> Response {
    let t = cx.t;
    let sense = if row.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), sense);
    let text = row.label.text().to_owned();
    if row.checked {
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, row.enabled, true, &text)
        });
    } else {
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, row.enabled, &text)
        });
    }
    let highlighted = row.enabled && (response.hovered() || response.has_focus());
    let painter = ui.painter();
    if highlighted {
        painter.rect_filled(rect, 0.0, t.menu_hover_bg);
    }
    let color = if !row.enabled {
        t.text_disabled
    } else if highlighted {
        t.menu_hover_text
    } else {
        t.text
    };
    let icon_rect = Rect::from_min_size(rect.min, vec2(ICON_COLUMN, ROW_HEIGHT));
    if row.checked {
        let check_box = Rect::from_center_size(icon_rect.center(), vec2(18.0, 18.0));
        painter.rect_filled(check_box, 0.0, t.selection_inactive_bg);
        painter.rect_stroke(
            check_box,
            0.0,
            Stroke::new(1.0, t.accent),
            egui::StrokeKind::Inside,
        );
        icons::paint(painter, check_box, Glyph::Check, color);
    } else if let Some(icon) = &row.icon {
        let pos = icon_rect.center() - icon.size() / 2.0;
        painter.galley(pos, icon.clone(), color);
    }
    let label_pos = pos2(
        rect.left() + ICON_COLUMN,
        rect.center().y - row.label.size().y / 2.0,
    );
    painter.galley(label_pos, row.label.clone(), color);
    if cx.show_keys
        && let Some(i) = row.key
    {
        let a = row.label.pos_from_cursor(CCursor::new(i));
        let b = row.label.pos_from_cursor(CCursor::new(i + 1));
        let y = label_pos.y + a.bottom() - 1.0;
        painter.hline(
            (label_pos.x + a.left())..=(label_pos.x + b.left()),
            y,
            Stroke::new(1.0, color),
        );
    }
    if let Some(shortcut) = &row.shortcut {
        let pos = pos2(
            rect.right() - 16.0 - shortcut.size().x,
            rect.center().y - shortcut.size().y / 2.0,
        );
        let shortcut_color = if row.enabled {
            t.text_weak
        } else {
            t.text_disabled
        };
        painter.galley(pos, shortcut.clone(), shortcut_color);
    }
    if submenu {
        let arrow =
            Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(10.0, 10.0));
        icons::paint(painter, arrow, Glyph::ChevronRight, color);
    }
    response
}
