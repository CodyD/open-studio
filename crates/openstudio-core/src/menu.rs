//! Menu and toolbar contributions plus the pure menu model built from them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CommandId, MenuPath};

/// Conventional order values for the top-level menus.
pub mod order {
    /// File menu.
    pub const FILE: i32 = 100;
    /// Edit menu.
    pub const EDIT: i32 = 200;
    /// View menu.
    pub const VIEW: i32 = 300;
    /// Default position for plugin-defined top-level menus.
    pub const PLUGIN: i32 = 500;
    /// Tools menu.
    pub const TOOLS: i32 = 800;
    /// Window menu.
    pub const WINDOW: i32 = 900;
    /// Help menu.
    pub const HELP: i32 = 1000;
}

/// Declares a menu or sub menu, giving it a label and a position.
///
/// Menus referenced by items but never declared are created automatically, labelled with
/// their last path segment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MenuDescriptor {
    /// Path of the menu itself, e.g. `"SQL"` or `"View/Other Windows"`.
    pub path: MenuPath,
    /// Display label.
    pub label: String,
    /// Group inside the parent menu. Groups sort lexicographically and are separated by lines.
    #[serde(default = "default_group")]
    pub group: String,
    /// Order inside the group (for top-level menus: position on the menu bar).
    #[serde(default)]
    pub order: i32,
}

impl MenuDescriptor {
    /// Declares a top-level menu.
    pub fn top(path: &str, label: &str, order: i32) -> Self {
        Self {
            path: MenuPath::new(path),
            label: label.to_owned(),
            group: default_group(),
            order,
        }
    }

    /// Declares a sub menu.
    pub fn submenu(path: &str, label: &str, group: &str, order: i32) -> Self {
        Self {
            path: MenuPath::new(path),
            label: label.to_owned(),
            group: group.to_owned(),
            order,
        }
    }
}

/// A command placed in a menu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MenuItem {
    /// The menu that contains the item.
    pub path: MenuPath,
    /// Command to execute.
    pub command: CommandId,
    /// Arguments for the command.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub args: Value,
    /// Label override; defaults to the command title.
    #[serde(default)]
    pub label: Option<String>,
    /// Group inside the menu.
    #[serde(default = "default_group")]
    pub group: String,
    /// Order inside the group.
    #[serde(default)]
    pub order: i32,
}

impl MenuItem {
    /// Places `command` in the menu at `path`.
    pub fn new(path: &str, command: impl Into<CommandId>) -> Self {
        Self {
            path: MenuPath::new(path),
            command: command.into(),
            args: Value::Null,
            label: None,
            group: default_group(),
            order: 0,
        }
    }

    /// Sets the group and order.
    pub fn at(mut self, group: &str, order: i32) -> Self {
        self.group = group.to_owned();
        self.order = order;
        self
    }

    /// Sets command arguments.
    pub fn args(mut self, args: Value) -> Self {
        self.args = args;
        self
    }

    /// Overrides the label.
    pub fn label(mut self, label: &str) -> Self {
        self.label = Some(label.to_owned());
        self
    }
}

/// A command placed on the main toolbar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolbarItem {
    /// Command to execute.
    pub command: CommandId,
    /// Arguments for the command.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub args: Value,
    /// Group; groups are separated by a vertical line.
    #[serde(default = "default_group")]
    pub group: String,
    /// Order inside the group.
    #[serde(default)]
    pub order: i32,
    /// Show the command title next to the icon.
    #[serde(default)]
    pub show_label: bool,
}

impl ToolbarItem {
    /// Places `command` on the toolbar.
    pub fn new(command: impl Into<CommandId>) -> Self {
        Self {
            command: command.into(),
            args: Value::Null,
            group: default_group(),
            order: 0,
            show_label: false,
        }
    }

    /// Sets the group and order.
    pub fn at(mut self, group: &str, order: i32) -> Self {
        self.group = group.to_owned();
        self.order = order;
        self
    }

    /// Shows the label next to the icon.
    pub fn with_label(mut self) -> Self {
        self.show_label = true;
        self
    }

    /// Sets command arguments.
    pub fn args(mut self, args: Value) -> Self {
        self.args = args;
        self
    }
}

fn default_group() -> String {
    "5_default".to_owned()
}

/// A resolved menu command entry.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuCommand {
    /// Command to execute.
    pub command: CommandId,
    /// Arguments.
    pub args: Value,
    /// Label override.
    pub label: Option<String>,
}

/// One entry inside a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuEntry {
    /// A command.
    Command(MenuCommand),
    /// A nested menu.
    Submenu(MenuNode),
    /// A separator line between groups.
    Separator,
}

/// A menu with its sorted entries.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuNode {
    /// Path of this menu.
    pub path: MenuPath,
    /// Display label.
    pub label: String,
    /// Entries in display order.
    pub entries: Vec<MenuEntry>,
}

/// The full menu bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuModel {
    /// Top-level menus in menu bar order.
    pub menus: Vec<MenuNode>,
}

