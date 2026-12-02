//! Requests a plugin or view sends to the host.
//!
//! Plugins never mutate the studio directly. They enqueue [`HostRequest`]s which the studio
//! processes after the current frame. Because requests are plain serializable data, the same
//! protocol can be spoken by an out-of-process or WASM plugin.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CommandId, DocumentTypeId, InstanceId, PaneRef, StatusItemId, ToolCall, ToolWindowId};

/// Severity of a notification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotifyLevel {
    /// Informational.
    #[default]
    Info,
    /// Success.
    Success,
    /// Warning.
    Warning,
    /// Error.
    Error,
}

/// Something a plugin asks the studio to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "snake_case")]
pub enum HostRequest {
    /// Execute a command.
    ExecuteCommand {
        /// Command id.
        command: CommandId,
        /// Arguments.
        #[serde(default)]
        args: Value,
    },
    /// Show (open, un-hide or focus) a tool window.
    ShowToolWindow {
        /// Tool window id.
        id: ToolWindowId,
        /// Instance; `None` picks the singleton or a new instance for multi-instance windows.
        #[serde(default)]
        instance: Option<InstanceId>,
    },
    /// Open (or focus) a document.
    OpenDocument {
        /// Document type.
        doc_type: DocumentTypeId,
        /// Document identity.
        uri: String,
        /// Data handed to `create_view`.
        #[serde(default)]
        init: Value,
    },
    /// Close a view (documents) or hide it (tool windows).
    CloseView {
        /// The view.
        pane: PaneRef,
    },
    /// Broadcast an event to every active plugin and view.
    Publish {
        /// Topic, e.g. `"work-item.selected"`.
        topic: String,
        /// Payload.
        #[serde(default)]
        payload: Value,
    },
    /// Set the text of a status bar item.
    SetStatus {
        /// Item id.
        id: StatusItemId,
        /// Text; empty hides the item.
        text: String,
        /// Tooltip.
        #[serde(default)]
        tooltip: Option<String>,
    },
    /// Show a message in the status bar / notification log.
    Notify {
        /// Severity.
        level: NotifyLevel,
        /// Message.
        message: String,
    },
    /// Replace the sender's settings in the active profile.
    UpdateSettings {
        /// New settings object.
        settings: Value,
    },
    /// Record an action the user can undo. It becomes the next entry of Edit > Undo and
    /// the redo stack is discarded. Undo / redo call the sender's `Plugin::undo` /
    /// `Plugin::redo` with the entry.
    PushHistory {
        /// What the user did, e.g. "Add Event" (shown as "Undo Add Event").
        label: String,
        /// Whatever the plugin needs to undo and redo the action. Saved with the project.
        #[serde(default)]
        data: Value,
    },
    /// Remove the sender's newest undo entry (to merge it into a new one, or because the
    /// action could not be completed).
    PopHistory,
    /// Remove the sender's oldest undo entry.
    DequeueHistory,
    /// Remove every undo and redo entry of the sender.
    ClearHistory,
    /// Invoke AI tools of any plugin, subject to the workspace AI policy. The answer arrives
    /// as one or more `AiToolResponse`s carrying the same request id.
    InvokeAiTools {
        /// Caller-chosen request id, echoed in `AiToolResponse::request`.
        request_id: u64,
        /// Calls to make.
        #[serde(default)]
        calls: Vec<ToolCall>,
        /// Also call every ambient read tool.
        #[serde(default)]
        include_ambient: bool,
    },
}
