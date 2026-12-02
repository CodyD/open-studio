//! Docking: layout engine on top of egui_dock plus the auto-hide (unpin) machinery.

mod engine;

pub use engine::{AutoHideGroup, DockEngine, PaneLocation, ShowOutcome};
