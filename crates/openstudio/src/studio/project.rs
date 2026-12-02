//! File > New / Open / Save Project.
//!
//! The studio writes the project envelope (workspace, layout, view states); every active
//! plugin of the workspace adds its own data through [`crate::Plugin::save_project`] and
//! reads it back through [`crate::Plugin::load_project`]. Which workspace a file belongs
//! to comes from the workspaces' [`ProjectType`]s (file extension), then from the
//! `workspace` recorded in the file.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Studio;
use crate::dock::DockEngine;
use crate::plugin::PluginCx;
use crate::{NotifyLevel, PaneRef, ProfileId, ProjectCx, ProjectFile, ProjectType, ViewState};

/// Most recent projects remembered per workspace.
const RECENT_MAX: usize = 8;

/// Something that would discard the open project, waiting for "save changes?".
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ProjectAction {
    New,
    Open(Option<PathBuf>),
    Exit,
}

impl Studio {
    /// The open project file (`None`: a new project that was never saved).
    pub fn project_path(&self) -> Option<&Path> {
        self.project.as_deref()
    }

    /// The project file type of the active workspace, if it has projects.
    pub fn project_type(&self) -> Option<&ProjectType> {
        self.profile.project.as_ref()
    }

    /// Whether any plugin reports unsaved project changes.
    pub fn project_dirty(&self) -> bool {
        self.profile.project.is_some()
            && self
                .host
                .entries
                .iter()
                .filter(|e| e.active)
                .any(|e| e.plugin.project_dirty())
    }

    /// The workspace that opens `path`: one whose project type claims the extension
    /// (preferring the active workspace, then the one recorded in the file), else the
    /// recorded one.
    pub fn workspace_for_project(
        &self,
        path: &Path,
        recorded: Option<&ProfileId>,
    ) -> Option<ProfileId> {
        let claims: Vec<ProfileId> = self
            .store
            .list()
            .into_iter()
            .filter(|p| self.project_type_of(&p.id).is_some_and(|t| t.matches(path)))
            .map(|p| p.id.clone())
            .collect();
        if claims.contains(&self.profile.id) {
            return Some(self.profile.id.clone());
        }
        if let Some(r) = recorded.filter(|r| claims.contains(r)) {
            return Some(r.clone());
        }
        claims
            .into_iter()
            .next()
            .or_else(|| recorded.filter(|r| self.store.contains(r)).cloned())
    }

    /// The project type of a stored workspace (built-in workspaces use the application's
    /// current definition, so a type added in a newer version applies to old profiles).
    pub(crate) fn project_type_of(&self, id: &ProfileId) -> Option<&ProjectType> {
        self.seeds
            .get(id)
            .and_then(|s| s.project.as_ref())
            .or_else(|| self.store.get(id).and_then(|p| p.project.as_ref()))
    }

    /// Starts a blank project: every plugin resets its project data.
    pub fn new_project(&mut self) {
        self.project = None;
        self.load_plugins_project(None);
        self.set_history(crate::History::default());
        self.title_dirty = true;
    }

    /// Saves the project to `path`.
    pub fn save_project(&mut self, path: &Path) -> Result<(), String> {
        if self.profile.project.is_none() {
            return Err(format!(
                "The workspace \"{}\" has no projects",
                self.profile.name
            ));
        }
        let cx = ProjectCx { path: Some(path) };
        let mut file = ProjectFile::new(self.profile.id.clone(), &self.app_name);
        file.layout = self.dock.snapshot();
        file.view_states = self.view_states();
        file.history = self.history.clone();
        for entry in self.host.entries.iter().filter(|e| e.active) {
            if let Some(state) = entry.plugin.save_project(&cx) {
                file.plugins.insert(entry.manifest.id.clone(), state);
            }
        }
        file.save(path)?;
        for entry in self.host.entries.iter_mut().filter(|e| e.active) {
            entry.plugin.project_saved(&cx);
        }
        self.project = Some(path.to_path_buf());
        self.remember_recent(path);
        self.title_dirty = true;
        Ok(())
    }

    /// Opens a project file, switching to the workspace it belongs to.
    pub fn open_project(&mut self, path: &Path) -> Result<(), String> {
        let file = ProjectFile::load(path)?;
        let Some(workspace) = self.workspace_for_project(path, Some(&file.workspace)) else {
            return Err(format!(
                "{}: no workspace opens this file (it was saved by workspace `{}`)",
                path.display(),
                file.workspace
            ));
        };
        if workspace != self.profile.id {
            self.switch_profile(&workspace);
            if self.profile.id != workspace {
                return Err(format!("Could not switch to workspace `{workspace}`"));
            }
        }

        if !file.layout.is_empty() {
            let host = &self.host;
            self.dock = DockEngine::from_snapshot(&file.layout).retained(|pane| match pane {
                PaneRef::DocumentWell => true,
                PaneRef::Tool { id, .. } => {
                    host.tool_window(id).is_some() && host.pane_available(pane)
                }
                PaneRef::Document { doc_type, .. } => {
                    host.document_type(doc_type).is_some() && host.pane_available(pane)
                }
            });
            self.dock.ensure_document_well();
        }
        // Views are recreated from the project's view states.
        self.views.clear();
        self.pending_init.clear();
        for state in file.view_states {
            if self.host.pane_available(&state.pane) {
                self.pending_init.insert(state.pane, state.state);
            }
        }
        self.flyout = Default::default();

        self.project = Some(path.to_path_buf());
        self.load_plugins_project(Some(&file.plugins));
        self.set_history(file.history);
        self.remember_recent(path);
        self.title_dirty = true;
        Ok(())
    }

