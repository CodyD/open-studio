//! The native plugin API.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::theme::{Theme, ThemeTokens};
use crate::{
    AiToolId, AiToolResponse, CommandId, CommandState, ContextItem, DocumentTypeId, Handled,
    HistoryEntry, HostRequest, InstanceId, NotifyLevel, PaneRef, PluginId, PluginManifest,
    ProjectCx, StatusItemId, ToolAccess, ToolCall, ToolWindowId,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A process-wide unique id for requests and tool calls.
pub fn next_request_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Where a view stands when one of its plugin's AI tools is invoked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolQuery {
    /// 0 for the most recently focused view of this kind (same document type or tool
    /// window), 1 for the one before, and so on.
    pub recency: usize,
    /// Whether the view currently has keyboard focus.
    pub focused: bool,
}

/// Error returned by a plugin that fails to activate.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PluginError(pub String);

impl PluginError {
    /// Creates an error with a message.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// A studio extension.
///
/// A plugin declares its contributions in [`manifest`](Plugin::manifest) and implements the
/// behaviour: creating views for its tool windows and documents and executing its commands.
/// Every callback receives a [`PluginCx`] through which it can ask the studio to do things.
///
/// Plugins are registered once by the host application; workspace profiles decide which of
/// them are active. A plugin that is deactivated keeps its Rust state, but its views are
/// dropped and its contributions disappear from the UI.
pub trait Plugin: 'static {
    /// Identity and contributions. Called once at registration.
    fn manifest(&self) -> PluginManifest;

    /// Called when a profile enabling the plugin becomes active.
    fn activate(&mut self, _cx: &mut PluginCx<'_>) -> Result<(), PluginError> {
        Ok(())
    }

