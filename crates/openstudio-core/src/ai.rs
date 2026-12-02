//! AI integration: tools that plugins expose to AI assistants, and the permission policy
//! that decides which tool calls an assistant may make.
//!
//! A plugin declares [`AiToolDescriptor`]s in its manifest. They map one-to-one onto the
//! "tools" / "functions" of LLM APIs: an id, a description for the model and a JSON schema
//! for the arguments. Any plugin (typically an AI chat) can invoke tools through the studio
//! with `HostRequest::InvokeAiTools`. The studio classifies every call by [`ToolAccess`],
//! checks it against the workspace [`AiPolicy`], asks the user when needed, runs it and
//! routes the [`AiToolResponse`] back to the caller.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AiToolId, PaneRef, PluginId};

/// What a tool call does, from least to most dangerous.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolAccess {
    /// Only reads data (editor contents, schema, query results, issues, ...).
    Read,
    /// Changes content inside the studio (editor text, opened documents) but nothing outside.
    Edit,
    /// Has side effects outside the studio (write queries, transitions, approvals, ...).
    Write,
}

impl ToolAccess {
    /// All access levels.
    pub const ALL: [ToolAccess; 3] = [ToolAccess::Read, ToolAccess::Edit, ToolAccess::Write];

    /// Human readable name.
    pub fn label(self) -> &'static str {
        match self {
            ToolAccess::Read => "Read",
            ToolAccess::Edit => "Edit",
            ToolAccess::Write => "Write",
        }
    }
}

/// Whether a class of tool calls may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Run without asking.
    Allow,
    /// Ask the user every time.
    Ask,
    /// Never run.
    Deny,
}

impl Permission {
    /// All permissions.
    pub const ALL: [Permission; 3] = [Permission::Allow, Permission::Ask, Permission::Deny];

    /// Human readable name.
    pub fn label(self) -> &'static str {
        match self {
            Permission::Allow => "Allow",
            Permission::Ask => "Ask",
            Permission::Deny => "Deny",
        }
    }
}

/// Describes a tool a plugin offers to AI assistants.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiToolDescriptor {
    /// Fully qualified id, used as the tool name for the model.
    pub id: AiToolId,
    /// Short title for the UI.
    pub title: String,
    /// Description for the model: what the tool returns or does and when to use it.
    pub description: String,
    /// JSON schema of the arguments object.
    #[serde(default = "empty_schema")]
    pub parameters: Value,
    /// The most dangerous thing the tool can do. Individual calls may be classified as less
    /// dangerous by the plugin (e.g. a `SELECT` through a query tool is `Read`).
    pub access: ToolAccess,
    /// Include automatically as context with every request that asks for ambient context.
    /// Only honoured for read tools that need no arguments.
    #[serde(default)]
    pub ambient: bool,
}

fn empty_schema() -> Value {
    serde_json::json!({ "type": "object", "properties": {} })
}

impl AiToolDescriptor {
    /// A read-only tool without arguments.
    pub fn read(id: impl Into<AiToolId>, title: &str, description: &str) -> Self {
        Self {
            id: id.into(),
            title: title.to_owned(),
            description: description.to_owned(),
            parameters: empty_schema(),
            access: ToolAccess::Read,
            ambient: false,
        }
    }

    /// A tool that edits studio content.
    pub fn edit(id: impl Into<AiToolId>, title: &str, description: &str) -> Self {
        Self {
            access: ToolAccess::Edit,
            ..Self::read(id, title, description)
        }
    }

    /// A tool with external side effects.
    pub fn write(id: impl Into<AiToolId>, title: &str, description: &str) -> Self {
        Self {
            access: ToolAccess::Write,
            ..Self::read(id, title, description)
        }
    }

    /// Sets the JSON schema of the arguments.
    pub fn parameters(mut self, schema: Value) -> Self {
        self.parameters = schema;
        self
    }

    /// Marks a read tool as ambient context.
    pub fn ambient(mut self) -> Self {
        self.ambient = true;
        self
    }
}

/// One tool invocation requested by an assistant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// Caller-chosen id used to match results (assigned automatically when `0`).
    #[serde(default)]
    pub id: u64,
    /// Tool to call.
    pub tool: AiToolId,
    /// Arguments object.
    #[serde(default)]
    pub args: Value,
}

impl ToolCall {
    /// A call without an explicit id.
    pub fn new(tool: impl Into<AiToolId>, args: Value) -> Self {
        Self {
            id: 0,
            tool: tool.into(),
            args,
        }
    }
}

/// Content returned by a tool.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContextContent {
    /// Plain text.
    Text {
        /// The text.
        text: String,
    },
    /// Markdown.
    Markdown {
        /// The markdown.
        text: String,
    },
    /// Source code.
    Code {
        /// Language tag, e.g. `sql`, `diff`.
        language: String,
        /// The code.
        code: String,
    },
    /// Structured data.
    Json {
        /// The value.
        value: Value,
    },
    /// Tabular data.
    Table {
        /// Column names.
        columns: Vec<String>,
        /// Rows (possibly truncated).
        rows: Vec<Vec<String>>,
        /// Total number of rows before truncation.
        total_rows: usize,
    },
}

