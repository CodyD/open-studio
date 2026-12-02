//! A deterministic stand-in for an LLM.
//!
//! `plan` plays the part of the model choosing tool calls from the user's question and
//! the tools the studio advertises; `compose` plays the part of the model writing an answer
//! from the tool results. Swap both for a real model call (send `AiToolInfo`s as tool
//! definitions, feed `ToolResult`s back) to get a real assistant.

use openstudio::serde_json::{Value, json};
use openstudio::{AiToolInfo, ContextContent, ContextItem, ToolCall, ToolOutcome, ToolResult};

const TABLES: &[&str] = &[
    "Customers",
    "Orders",
    "Products",
    "OrderLines",
    "Employees",
    "Suppliers",
    "Categories",
    "Warehouses",
    "Items",
    "StockMovements",
];

fn detect_table(lower: &str) -> Option<&'static str> {
    TABLES
        .iter()
        .copied()
        .filter(|t| lower.contains(&t.to_lowercase()))
        .max_by_key(|t| t.len())
}

fn extract_sql(prompt: &str) -> Option<String> {
    if let Some(start) = prompt.find("```") {
        let rest = &prompt[start + 3..];
        let rest = rest.strip_prefix("sql").unwrap_or(rest);
        if let Some(end) = rest.find("```") {
            return Some(rest[..end].trim().to_owned());
        }
    }
    if let Some(start) = prompt.find('`') {
        let rest = &prompt[start + 1..];
        if let Some(end) = rest.find('`') {
            let candidate = rest[..end].trim();
            let lower = candidate.to_lowercase();
            if [
                "select", "insert", "update", "delete", "with", "drop", "exec",
            ]
            .iter()
            .any(|k| lower.starts_with(k))
            {
                return Some(candidate.to_owned());
            }
        }
    }
    None
}

/// Chooses tool calls for a question. Only tools the studio advertises are used.
pub fn plan(prompt: &str, available: &[AiToolInfo]) -> Vec<ToolCall> {
    let lower = prompt.to_lowercase();
    let has = |id: &str| available.iter().any(|t| t.descriptor.id.as_str() == id);
    let any = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    let mut calls = Vec::new();
    let mut push = |tool: &str, args: Value| {
        if has(tool) && !calls.iter().any(|c: &ToolCall| c.tool.as_str() == tool) {
            calls.push(ToolCall::new(tool, args));
        }
    };

    let table = detect_table(&lower);
    if any(&["schema", "table", "column", "field", "structure", "index"]) {
        push(
            "sql.schema",
            table.map_or_else(|| json!({}), |t| json!({ "table": t })),
        );
    }
    if any(&["history", "ran before", "previous quer", "executed so far"]) {
        push("sql.history", json!({}));
    }
    let explicit_sql = extract_sql(prompt);
    let wants_write = any(&[
        "delete ", "remove ", "drop ", "truncate", "clean up", "archive ",
    ]);
    if let Some(sql) = &explicit_sql
        && any(&["run", "execute", "try"])
    {
        push("sql.run_query", json!({ "sql": sql }));
    } else if wants_write {
        let target = table.unwrap_or("Orders");
        let sql = if lower.contains("cancel") {
            "DELETE FROM Orders WHERE Status = 'Cancelled'".to_owned()
        } else if lower.contains("archive") {
            format!("UPDATE {target} SET Status = 'Archived' WHERE Status = 'Delivered'")
        } else {
            format!("DELETE FROM {target}")
        };
        push("sql.run_query", json!({ "sql": sql }));
    } else if any(&["how many", "count ", "number of"]) {
        let target = table.unwrap_or("Customers");
        let filter = if lower.contains("cancel") && target == "Orders" {
            " WHERE Status = 'Cancelled'"
        } else {
            ""
        };
        push(
            "sql.run_query",
            json!({ "sql": format!("SELECT COUNT(*) AS Total FROM {target}{filter}") }),
        );
    } else if any(&["show me", "list ", "top ", "sample"]) && table.is_some() {
        push(
            "sql.run_query",
            json!({ "sql": format!("SELECT TOP 10 * FROM {}", table.unwrap_or("Customers")) }),
        );
    }
    if any(&[
        "into the editor",
        "write a query",
        "rewrite",
        "put it in",
        "draft a query",
    ]) {
        let target = table.unwrap_or("Customers");
        push(
            "sql.set_editor_text",
            json!({ "sql": format!("SELECT TOP 100 *\nFROM {target}\nORDER BY Id DESC;") }),
        );
    }

    if any(&[
        "search issues",
        "find issues",
        "backlog",
        "which issues",
        "open issues",
    ]) {
        push("jira.search_issues", json!({}));
    }
    if any(&["move ", "mark ", "transition"]) {
        let status = ["in progress", "in review", "to do", "done"]
            .into_iter()
            .find(|s| lower.contains(s));
        if let Some(status) = status {
            let status = match status {
                "in progress" => "In Progress",
                "in review" => "In Review",
                "to do" => "To Do",
                _ => "Done",
            };
            push("jira.transition_issue", json!({ "status": status }));
        }
    }
    if any(&["open prs", "pull requests", "list prs", "other prs"]) {
        push("github.list_prs", json!({}));
    }
    if lower.contains("approve") {
        push("github.review_pr", json!({ "verdict": "approve" }));
    } else if lower.contains("request changes") {
        push("github.review_pr", json!({ "verdict": "request_changes" }));
    }
    if any(&[
        "search confluence",
        "find page",
        "docs about",
        "documentation",
    ]) {
        let text = lower
            .split_whitespace()
            .last()
            .unwrap_or_default()
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_owned();
        push("confluence.search_pages", json!({ "text": text }));
    }
    calls
}

