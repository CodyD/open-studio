//! Sample OpenStudio plugin: an AI assistant that works with the other plugins through
//! AI tools.
//!
//! The chat talks to the local Claude Code install: each turn is one headless
//! `claude -p` run with the user's own login, and follow-ups resume the same Claude Code
//! session. An offline mock model is available too.
//!
//! The chat asks the studio for context (the active SQL query, its results, the schema,
//! the current Jira issue, pull request or Confluence page, ...) and the model may ask for
//! more or ask to perform actions. The studio enforces the workspace's AI permissions on
//! every call. Other plugins can open the chat with a question and a set of tools via the
//! `ai.ask` command.

mod claude_code;
mod model;
mod prompt;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

use openstudio::egui::{self, Align, Frame, Layout, Margin, RichText, ScrollArea};
use openstudio::serde_json::{Value, json};
use openstudio::widgets::{self, badge, section_header, tool_strip};
use openstudio::{
    AiToolInfo, AiToolResponse, CommandDescriptor, CommandId, CommandState, DefaultDock, Handled,
    KeyBinding, MenuDescriptor, MenuItem, NotifyLevel, PaneRef, Permission, Plugin, PluginCx,
    PluginManifest, SettingDescriptor, StatusItemDescriptor, ThemeTokens, ToolAccess, ToolCall,
    ToolOutcome, ToolResult, ToolWindowDescriptor, ToolbarItem, View, ViewCx, ViewMenuPlacement,
    cmd, next_request_id, order,
};
use serde::{Deserialize, Serialize};

/// Plugin id.
pub const ID: &str = "ai";
/// Chat tool window.
pub const CHAT: &str = "ai.chat";
/// Prompt library tool window.
pub const PROMPTS: &str = "ai.prompts";
/// Token usage tool window.
pub const USAGE: &str = "ai.usage";
/// Opens the chat and asks a question.
///
/// Args: `{ "prompt": string, "tools"?: [tool ids] }`. With `tools`, exactly those tools
/// are called (with empty arguments) to gather context instead of letting the assistant
/// choose.
pub const ASK: &str = "ai.ask";
/// Checks the Claude Code install and selects it as the chat's model.
pub const CONNECT: &str = "ai.connectClaudeCode";

const NEW_CHAT: &str = "ai.newChat";
const CLEAR_CHAT: &str = "ai.clearChat";
const STATUS: &str = "ai.model";
const MOCK: &str = "mock";
const DEFAULT_MODEL: &str = "sonnet";

#[derive(Clone, Debug, PartialEq)]
enum Backend {
    Mock,
    ClaudeCode(String),
}

impl Backend {
    fn from_setting(model: Option<&str>) -> Self {
        match model.unwrap_or(DEFAULT_MODEL) {
            m if m.starts_with(MOCK) => Self::Mock,
            m => Self::ClaudeCode(m.to_owned()),
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Mock => "Mock model".to_owned(),
            Self::ClaudeCode(model) => {
                format!("Claude Code · {}", claude_code::model_label(model))
            }
        }
    }

