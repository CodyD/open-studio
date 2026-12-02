//! Claude Code as the chat's model.
//!
//! Every turn is one headless run of the local `claude` CLI, the way scripts drive Claude
//! Code: `claude -p --model <alias> --output-format stream-json ...` with the prompt on
//! stdin. Follow-up turns pass `--resume <session id>` so Claude Code keeps the
//! conversation. The run uses the user's normal Claude Code login, so a Claude
//! subscription works without an API key.
//!
//! The run is kept away from the user's machine and personal setup: it starts in an empty
//! working directory, skips CLAUDE.md files and user/project/local settings (and so their
//! hooks and plugins), and has every built-in tool disabled. Workspace context reaches the
//! model only through the prompt, gathered by the studio's AI tool broker, which enforces
//! the workspace's AI permissions.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;

use openstudio::serde_json::{self, Value};

/// Model aliases offered in the model picker, in display order.
pub const MODELS: &[(&str, &str)] = &[
    ("sonnet", "Sonnet"),
    ("opus", "Opus"),
    ("haiku", "Haiku"),
    ("fable", "Fable"),
    ("default", "Claude Code default"),
];

/// Display name of a model alias.
pub fn model_label(alias: &str) -> &str {
    MODELS
        .iter()
        .find(|(id, _)| *id == alias)
        .map_or(alias, |(_, label)| label)
}

/// The Claude account Claude Code is signed in with (from `~/.claude.json`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub email: String,
    pub display_name: String,
    pub organization: String,
}

impl Account {
    /// `Name <email> (Org)`, leaving out empty parts.
    pub fn summary(&self) -> String {
        let mut text = match (self.display_name.is_empty(), self.email.is_empty()) {
            (false, false) => format!("{} <{}>", self.display_name, self.email),
            (false, true) => self.display_name.clone(),
            _ => self.email.clone(),
        };
        if !self.organization.is_empty() {
            text.push_str(&format!(" ({})", self.organization));
        }
        text
    }
}

/// Reads the account from the `oauthAccount` entry of a `~/.claude.json` document.
pub fn parse_account(config: &Value) -> Option<Account> {
    let account = config.get("oauthAccount")?;
    let field = |key: &str| account[key].as_str().unwrap_or_default().to_owned();
    let account = Account {
        email: field("emailAddress"),
        display_name: field("displayName"),
        organization: field("organizationName"),
    };
    (!account.email.is_empty() || !account.display_name.is_empty()).then_some(account)
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// The signed-in Claude account, if Claude Code is signed in with one.
pub fn read_account() -> Option<Account> {
    let text = std::fs::read_to_string(home()?.join(".claude.json")).ok()?;
    parse_account(&serde_json::from_str(&text).ok()?)
}

/// What probing the install found.
#[derive(Clone, Debug, PartialEq)]
pub struct Detection {
    pub path: PathBuf,
    pub version: String,
    pub logged_in: bool,
    pub auth_method: String,
    pub account: Option<Account>,
}

impl Detection {
    /// Whether chats can run.
    pub fn ready(&self) -> bool {
        self.logged_in
    }

    /// One line for the UI.
    pub fn summary(&self) -> String {
        let auth = if !self.logged_in {
            "not signed in - run `claude` in a terminal and sign in".to_owned()
        } else if let Some(account) = &self.account {
            format!("signed in as {}", account.summary())
        } else {
            match self.auth_method.as_str() {
                "api_key" | "api_key_helper" => "using an API key".to_owned(),
                _ => "signed in".to_owned(),
            }
        };
        format!("Claude Code {}, {auth}", self.version)
    }
}

fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = command;
}

/// Finds the `claude` executable: the configured path, then `PATH`, then the default
/// install location (`~/.local/bin`).
pub fn find_executable(setting: &str) -> Option<PathBuf> {
    let setting = setting.trim().trim_matches('"');
    if !setting.is_empty() {
        let path = PathBuf::from(setting);
        return path.is_file().then_some(path);
    }
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for name in names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    let candidate = home()?.join(".local").join("bin").join(if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    });
    candidate.is_file().then_some(candidate)
}

/// The error shown when no install is found.
pub fn not_found_message() -> String {
    "Claude Code was not found. Install it from https://claude.com/claude-code, or set its \
     path in Tools > Options > AI Assistant."
        .to_owned()
}

