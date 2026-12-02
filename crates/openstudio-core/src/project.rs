//! Project files: a saved session of a workspace that can be reopened later.
//!
//! The studio owns the envelope (format, workspace, window layout, view states). Each
//! plugin of the workspace stores its own data under its id in [`ProjectFile::plugins`]
//! and reads it back when the project is opened.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{History, LayoutSnapshot, PluginId, ProfileId, ViewState};

/// `format` value of every project file.
pub const PROJECT_FORMAT: &str = "openstudio.project";
/// Current project file version.
pub const PROJECT_VERSION: u32 = 1;

/// The contents of a project file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectFile {
    /// Always [`PROJECT_FORMAT`].
    pub format: String,
    /// File version.
    pub version: u32,
    /// Workspace that wrote the file.
    pub workspace: ProfileId,
    /// Application that wrote the file (informational).
    #[serde(default)]
    pub app: String,
    /// Window layout.
    #[serde(default)]
    pub layout: LayoutSnapshot,
    /// View states (zoom, scroll, ...).
    #[serde(default)]
    pub view_states: Vec<ViewState>,
    /// Plugin data by plugin id.
    #[serde(default)]
    pub plugins: BTreeMap<PluginId, Value>,
    /// Undo / redo history at the time of saving.
    #[serde(default, skip_serializing_if = "History::is_empty")]
    pub history: History,
}

impl ProjectFile {
    /// An empty project of `workspace`.
    pub fn new(workspace: ProfileId, app: &str) -> Self {
        Self {
            format: PROJECT_FORMAT.to_owned(),
            version: PROJECT_VERSION,
            workspace,
            app: app.to_owned(),
            layout: LayoutSnapshot::default(),
            view_states: Vec::new(),
            plugins: BTreeMap::new(),
            history: History::default(),
        }
    }

    /// Parses a project file.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let file: ProjectFile =
            serde_json::from_str(text).map_err(|e| format!("not a project file: {e}"))?;
        if file.format != PROJECT_FORMAT {
            return Err(format!("not a project file (format `{}`)", file.format));
        }
        if file.version > PROJECT_VERSION {
            return Err(format!(
                "project file version {} is newer than this application supports ({PROJECT_VERSION})",
                file.version
            ));
        }
        Ok(file)
    }

    /// Reads a project file from disk.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Writes the file atomically (temp file, then rename).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let tmp = path.with_extension("tmp-save");
        std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("{}: {e}", path.display())
        })
    }
}

/// Where the project being saved or opened lives, for plugins that store paths.
#[derive(Clone, Copy, Debug)]
pub struct ProjectCx<'a> {
    /// The project file (`None` for a new, unsaved project).
    pub path: Option<&'a Path>,
}

impl<'a> ProjectCx<'a> {
    /// Folder of the project file.
    pub fn dir(&self) -> Option<&'a Path> {
        self.path.and_then(Path::parent)
    }

    /// `path` relative to the project folder when it is inside it, otherwise unchanged.
    /// Use when saving so a project folder can be moved or shared.
    pub fn relative(&self, path: &Path) -> String {
        self.dir()
            .and_then(|d| path.strip_prefix(d).ok())
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// Resolves a path stored with [`ProjectCx::relative`].
    pub fn resolve(&self, stored: &str) -> std::path::PathBuf {
        let p = Path::new(stored);
        match self.dir() {
            Some(d) if p.is_relative() => d.join(p),
            _ => p.to_path_buf(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_validation() {
        let dir = tempfile_dir();
        let path = dir.join("a.proj");
        let mut file = ProjectFile::new(ProfileId::new("ws"), "test");
        file.plugins
            .insert(PluginId::new("p"), serde_json::json!({ "x": 1 }));
        file.history
            .push(PluginId::new("p"), "Edit", serde_json::json!(1), 5, 0);
        file.save(&path).unwrap();
        assert_eq!(ProjectFile::load(&path).unwrap(), file);
        assert!(
            ProjectFile::from_json(r#"{"format":"other","version":1,"workspace":"ws"}"#).is_err()
        );
        assert!(
            ProjectFile::from_json(
                r#"{"format":"openstudio.project","version":99,"workspace":"ws"}"#
            )
            .is_err()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn paths_relative_to_project() {
        let base = std::env::temp_dir().join("proj");
        let file = base.join("x.proj");
        let cx = ProjectCx { path: Some(&file) };
        let inside = base.join("audio").join("a.wav");
        assert_eq!(cx.relative(&inside), "audio/a.wav");
        assert_eq!(cx.resolve("audio/a.wav"), base.join("audio/a.wav"));
        let outside = std::env::temp_dir().join("elsewhere.wav");
        assert_eq!(cx.resolve(&cx.relative(&outside)), outside);
        let none = ProjectCx { path: None };
        assert_eq!(none.resolve("a.wav"), Path::new("a.wav"));
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("openstudio-proj-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
