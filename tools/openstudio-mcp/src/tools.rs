//! The MCP tools: definitions (name, description, input schema) and implementations.

use std::path::Path;
use std::time::Duration;

use openstudio_core::serde_json::{self, Value, json};
use openstudio_core::{
    AiToolDescriptor, CommandDescriptor, DefaultDock, DocumentTypeDescriptor, KeyBinding, KeyChord,
    MenuDescriptor, MenuItem, PluginManifest, SettingDescriptor, StatusAlign, StatusItemDescriptor,
    ToolWindowDescriptor, ToolbarItem, order,
};

use crate::codegen::{self, Deps, Gen};
use crate::source::{self, Builtin};
use crate::{docs, lint, workspace};

const GUIDE: &str = "docs/plugin-development.md";
const BUILTIN_RS: &str = "crates/openstudio/src/studio/builtin.rs";
const CRLF: &str = "\u{d}\u{a}";
const LF: &str = "\u{a}";

const NAMES: &[&str] = &[
    "plugin_guide",
    "search_guide",
    "api_reference",
    "list_plugins",
    "validate_manifest",
    "generate_manifest_code",
    "scaffold_plugin",
    "check_plugin",
    "parse_key_chords",
];

/// Whether a tool with this name exists.
pub fn exists(name: &str) -> bool {
    NAMES.contains(&name)
}