    fn short_label(&self) -> String {
        match self {
            Self::Mock => "Mock".to_owned(),
            Self::ClaudeCode(model) => claude_code::model_label(model).to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
struct UsageEntry {
    model: String,
    prompt_tokens: u64,
    completion_tokens: u64,
    cost_usd: Option<f64>,
}

#[derive(Clone, Debug)]
struct Ask {
    prompt: String,
    tools: Option<Vec<String>>,
}

type DetectResult = Result<claude_code::Detection, String>;

#[derive(Default)]
enum Detect {
    #[default]
    Unknown,
    Running {
        rx: mpsc::Receiver<DetectResult>,
        notify: bool,
    },
    Done(DetectResult),
}

#[derive(Default)]
struct Shared {
    usage: Vec<UsageEntry>,
    pending_prompt: Option<String>,
    pending_ask: Option<Ask>,
    available: Vec<AiToolInfo>,
    detection: Detect,
    detected_path: Option<String>,
    ctx: Option<egui::Context>,
}

impl Shared {
    fn start_detection(&mut self, path: &str, notify: bool) {
        if let Detect::Running { notify: n, .. } = &mut self.detection {
            *n |= notify;
            return;
        }
        self.detected_path = Some(path.to_owned());
        self.detection = Detect::Running {
            rx: claude_code::detect_in_background(path.to_owned(), self.ctx.clone()),
            notify,
        };
    }
}

/// The AI assistant plugin.
#[derive(Default)]
pub struct AiChatPlugin {
    shared: Rc<RefCell<Shared>>,
}

impl AiChatPlugin {
    /// Creates the plugin.
    pub fn new() -> Self {
        Self::default()
    }

    fn update_status(cx: &mut PluginCx<'_>) {
        let backend = Backend::from_setting(cx.setting_str("model"));
        cx.set_status(STATUS, format!("✨ {}", backend.label()));
    }
}

impl Plugin for AiChatPlugin {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new(ID, "AI Assistant", env!("CARGO_PKG_VERSION"))
            .describe(
                "Chat with Claude through your Claude Code install (or an offline mock model). \
                 The assistant can use the other plugins' AI tools.",
            )
            .author("OpenStudio samples")
            .tool_window(
                ToolWindowDescriptor::new(CHAT, "AI Chat")
                    .icon("💬")
                    .dock(DefaultDock::Right)
                    .size(0.28)
                    .multi_instance()
                    .open_by_default()
                    .shortcut("Ctrl+Alt+I"),
            )
            .tool_window(
                ToolWindowDescriptor::new(PROMPTS, "Prompt Library")
                    .icon("📚")
                    .dock(DefaultDock::Left),
            )
            .tool_window(
                ToolWindowDescriptor::new(USAGE, "Token Usage")
                    .icon("📊")
                    .dock(DefaultDock::Bottom)
                    .view_menu(ViewMenuPlacement::OtherWindows),
            )
            .command(
                CommandDescriptor::new(NEW_CHAT, "New Chat")
                    .icon("✚")
                    .category("AI")
                    .key("Ctrl+Shift+I"),
            )
            .command(
                CommandDescriptor::new(CLEAR_CHAT, "Clear Conversation")
                    .icon("🗑")
                    .category("AI"),
            )
            .command(
                CommandDescriptor::new(ASK, "Ask AI")
                    .icon("✨")
                    .category("AI")
                    .describe("Opens the chat and asks a question. Args: { prompt, tools? }"),
            )
            .command(
                CommandDescriptor::new(CONNECT, "Connect Claude Code")
                    .icon("🔌")
                    .category("AI")
                    .describe("Checks your Claude Code install and uses it for the chat."),
            )
            .menu(MenuDescriptor::top("AI", "AI", order::PLUGIN + 30))
            .menu_item(MenuItem::new("AI", NEW_CHAT).at("1_chat", 0))
            .menu_item(MenuItem::new("AI", CLEAR_CHAT).at("1_chat", 1))
            .menu_item(
                MenuItem::new("AI", cmd::SHOW_TOOL)
                    .at("2_windows", 0)
                    .label("Prompt Library")
                    .args(json!({ "id": PROMPTS })),
            )
            .menu_item(
                MenuItem::new("AI", cmd::SHOW_TOOL)
                    .at("2_windows", 1)
                    .label("Token Usage")
                    .args(json!({ "id": USAGE })),
            )
            .menu_item(MenuItem::new("AI", CONNECT).at("3_settings", 0))
            .menu_item(
                MenuItem::new("AI", cmd::OPTIONS)
                    .at("3_settings", 1)
                    .label("AI Settings...")
                    .args(json!({ "plugin": ID })),
            )
            .menu_item(MenuItem::new("AI", cmd::AI_PERMISSIONS).at("3_settings", 2))
            .toolbar_item(ToolbarItem::new(NEW_CHAT).at("5_ai", 0).with_label())
            .keybinding(
                KeyBinding::new("Ctrl+Alt+U", cmd::SHOW_TOOL).with_args(json!({ "id": USAGE })),
            )
            .status_item(
                StatusItemDescriptor::new(STATUS)
                    .priority(10)
                    .on_click(cmd::OPTIONS),
            )
            .setting(
                SettingDescriptor::choice(
                    "model",
                    "Model",
                    &["sonnet", "opus", "haiku", "fable", "default", MOCK],
                    DEFAULT_MODEL,
                )
                .describe(
                    "Claude Code model alias (default = whatever your Claude Code is set to), \
                     or mock for the offline demo model.",
                ),
            )
            .setting(
                SettingDescriptor::text("claude_code_path", "Claude Code executable", "").describe(
                    "Path to the claude executable. Leave empty to find it on PATH or in \
                     ~/.local/bin. The chat uses your Claude Code login.",
                ),
            )
            .setting(
                SettingDescriptor::choice(
                    "context",
                    "Workspace context",
                    &["auto", "ambient", "off"],
                    "auto",
                )
                .describe(
                    "auto: send open-window context and let the assistant call tools; \
                     ambient: only send open-window context; off: no tools at all.",
                ),
            )
            .setting(
                SettingDescriptor::int(
                    "speed",
                    "Streaming speed (chars/s)",
                    400,
                    Some(20),
                    Some(4000),
                )
                .describe("How fast mock replies are streamed into the chat."),
            )
            .setting(
                SettingDescriptor::bool("web_access", "Allow web research", false).describe(
                    "Let Claude Code search the web and read pages while answering (its \
                     WebSearch and WebFetch tools). Needed for research tasks like market \
                     sizing or finding communities. Off: no network access at all.",
                ),
            )
            .setting(
                SettingDescriptor::int(
                    "max_rounds",
                    "Tool rounds per question",
                    prompt::MAX_ROUNDS as i64,
                    Some(1),
                    Some(50),
                )
                .describe(
                    "How many times in a row the assistant may call studio tools before it \
                     stops. Raise it for long multi-step jobs.",
                ),
            )
            .setting(SettingDescriptor::multiline(
                "system_prompt",
                "System prompt",
                "You are a helpful engineering assistant.",
            ))
    }

    fn activate(&mut self, cx: &mut PluginCx<'_>) -> Result<(), openstudio::PluginError> {
        Self::update_status(cx);
        Ok(())
    }

    fn settings_changed(&mut self, _settings: &Value, cx: &mut PluginCx<'_>) {
        Self::update_status(cx);
        let path = cx.setting_str("claude_code_path").unwrap_or("").to_owned();
        let mut shared = self.shared.borrow_mut();
        if shared.detected_path.as_deref().is_some_and(|p| p != path)
            && !matches!(shared.detection, Detect::Running { .. })
        {
            shared.detection = Detect::Unknown;
        }
    }

    fn tick(&mut self, ctx: &egui::Context, cx: &mut PluginCx<'_>) {
        let mut shared = self.shared.borrow_mut();
        if shared.ctx.is_none() {
            shared.ctx = Some(ctx.clone());
        }
        let Detect::Running { rx, notify } = &shared.detection else {
            return;
        };
        let notify = *notify;
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Checking Claude Code failed unexpectedly.".to_owned())
            }
        };
        shared.detection = Detect::Done(result.clone());
        drop(shared);
        if !notify {
            return;
        }
        match result {
            Ok(found) if found.ready() => {
                cx.notify(NotifyLevel::Info, format!("Connected: {}", found.summary()));
                if Backend::from_setting(cx.setting_str("model")) == Backend::Mock {
                    let mut settings = cx.settings_value().clone();
                    settings["model"] = json!(DEFAULT_MODEL);
                    cx.update_settings(settings);
                }
            }
            Ok(found) => cx.notify(NotifyLevel::Warning, found.summary()),
            Err(error) => cx.notify(NotifyLevel::Error, error),
        }
    }

    fn create_view(
        &mut self,
        pane: &PaneRef,
        init: &Value,
        _cx: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        match pane.tool_id()?.as_str() {
            CHAT => Some(Box::new(ChatView::restore(self.shared.clone(), init))),
            PROMPTS => Some(Box::new(PromptLibrary {
                shared: self.shared.clone(),
                filter: String::new(),
                selected: None,
            })),
            USAGE => Some(Box::new(UsageView {
                shared: self.shared.clone(),
            })),
            _ => None,
        }
    }

