//! Plugin manifests: the declarative description of everything a plugin contributes.
//!
//! A manifest is plain data (no UI types) so that the same description can be produced by a
//! native Rust plugin today and by a sandboxed WASM plugin later.

use serde::{Deserialize, Serialize};

use crate::{
    AiToolDescriptor, CommandDescriptor, CoreError, DocumentTypeId, KeyBinding, MenuDescriptor,
    MenuItem, PluginId, SettingDescriptor, StatusItemId, ToolWindowId, ToolbarItem,
};

/// Where a tool window docks the first time it is opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultDock {
    /// Left side.
    Left,
    /// Right side.
    #[default]
    Right,
    /// Bottom.
    Bottom,
    /// Top.
    Top,
    /// Tabbed into the document well.
    Document,
    /// Floating window.
    Float,
}

/// Where a tool window is listed in the View menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMenuPlacement {
    /// Directly in the View menu.
    #[default]
    Main,
    /// In `View/Other Windows`.
    OtherWindows,
    /// Not listed (opened programmatically only).
    Hidden,
}

/// Describes a tool window type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolWindowDescriptor {
    /// Fully qualified id.
    pub id: ToolWindowId,
    /// Title shown on its tab.
    pub title: String,
    /// Optional single glyph icon.
    #[serde(default)]
    pub icon: Option<String>,
    /// Whether several instances may be open at once.
    #[serde(default)]
    pub multi_instance: bool,
    /// Initial dock position.
    #[serde(default)]
    pub default_dock: DefaultDock,
    /// Initial size as a fraction of the window (0..1).
    #[serde(default = "default_size")]
    pub default_size: f32,
    /// View menu placement.
    #[serde(default)]
    pub view_menu: ViewMenuPlacement,
    /// Whether the window may be floated.
    #[serde(default = "yes")]
    pub can_float: bool,
    /// Open this window when a profile without an explicit layout enables the plugin.
    #[serde(default)]
    pub open_by_default: bool,
    /// Default key binding that shows the window.
    #[serde(default)]
    pub shortcut: Option<crate::KeyChord>,
}

fn default_size() -> f32 {
    0.22
}

fn yes() -> bool {
    true
}

impl ToolWindowDescriptor {
    /// Creates a descriptor docked on the right.
    pub fn new(id: impl Into<ToolWindowId>, title: &str) -> Self {
        Self {
            id: id.into(),
            title: title.to_owned(),
            icon: None,
            multi_instance: false,
            default_dock: DefaultDock::Right,
            default_size: default_size(),
            view_menu: ViewMenuPlacement::Main,
            can_float: true,
            open_by_default: false,
            shortcut: None,
        }
    }

    /// Sets the default dock position.
    pub fn dock(mut self, dock: DefaultDock) -> Self {
        self.default_dock = dock;
        self
    }

    /// Sets the default size fraction.
    pub fn size(mut self, fraction: f32) -> Self {
        self.default_size = fraction;
        self
    }

    /// Sets the icon glyph.
    pub fn icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.to_owned());
        self
    }

    /// Allows several instances.
    pub fn multi_instance(mut self) -> Self {
        self.multi_instance = true;
        self
    }

    /// Sets the View menu placement.
    pub fn view_menu(mut self, placement: ViewMenuPlacement) -> Self {
        self.view_menu = placement;
        self
    }

    /// Opens the window by default.
    pub fn open_by_default(mut self) -> Self {
        self.open_by_default = true;
        self
    }

    /// Sets a key binding that shows the window.
    pub fn shortcut(mut self, chord: &str) -> Self {
        self.shortcut = Some(crate::KeyChord::new(chord));
        self
    }
}

/// Describes a document type that opens in the document well.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocumentTypeDescriptor {
    /// Fully qualified id.
    pub id: DocumentTypeId,
    /// Display name, e.g. "SQL Query".
    pub display_name: String,
    /// Optional single glyph icon.
    #[serde(default)]
    pub icon: Option<String>,
    /// File extensions handled by this type (without dot).
    #[serde(default)]
    pub extensions: Vec<String>,
}

impl DocumentTypeDescriptor {
    /// Creates a descriptor.
    pub fn new(id: impl Into<DocumentTypeId>, display_name: &str) -> Self {
        Self {
            id: id.into(),
            display_name: display_name.to_owned(),
            icon: None,
            extensions: Vec::new(),
        }
    }

    /// Sets the icon glyph.
    pub fn icon(mut self, icon: &str) -> Self {
        self.icon = Some(icon.to_owned());
        self
    }
}