/// A piece of information returned by a tool.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContextItem {
    /// Short title, e.g. "Active SQL query".
    pub title: String,
    /// The content.
    pub content: ContextContent,
    /// The pane the data came from, if any.
    #[serde(default)]
    pub source: Option<PaneRef>,
}

impl ContextItem {
    /// Plain text item.
    pub fn text(title: &str, text: impl Into<String>) -> Self {
        Self::new(title, ContextContent::Text { text: text.into() })
    }

    /// Markdown item.
    pub fn markdown(title: &str, text: impl Into<String>) -> Self {
        Self::new(title, ContextContent::Markdown { text: text.into() })
    }

    /// Code item.
    pub fn code(title: &str, language: &str, code: impl Into<String>) -> Self {
        Self::new(
            title,
            ContextContent::Code {
                language: language.to_owned(),
                code: code.into(),
            },
        )
    }

    /// JSON item.
    pub fn json(title: &str, value: Value) -> Self {
        Self::new(title, ContextContent::Json { value })
    }

    /// Table item.
    pub fn table(
        title: &str,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
        total_rows: usize,
    ) -> Self {
        Self::new(
            title,
            ContextContent::Table {
                columns,
                rows,
                total_rows,
            },
        )
    }

    /// Generic constructor.
    pub fn new(title: &str, content: ContextContent) -> Self {
        Self {
            title: title.to_owned(),
            content,
            source: None,
        }
    }

    /// Sets the source pane.
    pub fn from_pane(mut self, pane: PaneRef) -> Self {
        self.source = Some(pane);
        self
    }

    /// Renders the item as markdown suitable for an LLM prompt, truncated to `max_chars`.
    pub fn to_prompt_text(&self, max_chars: usize) -> String {
        let body = match &self.content {
            ContextContent::Text { text } | ContextContent::Markdown { text } => text.clone(),
            ContextContent::Code { language, code } => format!("```{language}\n{code}\n```"),
            ContextContent::Json { value } => format!(
                "```json\n{}\n```",
                serde_json::to_string_pretty(value).unwrap_or_default()
            ),
            ContextContent::Table {
                columns,
                rows,
                total_rows,
            } => {
                let mut out = format!(
                    "| {} |
|{}
",
                    columns.join(" | "),
                    " --- |".repeat(columns.len())
                );
                for row in rows {
                    out.push_str(&format!("| {} |\n", row.join(" | ")));
                }
                if *total_rows > rows.len() {
                    out.push_str(&format!("({} of {} rows shown)\n", rows.len(), total_rows));
                }
                out
            }
        };
        let mut text = format!("### {}\n{}", self.title, body);
        if text.chars().count() > max_chars {
            text = text.chars().take(max_chars).collect::<String>() + "\n…(truncated)";
        }
        text
    }
}

/// Result of one tool call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ToolOutcome {
    /// The tool ran.
    Ok {
        /// Returned information.
        items: Vec<ContextItem>,
    },
    /// The workspace policy or the user refused the call.
    Denied {
        /// Why.
        reason: String,
    },
    /// The tool failed or does not exist.
    Error {
        /// Error message.
        message: String,
    },
}

/// A tool call with its classification and outcome.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    /// The call.
    pub call: ToolCall,
    /// How the call was classified.
    pub access: ToolAccess,
    /// What happened.
    pub outcome: ToolOutcome,
}

/// A tool as seen by an assistant: descriptor plus owner and effective permission.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiToolInfo {
    /// The tool.
    pub descriptor: AiToolDescriptor,
    /// Owning plugin.
    pub plugin: PluginId,
    /// Effective permission for the tool's declared access level.
    pub permission: Permission,
}

/// Answer to `HostRequest::InvokeAiTools`. A request may produce several responses when
/// some calls wait for user approval; `pending` tells how many results are still to come.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiToolResponse {
    /// The request id chosen by the caller.
    pub request: u64,
    /// Results available now.
    pub results: Vec<ToolResult>,
    /// Number of calls still waiting for approval.
    pub pending: usize,
    /// Tools currently available to assistants.
    pub available: Vec<AiToolInfo>,
}

/// A per-tool, per-access permission override.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolOverride {
    /// The tool.
    pub tool: AiToolId,
    /// The access level the override applies to.
    pub access: ToolAccess,
    /// The permission.
    pub permission: Permission,
}

/// AI permissions for the tools of one plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginAiPolicy {
    /// Read calls.
    pub read: Permission,
    /// Edit calls.
    pub edit: Permission,
    /// Write calls.
    pub write: Permission,
    /// Exceptions for individual tools.
    pub overrides: Vec<ToolOverride>,
}

impl Default for PluginAiPolicy {
    fn default() -> Self {
        Self {
            read: Permission::Allow,
            edit: Permission::Ask,
            write: Permission::Deny,
            overrides: Vec::new(),
        }
    }
}

impl PluginAiPolicy {
    /// The permission for an access level, ignoring overrides.
    pub fn for_access(&self, access: ToolAccess) -> Permission {
        match access {
            ToolAccess::Read => self.read,
            ToolAccess::Edit => self.edit,
            ToolAccess::Write => self.write,
        }
    }

