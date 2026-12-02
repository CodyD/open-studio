//! Manifest validation: `PluginManifest::validate` from `openstudio-core` plus the checks the
//! studio only makes (or silently tolerates) at runtime.

use std::collections::{HashMap, HashSet};

use openstudio_core::serde_json::{self, Value};
use openstudio_core::{BUILTIN_PREFIX, KeyChord, PluginManifest, SettingKind, ToolAccess};

use crate::source::Builtin;

/// Built-in menus a plugin can add items to without declaring them.
pub const BUILTIN_MENUS: &[&str] = &[
    "File", "Edit", "View", "View/Other Windows", "View/Zoom", "Tools", "Tools/Theme", "Window",
    "Window/Workspaces", "Help",
];

/// Result of linting a manifest.
#[derive(Default)]
pub struct Report {
    /// Problems that make registration fail or the contribution not work.
    pub errors: Vec<String>,
    /// Things that work but are likely mistakes.
    pub warnings: Vec<String>,
}

impl Report {
    fn error(&mut self, msg: impl Into<String>) {
        self.errors.push(msg.into());
    }

    fn warn(&mut self, msg: impl Into<String>) {
        self.warnings.push(msg.into());
    }

    /// Markdown rendering.
    pub fn render(&self, manifest: Option<&PluginManifest>) -> String {
        let mut out = String::new();
        if self.errors.is_empty() {
            out.push_str("✔ Manifest is valid");
            out.push_str(if self.warnings.is_empty() { ".\n" } else { " (with warnings).\n" });
        } else {
            out.push_str(&format!("✖ {} error(s).\n", self.errors.len()));
        }
        for e in &self.errors {
            out.push_str(&format!("ERROR: {e}\n"));
        }
        for w in &self.warnings {
            out.push_str(&format!("WARN:  {w}\n"));
        }
        if let Some(m) = manifest {
            let c = &m.contributes;
            out.push_str(&format!(
                "\n`{}` {} v{}: {} tool window(s), {} document type(s), {} command(s), {} menu(s), \
                 {} menu item(s), {} toolbar item(s), {} key binding(s), {} status item(s), \
                 {} setting(s), {} AI tool(s).\n",
                m.id, m.name, m.version, c.tool_windows.len(), c.document_types.len(),
                c.commands.len(), c.menus.len(), c.menu_items.len(), c.toolbar.len(),
                c.keybindings.len(), c.status_items.len(), c.settings.len(), c.ai_tools.len()
            ));
        }
        out
    }
}

/// Accepts a manifest as a JSON object or a JSON string holding one.
pub fn parse(value: &Value) -> Result<PluginManifest, String> {
    let value = match value {
        Value::String(s) => serde_json::from_str(s).map_err(|e| format!("manifest is not valid JSON: {e}"))?,
        other => other.clone(),
    };
    if !value.is_object() {
        return Err("`manifest` must be a JSON object (see api_reference topic `manifest_json`)".into());
    }
    serde_json::from_value(value).map_err(|e| {
        format!("manifest does not match the PluginManifest format: {e}\n(see api_reference topic `manifest_json`)")
    })
}