impl MenuModel {
    /// Builds the menu bar from menu declarations and items.
    ///
    /// Entries are sorted by `(group, order, label)`, separators are inserted between groups
    /// and menus without any command (recursively) are dropped.
    pub fn build(descriptors: &[MenuDescriptor], items: &[MenuItem]) -> MenuModel {
        let mut declared: BTreeMap<MenuPath, &MenuDescriptor> = BTreeMap::new();
        for descriptor in descriptors {
            if descriptor.path.depth() > 0 {
                declared
                    .entry(descriptor.path.clone())
                    .or_insert(descriptor);
            }
        }

        let mut all_paths: BTreeSet<MenuPath> = BTreeSet::new();
        let mut add_with_ancestors = |path: &MenuPath| {
            let mut current = Some(path.clone());
            while let Some(path) = current {
                if path.depth() == 0 {
                    break;
                }
                current = path.parent();
                all_paths.insert(path);
            }
        };
        for path in declared.keys() {
            add_with_ancestors(path);
        }
        for item in items {
            add_with_ancestors(&item.path);
        }

        let info = |path: &MenuPath| -> (String, String, i32) {
            match declared.get(path) {
                Some(descriptor) => (
                    descriptor.label.clone(),
                    descriptor.group.clone(),
                    descriptor.order,
                ),
                None if path.depth() == 1 => {
                    (path.leaf().to_owned(), default_group(), order::PLUGIN)
                }
                None => (path.leaf().to_owned(), "9_submenus".to_owned(), 0),
            }
        };

        fn build_node(
            path: &MenuPath,
            all_paths: &BTreeSet<MenuPath>,
            items: &[MenuItem],
            info: &dyn Fn(&MenuPath) -> (String, String, i32),
        ) -> Option<MenuNode> {
            enum Child<'a> {
                Item(&'a MenuItem),
                Menu(MenuNode),
            }
            let mut children: Vec<(String, i32, String, Child<'_>)> = Vec::new();
            for item in items.iter().filter(|item| &item.path == path) {
                let label = item
                    .label
                    .clone()
                    .unwrap_or_else(|| item.command.to_string());
                children.push((item.group.clone(), item.order, label, Child::Item(item)));
            }
            for sub in all_paths
                .iter()
                .filter(|candidate| candidate.parent().as_ref() == Some(path))
            {
                if let Some(node) = build_node(sub, all_paths, items, info) {
                    let (label, group, order) = info(sub);
                    children.push((group, order, label, Child::Menu(node)));
                }
            }
            if children.is_empty() {
                return None;
            }
            children.sort_by(|a, b| (&a.0, a.1, &a.2).cmp(&(&b.0, b.1, &b.2)));

            let mut entries = Vec::with_capacity(children.len());
            let mut last_group: Option<String> = None;
            for (group, _, _, child) in children {
                if last_group.as_ref().is_some_and(|last| last != &group) {
                    entries.push(MenuEntry::Separator);
                }
                last_group = Some(group);
                entries.push(match child {
                    Child::Item(item) => MenuEntry::Command(MenuCommand {
                        command: item.command.clone(),
                        args: item.args.clone(),
                        label: item.label.clone(),
                    }),
                    Child::Menu(node) => MenuEntry::Submenu(node),
                });
            }
            let (label, _, _) = info(path);
            Some(MenuNode {
                path: path.clone(),
                label,
                entries,
            })
        }

        let mut roots: Vec<(i32, String, MenuNode)> = all_paths
            .iter()
            .filter(|path| path.depth() == 1)
            .filter_map(|path| {
                let node = build_node(path, &all_paths, items, &info)?;
                let (label, _, order) = info(path);
                Some((order, label, node))
            })
            .collect();
        roots.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        MenuModel {
            menus: roots.into_iter().map(|(_, _, node)| node).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(node: &MenuNode) -> Vec<String> {
        node.entries
            .iter()
            .map(|entry| match entry {
                MenuEntry::Command(cmd) => cmd.command.to_string(),
                MenuEntry::Submenu(menu) => format!("[{}]", menu.label),
                MenuEntry::Separator => "---".to_owned(),
            })
            .collect()
    }

    #[test]
    fn builds_sorted_menus_with_separators() {
        let descriptors = vec![
            MenuDescriptor::top("File", "File", order::FILE),
            MenuDescriptor::top("View", "View", order::VIEW),
            MenuDescriptor::submenu("View/Other Windows", "Other Windows", "2_more", 0),
            MenuDescriptor::top("Empty", "Empty", 50),
        ];
        let items = vec![
            MenuItem::new("View", "b.second").at("1_tools", 2),
            MenuItem::new("View", "a.first").at("1_tools", 1),
            MenuItem::new("View", "z.toolbar").at("3_bars", 0),
            MenuItem::new("View/Other Windows", "c.other"),
            MenuItem::new("File", "f.exit").at("9_exit", 0),
            MenuItem::new("SQL", "sql.execute"),
        ];
        let model = MenuModel::build(&descriptors, &items);
        let names: Vec<_> = model.menus.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(names, vec!["File", "View", "SQL"]);
        assert_eq!(
            labels(&model.menus[1]),
            vec![
                "a.first",
                "b.second",
                "---",
                "[Other Windows]",
                "---",
                "z.toolbar"
            ]
        );
    }
}
