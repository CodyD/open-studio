//! Visual Studio-style themes and their mapping onto egui and egui_dock styles.

mod fonts;
mod presets;
mod tokens;

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};
use egui_dock::{TabInteractionStyle, TabStyle};

pub use fonts::install_system_fonts;
pub use presets::{
    HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, VS_BLUE, VS_DARK, VS_LIGHT, VS2022_DARK,
    builtin_themes, high_contrast_dark, high_contrast_light, vs_blue, vs_dark, vs_light,
    vs2022_dark,
};
pub use tokens::{ThemeTokens, hex};

use crate::ThemeId;

/// Height of every tab strip.
pub const TAB_BAR_HEIGHT: f32 = 24.0;
/// Width reserved at the right of each tab strip for the window buttons.
pub const TAB_BAR_BUTTONS_WIDTH: f32 = 60.0;
/// Height of the menu bar.
pub const MENU_BAR_HEIGHT: f32 = 24.0;
/// Height of the toolbar.
pub const TOOLBAR_HEIGHT: f32 = 28.0;
/// Height of the status bar.
pub const STATUS_BAR_HEIGHT: f32 = 22.0;
/// Thickness of the auto-hide tab strips.
pub const AUTOHIDE_STRIP_SIZE: f32 = 24.0;

/// A named color theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Unique id.
    pub id: ThemeId,
    /// Display name.
    pub name: String,
    /// Whether text is light on dark backgrounds.
    pub dark: bool,
    /// A high contrast theme: thick outlines, no shadows.
    pub high_contrast: bool,
    /// Colors.
    pub tokens: ThemeTokens,
}

impl Theme {
    /// Applies the theme to every egui style of `ctx`.
    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(if self.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.all_styles_mut(|style| self.apply_to_style(style));
    }