/// Lints a parsed manifest.
pub fn lint(m: &PluginManifest, builtins: &[Builtin]) -> Report {
    let mut r = Report::default();
    if let Err(e) = m.validate() {
        r.error(e.to_string());
    }
    let ns = m.id.as_str();
    if !ns.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
        r.warn(format!("plugin id `{ns}` should be a short lowercase word (a-z, 0-9, `_`, `-`)"));
    }
    if m.name.trim().is_empty() {
        r.error("`name` (display name) is empty");
    }
    if !is_semver(&m.version) {
        r.warn(format!("version `{}` is not MAJOR.MINOR.PATCH", m.version));
    }
    if m.dependencies.iter().any(|d| d.as_str() == ns) {
        r.error("the plugin depends on itself");
    }
    let c = &m.contributes;

    // Key chords.
    let mut chords: HashMap<String, Vec<String>> = HashMap::new();
    let mut check_chord = |r: &mut Report, chord: &KeyChord, what: String| match chord.parse() {
        Ok(p) => {
            if !known_key(&p.key) {
                r.warn(format!("{what}: key `{}` in `{chord}` is not a known egui key name", p.key));
            }
            let canonical = format!("{}{}{}{}{}", p.ctrl as u8, p.shift as u8, p.alt as u8, p.cmd as u8, p.key);
            chords.entry(canonical).or_default().push(what);
        }
        Err(e) => r.error(format!("{what}: {e} (use e.g. `Ctrl+Shift+N`, `F5`, `Alt+Left`)")),
    };
    for d in &c.commands {
        if let Some(chord) = &d.default_key {
            check_chord(&mut r, chord, format!("command `{}`", d.id));
        }
    }
    for d in &c.tool_windows {
        if let Some(chord) = &d.shortcut {
            check_chord(&mut r, chord, format!("tool window `{}` shortcut", d.id));
        }
    }
    for b in &c.keybindings {
        check_chord(&mut r, &b.chord, format!("key binding → `{}`", b.command));
    }
    for users in chords.values().filter(|u| u.len() > 1) {
        r.warn(format!("the same key chord is bound by {}", users.join(" and ")));
    }

    // Command references.
    let own: HashSet<&str> = c.commands.iter().map(|d| d.id.as_str()).collect();
    let builtin_ids: HashMap<&str, &Builtin> = builtins.iter().map(|b| (b.id.as_str(), b)).collect();
    let tools: HashMap<&str, bool> = c.tool_windows.iter().map(|t| (t.id.as_str(), t.multi_instance)).collect();
    let check_ref = |r: &mut Report, command: &str, args: &Value, what: String| {
        let prefix = format!("{BUILTIN_PREFIX}.");
        if command.starts_with(&prefix) {
            if !builtins.is_empty() && !builtin_ids.contains_key(command) {
                r.error(format!("{what} uses unknown built-in command `{command}` (see api_reference `builtin_commands`)"));
            }
            if command == "openstudio.view.tool" || command == "openstudio.view.newInstance" {
                match args["id"].as_str() {
                    None => r.error(format!("{what}: `{command}` needs args `{{ \"id\": <tool window id> }}`")),
                    Some(id) if id.starts_with(&format!("{ns}.")) => match tools.get(id) {
                        None => r.error(format!("{what}: tool window `{id}` is not declared")),
                        Some(false) if command == "openstudio.view.newInstance" => {
                            r.error(format!("{what}: `{id}` is not `multi_instance`, so it can't get new instances"))
                        }
                        _ => {}
                    },
                    Some(_) => {}
                }
            }
        } else if command.starts_with(&format!("{ns}.")) {
            if !own.contains(command) {
                r.error(format!("{what} refers to `{command}`, which is not declared in `contributes.commands`"));
            }
        } else {
            r.warn(format!("{what} runs `{command}` from another plugin; it only works while that plugin is enabled"));
        }
    };
    for item in &c.menu_items {
        check_ref(&mut r, item.command.as_str(), &item.args, format!("menu item in `{}`", item.path.as_str()));
    }
    for item in &c.toolbar {
        check_ref(&mut r, item.command.as_str(), &item.args, "toolbar item".into());
    }
    for b in &c.keybindings {
        check_ref(&mut r, b.command.as_str(), &b.args, format!("key binding `{}`", b.chord));
    }
    for s in &c.status_items {
        if let Some(cmd) = &s.command {
            check_ref(&mut r, cmd.as_str(), &Value::Null, format!("status item `{}` on_click", s.id));
        }
    }

    // Menus.
    let declared: HashSet<&str> = c.menus.iter().map(|d| d.path.as_str()).collect();
    for d in &c.menus {
        if let Some((parent, _)) = d.path.as_str().rsplit_once('/')
            && !declared.contains(parent)
            && !BUILTIN_MENUS.contains(&parent)
        {
            r.warn(format!("sub menu `{}`: parent menu `{parent}` is neither declared nor built in; it will be created with label `{}`", d.path.as_str(), last(parent)));
        }
        if d.label.trim().is_empty() {
            r.error(format!("menu `{}` has an empty label", d.path.as_str()));
        }
    }
    for item in &c.menu_items {
        let path = item.path.as_str();
        if !declared.contains(path) && !BUILTIN_MENUS.contains(&path) {
            r.warn(format!("menu `{path}` is not declared; it will be auto-created with label `{}` (declare it with `menus` to set its label and order)", last(path)));
        }
    }
    for d in &c.commands {
        let used = c.menu_items.iter().any(|i| i.command == d.id)
            || c.toolbar.iter().any(|i| i.command == d.id)
            || c.keybindings.iter().any(|i| i.command == d.id)
            || c.status_items.iter().any(|i| i.command.as_ref() == Some(&d.id))
            || d.default_key.is_some();
        if !used {
            r.warn(format!("command `{}` has no menu item, toolbar button or key; users can only reach it from code", d.id));
        }
    }

    // Views.
    for t in &c.tool_windows {
        if !(t.default_size > 0.0 && t.default_size < 1.0) {
            r.error(format!("tool window `{}`: default_size {} must be a fraction between 0 and 1", t.id, t.default_size));
        }
        if t.title.trim().is_empty() {
            r.error(format!("tool window `{}` has an empty title", t.id));
        }
        check_icon(&mut r, t.icon.as_deref(), &format!("tool window `{}`", t.id));
    }
    for d in &c.document_types {
        check_icon(&mut r, d.icon.as_deref(), &format!("document type `{}`", d.id));
    }
    for d in &c.commands {
        check_icon(&mut r, d.icon.as_deref(), &format!("command `{}`", d.id));
    }

    // Settings.
    for s in &c.settings {
        let what = format!("setting `{}`", s.key);
        if s.key.is_empty() {
            r.error("a setting has an empty key");
        }
        if !default_fits(&s.kind, &s.default) {
            r.error(format!("{what}: default {} does not fit its kind {}", s.default, kind_name(&s.kind)));
        }
        match &s.kind {
            SettingKind::Int { min: Some(lo), max: Some(hi) } if lo > hi => r.error(format!("{what}: min > max")),
            SettingKind::Float { min: Some(lo), max: Some(hi) } if lo > hi => r.error(format!("{what}: min > max")),
            SettingKind::Enum { options } if options.is_empty() => r.error(format!("{what}: choice has no options")),
            SettingKind::Secret => r.warn(format!("{what}: secrets are stored in plain text in the profile JSON; prefer the OS keychain for real credentials")),
            _ => {}
        }
    }

    // AI tools.
    for t in &c.ai_tools {
        let what = format!("AI tool `{}`", t.id);
        if t.description.trim().is_empty() {
            r.warn(format!("{what}: empty description; the model uses it to decide when to call the tool"));
        }
        if t.parameters.get("type").and_then(Value::as_str) != Some("object") {
            r.error(format!("{what}: parameters must be a JSON schema with \"type\": \"object\""));
        }
        let required = t.parameters["required"].as_array().is_some_and(|a| !a.is_empty());
        if t.ambient && t.access != ToolAccess::Read {
            r.error(format!("{what}: ambient tools must be read tools"));
        }
        if t.ambient && required {
            r.error(format!("{what}: ambient tools are called without arguments, so they can't have required parameters"));
        }
    }
    r
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn check_icon(r: &mut Report, icon: Option<&str>, what: &str) {
    // A glyph plus an optional variation selector.
    if let Some(icon) = icon
        && (icon.is_empty() || icon.chars().filter(|c| *c != '\u{fe0f}').count() > 1)
    {
        r.warn(format!("{what}: icon `{icon}` should be a single glyph"));
    }
}