/// Probes the install: version, login status and account. Runs two short processes
/// (`claude --version`, `claude auth status`); no prompt is sent.
pub fn detect(setting: &str) -> Result<Detection, String> {
    let path = find_executable(setting).ok_or_else(not_found_message)?;
    let mut version = Command::new(&path);
    version.arg("--version").stdin(Stdio::null());
    hide_console(&mut version);
    let output = version
        .output()
        .map_err(|e| format!("Could not run {}: {e}", path.display()))?;
    let version = String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .unwrap_or("unknown")
        .to_owned();

    let mut status = Command::new(&path);
    status.args(["auth", "status"]).stdin(Stdio::null());
    hide_console(&mut status);
    let (logged_in, auth_method) = match status.output() {
        Ok(output) => {
            let parsed: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
            let method = parsed["authMethod"].as_str().unwrap_or_default().to_owned();
            (output.status.success() && method != "none", method)
        }
        Err(_) => (false, String::new()),
    };
    Ok(Detection {
        path,
        version,
        logged_in,
        auth_method,
        account: read_account(),
    })
}

/// Probes the install on a worker thread.
pub fn detect_in_background(
    setting: String,
    ctx: Option<openstudio::egui::Context>,
) -> mpsc::Receiver<Result<Detection, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(detect(&setting));
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
    });
    rx
}

/// Everything needed for one turn.
#[derive(Clone, Debug)]
pub struct TurnOptions {
    pub executable: PathBuf,
    pub model: String,
    pub system_prompt: String,
    pub resume: Option<String>,
    pub workdir: PathBuf,
    /// Let the model search the web and fetch pages (Claude Code's WebSearch and WebFetch).
    pub web: bool,
}

/// The built-in Claude Code tools a turn may use when web access is on.
pub const WEB_TOOLS: &str = "WebSearch,WebFetch";

/// The command line of one turn (the prompt goes to stdin).
pub fn arguments(options: &TurnOptions) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--tools",
        if options.web { WEB_TOOLS } else { "" },
        "--permission-mode",
        "dontAsk",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    if options.web {
        // dontAsk refuses tools that aren't pre-approved.
        args.push("--allowedTools".to_owned());
        args.push(WEB_TOOLS.to_owned());
    }
    if options.model != "default" {
        args.push("--model".to_owned());
        args.push(options.model.clone());
    }
    if let Some(session) = &options.resume {
        args.push("--resume".to_owned());
        args.push(session.clone());
    }
    if !options.system_prompt.is_empty() {
        args.push("--append-system-prompt".to_owned());
        args.push(options.system_prompt.clone());
    }
    args
}

/// The final message of a turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnResult {
    pub is_error: bool,
    pub text: String,
    pub errors: Vec<String>,
    pub session_id: Option<String>,
    pub cost_usd: Option<f64>,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl TurnResult {
    /// The error text to show, if the turn failed.
    pub fn error_message(&self) -> Option<String> {
        if !self.is_error {
            return None;
        }
        let mut parts: Vec<&str> = Vec::new();
        if !self.text.trim().is_empty() {
            parts.push(self.text.trim());
        }
        parts.extend(self.errors.iter().map(String::as_str));
        Some(if parts.is_empty() {
            "Claude Code reported an error.".to_owned()
        } else {
            parts.join("\n")
        })
    }
}

/// Events read from a turn's stream-json output.
#[derive(Clone, Debug, PartialEq)]
pub enum TurnEvent {
    Started { session_id: String, model: String },
    TextDelta(String),
    Retry { attempt: u64, error: String },
    Finished(TurnResult),
    Stderr(String),
    Exited,
}

