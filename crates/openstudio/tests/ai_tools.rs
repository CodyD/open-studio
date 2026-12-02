//! The AI tool broker: policy enforcement, approvals, view dispatch and response routing.

use std::cell::RefCell;
use std::rc::Rc;

use openstudio::egui;
use openstudio::serde_json::{Value, json};
use openstudio::{
    AiToolDescriptor, AiToolId, AiToolResponse, ContextContent, ContextItem,
    DocumentTypeDescriptor, HostRequest, LayoutSnapshot, PaneRef, Permission, Plugin, PluginCx,
    PluginId, PluginManifest, Profile, Studio, ToolAccess, ToolCall, ToolOutcome, ToolQuery,
    ToolWindowDescriptor, View, ViewCx, cmd,
};

#[derive(Default)]
struct Inbox {
    responses: Vec<AiToolResponse>,
}

struct Source;

struct Editor {
    text: String,
}

impl View for Editor {
    fn ui(&mut self, ui: &mut egui::Ui, _cx: &mut ViewCx<'_>) {
        ui.label(&self.text);
    }

    fn invoke_tool(
        &mut self,
        tool: &AiToolId,
        _args: &Value,
        query: &ToolQuery,
        _cx: &mut ViewCx<'_>,
    ) -> Option<Result<Vec<ContextItem>, String>> {
        (tool.as_str() == "src.editor" && query.recency == 0)
            .then(|| Ok(vec![ContextItem::code("Editor", "text", self.text.clone())]))
    }
}

struct Asker {
    inbox: Rc<RefCell<Inbox>>,
    sent: bool,
}

impl View for Asker {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        ui.label("asker");
        if !self.sent {
            self.sent = true;
            cx.invoke_ai_tools(vec![ToolCall::new("src.info", Value::Null)], false);
        }
    }

    fn on_ai_tool_response(&mut self, response: &AiToolResponse, _cx: &mut ViewCx<'_>) {
        self.inbox.borrow_mut().responses.push(response.clone());
    }
}

impl Plugin for Source {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("src", "Source", "1.0.0")
            .document_type(DocumentTypeDescriptor::new("src.doc", "Doc"))
            .ai_tool(AiToolDescriptor::read("src.info", "Info", "Static info").ambient())
            .ai_tool(AiToolDescriptor::read(
                "src.editor",
                "Editor",
                "Active editor text",
            ))
            .ai_tool(AiToolDescriptor::edit(
                "src.insert",
                "Insert",
                "Insert text",
            ))
            .ai_tool(AiToolDescriptor::write("src.run", "Run", "Run a statement"))
    }

    fn create_view(
        &mut self,
        pane: &PaneRef,
        _: &Value,
        _: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        match pane {
            PaneRef::Document { uri, .. } => Some(Box::new(Editor {
                text: format!("text of {uri}"),
            })),
            _ => None,
        }
    }

    fn classify_tool_call(&self, tool: &AiToolId, args: &Value) -> Option<ToolAccess> {
        let sql = args["sql"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        (tool.as_str() == "src.run" && sql.starts_with("select") && !sql.contains(';'))
            .then_some(ToolAccess::Read)
    }

    fn invoke_tool(
        &mut self,
        tool: &AiToolId,
        args: &Value,
        _: &mut PluginCx<'_>,
    ) -> Result<Vec<ContextItem>, String> {
        match tool.as_str() {
            "src.info" => Ok(vec![ContextItem::text("Info", "static info")]),
            "src.insert" => Ok(vec![ContextItem::text("Inserted", "ok")]),
            "src.run" => Ok(vec![ContextItem::text(
                "Ran",
                args["sql"].as_str().unwrap_or_default(),
            )]),
            "src.editor" => Err("no editor open".to_owned()),
            _ => Err("unknown".to_owned()),
        }
    }
}

struct Consumer {
    inbox: Rc<RefCell<Inbox>>,
}

impl Plugin for Consumer {
    fn manifest(&self) -> PluginManifest {
        PluginManifest::new("consumer", "Consumer", "1.0.0")
            .tool_window(ToolWindowDescriptor::new("consumer.asker", "Asker"))
    }

    fn create_view(
        &mut self,
        _: &PaneRef,
        _: &Value,
        _: &mut PluginCx<'_>,
    ) -> Option<Box<dyn View>> {
        Some(Box::new(Asker {
            inbox: self.inbox.clone(),
            sent: false,
        }))
    }
}

