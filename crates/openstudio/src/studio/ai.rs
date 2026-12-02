//! The AI tool broker: checks every tool call against the workspace AI policy, asks the user
//! when the policy says so, dispatches calls to views and plugins and routes the answers
//! back to the caller.

use std::collections::HashMap;

use serde_json::Value;

use super::Studio;
use super::viewer::pane_title;
use crate::plugin::{PluginCx, ToolQuery, ViewCx, next_request_id};
use crate::{
    AiToolDescriptor, AiToolId, AiToolInfo, AiToolResponse, ContextItem, NotifyLevel, PaneRef,
    Permission, PluginId, ToolAccess, ToolCall, ToolOutcome, ToolResult,
};

/// Id of the built-in workspace overview tool.
pub const WORKSPACE_TOOL: &str = "openstudio.workspace";

/// Who sent a tool request.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Origin {
    pub plugin: Option<PluginId>,
    pub pane: Option<PaneRef>,
}

/// A tool call waiting for the user's decision.
#[derive(Clone, Debug)]
pub(crate) struct Approval {
    pub request_id: u64,
    pub call: ToolCall,
    pub access: ToolAccess,
    pub plugin: PluginId,
    pub plugin_name: String,
    pub tool_title: String,
    pub requester: String,
    pub summary: String,
    pub origin: Origin,
}

/// The user's answer to an approval prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    /// Run this call.
    AllowOnce,
    /// Run this call and allow this tool at this access level from now on.
    AlwaysAllow,
    /// Refuse this call.
    Deny,
}

fn workspace_descriptor() -> AiToolDescriptor {
    AiToolDescriptor::read(
        WORKSPACE_TOOL,
        "Workspace overview",
        "The active workspace profile, the active document, open documents and visible tool windows.",
    )
    .ambient()
}

enum Owner {
    Builtin,
    Plugin(usize),
}

impl Studio {
    /// Every tool available to AI assistants right now, with its effective permission.
    pub fn ai_tools(&self) -> Vec<AiToolInfo> {
        let builtin = PluginId::new(crate::BUILTIN_PREFIX);
        let descriptor = workspace_descriptor();
        let mut tools = vec![AiToolInfo {
            permission: self
                .profile
                .ai
                .permission(&builtin, &descriptor.id, descriptor.access),
            descriptor,
            plugin: builtin,
        }];
        for entry in self.host.entries.iter().filter(|e| e.active) {
            for descriptor in &entry.manifest.contributes.ai_tools {
                tools.push(AiToolInfo {
                    permission: self.profile.ai.permission(
                        &entry.manifest.id,
                        &descriptor.id,
                        descriptor.access,
                    ),
                    descriptor: descriptor.clone(),
                    plugin: entry.manifest.id.clone(),
                });
            }
        }
        tools
    }

    /// The active workspace's AI permission policy.
    pub fn ai_policy(&self) -> &crate::AiPolicy {
        &self.profile.ai
    }

    /// Replaces the active workspace's AI permission policy.
    pub fn set_ai_policy(&mut self, policy: crate::AiPolicy) {
        self.profile.ai = policy;
    }

    /// Turns all AI tool access on or off for the active workspace.
    pub fn set_ai_enabled(&mut self, enabled: bool) {
        self.profile.ai.enabled = enabled;
    }

    /// Number of tool calls waiting for the user's approval.
    pub fn pending_ai_approvals(&self) -> usize {
        self.approvals.len()
    }

    /// Answers sent to the host application (requests queued with `Studio::request`).
    pub fn take_ai_tool_responses(&mut self) -> Vec<AiToolResponse> {
        std::mem::take(&mut self.host_ai_responses)
    }

    /// Records which pane has focus so tools can find "the active editor" even while the
    /// user is typing in an AI chat.
    pub(crate) fn track_focus(&mut self) {
        let Some(pane) = self.command_target() else {
            return;
        };
        if self.mru.first() != Some(&pane) {
            self.mru.retain(|p| p != &pane);
            self.mru.insert(0, pane);
            self.mru.truncate(64);
        }
    }