/// `tools/list` entries.
pub fn definitions() -> Value {
    let manifest_param = json!({
        "type": "object",
        "description": "A PluginManifest as JSON: { id, name, version, description?, author?, dependencies?, contributes: { tool_windows, document_types, commands, menus, menu_items, toolbar, keybindings, status_items, settings, ai_tools } }. Call api_reference with topic `manifest_json` for the exact format."
    });
    json!([
        {
            "name": "plugin_guide",
            "title": "Read the plugin guide",
            "description": "Reads docs/plugin-development.md, the OpenStudio plugin development guide (every code sample in it is compiled as a doctest, so it matches the API). Without `section` returns the table of contents. With `section` returns that part: a top-level number (\"7\") or a heading keyword (\"settings\", \"undo\", \"key chords\", \"testing\").",
            "inputSchema": { "type": "object", "properties": {
                "section": { "type": "string", "description": "Section number or heading keyword." }
            } },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "search_guide",
            "title": "Search the plugin guide",
            "description": "Finds lines of the plugin guide that contain every word of `query` (case-insensitive) and tells you which section they are in.",
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string" },
                "max_results": { "type": "integer", "default": 30 }
            }, "required": ["query"] },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "api_reference",
            "title": "OpenStudio API reference",
            "description": "API surface read live from the framework sources. Topics: `manifest_json` (the manifest JSON format used by validate_manifest / scaffold_plugin, with a full example), `builtin_commands` (openstudio::cmd ids and their args), `plugin_trait`, `view_trait`, `contexts` (PluginCx / ViewCx methods: execute, open_document, notify, settings, history...), `theme_tokens` (ThemeTokens colors), `widgets` (openstudio::widgets), `exports` (what `use openstudio::...` offers), `menus` (built-in menu paths and order constants).",
            "inputSchema": { "type": "object", "properties": {
                "topic": { "type": "string", "enum": ["manifest_json", "builtin_commands", "plugin_trait", "view_trait", "contexts", "theme_tokens", "widgets", "exports", "menus"] }
            }, "required": ["topic"] },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "list_plugins",
            "title": "List plugins in the workspace",
            "description": "Lists the crates of the workspace and the directories under plugins/, with each plugin's id and Plugin type where found. Use existing plugins (e.g. plugins/ai-chat) as examples.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "validate_manifest",
            "title": "Validate a plugin manifest",
            "description": "Checks a manifest with openstudio-core's PluginManifest::validate (namespaced, unique ids) plus the checks the studio otherwise only makes at runtime: key chords parse, menu/toolbar/key binding commands are declared or real built-ins, SHOW_TOOL/NEW_TOOL_INSTANCE args name a declared (multi-instance) tool window, setting defaults fit their kind, AI tool schemas, ambient tool rules, sizes and icons. Reports errors and warnings.",
            "inputSchema": { "type": "object", "properties": { "manifest": manifest_param }, "required": ["manifest"] },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "generate_manifest_code",
            "title": "Generate manifest Rust code",
            "description": "Turns a manifest JSON into the equivalent Rust builder code (`PluginManifest::new(..).tool_window(..)...`) with the `use` line it needs, for pasting into an existing plugin's `fn manifest()`. Validates first.",
            "inputSchema": { "type": "object", "properties": { "manifest": manifest_param }, "required": ["manifest"] },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "scaffold_plugin",
            "title": "Create a plugin crate",
            "description": "Creates plugins/<id>/ as crate `openstudio-plugin-<id>`: Cargo.toml, src/lib.rs (id constants, Plugin impl with create_view/execute/settings_changed/invoke_tool stubs, `fn manifest()`, a placeholder View per tool window and document type), tests/plugin.rs (manifest validation, activation in a real Studio, command handling, a headless egui_kittest render test per view) and README.md. Adds the crate to the workspace members and [workspace.dependencies]. The manifest is validated first; nothing is written if it has errors or the directory exists. Without `contributes` you get one tool window, one command and a menu. Use dry_run to preview the files.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string", "description": "Plugin id: short lowercase word, no dots (e.g. `notes`). Also the directory name and crate suffix." },
                "name": { "type": "string", "description": "Display name. Default: the id in title case." },
                "description": { "type": "string" },
                "author": { "type": "string" },
                "version": { "type": "string", "default": "0.1.0" },
                "dependencies": { "type": "array", "items": { "type": "string" }, "description": "Plugin ids this plugin depends on." },
                "contributes": { "type": "object", "description": "The manifest's `contributes` object (see api_reference `manifest_json`). Ids must start with `<id>.`." },
                "add_to_workspace": { "type": "boolean", "default": true, "description": "Register the crate in the root Cargo.toml. If false, the crate gets path dependencies and its own [workspace] table." },
                "dry_run": { "type": "boolean", "default": false, "description": "Return the files instead of writing them." }
            }, "required": ["id"] },
            "annotations": { "destructiveHint": false, "idempotentHint": false }
        },
        {
            "name": "check_plugin",
            "title": "Build, lint or test a plugin",
            "description": "Runs cargo for one workspace package and returns the diagnostics: `check` (cargo check --all-targets), `clippy` (cargo clippy --all-targets; the workspace warns on clippy::all), `test` (cargo test) or `build`. `package` is the crate name, the plugin id, or the crate path. First builds of egui can take minutes.",
            "inputSchema": { "type": "object", "properties": {
                "package": { "type": "string" },
                "action": { "type": "string", "enum": ["check", "clippy", "test", "build"], "default": "check" },
                "test_filter": { "type": "string", "description": "For `test`: only run tests whose name contains this." },
                "timeout_secs": { "type": "integer", "default": 900 }
            }, "required": ["package"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false }
        },
        {
            "name": "parse_key_chords",
            "title": "Parse key chords",
            "description": "Parses key chords the way the studio does (KeyChord::parse) and shows the modifiers and normalized key, flagging key names egui doesn't know.",
            "inputSchema": { "type": "object", "properties": {
                "chords": { "type": "array", "items": { "type": "string" } }
            }, "required": ["chords"] },
            "annotations": { "readOnlyHint": true }
        }
    ])
}

/// Runs a tool. `Ok` is the text result, `Err` a tool-level error shown to the model.
pub fn call(root: &Path, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "plugin_guide" => plugin_guide(root, args),
        "search_guide" => {
            let query = str_arg(args, "query")?;
            let max = args["max_results"].as_u64().unwrap_or(30).clamp(1, 200) as usize;
            Ok(docs::search(&workspace::read(root, GUIDE)?, query, max))
        }
        "api_reference" => api_reference(root, str_arg(args, "topic")?),
        "list_plugins" => list_plugins(root),
        "validate_manifest" => {
            let manifest = lint::parse(args.get("manifest").ok_or("missing `manifest`")?)?;
            let report = lint::lint(&manifest, &builtins(root));
            let text = report.render(Some(&manifest));
            if report.errors.is_empty() { Ok(text) } else { Err(text) }
        }
        "generate_manifest_code" => generate_manifest_code(root, args),
        "scaffold_plugin" => scaffold_plugin(root, args),
        "check_plugin" => check_plugin(root, args),
        "parse_key_chords" => parse_key_chords(args),
        other => Err(format!("unknown tool `{other}`")),
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing string argument `{key}`"))
}

