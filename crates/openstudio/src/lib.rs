#![warn(missing_docs)]
#![doc = include_str!("../README.md")]

pub mod chrome;
pub(crate) mod dialogs;
pub mod dock;
pub mod host;
pub mod hot_reload;
pub mod persist;
pub mod plugin;
pub mod studio;
pub mod theme;
pub mod widgets;

pub use openstudio_core::*;

pub use egui;
pub use egui_dock;
pub use egui_extras;

pub use dock::{DockEngine, PaneLocation, ShowOutcome};
pub use host::{ActivationReport, PluginHost};
pub use hot_reload::HotReload;
pub use persist::{ProfileStore, Storage};
pub use plugin::{
    Plugin, PluginCx, PluginError, QueuedRequest, RequestQueue, TOOL_PADDING, ToolQuery, View,
    ViewCx, next_request_id,
};
pub use studio::{ApprovalDecision, Studio, StudioBuilder, StudioError, WORKSPACE_TOOL, cmd};
pub use theme::{Theme, ThemeTokens};

/// Compiles and runs every code block of the plugin developer guide as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/plugin-development.md")]
pub struct PluginDevelopmentGuide;