    fn load_plugins_project(
        &mut self,
        states: Option<&std::collections::BTreeMap<crate::PluginId, Value>>,
    ) {
        let path = self.project.clone();
        let cx = ProjectCx {
            path: path.as_deref(),
        };
        // Loading is not an action: history requests sent meanwhile are dropped (the
        // project brings its own history).
        let mut queue = crate::plugin::RequestQueue::default();
        for entry in self.host.entries.iter_mut().filter(|e| e.active) {
            let state = states.and_then(|s| s.get(&entry.manifest.id));
            let mut pcx =
                PluginCx::new(&entry.manifest.id, &entry.settings, &self.theme, &mut queue);
            entry.plugin.load_project(state, &cx, &mut pcx);
        }
        for queued in queue.drain() {
            if !super::history::is_history_request(&queued.request) {
                self.queue
                    .push_from(queued.source, queued.pane, queued.request);
            }
        }
    }

    pub(crate) fn view_states(&self) -> Vec<ViewState> {
        let mut states: Vec<ViewState> = self
            .views
            .iter()
            .filter_map(|(pane, view)| {
                view.save_state().map(|state| ViewState {
                    pane: pane.clone(),
                    state,
                })
            })
            .collect();
        states.sort_by(|a, b| a.pane.cmp(&b.pane));
        states
    }

    fn remember_recent(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let recent = &mut self.profile.recent_projects;
        recent.retain(|p| p != &path);
        recent.insert(0, path);
        recent.truncate(RECENT_MAX);
        self.menu_dirty = true;
    }

    /// Window title: `project* - workspace - app`.
    pub(crate) fn window_title_text(&self) -> String {
        let base = format!("{} - {}", self.profile.name, self.app_name);
        if self.profile.project.is_none() {
            return base;
        }
        let name = self
            .project
            .as_deref()
            .and_then(Path::file_stem)
            .map_or_else(
                || "Untitled".to_owned(),
                |s| s.to_string_lossy().into_owned(),
            );
        let dirty = if self.project_dirty() { "*" } else { "" };
        format!("{name}{dirty} - {base}")
    }

    // ------------------------------------------------------------------ commands

    /// Runs `action`, first asking to save unsaved project changes.
    pub(crate) fn guard_project(&mut self, ctx: &egui::Context, action: ProjectAction) {
        if self.project_dirty() {
            self.dialogs.unsaved = Some(action);
        } else {
            self.perform_project_action(ctx, action);
        }
    }

    pub(crate) fn perform_project_action(&mut self, ctx: &egui::Context, action: ProjectAction) {
        match action {
            ProjectAction::New => self.new_project(),
            ProjectAction::Open(path) => {
                let Some(path) = path.or_else(|| self.pick_project_to_open()) else {
                    return;
                };
                if let Err(e) = self.open_project(&path) {
                    self.notify(NotifyLevel::Error, e);
                }
            }
            ProjectAction::Exit => {
                self.exit_requested = true;
                self.save();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Saves to the current file, or asks for one. Returns whether it was saved.
    pub(crate) fn save_project_command(&mut self, save_as: bool) -> bool {
        let path = match self.project.clone().filter(|_| !save_as) {
            Some(p) => p,
            None => match self.pick_project_to_save() {
                Some(p) => p,
                None => return false,
            },
        };
        match self.save_project(&path) {
            Ok(()) => {
                self.notify(NotifyLevel::Success, format!("Saved {}", path.display()));
                true
            }
            Err(e) => {
                self.notify(NotifyLevel::Error, format!("Could not save project: {e}"));
                false
            }
        }
    }

    fn dialog_dir(&self) -> Option<PathBuf> {
        self.project
            .as_deref()
            .and_then(Path::parent)
            .or_else(|| {
                self.profile
                    .recent_projects
                    .first()
                    .and_then(|p| p.parent())
            })
            .filter(|d| d.is_dir())
            .map(Path::to_path_buf)
    }

    fn pick_project_to_open(&self) -> Option<PathBuf> {
        let mut dlg = rfd::FileDialog::new().set_title("Open Project");
        // Every workspace's project type, the active one first.
        let mut types: Vec<&ProjectType> = self.profile.project.iter().collect();
        for p in self.store.list() {
            if let Some(t) = self.project_type_of(&p.id)
                && !types.contains(&t)
            {
                types.push(t);
            }
        }
        for t in types {
            dlg = dlg.add_filter(&t.name, &t.extensions);
        }
        dlg = dlg.add_filter("All files", &["*"]);
        if let Some(d) = self.dialog_dir() {
            dlg = dlg.set_directory(d);
        }
        dlg.pick_file()
    }

    fn pick_project_to_save(&self) -> Option<PathBuf> {
        let t = self.profile.project.as_ref()?;
        let mut dlg = rfd::FileDialog::new()
            .set_title("Save Project As")
            .add_filter(&t.name, &t.extensions)
            .set_file_name(format!(
                "{}.{}",
                self.project
                    .as_deref()
                    .and_then(Path::file_stem)
                    .map_or_else(|| "Untitled".into(), |s| s.to_string_lossy()),
                t.save_extension()
            ));
        if let Some(d) = self.dialog_dir() {
            dlg = dlg.set_directory(d);
        }
        let mut path = dlg.save_file()?;
        if !t.matches(&path) {
            let name = format!(
                "{}.{}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                t.save_extension()
            );
            path.set_file_name(name);
        }
        Some(path)
    }
}