fn builtins(root: &Path) -> Vec<Builtin> {
    workspace::read(root, BUILTIN_RS)
        .map(|src| source::builtin_commands(&src))
        .unwrap_or_default()
}

fn plugin_guide(root: &Path, args: &Value) -> Result<String, String> {
    let text = workspace::read(root, GUIDE)?;
    match args["section"].as_str().filter(|s| !s.trim().is_empty()) {
        None => Ok(docs::contents(&text)),
        Some(q) => docs::section(&text, q)
            .ok_or_else(|| format!("no section matches `{q}`.\n\n{}", docs::contents(&text))),
    }
}

fn api_reference(root: &Path, topic: &str) -> Result<String, String> {
    let read = |rel: &str| workspace::read(root, rel);
    let from_block = |rel: &str, start: &str, prefixes: &[&str]| -> Result<String, String> {
        let src = read(rel)?;
        let lines = source::block(&src, start).ok_or_else(|| format!("`{start}` not found in {rel}"))?;
        Ok(source::render(&source::items(&lines, prefixes)))
    };
    Ok(match topic {
        "manifest_json" => manifest_json_reference(),
        "builtin_commands" => {
            let cmds = builtins(root);
            if cmds.is_empty() {
                return Err(format!("no built-in commands found in {BUILTIN_RS}"));
            }
            let mut out = String::from(
                "Built-in commands (`openstudio::cmd::NAME` in Rust, the id string in manifest JSON). \
                 Commands documented with a pane take an optional `{ \"pane\": PaneRef }` and default to the focused window.\n\n",
            );
            for c in cmds {
                out.push_str(&format!("- `cmd::{}` = `{}`: {}\n", c.name, c.id, c.doc));
            }
            out
        }
        "plugin_trait" => format!(
            "`openstudio::Plugin` (crates/openstudio/src/plugin.rs). Only `manifest` and `create_view` are required.\n\n{}",
            from_block("crates/openstudio/src/plugin.rs", "pub trait Plugin", &["fn "])?
        ),
        "view_trait" => format!(
            "`openstudio::View` (crates/openstudio/src/plugin.rs). Only `ui` is required.\n\n{}",
            from_block("crates/openstudio/src/plugin.rs", "pub trait View", &["fn "])?
        ),
        "contexts" => format!(
            "Methods shared by `PluginCx` and `ViewCx` (requests are queued and processed after the frame):\n\n{}\n\n\
             `PluginCx`:\n\n{}\n\n`ViewCx` only:\n\n{}",
            from_block("crates/openstudio/src/plugin.rs", "macro_rules! context_methods", &["pub fn "])?,
            from_block("crates/openstudio/src/plugin.rs", "impl<'a> PluginCx<'a>", &["pub fn "])?,
            from_block("crates/openstudio/src/plugin.rs", "impl<'a> ViewCx<'a>", &["pub fn "])?
        ),
        "theme_tokens" => format!(
            "`ThemeTokens` (get them with `cx.tokens()`; never hard-code colors). All fields are `egui::Color32` unless shown otherwise.\n\n{}",
            from_block("crates/openstudio/src/theme/tokens.rs", "pub struct ThemeTokens", &["pub "])?
        ),
        "widgets" => {
            let src = read("crates/openstudio/src/widgets.rs")?;
            let lines: Vec<&str> = src.lines().collect();
            format!(
                "`openstudio::widgets` (Visual Studio-styled building blocks):\n\n{}",
                source::render(&source::items(&lines, &["pub fn ", "pub use "]))
            )
        }
        "exports" => {
            let mut out = String::from(
                "`openstudio` re-exports all of `openstudio_core` plus the items below. Depend on `openstudio` only and use `openstudio::egui` / `openstudio::serde_json`.\n\n",
            );
            for (title, rel) in [
                ("openstudio (crates/openstudio/src/lib.rs)", "crates/openstudio/src/lib.rs"),
                ("openstudio_core (crates/openstudio-core/src/lib.rs)", "crates/openstudio-core/src/lib.rs"),
            ] {
                out.push_str(&format!("## {title}\n\n```rust\n{}\n```\n\n", pub_uses(&read(rel)?)));
            }
            out
        }
        "menus" => format!(
            "Built-in menu paths you can add items to: {}.\nMenu paths are `/`-separated; undeclared menus are created automatically, labelled with their last segment.\n\
             Top-level order constants (`openstudio::order`): FILE={}, EDIT={}, VIEW={}, PLUGIN={} (default for plugin menus; use PLUGIN + n), TOOLS={}, WINDOW={}, HELP={}.\n\
             Inside a menu, entries sort by (group, order, label) with separators between groups. Use sortable group names like \"1_new\", \"2_run\"; the default group is \"5_default\".",
            lint::BUILTIN_MENUS.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", "),
            order::FILE, order::EDIT, order::VIEW, order::PLUGIN, order::TOOLS, order::WINDOW, order::HELP
        ),
        other => return Err(format!("unknown topic `{other}`")),
    })
}