/// Maps one stream-json line to an event.
pub fn parse_line(line: &str) -> Option<TurnEvent> {
    let value: Value = serde_json::from_str(line).ok()?;
    match (value["type"].as_str()?, value["subtype"].as_str()) {
        ("system", Some("init")) => Some(TurnEvent::Started {
            session_id: value["session_id"].as_str().unwrap_or_default().to_owned(),
            model: value["model"].as_str().unwrap_or_default().to_owned(),
        }),
        ("system", Some("api_retry")) => Some(TurnEvent::Retry {
            attempt: value["attempt"].as_u64().unwrap_or(0),
            error: value["error"].as_str().unwrap_or_default().to_owned(),
        }),
        ("stream_event", _) => {
            let event = &value["event"];
            (event["type"] == "content_block_delta" && event["delta"]["type"] == "text_delta")
                .then(|| event["delta"]["text"].as_str().map(str::to_owned))
                .flatten()
                .map(TurnEvent::TextDelta)
        }
        ("result", _) => {
            let usage = &value["usage"];
            let tokens = |key: &str| usage[key].as_u64().unwrap_or(0);
            Some(TurnEvent::Finished(TurnResult {
                is_error: value["is_error"].as_bool().unwrap_or(false),
                text: value["result"].as_str().unwrap_or_default().to_owned(),
                errors: value["errors"]
                    .as_array()
                    .map(|e| {
                        e.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
                session_id: value["session_id"].as_str().map(str::to_owned),
                cost_usd: value["total_cost_usd"].as_f64(),
                input_tokens: tokens("input_tokens")
                    + tokens("cache_read_input_tokens")
                    + tokens("cache_creation_input_tokens"),
                output_tokens: tokens("output_tokens"),
            }))
        }
        _ => None,
    }
}

/// A running turn. Dropping it stops the process.
pub struct Turn {
    child: Child,
    events: mpsc::Receiver<TurnEvent>,
    stderr: Vec<String>,
    exited: bool,
}

impl Turn {
    /// Starts `claude` and writes the prompt to its stdin. Output is read on worker threads.
    pub fn start(
        options: &TurnOptions,
        prompt: String,
        ctx: Option<openstudio::egui::Context>,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(&options.workdir).map_err(|e| {
            format!(
                "Could not create the working directory {}: {e}",
                options.workdir.display()
            )
        })?;
        let mut command = Command::new(&options.executable);
        command
            .args(arguments(options))
            .current_dir(&options.workdir)
            .env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_console(&mut command);
        let mut child = command.spawn().map_err(|e| {
            format!(
                "Could not start Claude Code ({}): {e}",
                options.executable.display()
            )
        })?;
        let stdin = child.stdin.take().ok_or("Claude Code has no stdin")?;
        let stdout = child.stdout.take().ok_or("Claude Code has no stdout")?;
        let stderr = child.stderr.take().ok_or("Claude Code has no stderr")?;
        let (tx, rx) = mpsc::channel();

        std::thread::spawn(move || {
            let mut stdin = stdin;
            let _ = stdin.write_all(prompt.as_bytes());
        });
        let repaint = move |ctx: &Option<openstudio::egui::Context>| {
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        };
        let out_tx = tx.clone();
        let out_ctx = ctx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Some(event) = parse_line(&line) {
                    let _ = out_tx.send(event);
                    repaint(&out_ctx);
                }
            }
            let _ = out_tx.send(TurnEvent::Exited);
            repaint(&out_ctx);
        });
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                if !line.trim().is_empty() {
                    let _ = tx.send(TurnEvent::Stderr(line));
                    repaint(&ctx);
                }
            }
        });
        Ok(Self {
            child,
            events: rx,
            stderr: Vec::new(),
            exited: false,
        })
    }

    /// Events received since the last call.
    pub fn poll(&mut self) -> Vec<TurnEvent> {
        let events: Vec<TurnEvent> = self.events.try_iter().collect();
        for event in &events {
            match event {
                TurnEvent::Stderr(line) => {
                    self.stderr.push(line.clone());
                    if self.stderr.len() > 20 {
                        self.stderr.remove(0);
                    }
                }
                TurnEvent::Exited => self.exited = true,
                _ => {}
            }
        }
        events
    }

    /// Why the process ended without a result.
    pub fn failure(&mut self) -> String {
        let status = self.child.wait().ok().and_then(|s| s.code());
        let mut message = match status {
            Some(code) => format!("Claude Code exited with code {code} without an answer."),
            None => "Claude Code stopped without an answer.".to_owned(),
        };
        if !self.stderr.is_empty() {
            message.push_str("\n\n");
            message.push_str(&self.stderr.join("\n"));
        }
        message
    }

    /// Whether the output stream has ended.
    pub fn has_exited(&self) -> bool {
        self.exited
    }

    /// Stops the process.
    pub fn cancel(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.cancel();
        }
    }
}

