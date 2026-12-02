//! Development hot reload: the app side of `tools/hot-reload` (`openstudio-hot`).
//!
//! The launcher builds the app, runs a copy of it, watches the sources and, after a successful
//! rebuild, asks the running app to step aside by creating a signal file (named in
//! `OPENSTUDIO_HOT_RELOAD`). The app then saves its workspace (layout, open documents, undo
//! history), writes its window position and size next to the signal and closes. The launcher
//! starts the new build, which reopens the same workspace in the same window rectangle.
//!
//! Outside the launcher [`HotReload`] does nothing.
//!
//! ```ignore
//! struct App { studio: Studio, hot: HotReload }
//! impl eframe::App for App {
//!     fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
//!         self.studio.show(ui);
//!         self.hot.poll(ui.ctx(), &mut self.studio);
//!     }
//! }
//! // and: viewport: HotReload::restore_viewport(egui::ViewportBuilder::default()...)
//! ```

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::Studio;

/// Names the signal file; set by the launcher.
pub const SIGNAL_ENV: &str = "OPENSTUDIO_HOT_RELOAD";
/// `x,y,w,h` of the previous instance's window (points); set by the launcher.
pub const WINDOW_ENV: &str = "OPENSTUDIO_HOT_RELOAD_WINDOW";

/// Watches for the launcher's reload signal. See the module docs.
pub struct HotReload {
    signal: Option<PathBuf>,
    last_check: Instant,
    closing: bool,
}

impl Default for HotReload {
    fn default() -> Self {
        Self::from_env()
    }
}

impl HotReload {
    /// Active when the app runs under the launcher.
    pub fn from_env() -> Self {
        Self {
            signal: std::env::var_os(SIGNAL_ENV).map(PathBuf::from),
            last_check: Instant::now(),
            closing: false,
        }
    }

    /// Whether the app runs under the launcher.
    pub fn active(&self) -> bool {
        self.signal.is_some()
    }

    /// Call once per frame after showing the studio. When the launcher asks for a reload, saves
    /// the workspace, records the window rectangle and closes the window. Returns true then.
    pub fn poll(&mut self, ctx: &egui::Context, studio: &mut Studio) -> bool {
        let Some(signal) = &self.signal else {
            return false;
        };
        if self.closing {
            return true;
        }
        // Keep checking while idle.
        ctx.request_repaint_after(Duration::from_millis(300));
        if self.last_check.elapsed() < Duration::from_millis(250) {
            return false;
        }
        self.last_check = Instant::now();
        if !signal.exists() {
            return false;
        }
        studio.save();
        let rect = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
        if let (Some(outer), Some(inner)) = rect {
            let line = format!(
                "{},{},{},{}",
                outer.min.x,
                outer.min.y,
                inner.width(),
                inner.height()
            );
            let _ = std::fs::write(signal.with_extension("window"), line);
        }
        self.closing = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        true
    }

    /// Puts the window where the previous instance had it (under the launcher only).
    pub fn restore_viewport(builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
        let Some(value) = std::env::var_os(WINDOW_ENV) else {
            return builder;
        };
        let v: Vec<f32> = value
            .to_string_lossy()
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .collect();
        match v[..] {
            [x, y, w, h] if w > 100.0 && h > 100.0 => {
                builder.with_position([x, y]).with_inner_size([w, h])
            }
            _ => builder,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inactive_without_the_launcher() {
        // The test runner never sets the variable.
        if std::env::var_os(SIGNAL_ENV).is_none() {
            assert!(!HotReload::from_env().active());
        }
    }
}