fn pub_uses(src: &str) -> String {
    let mut out = Vec::new();
    let mut current = String::new();
    for line in src.lines() {
        let t = line.trim();
        if current.is_empty() && !(t.starts_with("pub use ") || t.starts_with("pub mod ")) {
            continue;
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(line);
        if t.ends_with(';') {
            out.push(std::mem::take(&mut current));
        }
    }
    out.join("\n")
}

/// Example manifest built with the real builders, so the JSON is always the true format.
fn example_manifest() -> PluginManifest {
    PluginManifest::new("notes", "Notes", "0.1.0")
        .describe("A scratch pad that survives restarts.")
        .author("You")
        .tool_window(
            ToolWindowDescriptor::new("notes.pad", "Notepad")
                .icon("📝")
                .dock(DefaultDock::Right)
                .open_by_default()
                .shortcut("Ctrl+Alt+N"),
        )
        .document_type(DocumentTypeDescriptor::new("notes.note", "Note").icon("📄"))
        .command(CommandDescriptor::new("notes.clear", "Clear Notes").icon("✖").category("Notes").key("Ctrl+Shift+L"))
        .command(CommandDescriptor::new("notes.newNote", "New Note"))
        .menu(MenuDescriptor::top("Notes", "Notes", order::PLUGIN))
        .menu(MenuDescriptor::submenu("File/New", "New", "1_new", 0))
        .menu_item(MenuItem::new("Notes", "notes.clear").at("2_edit", 0))
        .menu_item(MenuItem::new("File/New", "notes.newNote"))
        .menu_item(MenuItem::new("Notes", "openstudio.view.tool").label("Notepad").args(json!({ "id": "notes.pad" })))
        .toolbar_item(ToolbarItem::new("notes.newNote").at("5_notes", 0).with_label())
        .keybinding(KeyBinding::new("Ctrl+Shift+M", "notes.newNote"))
        .status_item(StatusItemDescriptor::new("notes.count").align(StatusAlign::Left).priority(10).on_click("notes.clear"))
        .setting(SettingDescriptor::int("font_size", "Font size", 13, Some(8), Some(32)))
        .setting(SettingDescriptor::choice("wrap", "Wrap", &["none", "word"], "word").describe("Line wrapping."))
        .setting(SettingDescriptor::bool("spell", "Spell check", false))
        .ai_tool(AiToolDescriptor::read("notes.text", "Notepad text", "Text of the notepad.").ambient())
        .ai_tool(
            AiToolDescriptor::edit("notes.append", "Append to notes", "Appends a line to the notepad.").parameters(json!({
                "type": "object",
                "properties": { "line": { "type": "string" } },
                "required": ["line"]
            })),
        )
}

fn manifest_json_reference() -> String {
    let example = serde_json::to_string_pretty(&example_manifest()).unwrap_or_default();
    format!(
        "Manifest JSON = serde form of `openstudio::PluginManifest`. Every field except `id`, `name`, `version` \
         (and per item: the ids/titles, a setting's `kind` and `default`, an AI tool's `access`) may be omitted.\n\n\
         Enums: `default_dock`: left | right (default) | bottom | top | document | float. `view_menu`: main | other_windows | hidden. \
         `align`: left | right. AI `access`: read | edit | write. Setting `kind.type`: bool | int {{min?, max?}} | float {{min?, max?}} | text | multiline_text | secret | enum {{options}}.\n\
         Defaults: tool window `default_size` 0.22, `can_float` true; menu item / toolbar `group` \"5_default\", `order` 0; AI tool `parameters` an empty object schema.\n\
         A command's key is `default_key`; a tool window's is `shortcut`. Built-in commands are referenced by id (see topic `builtin_commands`).\n\n\
         Example (passes validate_manifest):\n\n```json\n{example}\n```"
    )
}

fn list_plugins(root: &Path) -> Result<String, String> {
    let mut out = String::from("| Path | Crate | Plugin id | Plugin type | In workspace |\n|---|---|---|---|---|\n");
    for m in workspace::all_members(root)? {
        let (ids, types) = plugin_info(&root.join(&m.path));
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            m.path,
            if m.name.is_empty() { "(no Cargo.toml)" } else { &m.name },
            if ids.is_empty() { "-".into() } else { ids.join(", ") },
            if types.is_empty() { "-".into() } else { types.join(", ") },
            if m.in_workspace { "yes" } else { "no" }
        ));
    }
    out.push_str(
        "\nPlugin crates depend on `openstudio` only. Hosts (apps/*) register plugins with `Studio::builder(..).plugin(..)`.",
    );
    Ok(out)
}

