//! JSON-RPC 2.0 / MCP message handling. Messages are newline-delimited JSON on stdio.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::tools;

/// Protocol revisions this server speaks, newest first.
const SUPPORTED_PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "\
Tools for building OpenStudio plugins (Rust crates implementing `openstudio::Plugin`).
Recommended workflow:
1. `plugin_guide` (no args = contents) and `api_reference` to learn the API; `list_plugins` for examples.
2. Draft the manifest as JSON (`api_reference` topic `manifest_json` shows the format).
3. `validate_manifest` until it reports no errors.
4. `scaffold_plugin` to create the crate under plugins/ (adds it to the workspace), or
   `generate_manifest_code` to get the Rust builder code for an existing plugin.
5. Implement the views and commands, then `check_plugin` (check, clippy, test).
Rules: every contributed id is `<plugin-id>.<name>`; never add an `egui` dependency, use `openstudio::egui`.";

/// The MCP server state.
pub struct Server {
    root: PathBuf,
}

impl Server {
    /// Creates a server for the workspace at `root`.
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Handles one line of input and returns the line to send back, if any.
    pub fn handle_line(&self, line: &str) -> Option<String> {
        let message: Value = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}")).to_string()),
        };
        match &message {
            Value::Array(batch) => {
                let responses: Vec<Value> = batch.iter().filter_map(|m| self.handle(m)).collect();
                (!responses.is_empty()).then(|| Value::Array(responses).to_string())
            }
            _ => self.handle(&message).map(|r| r.to_string()),
        }
    }

    /// Handles one JSON-RPC message. Notifications and client responses get no answer.
    pub fn handle(&self, message: &Value) -> Option<Value> {
        let method = message.get("method").and_then(Value::as_str)?;
        let id = message.get("id").cloned();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => Ok(initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools::definitions() })),
            "tools/call" => self.call_tool(&params),
            "resources/list" => Ok(json!({ "resources": [] })),
            "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            m if m.starts_with("notifications/") => return None,
            m => Err((-32601, format!("method not found: {m}"))),
        };
        let id = id?;
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => error(id, code, &message),
        })
    }

    fn call_tool(&self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params["name"]
            .as_str()
            .ok_or((-32602, "tools/call needs a `name`".to_owned()))?;
        if !tools::exists(name) {
            return Err((-32602, format!("unknown tool `{name}`")));
        }
        let args = match params.get("arguments") {
            None | Some(Value::Null) => json!({}),
            Some(args) => args.clone(),
        };
        Ok(match tools::call(&self.root, name, &args) {
            Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
            Err(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": true }),
        })
    }
}

fn initialize(params: &Value) -> Value {
    let requested = params["protocolVersion"].as_str().unwrap_or_default();
    let version = SUPPORTED_PROTOCOLS
        .iter()
        .find(|v| **v == requested)
        .unwrap_or(&SUPPORTED_PROTOCOLS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "openstudio-mcp", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        Server::new(crate::workspace::build_root())
    }

    #[test]
    fn initialize_negotiates_version() {
        let s = server();
        let r = s
            .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } }))
            .unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2024-11-05");
        let r = s
            .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } }))
            .unwrap();
        assert_eq!(r["result"]["protocolVersion"], SUPPORTED_PROTOCOLS[0]);
    }

    #[test]
    fn notifications_get_no_reply() {
        let s = server();
        assert!(s.handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    }

    #[test]
    fn lists_and_calls_tools() {
        let s = server();
        let r = s.handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).unwrap();
        assert!(r["result"]["tools"].as_array().unwrap().len() >= 8);
        let r = s
            .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": { "name": "parse_key_chords", "arguments": { "chords": ["Ctrl+Shift+L"] } } }))
            .unwrap();
        assert!(r["result"]["isError"].is_null(), "{r}");
        let r = s
            .handle(&json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "nope" } }))
            .unwrap();
        assert_eq!(r["error"]["code"], -32602);
    }

    #[test]
    fn bad_json_is_a_parse_error() {
        let out = server().handle_line("{not json").unwrap();
        assert!(out.contains("-32700"));
    }
}