/// The working directory of chat turns: an empty directory, so no project CLAUDE.md,
/// `.claude/` or `.mcp.json` is picked up. Sessions are stored by Claude Code under this
/// directory's project entry, which is what `--resume` looks them up by.
pub fn workdir() -> PathBuf {
    std::env::temp_dir().join("openstudio-claude-code")
}

#[cfg(test)]
mod tests {
    use super::*;
    use openstudio::serde_json::json;

    #[test]
    fn parses_stream_json_events() {
        let init = r#"{"type":"system","subtype":"init","session_id":"abc","model":"claude-sonnet-5-5","tools":[]}"#;
        assert_eq!(
            parse_line(init),
            Some(TurnEvent::Started {
                session_id: "abc".into(),
                model: "claude-sonnet-5-5".into()
            })
        );
        let delta = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}},"session_id":"abc"}"#;
        assert_eq!(parse_line(delta), Some(TurnEvent::TextDelta("Hi".into())));
        let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"Done","total_cost_usd":0.012,"session_id":"abc","usage":{"input_tokens":10,"cache_read_input_tokens":90,"output_tokens":5}}"#;
        let Some(TurnEvent::Finished(result)) = parse_line(result) else {
            panic!("result event");
        };
        assert_eq!(result.text, "Done");
        assert_eq!(result.session_id.as_deref(), Some("abc"));
        assert_eq!(result.cost_usd, Some(0.012));
        assert_eq!((result.input_tokens, result.output_tokens), (100, 5));
        assert_eq!(result.error_message(), None);
        assert_eq!(parse_line(r#"{"type":"assistant","message":{}}"#), None);
        assert_eq!(parse_line("not json"), None);
    }

    #[test]
    fn error_results_carry_their_message() {
        let line = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"","errors":["No conversation found with session ID: x"]}"#;
        let Some(TurnEvent::Finished(result)) = parse_line(line) else {
            panic!("result event");
        };
        assert_eq!(
            result.error_message().as_deref(),
            Some("No conversation found with session ID: x")
        );
    }

    #[test]
    fn command_line_isolates_the_run() {
        let options = TurnOptions {
            executable: "claude".into(),
            model: "opus".into(),
            system_prompt: "be brief".into(),
            resume: Some("abc".into()),
            workdir: "w".into(),
            web: false,
        };
        let args = arguments(&options);
        let joined = args.join(" ");
        for expected in [
            "-p --output-format stream-json",
            "--strict-mcp-config",
            "--permission-mode dontAsk",
            "--model opus",
            "--resume abc",
            "--append-system-prompt be brief",
        ] {
            assert!(joined.contains(expected), "missing {expected}");
        }
        let tools = args.iter().position(|a| a == "--tools").unwrap();
        assert_eq!(args[tools + 1], "", "all built-in tools disabled");
        let sources = args.iter().position(|a| a == "--setting-sources").unwrap();
        assert_eq!(
            args[sources + 1],
            "",
            "user settings, hooks and plugins skipped"
        );

        let first = TurnOptions {
            model: "default".into(),
            resume: None,
            ..options
        };
        let args = arguments(&first);
        assert!(!args.contains(&"--model".to_owned()));
        assert!(!args.contains(&"--resume".to_owned()));
        assert!(!args.contains(&"--allowedTools".to_owned()));

        let web = arguments(&TurnOptions { web: true, ..first });
        let tools = web.iter().position(|a| a == "--tools").unwrap();
        assert_eq!(web[tools + 1], WEB_TOOLS, "only the web tools");
        let allowed = web.iter().position(|a| a == "--allowedTools").unwrap();
        assert_eq!(web[allowed + 1], WEB_TOOLS);
    }

    #[test]
    fn reads_the_account() {
        let config = json!({
            "oauthAccount": {
                "emailAddress": "dev@example.com",
                "displayName": "Dev",
                "organizationName": "Example"
            }
        });
        let account = parse_account(&config).expect("account");
        assert_eq!(account.summary(), "Dev <dev@example.com> (Example)");
        assert_eq!(parse_account(&json!({})), None);
    }
}
