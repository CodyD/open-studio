//! UI-toolkit independent data model of OpenStudio.
//!
//! This crate contains everything that describes a studio without drawing it: plugin
//! manifests and their contributions (tool windows, documents, commands, menus, settings),
//! the serializable window layout, the undo history, workspace profiles and the request
//! protocol between plugins and the host. It has no dependency on egui so that it can form the boundary for
//! future out-of-process or WASM plugins.

#![warn(missing_docs)]

mod ai;
mod command;
mod error;
mod history;
mod ids;
mod keychord;
mod layout;
mod manifest;
mod menu;
mod profile;
mod project;
mod request;
mod settings;

pub use ai::{
    AiPolicy, AiToolDescriptor, AiToolInfo, AiToolResponse, ContextContent, ContextItem,
    Permission, PluginAiPolicy, ToolAccess, ToolCall, ToolOutcome, ToolOverride, ToolResult,
};
pub use command::{CommandDescriptor, CommandState, Handled};
pub use error::CoreError;
pub use history::{DEFAULT_HISTORY_LIMIT, History, HistoryEntry};
pub use ids::{
    AiToolId, BUILTIN_PREFIX, CommandId, DocumentTypeId, InstanceId, MenuPath, PluginId, ProfileId,
    StatusItemId, ThemeId, ToolWindowId,
};
pub use keychord::{KeyBinding, KeyChord, ParsedChord};
pub use layout::{
    AutoHideGroupSnapshot, DockEdge, FloatingSnapshot, HiddenPane, LAYOUT_VERSION, LayoutBuilder,
    LayoutNode, LayoutSnapshot, PaneRef, RestoreAnchor, SplitAnchor, SplitAxis, SplitDir,
    default_edge_size, sanitize_fraction,
};
pub use manifest::{
    Contributions, DefaultDock, DocumentTypeDescriptor, PluginManifest, StatusAlign,
    StatusItemDescriptor, ToolWindowDescriptor, ViewMenuPlacement,
};
pub use menu::{
    MenuCommand, MenuDescriptor, MenuEntry, MenuItem, MenuModel, MenuNode, ToolbarItem, order,
};
pub use profile::{
    AccessibilitySettings, PROFILE_VERSION, Profile, ProjectType, StudioSettings, ViewState,
};
pub use project::{PROJECT_FORMAT, PROJECT_VERSION, ProjectCx, ProjectFile};
pub use request::{HostRequest, NotifyLevel};
pub use settings::{SettingDescriptor, SettingKind, default_settings, effective_settings};

/// Re-export of `serde_json` so plugins can build arguments and settings without adding it.
pub use serde_json;