/// Status bar alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusAlign {
    /// Left, after the message area.
    Left,
    /// Right.
    #[default]
    Right,
}

/// Describes a status bar item. Its text is set at runtime via `HostRequest::SetStatus`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatusItemDescriptor {
    /// Fully qualified id.
    pub id: StatusItemId,
    /// Alignment.
    #[serde(default)]
    pub align: StatusAlign,
    /// Higher priority items are placed closer to the edge.
    #[serde(default)]
    pub priority: i32,
    /// Command executed on click.
    #[serde(default)]
    pub command: Option<crate::CommandId>,
}

impl StatusItemDescriptor {
    /// Creates a right-aligned status item.
    pub fn new(id: impl Into<StatusItemId>) -> Self {
        Self {
            id: id.into(),
            align: StatusAlign::Right,
            priority: 0,
            command: None,
        }
    }

    /// Sets the alignment.
    pub fn align(mut self, align: StatusAlign) -> Self {
        self.align = align;
        self
    }

    /// Sets the priority.
    pub fn priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    /// Executes `command` on click.
    pub fn on_click(mut self, command: impl Into<crate::CommandId>) -> Self {
        self.command = Some(command.into());
        self
    }
}

/// Everything a plugin contributes to the studio.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Contributions {
    /// Tool windows.
    #[serde(default)]
    pub tool_windows: Vec<ToolWindowDescriptor>,
    /// Document types.
    #[serde(default)]
    pub document_types: Vec<DocumentTypeDescriptor>,
    /// Commands.
    #[serde(default)]
    pub commands: Vec<CommandDescriptor>,
    /// Menu and sub menu declarations.
    #[serde(default)]
    pub menus: Vec<MenuDescriptor>,
    /// Menu items.
    #[serde(default)]
    pub menu_items: Vec<MenuItem>,
    /// Toolbar buttons.
    #[serde(default)]
    pub toolbar: Vec<ToolbarItem>,
    /// Extra key bindings (in addition to command defaults).
    #[serde(default)]
    pub keybindings: Vec<KeyBinding>,
    /// Status bar items.
    #[serde(default)]
    pub status_items: Vec<StatusItemDescriptor>,
    /// Settings shown in Tools > Options.
    #[serde(default)]
    pub settings: Vec<SettingDescriptor>,
    /// Tools offered to AI assistants.
    #[serde(default)]
    pub ai_tools: Vec<AiToolDescriptor>,
}

/// Identity and contributions of a plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Unique id, also the namespace of every contributed id.
    pub id: PluginId,
    /// Display name.
    pub name: String,
    /// Semantic version.
    pub version: String,
    /// Short description.
    #[serde(default)]
    pub description: String,
    /// Author.
    #[serde(default)]
    pub author: Option<String>,
    /// Plugins that must be active for this one to work.
    #[serde(default)]
    pub dependencies: Vec<PluginId>,
    /// Contributions.
    #[serde(default)]
    pub contributes: Contributions,
}

impl PluginManifest {
    /// Creates a manifest with no contributions.
    pub fn new(id: impl Into<PluginId>, name: &str, version: &str) -> Self {
        Self {
            id: id.into(),
            name: name.to_owned(),
            version: version.to_owned(),
            description: String::new(),
            author: None,
            dependencies: Vec::new(),
            contributes: Contributions::default(),
        }
    }

    /// Sets the description.
    pub fn describe(mut self, description: &str) -> Self {
        self.description = description.to_owned();
        self
    }

    /// Sets the author.
    pub fn author(mut self, author: &str) -> Self {
        self.author = Some(author.to_owned());
        self
    }

    /// Adds a dependency.
    pub fn depends_on(mut self, plugin: impl Into<PluginId>) -> Self {
        self.dependencies.push(plugin.into());
        self
    }

    /// Adds a tool window.
    pub fn tool_window(mut self, descriptor: ToolWindowDescriptor) -> Self {
        self.contributes.tool_windows.push(descriptor);
        self
    }

    /// Adds a document type.
    pub fn document_type(mut self, descriptor: DocumentTypeDescriptor) -> Self {
        self.contributes.document_types.push(descriptor);
        self
    }

    /// Adds a command.
    pub fn command(mut self, descriptor: CommandDescriptor) -> Self {
        self.contributes.commands.push(descriptor);
        self
    }

    /// Declares a menu.
    pub fn menu(mut self, descriptor: MenuDescriptor) -> Self {
        self.contributes.menus.push(descriptor);
        self
    }