    pub(crate) fn handle_invoke_ai_tools(
        &mut self,
        origin: Origin,
        request_id: u64,
        mut calls: Vec<ToolCall>,
        include_ambient: bool,
    ) {
        for call in &mut calls {
            if call.id == 0 {
                call.id = next_request_id();
            }
        }
        if include_ambient {
            for info in self.ai_tools() {
                let d = &info.descriptor;
                if d.ambient
                    && d.access == ToolAccess::Read
                    && info.permission != Permission::Deny
                    && !calls.iter().any(|c| c.tool == d.id)
                {
                    calls.push(ToolCall {
                        id: next_request_id(),
                        tool: d.id.clone(),
                        args: Value::Object(Default::default()),
                    });
                }
            }
        }

        let mut results = Vec::new();
        let mut pending = 0;
        for call in calls {
            let (owner, plugin, descriptor) = match self.resolve_tool(&call.tool) {
                Ok(found) => found,
                Err(message) => {
                    results.push(ToolResult {
                        call,
                        access: ToolAccess::Read,
                        outcome: ToolOutcome::Error { message },
                    });
                    continue;
                }
            };
            let access = match owner {
                Owner::Builtin => descriptor.access,
                Owner::Plugin(index) => self.host.entries[index]
                    .plugin
                    .classify_tool_call(&call.tool, &call.args)
                    .unwrap_or(descriptor.access),
            };
            match self.profile.ai.permission(&plugin, &call.tool, access) {
                Permission::Allow => results.push(self.run_tool(&owner, call, access)),
                Permission::Deny => {
                    let reason = self.denial_reason(&plugin, access);
                    self.audit(&call, access, "denied by policy");
                    results.push(ToolResult {
                        call,
                        access,
                        outcome: ToolOutcome::Denied { reason },
                    });
                }
                Permission::Ask => {
                    let (plugin_name, summary) = match owner {
                        Owner::Builtin => ("Studio".to_owned(), None),
                        Owner::Plugin(index) => {
                            let entry = &self.host.entries[index];
                            (
                                entry.manifest.name.clone(),
                                entry.plugin.describe_tool_call(&call.tool, &call.args),
                            )
                        }
                    };
                    let summary = summary.unwrap_or_else(|| {
                        serde_json::to_string_pretty(&call.args).unwrap_or_default()
                    });
                    let requester = origin
                        .plugin
                        .as_ref()
                        .and_then(|id| self.host.manifest(id))
                        .map(|m| m.name.clone())
                        .unwrap_or_else(|| self.app_name.clone());
                    self.approvals.push_back(Approval {
                        request_id,
                        call,
                        access,
                        plugin,
                        plugin_name,
                        tool_title: descriptor.title.clone(),
                        requester,
                        summary,
                        origin: origin.clone(),
                    });
                    pending += 1;
                }
            }
        }
        let response = AiToolResponse {
            request: request_id,
            results,
            pending,
            available: self.ai_tools(),
        };
        self.deliver_ai(&origin, response);
    }

    /// Applies the user's decision to the oldest pending approval.
    pub fn resolve_ai_approval(&mut self, decision: ApprovalDecision) {
        let Some(approval) = self.approvals.pop_front() else {
            return;
        };
        let result = match decision {
            ApprovalDecision::Deny => {
                self.audit(&approval.call, approval.access, "denied by user");
                ToolResult {
                    call: approval.call,
                    access: approval.access,
                    outcome: ToolOutcome::Denied {
                        reason: "The user declined this action.".to_owned(),
                    },
                }
            }
            ApprovalDecision::AllowOnce | ApprovalDecision::AlwaysAllow => {
                if decision == ApprovalDecision::AlwaysAllow {
                    self.profile.ai.plugin_mut(&approval.plugin).set_override(
                        &approval.call.tool,
                        approval.access,
                        Some(Permission::Allow),
                    );
                }
                match self.resolve_tool(&approval.call.tool) {
                    Ok((owner, _, _)) => self.run_tool(&owner, approval.call, approval.access),
                    Err(message) => ToolResult {
                        call: approval.call,
                        access: approval.access,
                        outcome: ToolOutcome::Error { message },
                    },
                }
            }
        };
        let pending = self
            .approvals
            .iter()
            .filter(|a| a.request_id == approval.request_id && a.origin == approval.origin)
            .count();
        let response = AiToolResponse {
            request: approval.request_id,
            results: vec![result],
            pending,
            available: self.ai_tools(),
        };
        self.deliver_ai(&approval.origin, response);
    }