/// Plugin ids (from `PluginManifest::new(`) and `impl Plugin for` types under `dir/src`.
fn plugin_info(dir: &Path) -> (Vec<String>, Vec<String>) {
    let mut ids = Vec::new();
    let mut types = Vec::new();
    let mut stack = vec![dir.join("src")];
    let mut files = 0;
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if p.extension().is_none_or(|x| x != "rs") || files > 400 {
                continue;
            }
            files += 1;
            let Ok(src) = std::fs::read_to_string(&p) else { continue };
            // Test modules use throwaway plugins; only look at real code.
            let src = src.split("#[cfg(test)]").next().unwrap_or_default();
            if !src.contains("impl Plugin for ") {
                continue;
            }
            for (i, _) in src.match_indices("impl Plugin for ") {
                let name: String = src[i + 16..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                if !name.is_empty() && !types.contains(&name) {
                    types.push(name);
                }
            }
            for (i, _) in src.match_indices("PluginManifest::new(") {
                let arg = src[i + 20..].trim_start();
                let id = if let Some(rest) = arg.strip_prefix('"') {
                    rest.split('"').next().map(str::to_owned)
                } else {
                    let ident: String = arg.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    let pat = format!("const {ident}: &str = \"");
                    src.find(&pat).and_then(|j| src[j + pat.len()..].split('"').next().map(str::to_owned))
                };
                if let Some(id) = id
                    && !ids.contains(&id)
                {
                    ids.push(id);
                }
            }
        }
    }
    // Doc examples and tests use throwaway ids; the real ones come from `impl Plugin` files.
    if ids.len() > 3 {
        ids.truncate(3);
        ids.push("...".into());
    }
    (ids, types)
}

fn generate_manifest_code(root: &Path, args: &Value) -> Result<String, String> {
    let manifest = lint::parse(args.get("manifest").ok_or("missing `manifest`")?)?;
    let builtins = builtins(root);
    let report = lint::lint(&manifest, &builtins);
    if !report.errors.is_empty() {
        return Err(report.render(Some(&manifest)));
    }
    let mut g = Gen::new(Default::default(), &builtins);
    let body = g.manifest(&manifest, 4);
    let json_use = if g.uses_json { "use openstudio::serde_json::json;\n" } else { "" };
    let mut out = format!(
        "```rust\n{json_use}{}\n\nfn manifest() -> PluginManifest {{\n{body}\n}}\n```\n",
        g.use_line(&[])
    );
    if !report.warnings.is_empty() {
        out.push_str(&format!("\n{}", report.render(None)));
    }
    Ok(out)
}