fn studio(inbox: Rc<RefCell<Inbox>>, documents: &[&str]) -> Studio {
    Studio::builder("AI")
        .system_fonts(false)
        .window_title(false)
        .plugin(Source)
        .plugin(Consumer { inbox })
        .profile(
            Profile::new("p", "P").enable(["src", "consumer"]).layout(
                LayoutSnapshot::builder()
                    .documents(
                        documents
                            .iter()
                            .map(|uri| PaneRef::document("src.doc", *uri)),
                    )
                    .left([PaneRef::tool("consumer.asker")])
                    .build(),
            ),
        )
        .build()
        .expect("valid studio")
}

fn frame(studio: &mut Studio, ctx: &egui::Context) {
    let mut output = ctx.run_ui(Default::default(), |ui| studio.show(ui));
    output.textures_delta.clear();
}

fn ask(
    studio: &mut Studio,
    ctx: &egui::Context,
    calls: Vec<ToolCall>,
    include_ambient: bool,
) -> AiToolResponse {
    studio.request(HostRequest::InvokeAiTools {
        request_id: 99,
        calls,
        include_ambient,
    });
    frame(studio, ctx);
    let mut responses = studio.take_ai_tool_responses();
    assert_eq!(responses.len(), 1, "one response per request");
    responses.remove(0)
}

fn text_of(outcome: &ToolOutcome) -> String {
    match outcome {
        ToolOutcome::Ok { items } => match &items[0].content {
            ContextContent::Text { text } | ContextContent::Code { code: text, .. } => text.clone(),
            other => format!("{other:?}"),
        },
        other => panic!("expected Ok, got {other:?}"),
    }
}

#[test]
fn reads_are_allowed_and_writes_denied_by_default() {
    let ctx = egui::Context::default();
    let mut studio = studio(Rc::default(), &[]);
    frame(&mut studio, &ctx);
    let response = ask(
        &mut studio,
        &ctx,
        vec![
            ToolCall::new("src.info", Value::Null),
            ToolCall::new("src.run", json!({ "sql": "DELETE FROM users" })),
        ],
        false,
    );
    assert_eq!(text_of(&response.results[0].outcome), "static info");
    assert_eq!(response.results[1].access, ToolAccess::Write);
    assert!(matches!(
        response.results[1].outcome,
        ToolOutcome::Denied { .. }
    ));
    assert!(
        response
            .available
            .iter()
            .any(|t| t.descriptor.id.as_str() == "openstudio.workspace")
    );
}

#[test]
fn calls_are_classified_per_invocation() {
    let ctx = egui::Context::default();
    let mut studio = studio(Rc::default(), &[]);
    frame(&mut studio, &ctx);
    let response = ask(
        &mut studio,
        &ctx,
        vec![
            ToolCall::new("src.run", json!({ "sql": "SELECT * FROM users" })),
            ToolCall::new("src.run", json!({ "sql": "SELECT 1; DROP TABLE users" })),
        ],
        false,
    );
    assert_eq!(response.results[0].access, ToolAccess::Read);
    assert_eq!(text_of(&response.results[0].outcome), "SELECT * FROM users");
    assert_eq!(response.results[1].access, ToolAccess::Write);
    assert!(matches!(
        response.results[1].outcome,
        ToolOutcome::Denied { .. }
    ));
}

#[test]
fn ask_waits_for_the_user_and_always_allow_sticks() {
    let ctx = egui::Context::default();
    let mut studio = studio(Rc::default(), &[]);
    frame(&mut studio, &ctx);
    let first = ask(
        &mut studio,
        &ctx,
        vec![ToolCall::new("src.insert", Value::Null)],
        false,
    );
    assert!(first.results.is_empty());
    assert_eq!(first.pending, 1);
    assert_eq!(studio.pending_ai_approvals(), 1);

    studio.resolve_ai_approval(openstudio::ApprovalDecision::AlwaysAllow);
    let mut later = studio.take_ai_tool_responses();
    assert_eq!(later.len(), 1);
    let later = later.remove(0);
    assert_eq!(later.request, 99);
    assert_eq!(later.pending, 0);
    assert_eq!(text_of(&later.results[0].outcome), "ok");

    let again = ask(
        &mut studio,
        &ctx,
        vec![ToolCall::new("src.insert", Value::Null)],
        false,
    );
    assert_eq!(again.pending, 0, "always allow skips the prompt next time");
    assert_eq!(text_of(&again.results[0].outcome), "ok");
    assert_eq!(
        studio.active_profile().ai.permission(
            &PluginId::new("src"),
            &AiToolId::new("src.insert"),
            ToolAccess::Edit
        ),
        Permission::Allow
    );
}