fn one_line(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > max {
        format!("{}…", flat.chars().take(max).collect::<String>())
    } else {
        flat
    }
}

fn explain_sql(sql: &str) -> Option<String> {
    let lower = sql.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let from = words.iter().position(|w| *w == "from")?;
    let table = words
        .get(from + 1)?
        .trim_end_matches(';')
        .trim_start_matches("dbo.");
    let mut parts = Vec::new();
    match words.iter().position(|w| *w == "top") {
        Some(i) => parts.push(format!(
            "returns the first {} rows of `{table}`",
            words.get(i + 1).unwrap_or(&"?")
        )),
        None => parts.push(format!("returns rows from `{table}`")),
    }
    if let Some(i) = words.iter().position(|w| *w == "where") {
        parts.push(format!(
            "filtered by `{}`",
            words[i + 1..]
                .iter()
                .take_while(|w| **w != "order")
                .copied()
                .collect::<Vec<_>>()
                .join(" ")
                .trim_end_matches(';')
        ));
    }
    if let Some(i) = words.iter().position(|w| *w == "order") {
        let column = words.get(i + 2).unwrap_or(&"?").trim_end_matches(';');
        let direction = if words.get(i + 3).is_some_and(|w| w.starts_with("desc")) {
            "newest/highest first"
        } else {
            "ascending"
        };
        parts.push(format!("sorted by `{column}` ({direction})"));
    }
    Some(format!("The query {}.", parts.join(", ")))
}

fn summarize(item: &ContextItem) -> String {
    match &item.content {
        ContextContent::Code { language, code } if language == "sql" => {
            let mut text = format!("**{}**\n```sql\n{}\n```", item.title, code.trim());
            if let Some(explanation) = explain_sql(code) {
                text.push('\n');
                text.push_str(&explanation);
            }
            text
        }
        ContextContent::Code { language, code } if language == "diff" => {
            let added = code.lines().filter(|l| l.starts_with('+')).count();
            let removed = code.lines().filter(|l| l.starts_with('-')).count();
            format!(
                "**{}**: {added} lines added, {removed} removed. The change wraps the webhook call in a retry loop.",
                item.title
            )
        }
        ContextContent::Code { code, .. } => {
            format!("**{}**: `{}`", item.title, one_line(code, 160))
        }
        ContextContent::Table {
            columns,
            rows,
            total_rows,
        } => {
            let mut text = format!(
                "**{}** — {total_rows} row{}, columns {}.",
                item.title,
                if *total_rows == 1 { "" } else { "s" },
                columns.join(", ")
            );
            if let Some(first) = rows.first() {
                let pairs: Vec<String> = columns
                    .iter()
                    .zip(first)
                    .take(5)
                    .map(|(c, v)| format!("{c} = {v}"))
                    .collect();
                text.push_str(&format!(" First row: {}.", pairs.join(", ")));
            }
            text
        }
        ContextContent::Text { text } | ContextContent::Markdown { text } => {
            format!("**{}**: {}", item.title, one_line(text, 320))
        }
        ContextContent::Json { value } => {
            format!("**{}**: {}", item.title, one_line(&value.to_string(), 200))
        }
    }
}

