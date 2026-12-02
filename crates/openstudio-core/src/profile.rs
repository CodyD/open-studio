//! Workspace profiles: named sets of enabled plugins, layout, settings and theme.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{AiPolicy, History, LayoutSnapshot, PaneRef, PluginId, ProfileId, ThemeId};

/// Current profile format version.
pub const PROFILE_VERSION: u32 = 1;

/// Studio-level preferences stored per profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StudioSettings {
    /// Show the toolbar under the menu bar.
    pub show_toolbar: bool,
    /// Show the status bar.
    pub show_status_bar: bool,
    /// UI zoom factor.
    pub zoom: f32,
    /// Open auto-hidden windows when the mouse rests on their tab.
    pub auto_hide_open_on_hover: bool,
    /// Delay before hover-opening, in milliseconds.
    pub auto_hide_hover_delay_ms: u32,
    /// Unpinning a tool window unpins its whole tab group (Visual Studio default).
    pub auto_hide_whole_group: bool,
    /// Most undo steps kept (Edit > Undo); 0 = no limit.
    pub history_limit: usize,
}

impl Default for StudioSettings {
    fn default() -> Self {
        Self {
            show_toolbar: true,
            show_status_bar: true,
            zoom: 1.0,
            auto_hide_open_on_hover: true,
            auto_hide_hover_delay_ms: 350,
            auto_hide_whole_group: true,
            history_limit: crate::DEFAULT_HISTORY_LIMIT,
        }
    }
}

/// Accessibility preferences. They belong to the user, not to a workspace: they apply in
/// every workspace and are stored outside the profiles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibilitySettings {
    /// Theme used in every workspace instead of the workspace's own (for example one of
    /// the high contrast themes). `None`: each workspace's theme.
    pub theme: Option<ThemeId>,
    /// Extra scale for the whole interface, on top of the workspace zoom (1.0 - 3.0).
    pub ui_scale: f32,
    /// Underline menu access keys all the time, not only while Alt is held.
    pub always_underline_access_keys: bool,
    /// Turn off animations.
    pub reduce_motion: bool,
    /// Draw a thick, high-visibility outline around the keyboard focus.
    pub strong_focus: bool,
    /// Wide scroll bars that are always shown.
    pub wide_scrollbars: bool,
}

impl Default for AccessibilitySettings {
    fn default() -> Self {
        Self {
            theme: None,
            ui_scale: 1.0,
            always_underline_access_keys: false,
            reduce_motion: false,
            strong_focus: false,
            wide_scrollbars: false,
        }
    }
}

impl AccessibilitySettings {
    /// `ui_scale` clamped to its supported range.
    pub fn scale(&self) -> f32 {
        if self.ui_scale.is_finite() {
            self.ui_scale.clamp(1.0, 3.0)
        } else {
            1.0
        }
    }
}

/// Persisted state of an open view (document or tool window).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    /// The view.
    pub pane: PaneRef,
    /// Opaque state returned by the view.
    pub state: Value,
}

/// A named workspace: which plugins are on, how windows are arranged and how things look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// Format version.
    #[serde(default = "profile_version")]
    pub schema_version: u32,
    /// Unique id (also the file name).
    pub id: ProfileId,
    /// Display name.
    pub name: String,
    /// Description shown in the profile manager.
    #[serde(default)]
    pub description: String,
    /// Enabled plugins.
    #[serde(default)]
    pub enabled_plugins: BTreeSet<PluginId>,
    /// Color theme.
    #[serde(default = "default_theme")]
    pub theme: ThemeId,
    /// Window layout.
    #[serde(default)]
    pub layout: LayoutSnapshot,
    /// Per-plugin settings overrides.
    #[serde(default)]
    pub plugin_settings: BTreeMap<PluginId, Value>,
    /// Studio preferences.
    #[serde(default)]
    pub studio: StudioSettings,
    /// Saved view states.
    #[serde(default)]
    pub view_states: Vec<ViewState>,
    /// What AI assistants may do with plugin tools.
    #[serde(default)]
    pub ai: AiPolicy,
    /// The project files this workspace saves and opens. `None`: no projects
    /// (File > Open/Save Project are hidden).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectType>,
    /// Recently opened or saved projects, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_projects: Vec<std::path::PathBuf>,
    /// Undo / redo history of a workspace without projects (with projects the history is
    /// saved in the project file instead).
    #[serde(default, skip_serializing_if = "History::is_empty")]
    pub history: History,
}

/// A project file type owned by a workspace: what it is called and which extensions
/// belong to it. Opening a file with one of these extensions switches to the workspace,
/// whose plugins then read their part of the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectType {
    /// Name shown in file dialogs, e.g. "Audio Trace Project".
    pub name: String,
    /// Extensions without the dot; the first is used when saving.
    pub extensions: Vec<String>,
}