/// `SettingDescriptor::coerce` falls back to the default itself, so check it directly.
fn default_fits(kind: &SettingKind, default: &Value) -> bool {
    let within = |v: f64, min: Option<f64>, max: Option<f64>| min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m);
    match kind {
        SettingKind::Bool => default.is_boolean(),
        SettingKind::Int { min, max } => default
            .as_i64()
            .is_some_and(|v| min.is_none_or(|m| v >= m) && max.is_none_or(|m| v <= m)),
        SettingKind::Float { min, max } => default
            .as_f64()
            .is_some_and(|v| v.is_finite() && within(v, *min, *max)),
        SettingKind::Text | SettingKind::MultilineText | SettingKind::Secret => default.is_string(),
        SettingKind::Enum { options } => default.as_str().is_some_and(|v| options.iter().any(|o| o == v)),
    }
}

fn kind_name(kind: &SettingKind) -> &'static str {
    match kind {
        SettingKind::Bool => "bool",
        SettingKind::Int { .. } => "int",
        SettingKind::Float { .. } => "float",
        SettingKind::Text => "text",
        SettingKind::MultilineText => "multiline_text",
        SettingKind::Secret => "secret",
        SettingKind::Enum { .. } => "enum (default must be one of the options)",
    }
}

fn is_semver(v: &str) -> bool {
    let core = v.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Whether `key` (as normalized by `KeyChord::parse`) is an egui key name.
pub fn known_key(key: &str) -> bool {
    const NAMED: &[&str] = &[
        "Escape", "Enter", "Delete", "Insert", "Backspace", "Tab", "Space", "ArrowUp", "ArrowDown",
        "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown", "Plus", "Minus", "Comma",
        "Period", "Slash", "Backslash", "Semicolon", "Colon", "Equals", "Copy", "Cut", "Paste",
        "OpenBracket", "CloseBracket", "Backtick", "Quote", "Pipe", "Questionmark", "Exclamationmark",
    ];
    if NAMED.contains(&key) {
        return true;
    }
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return c.is_ascii_uppercase() || c.is_ascii_digit();
    }
    key.strip_prefix('F')
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| (1..=35).contains(&n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openstudio_core::serde_json::json;

    fn builtins() -> Vec<Builtin> {
        vec![Builtin { name: "SHOW_TOOL".into(), id: "openstudio.view.tool".into(), doc: String::new() }]
    }

    #[test]
    fn good_manifest_passes() {
        let m = parse(&json!({
            "id": "notes", "name": "Notes", "version": "0.1.0",
            "contributes": {
                "tool_windows": [{ "id": "notes.pad", "title": "Notepad", "icon": "📝" }],
                "commands": [{ "id": "notes.clear", "title": "Clear", "default_key": "Ctrl+Shift+L" }],
                "menus": [{ "path": "Notes", "label": "Notes", "order": 500 }],
                "menu_items": [
                    { "path": "Notes", "command": "notes.clear" },
                    { "path": "Notes", "command": "openstudio.view.tool", "args": { "id": "notes.pad" } }
                ],
                "settings": [{ "key": "size", "label": "Size", "kind": { "type": "int", "min": 8, "max": 32 }, "default": 13 }],
                "ai_tools": [{ "id": "notes.text", "title": "Text", "description": "The note.", "access": "read", "ambient": true }]
            }
        }))
        .unwrap();
        let r = lint(&m, &builtins());
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    }

    #[test]
    fn catches_mistakes() {
        let m = parse(&json!({
            "id": "notes", "name": "Notes", "version": "1",
            "contributes": {
                "tool_windows": [{ "id": "notes.pad", "title": "Pad", "default_size": 1.5 }],
                "commands": [{ "id": "notes.a", "title": "A", "default_key": "Hyper+A" }],
                "menu_items": [
                    { "path": "Notes", "command": "notes.missing" },
                    { "path": "Notes", "command": "openstudio.view.newInstance", "args": { "id": "notes.pad" } },
                    { "path": "Notes", "command": "openstudio.bogus" }
                ],
                "settings": [{ "key": "mode", "label": "Mode", "kind": { "type": "enum", "options": ["a"] }, "default": "b" }],
                "ai_tools": [{ "id": "notes.w", "title": "W", "description": "x", "access": "write", "ambient": true }]
            }
        }))
        .unwrap();
        let r = lint(&m, &builtins());
        let all = r.errors.join("\n");
        for needle in ["default_size", "Hyper+A", "notes.missing", "multi_instance", "openstudio.bogus", "`mode`", "ambient tools must be read"] {
            assert!(all.contains(needle), "missing `{needle}` in:\n{all}");
        }
        assert!(r.warnings.iter().any(|w| w.contains("MAJOR.MINOR.PATCH")));
    }

    #[test]
    fn namespace_errors_come_from_core() {
        let m = parse(&json!({ "id": "a", "name": "A", "version": "1.0.0",
            "contributes": { "commands": [{ "id": "b.x", "title": "X" }] } }))
        .unwrap();
        assert!(lint(&m, &[]).errors[0].contains("must be prefixed with `a.`"));
    }

    #[test]
    fn rejects_wrong_shape() {
        assert!(parse(&json!({ "id": "a" })).unwrap_err().contains("PluginManifest"));
        assert!(parse(&json!("{\"id\":\"a\",\"name\":\"A\",\"version\":\"1.0.0\"}")).is_ok());
    }
}