    /// Adds a menu item.
    pub fn menu_item(mut self, item: MenuItem) -> Self {
        self.contributes.menu_items.push(item);
        self
    }

    /// Adds a toolbar button.
    pub fn toolbar_item(mut self, item: ToolbarItem) -> Self {
        self.contributes.toolbar.push(item);
        self
    }

    /// Adds a key binding.
    pub fn keybinding(mut self, binding: KeyBinding) -> Self {
        self.contributes.keybindings.push(binding);
        self
    }

    /// Adds a status bar item.
    pub fn status_item(mut self, descriptor: StatusItemDescriptor) -> Self {
        self.contributes.status_items.push(descriptor);
        self
    }

    /// Adds a setting.
    pub fn setting(mut self, descriptor: SettingDescriptor) -> Self {
        self.contributes.settings.push(descriptor);
        self
    }

    /// Adds a tool for AI assistants.
    pub fn ai_tool(mut self, descriptor: AiToolDescriptor) -> Self {
        self.contributes.ai_tools.push(descriptor);
        self
    }

    /// Adds several tools for AI assistants.
    pub fn ai_tools(mut self, descriptors: impl IntoIterator<Item = AiToolDescriptor>) -> Self {
        self.contributes.ai_tools.extend(descriptors);
        self
    }

    /// Checks that every contributed id lives in this plugin's namespace and that ids are
    /// unique within the manifest.
    pub fn validate(&self) -> Result<(), CoreError> {
        let namespace = self.id.as_str();
        if namespace.is_empty() || namespace.contains('.') || namespace == crate::BUILTIN_PREFIX {
            return Err(CoreError::InvalidId(format!(
                "plugin id `{namespace}` must be non-empty, contain no `.` and not be `{}`",
                crate::BUILTIN_PREFIX
            )));
        }
        let mut seen = std::collections::HashSet::new();
        let mut check = |kind: &str, id: &str| -> Result<(), CoreError> {
            let in_namespace = id.len() > namespace.len()
                && id.starts_with(namespace)
                && id.as_bytes()[namespace.len()] == b'.';
            if !in_namespace {
                return Err(CoreError::InvalidId(format!(
                    "{kind} `{id}` must be prefixed with `{namespace}.`"
                )));
            }
            if !seen.insert(format!("{kind}:{id}")) {
                return Err(CoreError::DuplicateId(id.to_owned()));
            }
            Ok(())
        };
        let c = &self.contributes;
        for d in &c.tool_windows {
            check("tool window", d.id.as_str())?;
        }
        for d in &c.document_types {
            check("document type", d.id.as_str())?;
        }
        for d in &c.commands {
            check("command", d.id.as_str())?;
        }
        for d in &c.status_items {
            check("status item", d.id.as_str())?;
        }
        for d in &c.ai_tools {
            check("AI tool", d.id.as_str())?;
        }
        let mut keys = std::collections::HashSet::new();
        for setting in &c.settings {
            if !keys.insert(setting.key.as_str()) {
                return Err(CoreError::DuplicateId(format!(
                    "{namespace} setting {}",
                    setting.key
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_namespaces() {
        let ok = PluginManifest::new("sql", "SQL", "1.0.0")
            .tool_window(ToolWindowDescriptor::new("sql.explorer", "Explorer"))
            .command(CommandDescriptor::new("sql.execute", "Execute"));
        assert!(ok.validate().is_ok());

        let bad = PluginManifest::new("sql", "SQL", "1.0.0")
            .command(CommandDescriptor::new("other.execute", "Execute"));
        assert!(matches!(bad.validate(), Err(CoreError::InvalidId(_))));

        let dup = PluginManifest::new("sql", "SQL", "1.0.0")
            .command(CommandDescriptor::new("sql.a", "A"))
            .command(CommandDescriptor::new("sql.a", "A"));
        assert!(matches!(dup.validate(), Err(CoreError::DuplicateId(_))));

        assert!(
            PluginManifest::new("openstudio", "x", "1")
                .validate()
                .is_err()
        );
    }

    #[test]
    fn manifest_roundtrip() {
        let manifest = PluginManifest::new("ai", "AI", "0.1.0")
            .tool_window(ToolWindowDescriptor::new("ai.chat", "Chat").multi_instance())
            .setting(SettingDescriptor::bool("ai.stream", "Stream", true));
        let json = serde_json::to_string(&manifest).unwrap();
        let back: PluginManifest = serde_json::from_str(&json).unwrap();
        assert_eq!(back, manifest);
    }
}
