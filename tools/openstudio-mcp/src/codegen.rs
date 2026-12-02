//! Rust code generation: manifest builder chains and complete plugin crates.

use std::collections::{BTreeSet, HashMap};

use openstudio_core::serde_json::{self, Value};
use openstudio_core::{
    DefaultDock, PluginManifest, SettingDescriptor, SettingKind, StatusAlign, ToolAccess,
    ViewMenuPlacement, order,
};

use crate::source::Builtin;

/// Generates Rust expressions for a manifest. Ids are written as constants when `consts`
/// names one, as `cmd::X` for built-in commands, and as string literals otherwise.
pub struct Gen<'a> {
    consts: HashMap<String, String>,
    builtins: HashMap<&'a str, &'a str>,
    /// `openstudio` items the generated code uses.
    pub imports: BTreeSet<&'static str>,
    /// Whether `json!` is used.
    pub uses_json: bool,
    indent: usize,
}

/// A Rust string literal.
pub fn lit(s: &str) -> String {
    format!("{s:?}")
}

impl<'a> Gen<'a> {
    /// A generator with the given id → constant map.
    pub fn new(consts: HashMap<String, String>, builtins: &'a [Builtin]) -> Self {
        Self {
            consts,
            builtins: builtins.iter().map(|b| (b.id.as_str(), b.name.as_str())).collect(),
            imports: BTreeSet::new(),
            uses_json: false,
            indent: 0,
        }
    }

    fn id(&mut self, id: &str) -> String {
        if let Some(c) = self.consts.get(id) {
            return c.clone();
        }
        if let Some(name) = self.builtins.get(id) {
            self.imports.insert("cmd");
            return format!("cmd::{name}");
        }
        lit(id)
    }

    /// `json!(..)`. Long values are pretty-printed: rustfmt can't reflow macro bodies, and
    /// one over-long line makes it skip the whole builder chain.
    fn json(&mut self, value: &Value) -> String {
        self.uses_json = true;
        let compact = serde_json::to_string(value).unwrap_or_else(|_| "null".into());
        if compact.len() <= 50 {
            return format!("json!({compact})");
        }
        let pretty = serde_json::to_string_pretty(value).unwrap_or(compact);
        let indent = " ".repeat(self.indent + 4);
        format!("json!({})", pretty.replace('\n', &format!("\n{indent}")))
    }

    fn order(&mut self, value: i32, top: bool) -> String {
        if !top {
            return value.to_string();
        }
        let named = [
            ("FILE", order::FILE),
            ("EDIT", order::EDIT),
            ("VIEW", order::VIEW),
            ("PLUGIN", order::PLUGIN),
            ("TOOLS", order::TOOLS),
            ("WINDOW", order::WINDOW),
            ("HELP", order::HELP),
        ];
        let Some((name, base)) = named.iter().rev().find(|(_, base)| value >= *base) else {
            return value.to_string();
        };
        self.imports.insert("order");
        match value - base {
            0 => format!("order::{name}"),
            d => format!("order::{name} + {d}"),
        }
    }