    fn execute(&mut self, command: &CommandId, args: &Value, cx: &mut PluginCx<'_>) -> Handled {
        match command.as_str() {
            NEW_CHAT => {
                cx.execute(cmd::NEW_TOOL_INSTANCE, json!({ "id": CHAT }));
                Handled::Yes
            }
            CLEAR_CHAT => {
                cx.notify(
                    NotifyLevel::Info,
                    "Click into a chat window, then clear it.",
                );
                Handled::Yes
            }
            CONNECT => {
                let path = cx.setting_str("claude_code_path").unwrap_or("").to_owned();
                let mut shared = self.shared.borrow_mut();
                if !matches!(shared.detection, Detect::Running { .. }) {
                    shared.detection = Detect::Unknown;
                }
                shared.start_detection(&path, true);
                cx.notify(NotifyLevel::Info, "Checking your Claude Code install...");
                Handled::Yes
            }
            ASK => {
                let Some(prompt) = args["prompt"].as_str() else {
                    cx.notify(NotifyLevel::Warning, "ai.ask needs a `prompt` argument.");
                    return Handled::Yes;
                };
                let tools = args["tools"].as_array().map(|tools| {
                    tools
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                });
                self.shared.borrow_mut().pending_ask = Some(Ask {
                    prompt: prompt.to_owned(),
                    tools,
                });
                cx.show_tool(CHAT);
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    fn command_state(&self, _command: &CommandId, _args: &Value) -> CommandState {
        CommandState::ENABLED
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum CallStatus {
    Running,
    AwaitingApproval,
    Done,
    Denied,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Entry {
    User {
        text: String,
    },
    Assistant {
        text: String,
    },
    Error {
        text: String,
    },
    Tool {
        call: u64,
        tool: String,
        title: String,
        access: Option<ToolAccess>,
        status: CallStatus,
        detail: String,
    },
}

struct Streaming {
    full: String,
    shown: f64,
    prompt_tokens: u64,
}

#[derive(Clone, Debug)]
enum Stage {
    Context,
    Tools { round: u32, problems: Vec<String> },
}

struct Waiting {
    request: u64,
    prompt: String,
    explicit: bool,
    stage: Stage,
    results: Vec<ToolResult>,
}

struct ActiveTurn {
    turn: claude_code::Turn,
    model: String,
    text: String,
    round: u32,
    resumed: bool,
    status: Option<String>,
}

struct ChatView {
    shared: Rc<RefCell<Shared>>,
    entries: Vec<Entry>,
    input: String,
    streaming: Option<Streaming>,
    waiting: Option<Waiting>,
    turn: Option<ActiveTurn>,
    session_id: Option<String>,
    ctx: Option<egui::Context>,
    last_time: Option<f64>,
    describe_request: Option<u64>,
}

fn tool_title(available: &[AiToolInfo], tool: &str) -> String {
    available
        .iter()
        .find(|t| t.descriptor.id.as_str() == tool)
        .map(|t| t.descriptor.title.clone())
        .unwrap_or_else(|| tool.to_owned())
}

fn detail_of(result: &ToolResult) -> String {
    let mut text = String::new();
    if !result.call.args.is_null() && result.call.args != json!({}) {
        text.push_str(&format!("Arguments: {}\n\n", result.call.args));
    }
    match &result.outcome {
        ToolOutcome::Ok { items } => {
            let parts: Vec<String> = items.iter().map(|i| i.to_prompt_text(4000)).collect();
            text.push_str(&parts.join("\n\n"));
        }
        ToolOutcome::Denied { reason } => text.push_str(reason),
        ToolOutcome::Error { message } => text.push_str(message),
    }
    text
}

impl ChatView {
    fn restore(shared: Rc<RefCell<Shared>>, init: &Value) -> Self {
        let entries = init
            .get("entries")
            .and_then(|m| openstudio::serde_json::from_value(m.clone()).ok())
            .unwrap_or_default();
        Self {
            shared,
            entries,
            input: String::new(),
            streaming: None,
            waiting: None,
            turn: None,
            session_id: init["session"].as_str().map(str::to_owned),
            ctx: None,
            last_time: None,
            describe_request: None,
        }
    }

    fn busy(&self) -> bool {
        self.streaming.is_some() || self.waiting.is_some() || self.turn.is_some()
    }

    fn backend(cx: &ViewCx<'_>) -> Backend {
        Backend::from_setting(cx.setting_str("model"))
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.streaming = None;
        self.waiting = None;
        self.turn = None;
        self.session_id = None;
    }

    fn push_tool_cards(&mut self, calls: &mut [ToolCall], available: &[AiToolInfo]) {
        for call in calls {
            call.id = next_request_id();
            self.entries.push(Entry::Tool {
                call: call.id,
                tool: call.tool.to_string(),
                title: tool_title(available, call.tool.as_str()),
                access: None,
                status: CallStatus::Running,
                detail: String::new(),
            });
        }
    }

    fn send(&mut self, prompt: String, tools: Option<Vec<String>>, cx: &mut ViewCx<'_>) {
        let prompt = prompt.trim().to_owned();
        if prompt.is_empty() || self.busy() {
            return;
        }
        self.entries.push(Entry::User {
            text: prompt.clone(),
        });
        let backend = Self::backend(cx);
        let mode = cx.setting_str("context").unwrap_or("auto").to_owned();
        let available = self.shared.borrow().available.clone();
        let explicit = tools.is_some();
        if mode == "off" && !explicit {
            match backend {
                Backend::Mock => self.finish_mock(&prompt, &[], false),
                Backend::ClaudeCode(_) => self.start_turn(prompt, 0, cx),
            }
            return;
        }
        let mut calls: Vec<ToolCall> = match &tools {
            Some(tools) => tools
                .iter()
                .map(|tool| ToolCall::new(tool.as_str(), json!({})))
                .collect(),
            None if mode == "auto" => {
                let planned = model::plan(&prompt, &available);
                match backend {
                    Backend::Mock => planned,
                    Backend::ClaudeCode(_) => planned
                        .into_iter()
                        .filter(|call| {
                            available.iter().any(|t| {
                                t.descriptor.id == call.tool
                                    && t.descriptor.access == ToolAccess::Read
                                    && t.permission == Permission::Allow
                            })
                        })
                        .collect(),
                }
            }
            None => Vec::new(),
        };
        self.push_tool_cards(&mut calls, &available);
        let request = cx.invoke_ai_tools(calls, !explicit);
        self.waiting = Some(Waiting {
            request,
            prompt,
            explicit,
            stage: Stage::Context,
            results: Vec::new(),
        });
    }

    fn finish_mock(&mut self, prompt: &str, results: &[ToolResult], explicit: bool) {
        let context_chars: usize = results.iter().map(|r| detail_of(r).len()).sum();
        let full = model::compose(prompt, results, explicit, "mock", 0.4);
        self.streaming = Some(Streaming {
            full,
            shown: 0.0,
            prompt_tokens: ((prompt.len() + context_chars) / 4 + 12) as u64,
        });
    }

    fn start_turn(&mut self, message: String, round: u32, cx: &mut ViewCx<'_>) {
        let Backend::ClaudeCode(model) = Self::backend(cx) else {
            self.finish_mock(&message, &[], false);
            return;
        };
        let path = cx.setting_str("claude_code_path").unwrap_or("").to_owned();
        let Some(executable) = claude_code::find_executable(&path) else {
            self.entries.push(Entry::Error {
                text: claude_code::not_found_message(),
            });
            return;
        };
        let available = self.shared.borrow().available.clone();
        let web = cx.setting_bool("web_access").unwrap_or(false);
        let options = claude_code::TurnOptions {
            executable,
            model: model.clone(),
            system_prompt: prompt::system_prompt(
                cx.setting_str("system_prompt").unwrap_or(""),
                &available,
                web,
            ),
            resume: self.session_id.clone(),
            workdir: claude_code::workdir(),
            web,
        };
        match claude_code::Turn::start(&options, message, self.ctx.clone()) {
            Ok(turn) => {
                self.turn = Some(ActiveTurn {
                    turn,
                    model,
                    text: String::new(),
                    round,
                    resumed: options.resume.is_some(),
                    status: None,
                });
            }
            Err(error) => self.entries.push(Entry::Error { text: error }),
        }
    }

    fn poll_turn(&mut self, cx: &mut ViewCx<'_>) {
        let Some(active) = &mut self.turn else {
            return;
        };
        let mut finished = None;
        for event in active.turn.poll() {
            match event {
                claude_code::TurnEvent::Started { session_id, .. } if !session_id.is_empty() => {
                    self.session_id = Some(session_id);
                }
                claude_code::TurnEvent::TextDelta(text) => {
                    active.status = None;
                    active.text.push_str(&text);
                }
                claude_code::TurnEvent::Retry { attempt, error } => {
                    active.status = Some(format!("Retrying (attempt {attempt}): {error}"));
                }
                claude_code::TurnEvent::Finished(result) => finished = Some(result),
                _ => {}
            }
        }
        if let Some(result) = finished {
            let active = self.turn.take().expect("active turn");
            self.complete_turn(active, result, cx);
        } else if active.turn.has_exited() {
            let mut active = self.turn.take().expect("active turn");
            if active.resumed {
                self.session_id = None;
            }
            self.entries.push(Entry::Error {
                text: active.turn.failure(),
            });
        }
    }

    fn complete_turn(
        &mut self,
        active: ActiveTurn,
        result: claude_code::TurnResult,
        cx: &mut ViewCx<'_>,
    ) {
        if let Some(session) = &result.session_id {
            self.session_id = Some(session.clone());
        }
        self.shared.borrow_mut().usage.push(UsageEntry {
            model: format!("claude-code/{}", active.model),
            prompt_tokens: result.input_tokens,
            completion_tokens: result.output_tokens,
            cost_usd: result.cost_usd,
        });
        if let Some(error) = result.error_message() {
            if active.resumed {
                self.session_id = None;
            }
            self.entries.push(Entry::Error { text: error });
            return;
        }
        let reply = prompt::parse_reply(&result.text);
        if !reply.text.is_empty() {
            self.entries.push(Entry::Assistant { text: reply.text });
        }
        if reply.calls.is_empty() && reply.problems.is_empty() {
            return;
        }
        let round = active.round + 1;
        let max = cx
            .setting_i64("max_rounds")
            .map_or(prompt::MAX_ROUNDS, |n| n.clamp(1, 50) as u32);
        if round > max {
            self.entries.push(Entry::Error {
                text: format!(
                    "Stopped: the assistant asked for tools {max} times in a row. Say \"continue\" to go on, or raise Tool rounds per question in the AI chat settings."
                ),
            });
            return;
        }
        let mut calls = reply.calls;
        if calls.is_empty() {
            self.start_turn(prompt::tool_results(&[], &reply.problems), round, cx);
            return;
        }
        let available = self.shared.borrow().available.clone();
        self.push_tool_cards(&mut calls, &available);
        let request = cx.invoke_ai_tools(calls, false);
        self.waiting = Some(Waiting {
            request,
            prompt: String::new(),
            explicit: false,
            stage: Stage::Tools {
                round,
                problems: reply.problems,
            },
            results: Vec::new(),
        });
    }

    fn apply_result(&mut self, result: &ToolResult, available: &[AiToolInfo]) {
        let status = match &result.outcome {
            ToolOutcome::Ok { .. } => CallStatus::Done,
            ToolOutcome::Denied { .. } => CallStatus::Denied,
            ToolOutcome::Error { .. } => CallStatus::Failed,
        };
        let detail = detail_of(result);
        let existing = self
            .entries
            .iter_mut()
            .find(|entry| matches!(entry, Entry::Tool { call, .. } if *call == result.call.id));
        match existing {
            Some(Entry::Tool {
                access,
                status: entry_status,
                detail: entry_detail,
                title,
                ..
            }) => {
                *title = tool_title(available, result.call.tool.as_str());
                *access = Some(result.access);
                *entry_status = status;
                *entry_detail = detail;
            }
            _ => self.entries.push(Entry::Tool {
                call: result.call.id,
                tool: result.call.tool.to_string(),
                title: tool_title(available, result.call.tool.as_str()),
                access: Some(result.access),
                status,
                detail,
            }),
        }
    }

    fn advance_streaming(&mut self, now: f64, cx: &ViewCx<'_>, ui: &egui::Ui) {
        let dt = self.last_time.map_or(0.0, |last| now - last);
        self.last_time = Some(now);
        let Some(streaming) = &mut self.streaming else {
            return;
        };
        let speed = cx.setting_f64("speed").unwrap_or(400.0);
        streaming.shown += dt * speed;
        if streaming.shown as usize >= streaming.full.chars().count() {
            let streaming = self.streaming.take().expect("streaming");
            self.shared.borrow_mut().usage.push(UsageEntry {
                model: MOCK.to_owned(),
                prompt_tokens: streaming.prompt_tokens,
                completion_tokens: (streaming.full.len() / 4) as u64,
                cost_usd: None,
            });
            self.entries.push(Entry::Assistant {
                text: streaming.full,
            });
        } else {
            ui.ctx().request_repaint();
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, t: &ThemeTokens, cx: &mut ViewCx<'_>) {
        let mut settings = cx.settings_value().clone();
        let mut changed = false;
        let mut open_permissions = false;
        let mut open_settings = false;
        let mut recheck = false;
        let backend = Self::backend(cx);
        tool_strip(ui, t, |ui| {
            let current = settings["model"]
                .as_str()
                .unwrap_or(DEFAULT_MODEL)
                .to_owned();
            egui::ComboBox::from_id_salt("model")
                .selected_text(format!("✨ {}", backend.short_label()))
                .width(110.0)
                .show_ui(ui, |ui| {
                    ui.set_min_width(200.0);
                    for (alias, label) in claude_code::MODELS {
                        if ui
                            .selectable_label(current == *alias, format!("Claude Code · {label}"))
                            .clicked()
                        {
                            settings["model"] = json!(alias);
                            changed = true;
                        }
                    }
                    ui.separator();
                    if ui
                        .selectable_label(current.starts_with(MOCK), "Mock (offline demo)")
                        .clicked()
                    {
                        settings["model"] = json!(MOCK);
                        changed = true;
                    }
                })
                .response
                .on_hover_text("Model that answers in this chat");

            if matches!(backend, Backend::ClaudeCode(_)) {
                let shared = self.shared.borrow();
                let (dot, color, summary) = match &shared.detection {
                    Detect::Unknown | Detect::Running { .. } => {
                        ("◌", t.text_weak, "Checking Claude Code...".to_owned())
                    }
                    Detect::Done(Ok(found)) if found.ready() => ("●", t.success, found.summary()),
                    Detect::Done(Ok(found)) => ("●", t.warning, found.summary()),
                    Detect::Done(Err(error)) => ("●", t.error, error.clone()),
                };
                let path = match &shared.detection {
                    Detect::Done(Ok(found)) => Some(found.path.display().to_string()),
                    _ => None,
                };
                drop(shared);
                let response = ui
                    .add(egui::Button::new(RichText::new(dot).color(color)).frame(false))
                    .on_hover_text(&summary);
                egui::Popup::menu(&response).show(|ui| {
                    ui.set_min_width(300.0);
                    ui.label(RichText::new("Claude Code").strong());
                    ui.label(RichText::new(&summary).color(color));
                    if let Some(path) = &path {
                        ui.label(RichText::new(path).small().monospace().color(t.text_weak));
                    }
                    ui.separator();
                    if ui.button("Check again").clicked() {
                        recheck = true;
                    }
                    if ui.button("AI settings...").clicked() {
                        open_settings = true;
                    }
                });
            }

            let mode = settings["context"].as_str().unwrap_or("auto").to_owned();
            egui::ComboBox::from_id_salt("context-mode")
                .selected_text(match mode.as_str() {
                    "auto" => "🔧 auto",
                    "ambient" => "🔧 windows",
                    _ => "🔧 off",
                })
                .width(80.0)
                .show_ui(ui, |ui| {
                    ui.set_min_width(220.0);
                    for (value, label) in [
                        ("auto", "Auto (context + tool calls)"),
                        ("ambient", "Context of open windows only"),
                        ("off", "Off"),
                    ] {
                        if ui.selectable_label(mode == value, label).clicked() && mode != value {
                            settings["context"] = json!(value);
                            changed = true;
                        }
                    }
                })
                .response
                .on_hover_text("Workspace context and tools");
            let available = self.shared.borrow().available.clone();
            let tools_button =
                widgets::tool_button(ui, &format!("{} tools", available.len()), true, false, t)
                    .on_hover_text("Tools the assistant can use in this workspace");
            egui::Popup::menu(&tools_button).show(|ui| {
                ui.set_min_width(320.0);
                tools_popup(ui, t, &available);
                ui.separator();
                if ui.button("Edit AI permissions...").clicked() {
                    open_permissions = true;
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::tool_button(ui, "🗑", !self.entries.is_empty(), false, t)
                    .on_hover_text("Clear conversation")
                    .clicked()
                {
                    self.clear();
                }
            });
        });
        if changed {
            cx.update_settings(settings);
        }
        if recheck {
            let path = cx.setting_str("claude_code_path").unwrap_or("").to_owned();
            let mut shared = self.shared.borrow_mut();
            if !matches!(shared.detection, Detect::Running { .. }) {
                shared.detection = Detect::Unknown;
            }
            shared.start_detection(&path, false);
        }
        if open_settings {
            cx.execute(cmd::OPTIONS, json!({ "plugin": ID }));
        }
        if open_permissions {
            cx.execute(cmd::AI_PERMISSIONS, Value::Null);
        }
    }
}

impl View for ChatView {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        let t = cx.tokens().clone();
        if self.ctx.is_none() {
            self.ctx = Some(ui.ctx().clone());
        }
        let backend = Self::backend(cx);
        if matches!(backend, Backend::ClaudeCode(_)) {
            let mut shared = self.shared.borrow_mut();
            if shared.ctx.is_none() {
                shared.ctx = Some(ui.ctx().clone());
            }
            if matches!(shared.detection, Detect::Unknown) {
                let path = cx.setting_str("claude_code_path").unwrap_or("").to_owned();
                shared.start_detection(&path, false);
            }
        }
        let knows_tools = !self.shared.borrow().available.is_empty();
        if !knows_tools && self.describe_request.is_none() {
            self.describe_request = Some(cx.invoke_ai_tools(Vec::new(), false));
        }
        let ready = knows_tools || self.describe_request == Some(0);
        if let Some(prompt) = self.shared.borrow_mut().pending_prompt.take() {
            self.input = prompt;
        }
        if ready && !self.busy() {
            let ask = self.shared.borrow_mut().pending_ask.take();
            if let Some(ask) = ask {
                self.send(ask.prompt, ask.tools, cx);
            }
        }

        self.poll_turn(cx);
        self.advance_streaming(ui.input(|i| i.time), cx, ui);
        self.toolbar(ui, &t, cx);

        let input_height = 64.0;
        let available_height = ui.available_height() - input_height - 12.0;
        ScrollArea::vertical()
            .id_salt("messages")
            .max_height(available_height.max(40.0))
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.add_space(6.0);
                if self.entries.is_empty() && !self.busy() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        ui.label(RichText::new("💬").size(28.0));
                        ui.label(
                            RichText::new(
                                "Ask about your workspace: \"explain my query and its results\", \
                                 \"which city appears least in these results?\", \
                                 \"what columns does Orders have?\", \"summarize this PR\".",
                            )
                            .color(t.text_weak),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("Answering: {}", backend.label()))
                                .small()
                                .color(t.text_weak),
                        );
                    });
                }
                for (index, entry) in self.entries.iter().enumerate() {
                    match entry {
                        Entry::User { text } => bubble(ui, &t, Speaker::User, text),
                        Entry::Assistant { text } => bubble(ui, &t, Speaker::Assistant, text),
                        Entry::Error { text } => bubble(ui, &t, Speaker::Error, text),
                        Entry::Tool {
                            tool,
                            title,
                            access,
                            status,
                            detail,
                            ..
                        } => tool_card(ui, &t, index, tool, title, *access, *status, detail),
                    }
                }
                if let Some(streaming) = &self.streaming {
                    let shown: String = streaming
                        .full
                        .chars()
                        .take(streaming.shown as usize)
                        .collect();
                    bubble(ui, &t, Speaker::Assistant, &format!("{shown}▌"));
                } else if let Some(active) = &self.turn {
                    let shown = prompt::visible_prefix(&active.text);
                    if shown.trim().is_empty() {
                        let status = active.status.clone().unwrap_or_else(|| {
                            format!(
                                "{} is thinking...",
                                Backend::ClaudeCode(active.model.clone()).label()
                            )
                        });
                        spinner_row(ui, &t, &status);
                    } else {
                        bubble(ui, &t, Speaker::Assistant, &format!("{shown}▌"));
                    }
                } else if self.waiting.is_some() {
                    spinner_row(ui, &t, "Gathering context...");
                }
                ui.add_space(6.0);
            });

        ui.separator();
        ui.horizontal(|ui| {
            let send_width = 60.0;
            let response = ui.add_sized(
                [ui.available_width() - send_width - 8.0, input_height - 8.0],
                egui::TextEdit::multiline(&mut self.input)
                    .hint_text("Ask the assistant... (Enter to send, Shift+Enter for a new line)")
                    .return_key(egui::KeyboardShortcut::new(
                        egui::Modifiers::SHIFT,
                        egui::Key::Enter,
                    )),
            );
            let size = egui::vec2(send_width, input_height - 8.0);
            if self.turn.is_some() || self.waiting.is_some() {
                if ui
                    .add(egui::Button::new("Stop").min_size(size))
                    .on_hover_text("Stop the assistant")
                    .clicked()
                {
                    self.turn = None;
                    self.waiting = None;
                    self.entries.push(Entry::Error {
                        text: "Stopped.".to_owned(),
                    });
                }
                return;
            }
            let enter = response.has_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
            let send = ui
                .add_enabled(
                    ready && !self.busy() && !self.input.trim().is_empty(),
                    egui::Button::new("Send").min_size(size),
                )
                .clicked();
            if (enter || send) && ready {
                let prompt = std::mem::take(&mut self.input);
                self.send(prompt, None, cx);
                response.request_focus();
            }
        });
    }

    fn on_ai_tool_response(&mut self, response: &AiToolResponse, cx: &mut ViewCx<'_>) {
        self.shared.borrow_mut().available = response.available.clone();
        if self.describe_request == Some(response.request) {
            self.describe_request = Some(0);
        }
        let Some(waiting) = &mut self.waiting else {
            return;
        };
        if waiting.request != response.request {
            return;
        }
        waiting.results.extend(response.results.iter().cloned());
        let available = response.available.clone();
        for result in &response.results {
            self.apply_result(result, &available);
        }
        if response.pending > 0 {
            for entry in &mut self.entries {
                if let Entry::Tool { status, .. } = entry
                    && *status == CallStatus::Running
                {
                    *status = CallStatus::AwaitingApproval;
                }
            }
            return;
        }
        let waiting = self.waiting.take().expect("waiting");
        match (Self::backend(cx), waiting.stage) {
            (Backend::Mock, Stage::Context) => {
                self.finish_mock(&waiting.prompt, &waiting.results, waiting.explicit);
            }
            (Backend::Mock, Stage::Tools { .. }) => {
                self.finish_mock("", &waiting.results, false);
            }
            (Backend::ClaudeCode(_), Stage::Context) => {
                self.start_turn(prompt::question(&waiting.prompt, &waiting.results), 0, cx);
            }
            (Backend::ClaudeCode(_), Stage::Tools { round, problems }) => {
                self.start_turn(prompt::tool_results(&waiting.results, &problems), round, cx);
            }
        }
    }

    fn on_command(&mut self, command: &CommandId, _args: &Value, cx: &mut ViewCx<'_>) -> Handled {
        if command.as_str() == CLEAR_CHAT {
            self.clear();
            cx.notify(NotifyLevel::Info, "Conversation cleared");
            Handled::Yes
        } else {
            Handled::No
        }
    }

    fn command_state(&self, command: &CommandId, _args: &Value) -> Option<CommandState> {
        (command.as_str() == CLEAR_CHAT).then_some(if self.entries.is_empty() {
            CommandState::DISABLED
        } else {
            CommandState::ENABLED
        })
    }

    fn save_state(&self) -> Option<Value> {
        (!self.entries.is_empty())
            .then(|| json!({ "entries": self.entries, "session": self.session_id }))
    }

    fn scroll_bars(&self) -> [bool; 2] {
        [false, false]
    }
}

fn spinner_row(ui: &mut egui::Ui, t: &ThemeTokens, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.spinner();
        ui.label(RichText::new(text).color(t.text_weak));
    });
}