    /// Called when the plugin is turned off.
    fn deactivate(&mut self, _cx: &mut PluginCx<'_>) {}

    /// Creates the view for one of the plugin's tool windows or documents.
    ///
    /// `init` is the value passed with `HostRequest::OpenDocument` or the state saved by
    /// [`View::save_state`] in a previous session (or `Null`).
    fn create_view(
        &mut self,
        pane: &PaneRef,
        init: &Value,
        cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>>;

    /// Executes one of the plugin's commands.
    fn execute(&mut self, _command: &CommandId, _args: &Value, _cx: &mut PluginCx<'_>) -> Handled {
        Handled::No
    }

    /// Current state (enabled / checked / visible) of one of the plugin's commands.
    fn command_state(&self, _command: &CommandId, _args: &Value) -> CommandState {
        CommandState::ENABLED
    }

    /// Receives events published with `HostRequest::Publish`.
    fn on_event(&mut self, _topic: &str, _payload: &Value, _cx: &mut PluginCx<'_>) {}

    /// Called when the plugin's settings change (Tools > Options or a profile switch).
    fn settings_changed(&mut self, _settings: &Value, _cx: &mut PluginCx<'_>) {}

    /// Called once per frame while the plugin is active, whether or not any of its views
    /// are visible. Use it to drive background work (poll channels from worker threads,
    /// advance state machines). Keep it cheap; call `ctx.request_repaint()` (or hand a
    /// clone of `ctx` to a worker) when there is more to do.
    fn tick(&mut self, _ctx: &egui::Context, _cx: &mut PluginCx<'_>) {}

    /// Classifies one call of an AI tool. Return a less dangerous access level than the
    /// declared one when the arguments allow it (a `SELECT` through a query tool is `Read`).
    /// `None` uses the declared access. Be conservative: anything you cannot prove harmless
    /// should keep the declared level.
    fn classify_tool_call(&self, _tool: &AiToolId, _args: &Value) -> Option<ToolAccess> {
        None
    }

    /// A human readable summary of a call, shown when the user is asked to approve it.
    fn describe_tool_call(&self, _tool: &AiToolId, _args: &Value) -> Option<String> {
        None
    }

    /// Runs one of the plugin's AI tools. Called after the studio checked the workspace AI
    /// policy, and only when none of the plugin's views answered the call.
    fn invoke_tool(
        &mut self,
        tool: &AiToolId,
        _args: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Result<Vec<ContextItem>, String> {
        Err(format!("the tool `{tool}` is not available right now"))
    }

    /// Receives answers to `HostRequest::InvokeAiTools` sent from `PluginCx`.
    fn on_ai_tool_response(&mut self, _response: &AiToolResponse, _cx: &mut PluginCx<'_>) {}

    /// This plugin's part of a project being saved (File > Save Project). `None`: the plugin
    /// keeps nothing in projects. Store paths with [`ProjectCx::relative`] so the project
    /// folder can be moved.
    fn save_project(&self, _project: &ProjectCx<'_>) -> Option<Value> {
        None
    }

    /// Restores this plugin's part of a project being opened. `state` is `None` for
    /// File > New Project, or when the file has nothing for this plugin: reset to a blank
    /// project then.
    fn load_project(
        &mut self,
        _state: Option<&Value>,
        _project: &ProjectCx<'_>,
        _cx: &mut PluginCx<'_>,
    ) {
    }

    /// The project was written to `project.path` (after [`Plugin::save_project`]).
    fn project_saved(&mut self, _project: &ProjectCx<'_>) {}

    /// Whether the project has changes not yet saved (shown as `*` in the window title).
    fn project_dirty(&self) -> bool {
        false
    }

    /// Reverses an action this plugin recorded with [`PluginCx::push_history`] (Edit >
    /// Undo). History pushed while undoing is ignored, so a plugin that records changes by
    /// watching its own state should update its baseline here. An error leaves the entry
    /// where it was and is shown to the user.
    fn undo(&mut self, entry: &HistoryEntry, _cx: &mut PluginCx<'_>) -> Result<(), String> {
        Err(format!("\"{}\" cannot be undone", entry.label))
    }

    /// Repeats an action that was undone (Edit > Redo). Same rules as [`Plugin::undo`].
    fn redo(&mut self, entry: &HistoryEntry, _cx: &mut PluginCx<'_>) -> Result<(), String> {
        Err(format!("\"{}\" cannot be redone", entry.label))
    }
}

/// Left and right padding (points) the studio puts around a tool window's content, unless
/// its view opts out with [`View::padded`].
pub const TOOL_PADDING: i8 = 8;

/// The contents of a tool window or document tab.
pub trait View: 'static {
    /// Dynamic title; `None` uses the tool window title or document uri.
    fn title(&self) -> Option<String> {
        None
    }

    /// Draws the view.
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>);

    /// Commands are offered to the focused view first (e.g. "Execute" on the active query).
    fn on_command(&mut self, _command: &CommandId, _args: &Value, _cx: &mut ViewCx<'_>) -> Handled {
        Handled::No
    }

    /// State of a command while this view is focused; `None` defers to the plugin.
    fn command_state(&self, _command: &CommandId, _args: &Value) -> Option<CommandState> {
        None
    }

    /// Receives events published with `HostRequest::Publish`.
    fn on_event(&mut self, _topic: &str, _payload: &Value, _cx: &mut ViewCx<'_>) {}

    /// Unsaved changes; shown as `*` on the tab.
    fn is_dirty(&self) -> bool {
        false
    }

    /// State persisted with the workspace profile and passed back to `create_view`.
    fn save_state(&self) -> Option<Value> {
        None
    }

    /// Whether the studio should wrap the view in scroll areas `[horizontal, vertical]`.
    /// Views that scroll themselves (grids, editors) return `[false, false]`.
    fn scroll_bars(&self) -> [bool; 2] {
        [true, true]
    }

    /// Whether the studio pads a tool window's content on the left and right
    /// ([`TOOL_PADDING`](crate::TOOL_PADDING) each side). Views drawn edge to edge
    /// (canvases, terminals, full-width lists) return `false`. Documents are never padded.
    fn padded(&self) -> bool {
        true
    }

    /// Answers an AI tool call of this view's plugin from the view's own state (e.g. the
    /// text of the active editor). Views are asked in most-recently-focused order before
    /// the plugin; the first `Some` wins. Return `None` to let the next view or the plugin
    /// answer. The workspace AI policy has already been checked.
    fn invoke_tool(
        &mut self,
        _tool: &AiToolId,
        _args: &Value,
        _query: &ToolQuery,
        _cx: &mut ViewCx<'_>,
    ) -> Option<Result<Vec<ContextItem>, String>> {
        None
    }

    /// Receives answers to `HostRequest::InvokeAiTools` sent from this view's `ViewCx`.
    fn on_ai_tool_response(&mut self, _response: &AiToolResponse, _cx: &mut ViewCx<'_>) {}
}

/// A request together with the plugin (and view) that sent it.
#[derive(Clone, Debug, PartialEq)]
pub struct QueuedRequest {
    /// Sender; `None` for the host application.
    pub source: Option<PluginId>,
    /// The view that sent it, if it came from a `ViewCx`.
    pub pane: Option<PaneRef>,
    /// The request.
    pub request: HostRequest,
}

/// Requests waiting to be processed after the current frame.
#[derive(Clone, Debug, Default)]
pub struct RequestQueue {
    items: Vec<QueuedRequest>,
}

impl RequestQueue {
    /// Adds a request.
    pub fn push(&mut self, source: Option<PluginId>, request: HostRequest) {
        self.push_from(source, None, request);
    }

    /// Adds a request, remembering the view that sent it.
    pub fn push_from(
        &mut self,
        source: Option<PluginId>,
        pane: Option<PaneRef>,
        request: HostRequest,
    ) {
        self.items.push(QueuedRequest {
            source,
            pane,
            request,
        });
    }

    /// Takes all queued requests.
    pub fn drain(&mut self) -> Vec<QueuedRequest> {
        std::mem::take(&mut self.items)
    }

    /// `true` when nothing is queued.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

macro_rules! context_methods {
    () => {
        /// The calling plugin.
        pub fn plugin_id(&self) -> &PluginId {
            self.plugin_id
        }

        /// The plugin's effective settings for the active profile.
        pub fn settings_value(&self) -> &Value {
            self.settings
        }

        /// The plugin's settings deserialized into `T`.
        pub fn settings<T: DeserializeOwned>(&self) -> Option<T> {
            serde_json::from_value(self.settings.clone()).ok()
        }

        /// A single setting.
        pub fn setting(&self, key: &str) -> Option<&Value> {
            self.settings.get(key)
        }

        /// A string setting.
        pub fn setting_str(&self, key: &str) -> Option<&str> {
            self.settings.get(key).and_then(Value::as_str)
        }

        /// A boolean setting.
        pub fn setting_bool(&self, key: &str) -> Option<bool> {
            self.settings.get(key).and_then(Value::as_bool)
        }

        /// A numeric setting.
        pub fn setting_f64(&self, key: &str) -> Option<f64> {
            self.settings.get(key).and_then(Value::as_f64)
        }

        /// An integer setting.
        pub fn setting_i64(&self, key: &str) -> Option<i64> {
            self.settings.get(key).and_then(Value::as_i64)
        }

        /// The active theme.
        pub fn theme(&self) -> &Theme {
            self.theme
        }

        /// The active theme's colors.
        pub fn tokens(&self) -> &ThemeTokens {
            &self.theme.tokens
        }

        /// Queues a request for the studio.
        pub fn request(&mut self, request: HostRequest) {
            let pane = self.origin_pane();
            self.queue
                .push_from(Some(self.plugin_id.clone()), pane, request);
        }

        /// Invokes AI tools (of any plugin) under the workspace AI policy. Returns the request
        /// id; the answer arrives in `on_ai_tool_response` of the caller (this view, or the
        /// plugin when called from a `PluginCx`).
        pub fn invoke_ai_tools(&mut self, calls: Vec<ToolCall>, include_ambient: bool) -> u64 {
            let request_id = next_request_id();
            let calls = calls
                .into_iter()
                .map(|mut call| {
                    if call.id == 0 {
                        call.id = next_request_id();
                    }
                    call
                })
                .collect();
            self.request(HostRequest::InvokeAiTools {
                request_id,
                calls,
                include_ambient,
            });
            request_id
        }

        /// Executes a command after this frame.
        pub fn execute(&mut self, command: impl Into<CommandId>, args: Value) {
            self.request(HostRequest::ExecuteCommand {
                command: command.into(),
                args,
            });
        }

        /// Publishes an event to all active plugins and views.
        pub fn publish(&mut self, topic: &str, payload: Value) {
            self.request(HostRequest::Publish {
                topic: topic.to_owned(),
                payload,
            });
        }

        /// Shows a message in the status bar.
        pub fn notify(&mut self, level: NotifyLevel, message: impl Into<String>) {
            self.request(HostRequest::Notify {
                level,
                message: message.into(),
            });
        }

        /// Sets the text of one of the plugin's status bar items.
        pub fn set_status(&mut self, id: impl Into<StatusItemId>, text: impl Into<String>) {
            self.request(HostRequest::SetStatus {
                id: id.into(),
                text: text.into(),
                tooltip: None,
            });
        }

        /// Opens (or focuses) a document.
        pub fn open_document(
            &mut self,
            doc_type: impl Into<DocumentTypeId>,
            uri: impl Into<String>,
            init: Value,
        ) {
            self.request(HostRequest::OpenDocument {
                doc_type: doc_type.into(),
                uri: uri.into(),
                init,
            });
        }

        /// Shows a tool window.
        pub fn show_tool(&mut self, id: impl Into<ToolWindowId>) {
            self.request(HostRequest::ShowToolWindow {
                id: id.into(),
                instance: None,
            });
        }

        /// Shows a specific instance of a multi-instance tool window.
        pub fn show_tool_instance(&mut self, id: impl Into<ToolWindowId>, instance: u32) {
            self.request(HostRequest::ShowToolWindow {
                id: id.into(),
                instance: Some(InstanceId(instance)),
            });
        }

        /// Closes a document or hides a tool window.
        pub fn close(&mut self, pane: PaneRef) {
            self.request(HostRequest::CloseView { pane });
        }

        /// Records an action the user can undo (Edit > Undo). `data` is handed back to
        /// [`Plugin::undo`] / [`Plugin::redo`] and saved with the project, so keep it plain
        /// JSON (the values before and after the change, for example).
        pub fn push_history(&mut self, label: impl Into<String>, data: Value) {
            self.request(HostRequest::PushHistory {
                label: label.into(),
                data,
            });
        }

        /// Removes this plugin's newest undo entry.
        pub fn pop_history(&mut self) {
            self.request(HostRequest::PopHistory);
        }

        /// Removes this plugin's oldest undo entry.
        pub fn dequeue_history(&mut self) {
            self.request(HostRequest::DequeueHistory);
        }

        /// Removes every undo and redo entry of this plugin.
        pub fn clear_history(&mut self) {
            self.request(HostRequest::ClearHistory);
        }

        /// Replaces the plugin's settings in the active profile.
        pub fn update_settings(&mut self, settings: Value) {
            self.request(HostRequest::UpdateSettings { settings });
        }
    };
}

/// Context passed to [`Plugin`] callbacks.
pub struct PluginCx<'a> {
    pub(crate) plugin_id: &'a PluginId,
    pub(crate) settings: &'a Value,
    pub(crate) theme: &'a Theme,
    pub(crate) queue: &'a mut RequestQueue,
}

impl<'a> PluginCx<'a> {
    /// Creates a context. Mostly useful for testing plugins in isolation.
    pub fn new(
        plugin_id: &'a PluginId,
        settings: &'a Value,
        theme: &'a Theme,
        queue: &'a mut RequestQueue,
    ) -> Self {
        Self {
            plugin_id,
            settings,
            theme,
            queue,
        }
    }

    context_methods!();

    fn origin_pane(&self) -> Option<PaneRef> {
        None
    }
}

/// Context passed to [`View`] callbacks.
pub struct ViewCx<'a> {
    pub(crate) plugin_id: &'a PluginId,
    pub(crate) pane: &'a PaneRef,
    pub(crate) settings: &'a Value,
    pub(crate) theme: &'a Theme,
    pub(crate) queue: &'a mut RequestQueue,
    pub(crate) focused: bool,
}

impl<'a> ViewCx<'a> {
    /// Creates a context. Mostly useful for testing views in isolation.
    pub fn new(
        plugin_id: &'a PluginId,
        pane: &'a PaneRef,
        settings: &'a Value,
        theme: &'a Theme,
        queue: &'a mut RequestQueue,
    ) -> Self {
        Self {
            plugin_id,
            pane,
            settings,
            theme,
            queue,
            focused: false,
        }
    }

    context_methods!();

    fn origin_pane(&self) -> Option<PaneRef> {
        Some(self.pane.clone())
    }

    /// The pane this view is shown in.
    pub fn pane(&self) -> &PaneRef {
        self.pane
    }

    /// Whether the view's tab group has keyboard focus.
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Closes (document) or hides (tool window) this view.
    pub fn close_self(&mut self) {
        let pane = self.pane.clone();
        self.close(pane);
    }
}