    /// The body of `fn manifest() -> PluginManifest`, indented by `indent` spaces.
    pub fn manifest(&mut self, m: &PluginManifest, indent: usize) -> String {
        self.imports.insert("PluginManifest");
        self.indent = indent;
        let pad = " ".repeat(indent);
        let id = self.id(m.id.as_str());
        let mut out = format!("{pad}PluginManifest::new({id}, {}, {})", lit(&m.name), lit(&m.version));
        let mut push = |call: String| out.push_str(&format!("\n{pad}    .{call}"));
        if !m.description.is_empty() {
            push(format!("describe({})", lit(&m.description)));
        }
        if let Some(author) = &m.author {
            push(format!("author({})", lit(author)));
        }
        for d in &m.dependencies {
            push(format!("depends_on({})", lit(d.as_str())));
        }
        let c = &m.contributes;
        for t in &c.tool_windows {
            self.imports.insert("ToolWindowDescriptor");
            let mut e = format!("ToolWindowDescriptor::new({}, {})", self.id(t.id.as_str()), lit(&t.title));
            if let Some(icon) = &t.icon {
                e += &format!(".icon({})", lit(icon));
            }
            if t.default_dock != DefaultDock::Right {
                self.imports.insert("DefaultDock");
                e += &format!(".dock(DefaultDock::{:?})", t.default_dock);
            }
            if (t.default_size - 0.22).abs() > 1e-6 {
                e += &format!(".size({:?})", t.default_size);
            }
            if t.multi_instance {
                e += ".multi_instance()";
            }
            if t.view_menu != ViewMenuPlacement::Main {
                self.imports.insert("ViewMenuPlacement");
                e += &format!(".view_menu(ViewMenuPlacement::{:?})", t.view_menu);
            }
            if t.open_by_default {
                e += ".open_by_default()";
            }
            if let Some(chord) = &t.shortcut {
                e += &format!(".shortcut({})", lit(chord.as_str()));
            }
            if !t.can_float {
                e = format!("ToolWindowDescriptor {{ can_float: false, ..{e} }}");
            }
            push(format!("tool_window({e})"));
        }
        for d in &c.document_types {
            self.imports.insert("DocumentTypeDescriptor");
            let mut e = format!("DocumentTypeDescriptor::new({}, {})", self.id(d.id.as_str()), lit(&d.display_name));
            if let Some(icon) = &d.icon {
                e += &format!(".icon({})", lit(icon));
            }
            if !d.extensions.is_empty() {
                let exts: Vec<String> = d.extensions.iter().map(|x| format!("{}.into()", lit(x))).collect();
                e = format!("DocumentTypeDescriptor {{ extensions: vec![{}], ..{e} }}", exts.join(", "));
            }
            push(format!("document_type({e})"));
        }
        for d in &c.commands {
            self.imports.insert("CommandDescriptor");
            let mut e = format!("CommandDescriptor::new({}, {})", self.id(d.id.as_str()), lit(&d.title));
            if let Some(icon) = &d.icon {
                e += &format!(".icon({})", lit(icon));
            }
            if !d.category.is_empty() {
                e += &format!(".category({})", lit(&d.category));
            }
            if let Some(key) = &d.default_key {
                e += &format!(".key({})", lit(key.as_str()));
            }
            if !d.description.is_empty() {
                e += &format!(".describe({})", lit(&d.description));
            }
            push(format!("command({e})"));
        }
        for d in &c.menus {
            self.imports.insert("MenuDescriptor");
            let path = d.path.as_str();
            let e = if path.contains('/') {
                format!("MenuDescriptor::submenu({}, {}, {}, {})", lit(path), lit(&d.label), lit(&d.group), d.order)
            } else {
                let order = self.order(d.order, true);
                format!("MenuDescriptor::top({}, {}, {order})", lit(path), lit(&d.label))
            };
            push(format!("menu({e})"));
        }
        for i in &c.menu_items {
            self.imports.insert("MenuItem");
            let mut e = format!("MenuItem::new({}, {})", lit(i.path.as_str()), self.id(i.command.as_str()));
            if i.group != "5_default" || i.order != 0 {
                e += &format!(".at({}, {})", lit(&i.group), i.order);
            }
            if let Some(label) = &i.label {
                e += &format!(".label({})", lit(label));
            }
            if !i.args.is_null() {
                e += &format!(".args({})", self.json(&i.args));
            }
            push(format!("menu_item({e})"));
        }
        for i in &c.toolbar {
            self.imports.insert("ToolbarItem");
            let mut e = format!("ToolbarItem::new({})", self.id(i.command.as_str()));
            if i.group != "5_default" || i.order != 0 {
                e += &format!(".at({}, {})", lit(&i.group), i.order);
            }
            if i.show_label {
                e += ".with_label()";
            }
            if !i.args.is_null() {
                e += &format!(".args({})", self.json(&i.args));
            }
            push(format!("toolbar_item({e})"));
        }
        for b in &c.keybindings {
            self.imports.insert("KeyBinding");
            let mut e = format!("KeyBinding::new({}, {})", lit(b.chord.as_str()), self.id(b.command.as_str()));
            if !b.args.is_null() {
                e += &format!(".with_args({})", self.json(&b.args));
            }
            push(format!("keybinding({e})"));
        }
        for s in &c.status_items {
            self.imports.insert("StatusItemDescriptor");
            let mut e = format!("StatusItemDescriptor::new({})", self.id(s.id.as_str()));
            if s.align != StatusAlign::Right {
                self.imports.insert("StatusAlign");
                e += &format!(".align(StatusAlign::{:?})", s.align);
            }
            if s.priority != 0 {
                e += &format!(".priority({})", s.priority);
            }
            if let Some(cmd) = &s.command {
                e += &format!(".on_click({})", self.id(cmd.as_str()));
            }
            push(format!("status_item({e})"));
        }
        for s in &c.settings {
            self.imports.insert("SettingDescriptor");
            let e = self.setting(s);
            push(format!("setting({e})"));
        }
        for t in &c.ai_tools {
            self.imports.insert("AiToolDescriptor");
            let ctor = match t.access {
                ToolAccess::Read => "read",
                ToolAccess::Edit => "edit",
                ToolAccess::Write => "write",
            };
            let mut e = format!(
                "AiToolDescriptor::{ctor}({}, {}, {})",
                self.id(t.id.as_str()),
                lit(&t.title),
                lit(&t.description)
            );
            let empty = serde_json::json!({ "type": "object", "properties": {} });
            if t.parameters != empty {
                e += &format!(".parameters({})", self.json(&t.parameters));
            }
            if t.ambient {
                e += ".ambient()";
            }
            push(format!("ai_tool({e})"));
        }
        out
    }