fn tools_popup(ui: &mut egui::Ui, t: &ThemeTokens, available: &[AiToolInfo]) {
    if available.is_empty() {
        ui.label(RichText::new("No tools available.").color(t.text_weak));
        return;
    }
    egui::Grid::new("ai-tools")
        .num_columns(3)
        .spacing([10.0, 4.0])
        .show(ui, |ui| {
            for tool in available {
                ui.label(&tool.descriptor.title).on_hover_text(format!(
                    "{}\n\n{}",
                    tool.descriptor.id, tool.descriptor.description
                ));
                ui.label(
                    RichText::new(tool.descriptor.access.label())
                        .small()
                        .color(access_color(t, tool.descriptor.access)),
                );
                let (text, color) = match tool.permission {
                    Permission::Allow => ("allowed", t.success),
                    Permission::Ask => ("asks first", t.warning),
                    Permission::Deny => ("blocked", t.error),
                };
                ui.label(RichText::new(text).small().color(color));
                ui.end_row();
            }
        });
}

fn access_color(t: &ThemeTokens, access: ToolAccess) -> egui::Color32 {
    match access {
        ToolAccess::Read => t.success,
        ToolAccess::Edit => t.warning,
        ToolAccess::Write => t.error,
    }
}

#[allow(clippy::too_many_arguments)]
fn tool_card(
    ui: &mut egui::Ui,
    t: &ThemeTokens,
    index: usize,
    tool: &str,
    title: &str,
    access: Option<ToolAccess>,
    status: CallStatus,
    detail: &str,
) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        Frame::NONE
            .fill(t.tool_bg)
            .stroke(egui::Stroke::new(1.0, t.border))
            .corner_radius(4)
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 8.0);
                let (icon, color, label) = match status {
                    CallStatus::Running => ("⏳", t.text_weak, "running"),
                    CallStatus::AwaitingApproval => ("⏳", t.warning, "waiting for your approval"),
                    CallStatus::Done => ("✔", t.success, "done"),
                    CallStatus::Denied => ("⛔", t.error, "blocked"),
                    CallStatus::Failed => ("⚠", t.warning, "no result"),
                };
                let header = format!("{icon} {title}");
                egui::CollapsingHeader::new(RichText::new(header).color(color))
                    .id_salt(("tool-card", index))
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tool).monospace().small().color(t.text_weak));
                            if let Some(access) = access {
                                badge(ui, access.label(), access_color(t, access));
                            }
                            ui.label(RichText::new(label).small().color(color));
                        });
                        if !detail.is_empty() {
                            egui::ScrollArea::vertical()
                                .id_salt(("tool-detail", index))
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(detail).monospace().small())
                                            .wrap()
                                            .selectable(true),
                                    );
                                });
                        }
                    });
            });
    });
    ui.add_space(3.0);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Speaker {
    User,
    Assistant,
    Error,
}