    /// Sets the permission for an access level.
    pub fn set_access(&mut self, access: ToolAccess, permission: Permission) {
        match access {
            ToolAccess::Read => self.read = permission,
            ToolAccess::Edit => self.edit = permission,
            ToolAccess::Write => self.write = permission,
        }
    }

    /// The override for a tool and access level, if any.
    pub fn override_for(&self, tool: &AiToolId, access: ToolAccess) -> Option<Permission> {
        self.overrides
            .iter()
            .find(|o| &o.tool == tool && o.access == access)
            .map(|o| o.permission)
    }

    /// Sets (or with `None` removes) an override.
    pub fn set_override(
        &mut self,
        tool: &AiToolId,
        access: ToolAccess,
        permission: Option<Permission>,
    ) {
        self.overrides
            .retain(|o| !(&o.tool == tool && o.access == access));
        if let Some(permission) = permission {
            self.overrides.push(ToolOverride {
                tool: tool.clone(),
                access,
                permission,
            });
        }
    }
}

/// The AI permission policy of a workspace profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiPolicy {
    /// Master switch: when off, assistants cannot call any tool.
    pub enabled: bool,
    /// Per-plugin policies; plugins without an entry use [`PluginAiPolicy::default`].
    pub plugins: BTreeMap<PluginId, PluginAiPolicy>,
}

impl Default for AiPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            plugins: BTreeMap::new(),
        }
    }
}

impl AiPolicy {
    /// The policy of a plugin (default if none is stored).
    pub fn plugin(&self, plugin: &PluginId) -> PluginAiPolicy {
        self.plugins.get(plugin).cloned().unwrap_or_default()
    }

    /// Mutable policy of a plugin, created with defaults when missing.
    pub fn plugin_mut(&mut self, plugin: &PluginId) -> &mut PluginAiPolicy {
        self.plugins.entry(plugin.clone()).or_default()
    }

    /// Decides whether a call of `tool` (owned by `plugin`) classified as `access` may run.
    pub fn permission(&self, plugin: &PluginId, tool: &AiToolId, access: ToolAccess) -> Permission {
        if !self.enabled {
            return Permission::Deny;
        }
        let policy = self.plugin(plugin);
        policy
            .override_for(tool, access)
            .unwrap_or_else(|| policy.for_access(access))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_policy_allows_reads_and_denies_writes() {
        let policy = AiPolicy::default();
        let sql = PluginId::new("sql");
        let tool = AiToolId::new("sql.run_query");
        assert_eq!(
            policy.permission(&sql, &tool, ToolAccess::Read),
            Permission::Allow
        );
        assert_eq!(
            policy.permission(&sql, &tool, ToolAccess::Edit),
            Permission::Ask
        );
        assert_eq!(
            policy.permission(&sql, &tool, ToolAccess::Write),
            Permission::Deny
        );
    }

    #[test]
    fn overrides_are_per_access_level() {
        let mut policy = AiPolicy::default();
        let sql = PluginId::new("sql");
        let tool = AiToolId::new("sql.run_query");
        policy
            .plugin_mut(&sql)
            .set_override(&tool, ToolAccess::Read, Some(Permission::Ask));
        assert_eq!(
            policy.permission(&sql, &tool, ToolAccess::Read),
            Permission::Ask
        );
        assert_eq!(
            policy.permission(&sql, &tool, ToolAccess::Write),
            Permission::Deny
        );
        policy.plugin_mut(&sql).write = Permission::Allow;
        assert_eq!(
            policy.permission(&sql, &tool, ToolAccess::Write),
            Permission::Allow
        );
        policy.enabled = false;
        assert_eq!(
            policy.permission(&sql, &tool, ToolAccess::Read),
            Permission::Deny
        );
    }

    #[test]
    fn prompt_text_renders_tables_and_truncates() {
        let item = ContextItem::table(
            "Results",
            vec!["Id".into(), "Name".into()],
            vec![vec!["1".into(), "Ava".into()]],
            10,
        );
        let text = item.to_prompt_text(1000);
        assert!(text.contains(
            "| Id | Name |
| --- | --- |
| 1 | Ava |"
        ));
        assert!(text.contains("(1 of 10 rows shown)"));
        assert!(
            ContextItem::text("T", "x".repeat(100))
                .to_prompt_text(20)
                .ends_with("…(truncated)")
        );
    }

    #[test]
    fn serde_roundtrip() {
        let response = AiToolResponse {
            request: 7,
            results: vec![ToolResult {
                call: ToolCall::new("sql.schema", json!({ "table": "Orders" })),
                access: ToolAccess::Read,
                outcome: ToolOutcome::Ok {
                    items: vec![ContextItem::code("Query", "sql", "SELECT 1")],
                },
            }],
            pending: 0,
            available: Vec::new(),
        };
        let json = serde_json::to_string(&response).unwrap();
        assert_eq!(
            serde_json::from_str::<AiToolResponse>(&json).unwrap(),
            response
        );
    }
}