#[test]
fn denied_approvals_report_the_user_decision() {
    let ctx = egui::Context::default();
    let mut studio = studio(Rc::default(), &[]);
    frame(&mut studio, &ctx);
    ask(
        &mut studio,
        &ctx,
        vec![ToolCall::new("src.insert", Value::Null)],
        false,
    );
    studio.resolve_ai_approval(openstudio::ApprovalDecision::Deny);
    let response = studio.take_ai_tool_responses().remove(0);
    assert!(matches!(
        &response.results[0].outcome,
        ToolOutcome::Denied { reason } if reason.contains("declined")
    ));
}

#[test]
fn the_most_recently_focused_editor_answers() {
    let ctx = egui::Context::default();
    let mut studio = studio(Rc::default(), &["a.txt", "b.txt"]);
    frame(&mut studio, &ctx);
    for uri in ["b.txt", "a.txt"] {
        studio.execute(
            cmd::FOCUS,
            json!({ "pane": PaneRef::document("src.doc", uri) }),
        );
        frame(&mut studio, &ctx);
        frame(&mut studio, &ctx);
    }
    let response = ask(
        &mut studio,
        &ctx,
        vec![ToolCall::new("src.editor", Value::Null)],
        false,
    );
    assert_eq!(text_of(&response.results[0].outcome), "text of a.txt");
    match &response.results[0].outcome {
        ToolOutcome::Ok { items } => {
            assert_eq!(items[0].source, Some(PaneRef::document("src.doc", "a.txt")));
        }
        _ => unreachable!(),
    }
}

#[test]
fn plugin_answers_when_no_view_does() {
    let ctx = egui::Context::default();
    let mut studio = studio(Rc::default(), &[]);
    frame(&mut studio, &ctx);
    let response = ask(
        &mut studio,
        &ctx,
        vec![ToolCall::new("src.editor", Value::Null)],
        false,
    );
    assert!(matches!(
        &response.results[0].outcome,
        ToolOutcome::Error { message } if message == "no editor open"
    ));
}

#[test]
fn responses_return_to_the_requesting_view() {
    let ctx = egui::Context::default();
    let inbox: Rc<RefCell<Inbox>> = Rc::default();
    let mut studio = studio(inbox.clone(), &[]);
    frame(&mut studio, &ctx);
    frame(&mut studio, &ctx);
    let inbox = inbox.borrow();
    assert_eq!(inbox.responses.len(), 1);
    assert_eq!(
        text_of(&inbox.responses[0].results[0].outcome),
        "static info"
    );
    assert!(studio.take_ai_tool_responses().is_empty());
}

#[test]
fn ambient_context_and_master_switch() {
    let ctx = egui::Context::default();
    let mut studio = studio(Rc::default(), &[]);
    frame(&mut studio, &ctx);
    let response = ask(&mut studio, &ctx, Vec::new(), true);
    let tools: Vec<&str> = response
        .results
        .iter()
        .map(|r| r.call.tool.as_str())
        .collect();
    assert_eq!(tools, vec!["openstudio.workspace", "src.info"]);

    studio.set_ai_enabled(false);
    let response = ask(
        &mut studio,
        &ctx,
        vec![ToolCall::new("src.info", Value::Null)],
        true,
    );
    assert_eq!(response.results.len(), 1);
    assert!(matches!(
        response.results[0].outcome,
        ToolOutcome::Denied { .. }
    ));
}

#[test]
fn unknown_tools_are_errors() {
    let ctx = egui::Context::default();
    let mut studio = studio(Rc::default(), &[]);
    frame(&mut studio, &ctx);
    let response = ask(
        &mut studio,
        &ctx,
        vec![ToolCall::new("nope.tool", Value::Null)],
        false,
    );
    assert!(matches!(
        response.results[0].outcome,
        ToolOutcome::Error { .. }
    ));
}