    /// Denies every pending approval (e.g. when the workspace changes).
    pub(crate) fn deny_all_approvals(&mut self) {
        while !self.approvals.is_empty() {
            self.resolve_ai_approval(ApprovalDecision::Deny);
        }
    }

    fn resolve_tool(&self, tool: &AiToolId) -> Result<(Owner, PluginId, AiToolDescriptor), String> {
        if tool.as_str() == WORKSPACE_TOOL {
            return Ok((
                Owner::Builtin,
                PluginId::new(crate::BUILTIN_PREFIX),
                workspace_descriptor(),
            ));
        }
        let index = self
            .host
            .ai_tool_owner_index(tool)
            .ok_or_else(|| format!("Unknown tool `{tool}`."))?;
        let entry = &self.host.entries[index];
        if !entry.active {
            return Err(format!(
                "The tool `{tool}` belongs to \"{}\", which is disabled in this workspace.",
                entry.manifest.name
            ));
        }
        let descriptor = self
            .host
            .ai_tool(tool)
            .cloned()
            .ok_or_else(|| format!("Unknown tool `{tool}`."))?;
        Ok((Owner::Plugin(index), entry.manifest.id.clone(), descriptor))
    }

    fn denial_reason(&self, plugin: &PluginId, access: ToolAccess) -> String {
        if !self.profile.ai.enabled {
            return "AI tools are turned off in this workspace (Tools > Options > AI Permissions)."
                .to_owned();
        }
        let name = self
            .host
            .manifest(plugin)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "Studio".to_owned());
        format!(
            "The workspace policy denies {} access to {name} (Tools > Options > AI Permissions).",
            access.label().to_lowercase()
        )
    }

    fn audit(&mut self, call: &ToolCall, access: ToolAccess, outcome: &str) {
        let message = super::Message {
            level: if outcome.starts_with("denied") {
                NotifyLevel::Warning
            } else {
                NotifyLevel::Info
            },
            text: format!(
                "AI tool {} ({}) {outcome}",
                call.tool,
                access.label().to_lowercase()
            ),
            shown_at: None,
        };
        self.log.push(message);
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn run_tool(&mut self, owner: &Owner, call: ToolCall, access: ToolAccess) -> ToolResult {
        let outcome = match owner {
            Owner::Builtin => Ok(vec![self.workspace_context()]),
            Owner::Plugin(index) => self.run_plugin_tool(*index, &call),
        };
        let outcome = match outcome {
            Ok(items) => {
                self.audit(&call, access, "ran");
                ToolOutcome::Ok { items }
            }
            Err(message) => {
                self.audit(&call, access, "failed");
                ToolOutcome::Error { message }
            }
        };
        ToolResult {
            call,
            access,
            outcome,
        }
    }

    fn run_plugin_tool(
        &mut self,
        index: usize,
        call: &ToolCall,
    ) -> Result<Vec<ContextItem>, String> {
        let focused = self.command_target();
        let mut candidates: Vec<PaneRef> = self
            .mru
            .iter()
            .filter(|pane| self.views.contains_key(*pane))
            .cloned()
            .collect();
        let mut rest: Vec<PaneRef> = self
            .views
            .keys()
            .filter(|pane| !candidates.contains(pane))
            .cloned()
            .collect();
        rest.sort();
        candidates.extend(rest);
        candidates.retain(|pane| self.host.owner_index(pane) == Some(index));

        let mut seen: HashMap<String, usize> = HashMap::new();
        for pane in candidates {
            let kind = match &pane {
                PaneRef::Tool { id, .. } => id.to_string(),
                PaneRef::Document { doc_type, .. } => doc_type.to_string(),
                PaneRef::DocumentWell => continue,
            };
            let recency = {
                let counter = seen.entry(kind).or_insert(0);
                let value = *counter;
                *counter += 1;
                value
            };
            let query = ToolQuery {
                recency,
                focused: focused.as_ref() == Some(&pane),
            };
            let entry = &self.host.entries[index];
            let Some(view) = self.views.get_mut(&pane) else {
                continue;
            };
            let mut cx = ViewCx {
                plugin_id: &entry.manifest.id,
                pane: &pane,
                settings: &entry.settings,
                theme: &self.theme,
                queue: &mut self.queue,
                focused: query.focused,
            };
            if let Some(result) = view.invoke_tool(&call.tool, &call.args, &query, &mut cx) {
                return result.map(|items| {
                    items
                        .into_iter()
                        .map(|mut item| {
                            item.source.get_or_insert_with(|| pane.clone());
                            item
                        })
                        .collect()
                });
            }
        }
        let entry = &mut self.host.entries[index];
        let mut cx = PluginCx::new(
            &entry.manifest.id,
            &entry.settings,
            &self.theme,
            &mut self.queue,
        );
        entry.plugin.invoke_tool(&call.tool, &call.args, &mut cx)
    }

    fn deliver_ai(&mut self, origin: &Origin, response: AiToolResponse) {
        if let Some(pane) = &origin.pane
            && let Some(owner) = self.host.owner_index(pane)
            && self.host.entries[owner].active
            && let Some(view) = self.views.get_mut(pane)
        {
            let entry = &self.host.entries[owner];
            let mut cx = ViewCx {
                plugin_id: &entry.manifest.id,
                pane,
                settings: &entry.settings,
                theme: &self.theme,
                queue: &mut self.queue,
                focused: false,
            };
            view.on_ai_tool_response(&response, &mut cx);
            return;
        }
        if let Some(plugin) = &origin.plugin
            && let Some(entry) = self
                .host
                .entries
                .iter_mut()
                .find(|e| &e.manifest.id == plugin && e.active)
        {
            let mut cx = PluginCx::new(
                &entry.manifest.id,
                &entry.settings,
                &self.theme,
                &mut self.queue,
            );
            entry.plugin.on_ai_tool_response(&response, &mut cx);
            return;
        }
        if origin.plugin.is_none() {
            self.host_ai_responses.push(response);
        }
    }

    fn workspace_context(&self) -> ContextItem {
        let title = |pane: &PaneRef| pane_title(&self.host, &self.views, pane);
        let panes = self.dock.visible_panes();
        let documents: Vec<String> = panes
            .iter()
            .filter(|p| p.is_document())
            .map(&title)
            .collect();
        let tools: Vec<String> = panes.iter().filter(|p| p.is_tool()).map(&title).collect();
        let active = self
            .mru
            .iter()
            .find(|p| p.is_document() && panes.contains(p))
            .map(&title)
            .unwrap_or_else(|| "none".to_owned());
        let plugins: Vec<String> = self
            .host
            .entries
            .iter()
            .filter(|e| e.active)
            .map(|e| e.manifest.name.clone())
            .collect();
        ContextItem::markdown(
            "Workspace",
            format!(
                "- Workspace profile: {}\n- Active document: {active}\n- Open documents: {}\n- Visible tool windows: {}\n- Enabled plugins: {}",
                self.profile.name,
                if documents.is_empty() {
                    "none".to_owned()
                } else {
                    documents.join(", ")
                },
                if tools.is_empty() {
                    "none".to_owned()
                } else {
                    tools.join(", ")
                },
                plugins.join(", "),
            ),
        )
    }
}
