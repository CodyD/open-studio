//! Accessibility preferences: theme override, interface scale, motion, focus and
//! scroll bar visibility. They are the user's, not a workspace's, so they live in the
//! store's state file and apply in every workspace.

use egui::{Color32, Id, LayerId, Order, Stroke, StrokeKind};

use super::Studio;
use crate::{AccessibilitySettings, ThemeId};

impl Studio {
    /// The accessibility preferences.
    pub fn accessibility(&self) -> &AccessibilitySettings {
        self.store.accessibility()
    }

    /// Changes the accessibility preferences (saved immediately, applied next frame).
    pub fn set_accessibility(&mut self, settings: AccessibilitySettings) {
        if let Err(e) = self.store.set_accessibility(&settings) {
            self.notify(
                crate::NotifyLevel::Error,
                format!("Could not save accessibility settings: {e}"),
            );
        }
        self.apply_effective_theme();
        self.zoom_dirty = true;
        self.style_dirty = true;
        self.menu_dirty = true;
    }

    /// The theme in use: the accessibility override, else the workspace's.
    pub(crate) fn effective_theme_id(&self) -> ThemeId {
        self.store
            .accessibility()
            .theme
            .clone()
            .filter(|id| self.themes.iter().any(|t| &t.id == id))
            .unwrap_or_else(|| self.profile.theme.clone())
    }

    pub(crate) fn apply_effective_theme(&mut self) {
        let id = self.effective_theme_id();
        if let Some(theme) = self.themes.iter().find(|t| t.id == id) {
            self.theme = theme.clone();
            self.style_dirty = true;
        }
    }

    /// The zoom factor egui should use: workspace zoom times the accessibility scale.
    pub(crate) fn effective_zoom(&self) -> f32 {
        self.profile.studio.zoom * self.store.accessibility().scale()
    }

    /// Accessibility adjustments on top of the theme's style.
    pub(crate) fn apply_accessibility_style(&self, ctx: &egui::Context) {
        let a = self.store.accessibility().clone();
        ctx.all_styles_mut(|style| {
            if a.reduce_motion {
                style.animation_time = 0.0;
                style.scroll_animation = egui::style::ScrollAnimation::none();
            }
            if a.wide_scrollbars {
                style.spacing.scroll = egui::style::ScrollStyle::solid();
                style.spacing.scroll.bar_width = 16.0;
                style.spacing.scroll.handle_min_length = 24.0;
            }
            if a.strong_focus {
                style.visuals.text_cursor.stroke.width = 3.0;
            }
        });
    }

    /// Draws a thick two-tone ring around the widget with keyboard focus.
    pub(crate) fn paint_focus_ring(&self, ctx: &egui::Context) {
        if !self.store.accessibility().strong_focus {
            return;
        }
        let Some(id) = ctx.memory(|m| m.focused()) else {
            return;
        };
        let Some(response) = ctx.read_response(id) else {
            return;
        };
        let rect = response.rect;
        if !rect.is_positive() {
            return;
        }
        let t = &self.theme.tokens;
        let ring = if self.theme.high_contrast {
            t.accent
        } else {
            t.input_focus_border
        };
        // An inner line in the opposite tone keeps the ring visible on any background.
        let inner = if self.theme.dark {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        let painter = ctx.layer_painter(LayerId::new(
            Order::Tooltip,
            Id::new("openstudio.focus_ring"),
        ));
        painter.rect_stroke(
            rect.expand(3.0),
            2.0,
            Stroke::new(3.0, ring),
            StrokeKind::Middle,
        );
        painter.rect_stroke(
            rect.expand(1.0),
            1.0,
            Stroke::new(1.0, inner),
            StrokeKind::Middle,
        );
    }
}