fn bubble(ui: &mut egui::Ui, t: &ThemeTokens, speaker: Speaker, text: &str) {
    let layout = if speaker == Speaker::User {
        Layout::right_to_left(Align::Min)
    } else {
        Layout::left_to_right(Align::Min)
    };
    let (fill, stroke, caption) = match speaker {
        Speaker::User => (t.accent.gamma_multiply(0.35), t.border, "You"),
        Speaker::Assistant => (t.input_bg, t.border, "Assistant"),
        Speaker::Error => (t.error.gamma_multiply(0.12), t.error, "⚠ Problem"),
    };
    ui.with_layout(layout, |ui| {
        ui.add_space(8.0);
        let max_width = ui.available_width() * 0.92;
        Frame::NONE
            .fill(fill)
            .stroke(egui::Stroke::new(1.0, stroke))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_max_width(max_width);
                ui.vertical(|ui| {
                    ui.label(RichText::new(caption).small().color(t.text_weak));
                    match speaker {
                        Speaker::Assistant => markdown(ui, t, text),
                        _ => {
                            ui.add(
                                egui::Label::new(RichText::new(text).color(t.text))
                                    .wrap()
                                    .selectable(true),
                            );
                        }
                    }
                });
            });
    });
    ui.add_space(6.0);
}