fn action_of(call: &ToolCall) -> String {
    match call.tool.as_str() {
        "sql.run_query" => format!("run `{}`", call.args["sql"].as_str().unwrap_or("?")),
        "jira.transition_issue" => format!(
            "move the issue to {}",
            call.args["status"].as_str().unwrap_or("?")
        ),
        "github.review_pr" => format!(
            "submit a \"{}\" review",
            call.args["verdict"].as_str().unwrap_or("?")
        ),
        "sql.set_editor_text" => "write into your query editor".to_owned(),
        other => format!("use `{other}`"),
    }
}

/// Writes the assistant's answer from the tool results.
pub fn compose(
    prompt: &str,
    results: &[ToolResult],
    explicit: bool,
    model: &str,
    temperature: f64,
) -> String {
    let mut sections = Vec::new();
    let mut blocked_write = false;
    let mut used = 0;
    let mut seen_code: Vec<String> = Vec::new();
    for result in results {
        match &result.outcome {
            ToolOutcome::Ok { items } => {
                if result.call.tool.as_str() == "openstudio.workspace" && results.len() > 1 {
                    continue;
                }
                used += 1;
                for item in items {
                    if let ContextContent::Code { code, .. } = &item.content {
                        let key = one_line(code, 10_000).trim_end_matches(';').to_lowercase();
                        if seen_code.contains(&key) {
                            continue;
                        }
                        seen_code.push(key);
                    }
                    sections.push(summarize(item));
                }
            }
            ToolOutcome::Denied { reason } => {
                blocked_write |= result.access == openstudio::ToolAccess::Write;
                sections.push(format!(
                    "⛔ I wanted to {}, but I'm not allowed to: {reason}",
                    action_of(&result.call)
                ));
            }
            ToolOutcome::Error { message } => {
                let quiet = !explicit
                    && (message.starts_with("No ") || message.contains("not been executed"));
                if !quiet {
                    sections.push(format!("⚠ `{}` failed: {message}", result.call.tool));
                }
            }
        }
    }

    let mut reply = String::new();
    if sections.is_empty() {
        reply.push_str(&format!(
            "You asked: \"{}\".\n\nI couldn't find anything relevant in the open windows. This is a mock response from {model} (temperature {temperature:.1}); open a query, issue, page or pull request and ask again, or connect a real model.",
            prompt.trim()
        ));
        return reply;
    }
    reply.push_str(&format!(
        "Here's what I found using {used} tool{} from your workspace:\n\n",
        if used == 1 { "" } else { "s" }
    ));
    reply.push_str(&sections.join("\n\n"));
    if blocked_write {
        reply.push_str(
            "\n\nWrites are blocked by this workspace's AI permissions. If you want me to make changes like this, allow Write access for that plugin under Tools > Options > AI Permissions (or set it to Ask to approve each change).",
        );
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    use openstudio::{AiToolDescriptor, Permission, PluginId, ToolAccess};

    fn tool(id: &str) -> AiToolInfo {
        AiToolInfo {
            descriptor: AiToolDescriptor::read(id, id, ""),
            plugin: PluginId::new("x"),
            permission: Permission::Allow,
        }
    }

    #[test]
    fn plans_reads_writes_and_only_known_tools() {
        let available = vec![tool("sql.schema"), tool("sql.run_query")];
        let calls = plan("What columns does the Orders table have?", &available);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].args["table"], "Orders");

        let calls = plan("delete the cancelled orders", &available);
        assert_eq!(calls[0].tool.as_str(), "sql.run_query");
        assert!(calls[0].args["sql"].as_str().unwrap().starts_with("DELETE"));

        let calls = plan("how many cancelled orders are there?", &available);
        assert!(calls[0].args["sql"].as_str().unwrap().contains("COUNT(*)"));

        assert!(plan("approve this PR", &available).is_empty());
    }

    #[test]
    fn compose_reports_denials() {
        let results = vec![ToolResult {
            call: ToolCall::new("sql.run_query", json!({ "sql": "DELETE FROM Orders" })),
            access: ToolAccess::Write,
            outcome: ToolOutcome::Denied {
                reason: "policy".into(),
            },
        }];
        let reply = compose("delete", &results, false, "m", 0.0);
        assert!(reply.contains("run `DELETE FROM Orders`"));
        assert!(reply.contains("AI Permissions"));
    }

    #[test]
    fn explains_sql() {
        let text = explain_sql("SELECT TOP 100 * FROM Customers ORDER BY CreatedAt DESC;").unwrap();
        assert!(text.contains("first 100 rows of `customers`"));
        assert!(text.contains("sorted by `createdat`"));
    }
}