    fn setting(&mut self, s: &SettingDescriptor) -> String {
        let (key, label) = (lit(&s.key), lit(&s.label));
        let opt_i = |v: &Option<i64>| v.map_or("None".into(), |v| format!("Some({v})"));
        let opt_f = |v: &Option<f64>| v.map_or("None".into(), |v| format!("Some({v:?})"));
        let str_default = || lit(s.default.as_str().unwrap_or_default());
        let mut e = match &s.kind {
            SettingKind::Bool => format!("SettingDescriptor::bool({key}, {label}, {})", s.default.as_bool().unwrap_or_default()),
            SettingKind::Int { min, max } => format!(
                "SettingDescriptor::int({key}, {label}, {}, {}, {})",
                s.default.as_i64().unwrap_or_default(),
                opt_i(min),
                opt_i(max)
            ),
            SettingKind::Float { min, max } => format!(
                "SettingDescriptor::float({key}, {label}, {:?}, {}, {})",
                s.default.as_f64().unwrap_or_default(),
                opt_f(min),
                opt_f(max)
            ),
            SettingKind::Text => format!("SettingDescriptor::text({key}, {label}, {})", str_default()),
            SettingKind::MultilineText => format!("SettingDescriptor::multiline({key}, {label}, {})", str_default()),
            SettingKind::Secret if s.default.as_str().unwrap_or_default().is_empty() => {
                format!("SettingDescriptor::secret({key}, {label})")
            }
            SettingKind::Secret => {
                self.imports.insert("SettingKind");
                let default = self.json(&s.default);
                format!("SettingDescriptor::new({key}, {label}, SettingKind::Secret, {default})")
            }
            SettingKind::Enum { options } => {
                let opts: Vec<String> = options.iter().map(|o| lit(o)).collect();
                format!("SettingDescriptor::choice({key}, {label}, &[{}], {})", opts.join(", "), str_default())
            }
        };
        if !s.description.is_empty() {
            e += &format!(".describe({})", lit(&s.description));
        }
        e
    }

    /// `use openstudio::{...};` for the collected imports plus `extra`.
    pub fn use_line(&self, extra: &[&'static str]) -> String {
        let mut all: BTreeSet<&str> = self.imports.clone();
        all.extend(extra);
        // rustfmt order: types (CamelCase) first, then modules/functions (lowercase).
        let (mut upper, mut lower): (Vec<&str>, Vec<&str>) =
            all.into_iter().partition(|s| s.starts_with(|c: char| c.is_ascii_uppercase()));
        upper.sort_unstable();
        lower.sort_unstable();
        upper.extend(lower);
        format!("use openstudio::{{{}}};", upper.join(", "))
    }
}

/// `fooBar.baz-qux` → `FOO_BAR_BAZ_QUX`.
pub fn screaming(name: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            if c.is_ascii_uppercase() && prev_lower {
                out.push('_');
            }
            out.push(c.to_ascii_uppercase());
            prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        } else {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
            prev_lower = false;
        }
    }
    let out = out.trim_matches('_').to_owned();
    if out.starts_with(|c: char| c.is_ascii_digit()) { format!("_{out}") } else { out }
}