impl ProjectType {
    /// A project type. `extensions` are given without the leading dot.
    pub fn new<I, S>(name: &str, extensions: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self {
            name: name.to_owned(),
            extensions: extensions
                .into_iter()
                .map(|e| e.as_ref().trim_start_matches('.').to_ascii_lowercase())
                .filter(|e| !e.is_empty())
                .collect(),
        }
    }

    /// Extension used when saving (`"project"` if none were given).
    pub fn save_extension(&self) -> &str {
        self.extensions.first().map_or("project", String::as_str)
    }

    /// Whether `path` has one of this type's extensions.
    pub fn matches(&self, path: &std::path::Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
    }
}

fn profile_version() -> u32 {
    PROFILE_VERSION
}

fn default_theme() -> ThemeId {
    ThemeId::new("vs2022-dark")
}

impl Profile {
    /// Creates an empty profile.
    pub fn new(id: impl Into<ProfileId>, name: &str) -> Self {
        Self {
            schema_version: PROFILE_VERSION,
            id: id.into(),
            name: name.to_owned(),
            description: String::new(),
            enabled_plugins: BTreeSet::new(),
            theme: default_theme(),
            layout: LayoutSnapshot::default(),
            plugin_settings: BTreeMap::new(),
            studio: StudioSettings::default(),
            view_states: Vec::new(),
            ai: AiPolicy::default(),
            project: None,
            recent_projects: Vec::new(),
            history: History::default(),
        }
    }

    /// Lets the workspace save and open projects of `project_type`.
    pub fn project_type(mut self, project_type: ProjectType) -> Self {
        self.project = Some(project_type);
        self
    }

    /// Sets the description.
    pub fn describe(mut self, description: &str) -> Self {
        self.description = description.to_owned();
        self
    }

    /// Enables plugins.
    pub fn enable<I, P>(mut self, plugins: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PluginId>,
    {
        self.enabled_plugins
            .extend(plugins.into_iter().map(Into::into));
        self
    }

    /// Sets the theme.
    pub fn theme(mut self, theme: impl Into<ThemeId>) -> Self {
        self.theme = theme.into();
        self
    }

    /// Sets the layout.
    pub fn layout(mut self, layout: LayoutSnapshot) -> Self {
        self.layout = layout;
        self
    }

    /// Sets settings overrides for a plugin.
    pub fn plugin_settings(mut self, plugin: impl Into<PluginId>, settings: Value) -> Self {
        self.plugin_settings.insert(plugin.into(), settings);
        self
    }

    /// Sets the AI permission policy.
    pub fn ai_policy(mut self, policy: AiPolicy) -> Self {
        self.ai = policy;
        self
    }

    /// Repairs values loaded from disk.
    pub fn sanitize(&mut self) {
        self.schema_version = PROFILE_VERSION;
        self.layout.sanitize();
        if !self.studio.zoom.is_finite() {
            self.studio.zoom = 1.0;
        }
        self.studio.zoom = self.studio.zoom.clamp(0.5, 3.0);
        self.studio.auto_hide_hover_delay_ms = self.studio.auto_hide_hover_delay_ms.min(5000);
    }

    /// Returns a slug usable as a profile id derived from `name`.
    pub fn slug(name: &str) -> String {
        let mut slug = String::new();
        let mut dash = false;
        for c in name.chars() {
            if c.is_ascii_alphanumeric() {
                slug.push(c.to_ascii_lowercase());
                dash = false;
            } else if !dash && !slug.is_empty() {
                slug.push('-');
                dash = true;
            }
        }
        while slug.ends_with('-') {
            slug.pop();
        }
        if slug.is_empty() {
            "profile".to_owned()
        } else {
            slug
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DockEdge;

    #[test]
    fn profile_roundtrip_and_defaults() {
        let profile = Profile::new("sql-workflow", "SQL Workflow")
            .enable(["sql", "ai"])
            .theme("vs-blue")
            .layout(
                LayoutSnapshot::builder()
                    .left([PaneRef::tool("sql.explorer")])
                    .auto_hide(DockEdge::Bottom, [PaneRef::tool("ai.usage")])
                    .build(),
            )
            .plugin_settings("sql", serde_json::json!({"rows": 50}));
        let json = serde_json::to_string(&profile).unwrap();
        let back: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(back, profile);

        let minimal: Profile = serde_json::from_str(r#"{"id":"x","name":"X"}"#).unwrap();
        assert_eq!(minimal.theme, ThemeId::new("vs2022-dark"));
        assert!(minimal.studio.show_toolbar);
    }

    #[test]
    fn slugs() {
        assert_eq!(
            Profile::slug("Jira / Confluence / GitHub PR"),
            "jira-confluence-github-pr"
        );
        assert_eq!(Profile::slug("  "), "profile");
    }
}