fn title_case(id: &str) -> String {
    id.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            let first = c.next().unwrap_or_default().to_ascii_uppercase();
            format!("{first}{}", c.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn scaffold_plugin(root: &Path, args: &Value) -> Result<String, String> {
    let id = str_arg(args, "id")?.trim();
    let valid_id = id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !valid_id || id == "openstudio" {
        return Err(format!("plugin id `{id}` must start with a-z and contain only a-z, 0-9, `-`, `_` (and not be `openstudio`)"));
    }
    let name = args["name"].as_str().map_or_else(|| title_case(id), str::to_owned);
    let contributes = match args.get("contributes") {
        Some(c) if c.is_object() => c.clone(),
        Some(Value::Null) | None => json!({
            "tool_windows": [{ "id": format!("{id}.main"), "title": name, "open_by_default": true }],
            "commands": [{ "id": format!("{id}.hello"), "title": "Say Hello" }],
            "menus": [{ "path": name, "label": name, "order": order::PLUGIN }],
            "menu_items": [
                { "path": name, "command": format!("{id}.hello") },
                { "path": name, "command": "openstudio.view.tool", "label": name, "args": { "id": format!("{id}.main") } }
            ]
        }),
        Some(_) => return Err("`contributes` must be an object".into()),
    };
    let mut manifest_json = json!({
        "id": id,
        "name": name,
        "version": args["version"].as_str().unwrap_or("0.1.0"),
        "description": args["description"].as_str().unwrap_or_default(),
        "contributes": contributes,
    });
    if let Some(author) = args["author"].as_str() {
        manifest_json["author"] = json!(author);
    }
    if let Some(deps) = args.get("dependencies").filter(|d| d.is_array()) {
        manifest_json["dependencies"] = deps.clone();
    }
    let manifest = lint::parse(&manifest_json)?;
    let builtins = builtins(root);
    let report = lint::lint(&manifest, &builtins);
    if !report.errors.is_empty() {
        return Err(format!("Not scaffolded: the manifest has errors.\n\n{}", report.render(Some(&manifest))));
    }

    let add_to_workspace = args["add_to_workspace"].as_bool().unwrap_or(true);
    let dry_run = args["dry_run"].as_bool().unwrap_or(false);
    let deps = if add_to_workspace { Deps::Workspace } else { Deps::Standalone };
    let files = codegen::scaffold(&manifest, &builtins, deps);
    let rel_dir = format!("plugins/{id}");
    let crate_name = format!("openstudio-plugin-{id}");
    let dir = root.join(&rel_dir);

    if dry_run {
        let mut out = format!("Dry run: would create {rel_dir}/ (crate `{crate_name}`)");
        out.push_str(if add_to_workspace { " and register it in Cargo.toml.\n\n" } else { ".\n\n" });
        for f in &files {
            let lang = if f.path.ends_with(".rs") { "rust" } else if f.path.ends_with(".toml") { "toml" } else { "markdown" };
            out.push_str(&format!("### {rel_dir}/{}\n\n```{lang}\n{}```\n\n", f.path, f.contents));
        }
        out.push_str(&report.render(None));
        return Ok(out);
    }

    if dir.exists() {
        return Err(format!("{rel_dir} already exists; pick another id or remove it first"));
    }
    if root.join("Cargo.toml").is_file() {
        let toml = workspace::read(root, "Cargo.toml")?;
        if add_to_workspace && workspace::members(&toml).iter().any(|m| m == &rel_dir) {
            return Err(format!("{rel_dir} is already a workspace member"));
        }
    }
    for f in &files {
        let path = dir.join(&f.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        std::fs::write(&path, &f.contents).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    let mut notes = Vec::new();
    // rustfmt is optional; generated code is already valid without it.
    let rs: Vec<_> = files.iter().filter(|f| f.path.ends_with(".rs")).map(|f| dir.join(&f.path)).collect();
    match std::process::Command::new("rustfmt").arg("--edition").arg("2024").args(&rs).output() {
        Ok(o) if o.status.success() => {}
        Ok(o) => notes.push(format!("rustfmt failed: {}", String::from_utf8_lossy(&o.stderr).trim())),
        Err(_) => notes.push("rustfmt not found; files are unformatted".into()),
    }
    if add_to_workspace {
        let toml = workspace::read(root, "Cargo.toml")?;
        let dep_line = format!("{crate_name} = {{ path = \"{rel_dir}\", version = \"0.1.0\" }}");
        if let Some(mut updated) = workspace::register_member(&toml, &rel_dir, &crate_name, &dep_line)? {
            if toml.contains(CRLF) {
                updated = updated.replace(CRLF, LF).replace(LF, CRLF);
            }
            std::fs::write(root.join("Cargo.toml"), updated).map_err(|e| format!("cannot update Cargo.toml: {e}"))?;
            notes.push(format!("Cargo.toml: added `{rel_dir}` to members and `{crate_name}` to [workspace.dependencies]."));
        }
    }

    let lib_name = crate_name.replace('-', "_");
    let plugin_type = format!("{}Plugin", codegen::pascal(id));
    let mut out = format!("Created {rel_dir}/ (crate `{crate_name}`):\n");
    for f in &files {
        out.push_str(&format!("- {rel_dir}/{}\n", f.path));
    }
    for n in notes {
        out.push_str(&format!("- {n}\n"));
    }
    out.push_str(&format!(
        "\nNext steps:\n\
         1. Implement the views and commands in {rel_dir}/src/lib.rs (search for TODO).\n\
         2. `check_plugin` with package `{crate_name}` and action `test` (also `clippy`).\n\
         3. Register it in a host (e.g. apps/audio-trace-studio): add `{crate_name}.workspace = true` to the host's [dependencies], \
         then `.plugin({lib_name}::{plugin_type}::default())` on the `Studio::builder` and `{lib_name}::ID` in a profile's `.enable([..])`.\n"
    ));
    if !report.warnings.is_empty() {
        out.push_str(&format!("\n{}", report.render(None)));
    }
    Ok(out)
}

fn check_plugin(root: &Path, args: &Value) -> Result<String, String> {
    let wanted = str_arg(args, "package")?.trim().trim_end_matches('/').replace('\\', "/");
    let members = workspace::all_members(root)?;
    let member = members
        .iter()
        .find(|m| {
            m.name == wanted || m.path == wanted || m.name == format!("openstudio-plugin-{wanted}") || m.path == format!("plugins/{wanted}")
        })
        .ok_or_else(|| {
            let names: Vec<&str> = members.iter().filter(|m| m.in_workspace).map(|m| m.name.as_str()).collect();
            format!("no workspace package `{wanted}`. Packages: {}", names.join(", "))
        })?;
    if !member.in_workspace {
        return Err(format!("{} is not a workspace member; add it to the root Cargo.toml `members`", member.path));
    }
    let action = args["action"].as_str().unwrap_or("check");
    let pkg = member.name.as_str();
    let mut cargo_args: Vec<&str> = match action {
        "check" => vec!["check", "-p", pkg, "--all-targets", "--message-format=short"],
        "clippy" => vec!["clippy", "-p", pkg, "--all-targets", "--message-format=short"],
        "build" => vec!["build", "-p", pkg, "--message-format=short"],
        "test" => vec!["test", "-p", pkg],
        other => return Err(format!("unknown action `{other}` (check, clippy, test, build)")),
    };
    let filter = args["test_filter"].as_str().filter(|f| !f.is_empty());
    if action == "test"
        && let Some(f) = filter
    {
        cargo_args.push(f);
    }
    let timeout = Duration::from_secs(args["timeout_secs"].as_u64().unwrap_or(900).clamp(10, 3600));
    let run = workspace::run_cargo(root, &cargo_args, timeout)?;
    let noise = ["Compiling ", "Checking ", "Blocking ", "Downloaded ", "Downloading ", "Locking ", "Updating ", "Fresh ", "Running ", "Doc-tests "];
    let kept: Vec<&str> = run
        .output
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !noise.iter().any(|n| t.starts_with(n)) || (action == "test" && t.starts_with("Running "))
        })
        .collect();
    let mut body = kept.join("\n");
    const MAX: usize = 16_000;
    if body.len() > MAX {
        let mut cut = body.len() - MAX;
        while !body.is_char_boundary(cut) {
            cut += 1;
        }
        body = format!("... (output truncated)\n{}", &body[cut..]);
    }
    let status = match run.success {
        Some(true) => "succeeded",
        Some(false) => "FAILED",
        None => "TIMED OUT (killed)",
    };
    let text = format!(
        "`cargo {}` {status} in {:.1}s\n\n{}",
        cargo_args.join(" "),
        run.elapsed.as_secs_f64(),
        body.trim()
    );
    if run.success == Some(true) { Ok(text) } else { Err(text) }
}

fn parse_key_chords(args: &Value) -> Result<String, String> {
    let chords = args["chords"].as_array().ok_or("`chords` must be an array of strings")?;
    let mut out = Vec::new();
    let mut failed = false;
    for chord in chords {
        let Some(text) = chord.as_str() else {
            out.push(format!("{chord}: not a string"));
            failed = true;
            continue;
        };
        match KeyChord::new(text).parse() {
            Ok(p) => {
                let mut mods = Vec::new();
                for (on, name) in [(p.ctrl, "Ctrl (⌘ on macOS)"), (p.shift, "Shift"), (p.alt, "Alt"), (p.cmd, "Cmd")] {
                    if on {
                        mods.push(name);
                    }
                }
                let mut line = format!(
                    "`{text}` → key `{}`, modifiers: {}",
                    p.key,
                    if mods.is_empty() { "none".into() } else { mods.join(" + ") }
                );
                if !lint::known_key(&p.key) {
                    line.push_str(" ⚠ unknown egui key name; the binding will never fire");
                }
                if !(p.ctrl || p.alt || p.cmd) && !(p.key.starts_with('F') && p.key.len() > 1 || p.key == "Escape") {
                    line.push_str(" (note: ignored while a text box has focus; add Ctrl/Alt)");
                }
                out.push(line);
            }
            Err(e) => {
                failed = true;
                out.push(format!("`{text}`: {e}"));
            }
        }
    }
    let text = out.join("\n");
    if failed { Err(text) } else { Ok(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> std::path::PathBuf {
        workspace::build_root()
    }

    #[test]
    fn example_manifest_is_clean() {
        let m = example_manifest();
        let report = lint::lint(&m, &builtins(&root()));
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        // And it round-trips through the JSON the tools accept.
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(lint::parse(&json).unwrap(), m);
    }

    #[test]
    fn every_api_topic_renders() {
        for topic in ["manifest_json", "builtin_commands", "plugin_trait", "view_trait", "contexts", "theme_tokens", "widgets", "exports", "menus"] {
            let text = api_reference(&root(), topic).unwrap_or_else(|e| panic!("{topic}: {e}"));
            assert!(text.len() > 200, "{topic}: {text}");
        }
        let plugin = api_reference(&root(), "plugin_trait").unwrap();
        assert!(plugin.contains("fn create_view(&mut self, pane: &PaneRef"), "{plugin}");
        let cx = api_reference(&root(), "contexts").unwrap();
        assert!(cx.contains("pub fn open_document("), "{cx}");
        assert!(api_reference(&root(), "theme_tokens").unwrap().contains("pub text_weak: Color32"));
    }

    #[test]
    fn lists_this_workspace() {
        let text = list_plugins(&root()).unwrap();
        assert!(text.contains("openstudio-plugin-ai-chat"), "{text}");
    }

    #[test]
    fn guide_tools() {
        assert!(call(&root(), "plugin_guide", &json!({})).unwrap().contains("Settings"));
        assert!(call(&root(), "plugin_guide", &json!({ "section": "10" })).unwrap().starts_with("## 10."));
        assert!(call(&root(), "search_guide", &json!({ "query": "multi_instance" })).unwrap().contains("L"));
    }

    #[test]
    fn scaffold_dry_run() {
        let text = call(&root(), "scaffold_plugin", &json!({ "id": "zz-test", "dry_run": true })).unwrap();
        assert!(text.contains("pub struct ZzTestPlugin"), "{text}");
        assert!(text.contains("PaneRef::Tool { id, .. } if id.as_str() == MAIN"), "{text}");
        assert!(!root().join("plugins/zz-test").exists());
        let err = call(&root(), "scaffold_plugin", &json!({ "id": "Bad.Id" })).unwrap_err();
        assert!(err.contains("must start with"));
    }

    #[test]
    fn chords() {
        assert!(parse_key_chords(&json!({ "chords": ["Ctrl+Shift+N", "F5"] })).is_ok());
        assert!(parse_key_chords(&json!({ "chords": ["Hyper+X"] })).is_err());
    }
}
