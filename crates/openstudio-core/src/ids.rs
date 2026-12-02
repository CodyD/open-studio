//! Strongly typed identifiers.
//!
//! Every contribution is addressed by a string id so that the same model can later be
//! exchanged with out-of-process or WASM plugins. By convention ids are fully qualified:
//! `"<plugin-id>.<local-name>"`, e.g. `"sql.objectExplorer"`. Studio built-ins use the
//! reserved `"openstudio."` prefix.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Prefix reserved for ids contributed by the studio itself.
pub const BUILTIN_PREFIX: &str = "openstudio";

macro_rules! string_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Creates an id from any string.
            pub fn new(id: impl Into<String>) -> Self {
                Self(id.into())
            }

            /// The raw id string.
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// The namespace of the id: everything before the first `.`.
            pub fn namespace(&self) -> &str {
                self.0.split('.').next().unwrap_or_default()
            }

            /// Returns `true` when the id lives in the `namespace` namespace.
            pub fn is_in_namespace(&self, namespace: &str) -> bool {
                self.0.len() > namespace.len()
                    && self.0.starts_with(namespace)
                    && self.0.as_bytes()[namespace.len()] == b'.'
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl From<&String> for $name {
            fn from(value: &String) -> Self {
                Self(value.clone())
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl PartialEq<str> for $name {
            fn eq(&self, other: &str) -> bool {
                self.0 == other
            }
        }

        impl PartialEq<&str> for $name {
            fn eq(&self, other: &&str) -> bool {
                self.0 == *other
            }
        }
    };
}

string_id!(
    /// Identifies a plugin, e.g. `"sql"`.
    PluginId
);
string_id!(
    /// Identifies a tool window type, e.g. `"sql.objectExplorer"`.
    ToolWindowId
);
string_id!(
    /// Identifies a document type, e.g. `"sql.query"`.
    DocumentTypeId
);
string_id!(
    /// Identifies a command, e.g. `"sql.execute"`.
    CommandId
);
string_id!(
    /// Identifies a status bar item, e.g. `"sql.connection"`.
    StatusItemId
);
string_id!(
    /// Identifies a workspace profile, e.g. `"sql-workflow"`.
    ProfileId
);
string_id!(
    /// Identifies a color theme, e.g. `"vs2022-dark"`.
    ThemeId
);
string_id!(
    /// Identifies an AI tool contributed by a plugin, e.g. `"sql.schema"`.
    AiToolId
);

/// A `/`-separated path into the menu bar, e.g. `"View/Other Windows"`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MenuPath(String);

impl MenuPath {
    /// Creates a menu path. Leading, trailing and duplicate separators are removed.
    pub fn new(path: impl AsRef<str>) -> Self {
        let normalized = path
            .as_ref()
            .split('/')
            .map(str::trim)
            .filter(|segment| !segment.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        Self(normalized)
    }

    /// The raw path string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Path segments from the top-level menu downwards.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.0.split('/').filter(|segment| !segment.is_empty())
    }

    /// Number of segments.
    pub fn depth(&self) -> usize {
        self.segments().count()
    }

    /// The parent path, or `None` for a top-level menu.
    pub fn parent(&self) -> Option<MenuPath> {
        self.0
            .rsplit_once('/')
            .map(|(parent, _)| MenuPath(parent.to_owned()))
    }

    /// The last segment.
    pub fn leaf(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or_default()
    }

    /// Appends a segment.
    pub fn join(&self, segment: &str) -> MenuPath {
        if self.0.is_empty() {
            MenuPath::new(segment)
        } else {
            MenuPath::new(format!("{}/{}", self.0, segment))
        }
    }
}

impl fmt::Display for MenuPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for MenuPath {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for MenuPath {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

/// Distinguishes several open instances of a multi-instance tool window.
///
/// `InstanceId(0)` is the singleton instance.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct InstanceId(pub u32);

impl InstanceId {
    /// The singleton instance.
    pub const SINGLE: InstanceId = InstanceId(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_checks() {
        let id = CommandId::new("sql.execute");
        assert_eq!(id.namespace(), "sql");
        assert!(id.is_in_namespace("sql"));
        assert!(!id.is_in_namespace("sq"));
        assert!(!CommandId::new("sql").is_in_namespace("sql"));
    }

    #[test]
    fn menu_path_normalizes() {
        let path = MenuPath::new("/View//Other Windows/ ");
        assert_eq!(path.as_str(), "View/Other Windows");
        assert_eq!(path.depth(), 2);
        assert_eq!(path.leaf(), "Other Windows");
        assert_eq!(path.parent(), Some(MenuPath::new("View")));
        assert_eq!(MenuPath::new("View").parent(), None);
        assert_eq!(MenuPath::new("View").join("Zoom").as_str(), "View/Zoom");
    }

    #[test]
    fn ids_serialize_transparently() {
        let id = ToolWindowId::new("ai.chat");
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"ai.chat\"");
        let back: ToolWindowId = serde_json::from_str("\"ai.chat\"").unwrap();
        assert_eq!(back, id);
    }
}