/// Renders the Markdown subset assistants commonly produce: headings, bullet lists,
/// tables, fenced code blocks, `**bold**` and `` `code` `` spans.
fn markdown(ui: &mut egui::Ui, t: &ThemeTokens, text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            let mut code = Vec::new();
            index += 1;
            while index < lines.len() && !lines[index].trim_start().starts_with("```") {
                code.push(lines[index]);
                index += 1;
            }
            index += 1;
            code_block(ui, t, &code.join("\n"));
            continue;
        }
        if trimmed.starts_with('|') {
            let mut rows = Vec::new();
            while index < lines.len() && lines[index].trim_start().starts_with('|') {
                rows.push(lines[index].trim());
                index += 1;
            }
            table(ui, t, &rows);
            continue;
        }
        index += 1;
        if trimmed.is_empty() {
            ui.add_space(4.0);
            continue;
        }
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            let size = match hashes {
                1 => 16.0,
                2 => 14.5,
                _ => 13.0,
            };
            ui.add_space(2.0);
            inline(ui, t, trimmed[hashes..].trim(), size, true);
            continue;
        }
        let indent = (line.len() - trimmed.len()) as f32 * 4.0;
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            ui.horizontal_top(|ui| {
                ui.add_space(indent);
                ui.label(RichText::new("•").color(t.text));
                inline(ui, t, item, 12.5, false);
            });
            continue;
        }
        if indent > 0.0 {
            ui.horizontal_top(|ui| {
                ui.add_space(indent);
                inline(ui, t, trimmed, 12.5, false);
            });
        } else {
            inline(ui, t, trimmed, 12.5, false);
        }
    }
}