    /// Writes the theme into an egui [`egui::Style`].
    pub fn apply_to_style(&self, style: &mut egui::Style) {
        let t = &self.tokens;
        let mut v = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        v.override_text_color = None;
        v.weak_text_color = Some(t.text_weak);
        v.panel_fill = t.tool_bg;
        v.window_fill = t.popup_bg;
        v.window_stroke = Stroke::new(1.0, t.popup_border);
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = Shadow {
            offset: [2, 3],
            blur: 8,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark { 110 } else { 50 }),
        };
        v.popup_shadow = Shadow {
            offset: [2, 2],
            blur: 4,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark { 90 } else { 40 }),
        };
        v.window_highlight_topmost = false;
        v.extreme_bg_color = t.input_bg;
        v.text_edit_bg_color = Some(t.input_bg);
        v.faint_bg_color = blend(t.tool_bg, t.text, 0.04);
        v.code_bg_color = t.document_bg;
        v.selection.bg_fill = t.selection_bg;
        v.selection.stroke = Stroke::new(1.0, t.selection_text);
        v.hyperlink_color = t.link;
        v.warn_fg_color = t.warning;
        v.error_fg_color = t.error;
        v.striped = true;
        v.indent_has_left_vline = false;
        v.collapsing_header_frame = false;

        let zero = CornerRadius::ZERO;
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = t.tool_bg;
        w.noninteractive.weak_bg_fill = t.tool_bg;
        w.noninteractive.bg_stroke = Stroke::new(1.0, t.separator);
        w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
        w.noninteractive.corner_radius = zero;

        w.inactive.bg_fill = t.button_bg;
        w.inactive.weak_bg_fill = t.button_bg;
        w.inactive.bg_stroke = Stroke::new(1.0, t.button_border);
        w.inactive.fg_stroke = Stroke::new(1.0, t.text);
        w.inactive.corner_radius = zero;
        w.inactive.expansion = 0.0;

        w.hovered.bg_fill = t.button_hover_bg;
        w.hovered.weak_bg_fill = t.button_hover_bg;
        w.hovered.bg_stroke = Stroke::new(1.0, t.button_hover_border);
        w.hovered.fg_stroke = Stroke::new(1.0, t.menu_hover_text);
        w.hovered.corner_radius = zero;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = t.button_pressed_bg;
        w.active.weak_bg_fill = t.button_pressed_bg;
        w.active.bg_stroke = Stroke::new(1.0, t.accent);
        let strong = if self.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        w.active.fg_stroke = Stroke::new(1.0, strong);
        w.active.corner_radius = zero;
        w.active.expansion = 0.0;

        w.open.bg_fill = t.popup_bg;
        w.open.weak_bg_fill = t.menu_hover_bg;
        w.open.bg_stroke = Stroke::new(1.0, t.popup_border);
        w.open.fg_stroke = Stroke::new(1.0, t.text);
        w.open.corner_radius = zero;
        w.open.expansion = 0.0;

        if self.high_contrast {
            // Outlines carry the structure: thick borders, no soft shadows, and the
            // pressed text color on the bright pressed fill.
            v.window_stroke = Stroke::new(2.0, t.popup_border);
            v.window_shadow = Shadow::NONE;
            v.popup_shadow = Shadow::NONE;
            v.selection.stroke = Stroke::new(2.0, t.selection_text);
            v.striped = false;
            let w = &mut v.widgets;
            w.inactive.bg_stroke = Stroke::new(2.0, t.button_border);
            // egui draws slider rails and check box faces with `bg_fill`; black on black
            // would hide them. Mid grey is about 5:1 against both black and white.
            w.inactive.bg_fill = blend(t.text, t.tool_bg, 0.5);
            w.hovered.bg_stroke = Stroke::new(2.0, t.button_hover_border);
            w.active.bg_stroke = Stroke::new(2.0, t.accent);
            w.active.fg_stroke = Stroke::new(1.5, t.button_pressed_text);
            w.open.bg_stroke = Stroke::new(2.0, t.popup_border);
            w.hovered.fg_stroke = Stroke::new(1.5, t.menu_hover_text);
            w.inactive.fg_stroke = Stroke::new(1.5, t.text);
            w.noninteractive.fg_stroke = Stroke::new(1.5, t.text);
        }

        style.visuals = v;

        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(6.0, 4.0);
        s.button_padding = egui::vec2(6.0, 2.0);
        s.menu_margin = Margin::same(2);
        s.window_margin = Margin::same(6);
        s.interact_size.y = 20.0;
        s.icon_width = 13.0;
        s.icon_width_inner = 7.0;
        s.indent = 16.0;
        s.menu_width = 220.0;
        s.scroll.bar_width = 10.0;
        s.scroll.floating = true;

        style.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(16.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(12.5, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(12.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(10.5, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
        style.interaction.tooltip_delay = 0.4;
        style.interaction.selectable_labels = false;
    }

    /// Builds the egui_dock style for document tabs and the dock chrome.
    pub fn dock_style(&self, egui_style: &egui::Style) -> egui_dock::Style {
        let t = &self.tokens;
        let mut style = egui_dock::Style::from_egui(egui_style);
        style.dock_area_padding = None;
        style.main_surface_border_stroke = Stroke::NONE;
        style.main_surface_border_rounding = CornerRadius::ZERO;

        style.separator.width = 5.0;
        style.separator.extra_interact_width = 2.0;
        style.separator.color_idle = t.ide_bg;
        style.separator.color_hovered = t.border;
        style.separator.color_dragged = t.accent;

        style.tab_bar.bg_fill = t.tab_strip_bg;
        style.tab_bar.height = TAB_BAR_HEIGHT;
        style.tab_bar.inner_margin = Margin {
            left: 0,
            right: TAB_BAR_BUTTONS_WIDTH as i8,
            top: 0,
            bottom: 0,
        };
        style.tab_bar.corner_radius = CornerRadius::ZERO;
        style.tab_bar.hline_color = t.tab_underline;
        style.tab_bar.fill_tab_bar = false;
        style.tab_bar.show_scroll_bar_on_overflow = false;

        let tab = |bg: Color32, text: Color32| TabInteractionStyle {
            outline_color: Color32::TRANSPARENT,
            corner_radius: CornerRadius::ZERO,
            bg_fill: bg,
            text_color: text,
        };
        style.tab.active = tab(t.doc_tab_active_bg, t.doc_tab_active_text);
        style.tab.inactive = tab(t.doc_tab_inactive_bg, t.doc_tab_inactive_text);
        style.tab.focused = tab(t.tab_focused_bg, t.tab_focused_text);
        style.tab.hovered = tab(t.doc_tab_hover_bg, t.doc_tab_hover_text);
        style.tab.active_with_kb_focus = style.tab.active.clone();
        style.tab.inactive_with_kb_focus = style.tab.inactive.clone();
        style.tab.focused_with_kb_focus = style.tab.focused.clone();
        style.tab.tab_body.inner_margin = Margin::ZERO;
        style.tab.tab_body.stroke = Stroke::new(1.0, t.border);
        style.tab.tab_body.corner_radius = CornerRadius::ZERO;
        style.tab.tab_body.bg_fill = t.document_bg;
        style.tab.hline_below_active_tab_name = true;
        style.tab.spacing = 1.0;
        style.tab.minimum_width = Some(48.0);

        style.buttons.close_tab_color = t.text_weak;
        style.buttons.close_tab_active_color = t.text;
        style.buttons.close_tab_bg_fill = t.menu_hover_bg;

        style.overlay.selection_color = t.dock_preview.gamma_multiply(0.35);
        style.overlay.button_color = t.dock_target_bg;
        style.overlay.button_border_stroke = Stroke::new(1.0, t.dock_target_border);
        style.overlay.overlay_type = egui_dock::OverlayType::Widgets;
        style
    }

    /// Tab style for tool windows (VS tool window tabs differ from document tabs).
    pub fn tool_tab_style(&self, base: &TabStyle) -> TabStyle {
        let t = &self.tokens;
        let tab = |bg: Color32, text: Color32| TabInteractionStyle {
            outline_color: Color32::TRANSPARENT,
            corner_radius: CornerRadius::ZERO,
            bg_fill: bg,
            text_color: text,
        };
        let mut style = base.clone();
        style.active = tab(t.tool_tab_selected_bg, t.tool_tab_selected_text);
        style.inactive = tab(t.tab_strip_bg, t.tool_tab_text);
        style.hovered = tab(t.tool_tab_hover_bg, t.tool_tab_hover_text);
        style.focused = tab(t.caption_active_bg, t.caption_active_text);
        style.active_with_kb_focus = style.active.clone();
        style.inactive_with_kb_focus = style.inactive.clone();
        style.focused_with_kb_focus = style.focused.clone();
        style.tab_body.bg_fill = t.tool_bg;
        style
    }
}

/// Linear blend of two colors.
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}