/// `fooBar-baz` → `FooBarBaz`.
pub fn pascal(name: &str) -> String {
    screaming(name)
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut chars = p.chars();
            let first = chars.next().unwrap_or_default();
            format!("{first}{}", chars.as_str().to_ascii_lowercase())
        })
        .collect()
}

/// A generated file.
pub struct File {
    /// Path relative to the crate directory.
    pub path: String,
    /// Contents.
    pub contents: String,
}

/// How the crate's `Cargo.toml` refers to the framework.
pub enum Deps {
    /// `openstudio.workspace = true` (the crate is a workspace member).
    Workspace,
    /// Path dependencies plus an empty `[workspace]` table (standalone crate).
    Standalone,
}

struct ViewSpec {
    konst: String,
    type_name: String,
    title: String,
    document: bool,
}

/// Generates a complete plugin crate for `m`.
pub fn scaffold(m: &PluginManifest, builtins: &[Builtin], deps: Deps) -> Vec<File> {
    let ns = m.id.as_str().to_owned();
    let crate_name = format!("openstudio-plugin-{ns}");
    let lib_name = crate_name.replace('-', "_");
    let plugin_type = format!("{}Plugin", pascal(&ns));
    let c = &m.contributes;

    // Constants for every contributed id; prefix by kind only when local names collide.
    let mut entries: Vec<(&str, String, String)> = Vec::new(); // (kind, id, doc)
    for t in &c.tool_windows {
        entries.push(("TOOL", t.id.to_string(), format!("Tool window \"{}\".", t.title)));
    }
    for d in &c.document_types {
        entries.push(("DOC", d.id.to_string(), format!("Document type \"{}\".", d.display_name)));
    }
    for d in &c.commands {
        entries.push(("CMD", d.id.to_string(), format!("Command \"{}\".", d.title)));
    }
    for s in &c.status_items {
        entries.push(("STATUS", s.id.to_string(), "Status bar item; set its text with `cx.set_status`.".into()));
    }
    for t in &c.ai_tools {
        entries.push(("AI", t.id.to_string(), format!("AI tool \"{}\" ({}).", t.title, t.access.label())));
    }
    let local = |id: &str| screaming(id.strip_prefix(&format!("{ns}.")).unwrap_or(id));
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (_, id, _) in &entries {
        *counts.entry(local(id)).or_default() += 1;
    }
    let mut consts = HashMap::new();
    let mut const_lines = vec![
        "/// Plugin id; also the namespace of every contributed id.".to_owned(),
        format!("pub const ID: &str = {};", lit(&ns)),
    ];
    consts.insert(ns.clone(), "ID".to_owned());
    for (kind, id, doc) in &entries {
        let base = local(id);
        let name = if counts[&base] > 1 || base == "ID" || base.is_empty() { format!("{kind}_{base}") } else { base };
        const_lines.push(format!("/// {doc}"));
        const_lines.push(format!("pub const {name}: &str = {};", lit(id)));
        consts.insert(id.clone(), name);
    }

    let mut g = Gen::new(consts.clone(), builtins);
    let manifest_body = g.manifest(m, 4);

    let mut views: Vec<ViewSpec> = Vec::new();
    for t in &c.tool_windows {
        views.push(ViewSpec {
            konst: consts[t.id.as_str()].clone(),
            type_name: format!("{}View", pascal(&local(t.id.as_str()))),
            title: t.title.clone(),
            document: false,
        });
    }
    for d in &c.document_types {
        views.push(ViewSpec {
            konst: consts[d.id.as_str()].clone(),
            type_name: format!("{}Document", pascal(&local(d.id.as_str()))),
            title: d.display_name.clone(),
            document: true,
        });
    }
    // Avoid two view types with the same name.
    let mut seen = BTreeSet::new();
    for v in &mut views {
        while !seen.insert(v.type_name.clone()) || v.type_name == plugin_type {
            v.type_name.push('2');
        }
    }

    let mut extra: Vec<&'static str> = vec!["Plugin", "PluginCx"];
    if !views.is_empty() {
        extra.extend(["PaneRef", "View", "ViewCx", "widgets"]);
    } else {
        extra.extend(["PaneRef", "View"]);
    }
    if !c.commands.is_empty() {
        extra.extend(["CommandId", "Handled", "NotifyLevel"]);
    }
    if !c.ai_tools.is_empty() {
        extra.extend(["AiToolId", "ContextItem"]);
    }
    let uses_json = g.uses_json || !views.is_empty();
    let serde_use = if uses_json {
        "use openstudio::serde_json::{Value, json};"
    } else {
        "use openstudio::serde_json::Value;"
    };
    let egui_use = if views.is_empty() { "" } else { "use openstudio::egui;\n" };
    let use_line = g.use_line(&extra);

    let mut lib = String::new();
    let desc = if m.description.is_empty() { "An OpenStudio plugin.".to_owned() } else { m.description.clone() };
    lib += &format!(
        "//! {}: {desc}\n//!\n//! Generated by the `openstudio-mcp` scaffolder. The views, commands and AI tools are\n\
         //! stubs: search for `TODO`. The plugin guide is `docs/plugin-development.md`.\n\n",
        m.name
    );
    lib += &format!("{egui_use}{serde_use}\n{use_line}\n\n");
    lib += &const_lines.join("\n");
    lib += "\n\n";
    lib += &format!("/// The {} plugin. Register it with `Studio::builder(..).plugin({plugin_type}::default())`.\n", m.name);
    lib += &format!("#[derive(Default)]\npub struct {plugin_type} {{}}\n\n");
    lib += &format!("impl Plugin for {plugin_type} {{\n    fn manifest(&self) -> PluginManifest {{\n        manifest()\n    }}\n\n");

    // create_view
    if views.is_empty() {
        lib += "    fn create_view(\n        &mut self,\n        _pane: &PaneRef,\n        _init: &Value,\n        _cx: &mut PluginCx<'_>,\n    ) -> Option<Box<dyn View>> {\n        None\n    }\n";
    } else {
        lib += "    fn create_view(\n        &mut self,\n        pane: &PaneRef,\n        init: &Value,\n        _cx: &mut PluginCx<'_>,\n    ) -> Option<Box<dyn View>> {\n        match pane {\n";
        for v in &views {
            if v.document {
                lib += &format!(
                    "            PaneRef::Document {{ doc_type, uri }} if doc_type.as_str() == {} => {{\n                Some(Box::new({}::new(uri, init)))\n            }}\n",
                    v.konst, v.type_name
                );
            } else {
                lib += &format!(
                    "            PaneRef::Tool {{ id, .. }} if id.as_str() == {} => Some(Box::new({}::new(init))),\n",
                    v.konst, v.type_name
                );
            }
        }
        lib += "            _ => None,\n        }\n    }\n";
    }

    // execute
    if !c.commands.is_empty() {
        lib += "\n    fn execute(&mut self, command: &CommandId, _args: &Value, cx: &mut PluginCx<'_>) -> Handled {\n        match command.as_str() {\n";
        for d in &c.commands {
            lib += &format!(
                "            {} => {{\n                // TODO: implement \"{}\". Views get the command first (View::on_command).\n                cx.notify(NotifyLevel::Info, {});\n                Handled::Yes\n            }}\n",
                consts[d.id.as_str()],
                d.title,
                lit(&format!("{}: not implemented yet.", d.title))
            );
        }
        lib += "            _ => Handled::No,\n        }\n    }\n";
    }

    // settings_changed
    if !c.settings.is_empty() {
        let keys: Vec<String> = c.settings.iter().map(|s| format!("`{}`", s.key)).collect();
        lib += &format!(
            "\n    fn settings_changed(&mut self, _settings: &Value, _cx: &mut PluginCx<'_>) {{\n        // TODO: react to {} (read them with `cx.setting_*` or `cx.settings::<T>()`).\n    }}\n",
            keys.join(", ")
        );
    }

    // invoke_tool
    if !c.ai_tools.is_empty() {
        lib += "\n    fn invoke_tool(\n        &mut self,\n        tool: &AiToolId,\n        _args: &Value,\n        _cx: &mut PluginCx<'_>,\n    ) -> Result<Vec<ContextItem>, String> {\n        match tool.as_str() {\n";
        for t in &c.ai_tools {
            lib += &format!(
                "            // TODO: {} tool. Return small ContextItems; never return secrets.\n            {} => Err({}.into()),\n",
                t.access.label(),
                consts[t.id.as_str()],
                lit(&format!("{} is not implemented yet.", t.title))
            );
        }
        lib += "            _ => Err(format!(\"unknown tool `{tool}`\")),\n        }\n    }\n";
    }
    lib += "}\n\n";

    lib += "/// Everything the plugin contributes. Validate changes with `openstudio-mcp`'s\n/// `validate_manifest` tool or `manifest().validate()`.\n";
    lib += &format!("pub fn manifest() -> PluginManifest {{\n{manifest_body}\n}}\n");

    for v in &views {
        lib += "\n";
        if v.document {
            lib += &format!(
                "/// A \"{title}\" document.\nstruct {ty} {{\n    uri: String,\n    text: String,\n    saved: String,\n}}\n\n\
                 impl {ty} {{\n    fn new(uri: &str, init: &Value) -> Self {{\n        let text = init[\"text\"].as_str().unwrap_or_default().to_owned();\n        let saved = init[\"saved\"].as_str().unwrap_or(&text).to_owned();\n        Self {{ uri: uri.to_owned(), text, saved }}\n    }}\n}}\n\n\
                 impl View for {ty} {{\n    fn title(&self) -> Option<String> {{\n        Some(self.uri.clone())\n    }}\n\n\
                 \x20   fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {{\n        let tokens = cx.tokens().clone();\n        widgets::section_header(ui, &tokens, {title_lit});\n        // TODO: replace this placeholder with the document editor.\n        ui.label({placeholder});\n        ui.add_sized(ui.available_size(), egui::TextEdit::multiline(&mut self.text).code_editor());\n    }}\n\n\
                 \x20   fn is_dirty(&self) -> bool {{\n        self.text != self.saved\n    }}\n\n\
                 \x20   fn save_state(&self) -> Option<Value> {{\n        Some(json!({{ \"text\": self.text, \"saved\": self.saved }}))\n    }}\n\n\
                 \x20   fn scroll_bars(&self) -> [bool; 2] {{\n        [false, false]\n    }}\n}}\n",
                title = v.title,
                ty = v.type_name,
                title_lit = lit(&v.title),
                placeholder = lit(&format!("{}: replace this view with your UI.", v.title)),
            );
        } else {
            lib += &format!(
                "/// The \"{title}\" tool window.\nstruct {ty} {{\n    notes: String,\n}}\n\n\
                 impl {ty} {{\n    fn new(init: &Value) -> Self {{\n        Self {{ notes: init[\"notes\"].as_str().unwrap_or_default().to_owned() }}\n    }}\n}}\n\n\
                 impl View for {ty} {{\n    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {{\n        let tokens = cx.tokens().clone();\n        widgets::section_header(ui, &tokens, {title_lit});\n        // TODO: replace this placeholder with the tool window's UI.\n        ui.label({placeholder});\n        ui.text_edit_multiline(&mut self.notes);\n    }}\n\n\
                 \x20   fn save_state(&self) -> Option<Value> {{\n        Some(json!({{ \"notes\": self.notes }}))\n    }}\n}}\n",
                title = v.title,
                ty = v.type_name,
                title_lit = lit(&v.title),
                placeholder = lit(&format!("{}: replace this view with your UI.", v.title)),
            );
        }
    }

    // Tests.
    let mut tests = String::new();
    let mut test_imports: BTreeSet<&str> = ["Plugin", "Profile", "Storage", "Studio"].into();
    let mut lib_imports: Vec<String> = vec!["ID".into(), plugin_type.clone()];
    if !c.commands.is_empty() {
        test_imports.extend(["Handled", "PluginCx", "RequestQueue"]);
        lib_imports.extend(c.commands.iter().map(|d| consts[d.id.as_str()].clone()));
    }
    if !views.is_empty() {
        test_imports.extend(["LayoutSnapshot", "PaneRef"]);
        lib_imports.extend(views.iter().map(|v| v.konst.clone()));
    }
    lib_imports.sort();
    lib_imports.dedup();
    let (mut up, mut low): (Vec<&str>, Vec<&str>) =
        test_imports.into_iter().partition(|s| s.starts_with(|c: char| c.is_ascii_uppercase()));
    up.sort_unstable();
    low.sort_unstable();
    up.extend(low);
    tests += &format!("//! Tests for `{crate_name}` (generated by the `openstudio-mcp` scaffolder).\n\n");
    if !views.is_empty() {
        tests += "use egui_kittest::Harness;\nuse egui_kittest::kittest::Queryable;\nuse openstudio::egui;\n";
    }
    if !c.commands.is_empty() {
        tests += "use openstudio::serde_json::Value;\n";
    }
    tests += &format!("use openstudio::{{{}}};\n", up.join(", "));
    tests += &format!("use {lib_name}::{{{}}};\n\n", lib_imports.join(", "));
    tests += &format!(
        "#[test]\nfn manifest_is_valid() {{\n    {plugin_type}::default().manifest().validate().expect(\"valid manifest\");\n}}\n\n\
         #[test]\nfn studio_activates_the_plugin() {{\n    let studio = Studio::builder(\"Test\")\n        .storage(Storage::Memory)\n        .plugin({plugin_type}::default())\n        .profile(Profile::new(\"test\", \"Test\").enable([ID]))\n        .build()\n        .expect(\"valid plugin set\");\n    assert!(studio.host().is_active(&ID.into()));\n}}\n"
    );
    if !c.commands.is_empty() {
        let names: Vec<String> = c.commands.iter().map(|d| consts[d.id.as_str()].clone()).collect();
        tests += &format!(
            "\n#[test]\nfn plugin_handles_its_commands() {{\n    let theme = openstudio::theme::vs_dark();\n    let id = ID.into();\n    let settings = Value::Null;\n    let mut plugin = {plugin_type}::default();\n    for command in [{}] {{\n        let mut queue = RequestQueue::default();\n        let mut cx = PluginCx::new(&id, &settings, &theme, &mut queue);\n        let handled = plugin.execute(&command.into(), &Value::Null, &mut cx);\n        assert_eq!(handled, Handled::Yes, \"{{command}}\");\n    }}\n}}\n",
            names.join(", ")
        );
    }
    if !views.is_empty() {
        tests += &format!(
            "\n/// Renders the real studio headless with `pane` docked and returns the harness.\nfn show(pane: PaneRef, document: bool) -> Harness<'static, Studio> {{\n    let layout = if document {{\n        LayoutSnapshot::builder().documents([pane]).build()\n    }} else {{\n        LayoutSnapshot::builder().left([pane]).build()\n    }};\n    let studio = Studio::builder(\"Test\")\n        .system_fonts(false)\n        .window_title(false)\n        .storage(Storage::Memory)\n        .plugin({plugin_type}::default())\n        .profile(Profile::new(\"test\", \"Test\").enable([ID]).layout(layout))\n        .build()\n        .expect(\"valid plugin set\");\n    let mut harness = Harness::builder()\n        .with_size(egui::vec2(1200.0, 800.0))\n        .build_ui_state(|ui, studio: &mut Studio| studio.show(ui), studio);\n    harness.run_steps(4);\n    harness\n}}\n"
        );
        for v in &views {
            let fn_name = format!("renders_{}", screaming(&v.type_name).to_lowercase());
            let pane = if v.document {
                format!("PaneRef::document({}, \"Untitled\")", v.konst)
            } else {
                format!("PaneRef::tool({})", v.konst)
            };
            tests += &format!(
                "\n#[test]\nfn {fn_name}() {{\n    let harness = show({pane}, {});\n    harness.get_by_label({});\n}}\n",
                v.document,
                lit(&format!("{}: replace this view with your UI.", v.title))
            );
        }
    }

    let cargo = match deps {
        Deps::Workspace => format!(
            "[package]\nname = \"{crate_name}\"\ndescription = {}\nversion = \"0.1.0\"\nedition.workspace = true\nrust-version.workspace = true\nlicense.workspace = true\n\n\
             [dependencies]\nopenstudio.workspace = true\n{}\n[lints]\nworkspace = true\n",
            lit(&format!("OpenStudio plugin: {desc}")),
            if views.is_empty() { String::new() } else { "\n[dev-dependencies]\negui_kittest.workspace = true\n".into() }
        ),
        Deps::Standalone => format!(
            "[package]\nname = \"{crate_name}\"\ndescription = {}\nversion = {}\nedition = \"2024\"\n\n\
             [dependencies]\nopenstudio = {{ path = \"../../crates/openstudio\" }}\n{}\n# Not a member of the OpenStudio workspace.\n[workspace]\n",
            lit(&format!("OpenStudio plugin: {desc}")),
            lit(&m.version),
            if views.is_empty() { String::new() } else { "\n[dev-dependencies]\negui_kittest = \"0.36\"\n".into() }
        ),
    };

    let readme = format!(
        "# {name}\n\n{desc}\n\nOpenStudio plugin `{ns}` (crate `{crate_name}`), generated by `openstudio-mcp`.\n\n\
         ## Register it in a host\n\n```toml\n# host Cargo.toml\n{crate_name}.workspace = true\n```\n\n```rust,ignore\nStudio::builder(\"My Tool\")\n    .plugin({lib_name}::{plugin_type}::default())\n    .profile(Profile::new(\"default\", \"Default\").enable([{lib_name}::ID]))\n```\n\n\
         ## Develop\n\n- `cargo test -p {crate_name}`\n- Guide: `docs/plugin-development.md`\n",
        name = m.name
    );

    let mut files = vec![
        File { path: "Cargo.toml".into(), contents: cargo },
        File { path: "src/lib.rs".into(), contents: lib },
        File { path: "tests/plugin.rs".into(), contents: tests },
        File { path: "README.md".into(), contents: readme },
    ];
    for f in &mut files {
        if !f.contents.ends_with('\n') {
            f.contents.push('\n');
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use openstudio_core::serde_json::json;

    #[test]
    fn names() {
        assert_eq!(screaming("objectExplorer"), "OBJECT_EXPLORER");
        assert_eq!(screaming("run-query.v2"), "RUN_QUERY_V2");
        assert_eq!(screaming("2d"), "_2D");
        assert_eq!(pascal("objectExplorer"), "ObjectExplorer");
        assert_eq!(pascal("audio-trace"), "AudioTrace");
    }

    #[test]
    fn generates_builder_chain() {
        let m: PluginManifest = serde_json::from_value(json!({
            "id": "notes", "name": "Notes", "version": "0.1.0", "description": "Scratch \"pad\"",
            "contributes": {
                "tool_windows": [{ "id": "notes.pad", "title": "Notepad", "default_dock": "left", "open_by_default": true, "can_float": false }],
                "commands": [{ "id": "notes.clear", "title": "Clear", "default_key": "Ctrl+Shift+L" }],
                "menus": [{ "path": "Notes", "label": "Notes", "order": 510 }],
                "menu_items": [{ "path": "Notes", "command": "openstudio.view.tool", "args": { "id": "notes.pad" } }],
                "settings": [
                    { "key": "size", "label": "Size", "kind": { "type": "float", "min": 1.0 }, "default": 2.0 },
                    { "key": "mode", "label": "Mode", "kind": { "type": "enum", "options": ["a", "b"] }, "default": "a" }
                ],
                "ai_tools": [{ "id": "notes.text", "title": "Text", "description": "d", "access": "read", "ambient": true }]
            }
        }))
        .unwrap();
        let builtins = vec![Builtin { name: "SHOW_TOOL".into(), id: "openstudio.view.tool".into(), doc: String::new() }];
        let mut g = Gen::new(HashMap::new(), &builtins);
        let code = g.manifest(&m, 0);
        for needle in [
            r#"PluginManifest::new("notes", "Notes", "0.1.0")"#,
            r#".describe("Scratch \"pad\"")"#,
            r#"ToolWindowDescriptor { can_float: false, ..ToolWindowDescriptor::new("notes.pad", "Notepad").dock(DefaultDock::Left).open_by_default() }"#,
            r#"CommandDescriptor::new("notes.clear", "Clear").key("Ctrl+Shift+L")"#,
            r#"MenuDescriptor::top("Notes", "Notes", order::PLUGIN + 10)"#,
            r#"MenuItem::new("Notes", cmd::SHOW_TOOL).args(json!({"id":"notes.pad"}))"#,
            r#"SettingDescriptor::float("size", "Size", 2.0, Some(1.0), None)"#,
            r#"SettingDescriptor::choice("mode", "Mode", &["a", "b"], "a")"#,
            r#"AiToolDescriptor::read("notes.text", "Text", "d").ambient()"#,
        ] {
            assert!(code.contains(needle), "missing {needle} in\n{code}");
        }
        assert!(g.uses_json);
        assert!(g.use_line(&[]).starts_with("use openstudio::{AiToolDescriptor, CommandDescriptor, DefaultDock,"));
        assert!(g.use_line(&[]).ends_with("cmd, order};"));
    }
}