fn code_block(ui: &mut egui::Ui, t: &ThemeTokens, code: &str) {
    Frame::NONE
        .fill(t.document_bg)
        .stroke(egui::Stroke::new(1.0, t.border))
        .inner_margin(Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(code).monospace().color(t.text))
                    .wrap()
                    .selectable(true),
            );
        });
}

fn table_cells(row: &str) -> Vec<&str> {
    let row = row.trim();
    let row = row.strip_prefix('|').unwrap_or(row);
    let row = row.strip_suffix('|').unwrap_or(row);
    row.split('|').map(str::trim).collect()
}

fn is_separator_row(cells: &[&str]) -> bool {
    cells.iter().all(|cell| {
        let cell = cell.trim_matches(':');
        !cell.is_empty() && cell.chars().all(|c| c == '-')
    })
}

fn table(ui: &mut egui::Ui, t: &ThemeTokens, rows: &[&str]) {
    let rows: Vec<Vec<&str>> = rows
        .iter()
        .map(|row| table_cells(row))
        .filter(|cells| !is_separator_row(cells))
        .collect();
    let id = ui.next_auto_id();
    Frame::NONE
        .stroke(egui::Stroke::new(1.0, t.border))
        .inner_margin(Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
                egui::Grid::new(id)
                    .striped(true)
                    .spacing([14.0, 3.0])
                    .show(ui, |ui| {
                        for (index, row) in rows.iter().enumerate() {
                            for cell in row {
                                inline(ui, t, cell, 12.0, index == 0);
                            }
                            ui.end_row();
                        }
                    });
            });
        });
}

fn inline(ui: &mut egui::Ui, t: &ThemeTokens, text: &str, size: f32, strong_all: bool) {
    let mut job = egui::text::LayoutJob::default();
    let body = egui::FontId::proportional(size);
    let mono = egui::FontId::monospace(size - 0.5);
    let strong = ui.visuals().strong_text_color();
    let mut bold = false;
    for (index, part) in text.split("**").enumerate() {
        if index > 0 {
            bold = !bold;
        }
        for (code_index, piece) in part.split('`').enumerate() {
            if piece.is_empty() {
                continue;
            }
            let is_code = code_index % 2 == 1;
            job.append(
                piece,
                0.0,
                egui::TextFormat {
                    font_id: if is_code { mono.clone() } else { body.clone() },
                    color: if bold || strong_all { strong } else { t.text },
                    background: if is_code {
                        t.document_bg
                    } else {
                        egui::Color32::TRANSPARENT
                    },
                    ..Default::default()
                },
            );
        }
    }
    job.wrap.max_width = ui.available_width();
    ui.add(egui::Label::new(job).wrap().selectable(true));
}

const PROMPTS_LIST: &[(&str, &str)] = &[
    ("Explain my query", "Explain my query and its results."),
    (
        "Describe the schema",
        "What tables and columns does the database have?",
    ),
    (
        "Least common value",
        "Which city appears least often in the query results?",
    ),
    (
        "Count cancelled orders",
        "How many cancelled orders are there?",
    ),
    ("Clean up cancelled orders", "Delete the cancelled orders."),
    (
        "Summarize this pull request",
        "Summarize this PR and its checks.",
    ),
    ("Summarize this issue", "Summarize this Jira issue."),
    ("Summarize this page", "Summarize this Confluence page."),
];

struct PromptLibrary {
    shared: Rc<RefCell<Shared>>,
    filter: String,
    selected: Option<usize>,
}

impl View for PromptLibrary {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        let t = cx.tokens().clone();
        tool_strip(ui, &t, |ui| {
            widgets::search_box(ui, &mut self.filter, "Search prompts");
        });
        ui.add_space(2.0);
        let filter = self.filter.to_lowercase();
        for (index, (title, text)) in PROMPTS_LIST.iter().enumerate() {
            if !filter.is_empty() && !title.to_lowercase().contains(&filter) {
                continue;
            }
            let response = widgets::list_row(
                ui,
                &t,
                self.selected == Some(index),
                Some("📝"),
                title,
                None,
            )
            .on_hover_text(*text);
            if response.clicked() {
                self.selected = Some(index);
            }
            if response.double_clicked() {
                self.shared.borrow_mut().pending_prompt = Some((*text).to_owned());
                cx.show_tool(CHAT);
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Double-click a prompt to put it into the chat window.")
                    .small()
                    .color(t.text_weak),
            );
        });
    }
}

struct UsageView {
    shared: Rc<RefCell<Shared>>,
}

impl View for UsageView {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        let t = cx.tokens().clone();
        let shared = self.shared.borrow();
        let total_in: u64 = shared.usage.iter().map(|u| u.prompt_tokens).sum();
        let total_out: u64 = shared.usage.iter().map(|u| u.completion_tokens).sum();
        let cost: f64 = shared.usage.iter().filter_map(|u| u.cost_usd).sum();
        // The studio already pads tool windows left and right.
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(0, 8))
            .show(ui, |ui| {
                section_header(ui, &t, "This session");
                ui.horizontal_wrapped(|ui| {
                    badge(ui, &format!("{} requests", shared.usage.len()), t.accent);
                    badge(ui, &format!("{total_in} input tokens"), t.link);
                    badge(ui, &format!("{total_out} output tokens"), t.success);
                    badge(
                        ui,
                        &format!("${cost:.4} reported by Claude Code"),
                        t.warning,
                    );
                });
                ui.add_space(8.0);
                section_header(ui, &t, "Recent requests");
                if shared.usage.is_empty() {
                    ui.label(RichText::new("No requests yet.").color(t.text_weak));
                }
                let max = shared
                    .usage
                    .iter()
                    .map(|u| u.prompt_tokens + u.completion_tokens)
                    .max()
                    .unwrap_or(1)
                    .max(1) as f32;
                for (index, usage) in shared.usage.iter().enumerate().rev().take(20) {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("#{:<3}", index + 1))
                                .monospace()
                                .color(t.text_weak),
                        );
                        ui.label(RichText::new(&usage.model).monospace());
                        let total = usage.prompt_tokens + usage.completion_tokens;
                        let width = 200.0 * total as f32 / max;
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(200.0, 12.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 0.0, t.input_bg);
                        let filled =
                            egui::Rect::from_min_size(rect.min, egui::vec2(width, rect.height()));
                        ui.painter().rect_filled(filled, 0.0, t.accent);
                        ui.label(format!("{total} tokens"));
                        if let Some(cost) = usage.cost_usd {
                            ui.label(RichText::new(format!("${cost:.4}")).color(t.text_weak));
                        }
                    });
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_setting_selects_the_backend() {
        assert_eq!(
            Backend::from_setting(None),
            Backend::ClaudeCode("sonnet".into())
        );
        assert_eq!(
            Backend::from_setting(Some("opus")),
            Backend::ClaudeCode("opus".into())
        );
        assert_eq!(Backend::from_setting(Some("mock")), Backend::Mock);
        assert_eq!(Backend::from_setting(Some("mock-sonnet")), Backend::Mock);
        assert_eq!(
            Backend::from_setting(Some("haiku")).label(),
            "Claude Code · Haiku"
        );
    }

    #[test]
    fn markdown_tables_drop_the_separator_row() {
        let cells = table_cells("| City | Customers |");
        assert_eq!(cells, vec!["City", "Customers"]);
        assert!(is_separator_row(&table_cells("| --- | :---: |")));
        assert!(!is_separator_row(&table_cells("| Oslo | 1 |")));
    }
}
