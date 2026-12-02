//! Plugin registry and activation lifecycle.

use std::collections::{BTreeSet, HashMap};

use serde_json::Value;

use crate::plugin::{Plugin, PluginCx, RequestQueue};
use crate::theme::Theme;
use crate::{
    AiToolDescriptor, AiToolId, CommandDescriptor, CommandId, CoreError, DocumentTypeDescriptor,
    DocumentTypeId, PaneRef, PluginId, PluginManifest, ToolWindowDescriptor, ToolWindowId,
    effective_settings,
};

pub(crate) struct PluginEntry {
    pub plugin: Box<dyn Plugin>,
    pub manifest: PluginManifest,
    pub active: bool,
    pub settings: Value,
    pub failure: Option<String>,
}

/// Result of [`PluginHost::apply_enabled`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivationReport {
    /// Plugins that were activated, in activation order.
    pub activated: Vec<PluginId>,
    /// Plugins that were deactivated, in deactivation order.
    pub deactivated: Vec<PluginId>,
    /// Plugins whose settings changed while staying active.
    pub reconfigured: Vec<PluginId>,
    /// Plugins that failed to activate, with the error.
    pub failed: Vec<(PluginId, String)>,
    /// Dependencies that were enabled implicitly.
    pub implied: Vec<PluginId>,
}

/// Owns the registered plugins and indexes their contributions.
#[derive(Default)]
pub struct PluginHost {
    pub(crate) entries: Vec<PluginEntry>,
    index: HashMap<PluginId, usize>,
    tool_owner: HashMap<ToolWindowId, (usize, usize)>,
    doc_owner: HashMap<DocumentTypeId, (usize, usize)>,
    command_owner: HashMap<CommandId, (usize, usize)>,
    ai_tool_owner: HashMap<AiToolId, (usize, usize)>,
}

impl PluginHost {
    /// Registers a plugin. Its manifest is validated and its ids indexed.
    pub fn register(&mut self, plugin: Box<dyn Plugin>) -> Result<PluginId, CoreError> {
        let manifest = plugin.manifest();
        manifest.validate()?;
        if self.index.contains_key(&manifest.id) {
            return Err(CoreError::DuplicateId(manifest.id.to_string()));
        }
        let entry_index = self.entries.len();
        let c = &manifest.contributes;
        for (i, d) in c.tool_windows.iter().enumerate() {
            self.tool_owner.insert(d.id.clone(), (entry_index, i));
        }
        for (i, d) in c.document_types.iter().enumerate() {
            self.doc_owner.insert(d.id.clone(), (entry_index, i));
        }
        for (i, d) in c.commands.iter().enumerate() {
            self.command_owner.insert(d.id.clone(), (entry_index, i));
        }
        for (i, d) in c.ai_tools.iter().enumerate() {
            self.ai_tool_owner.insert(d.id.clone(), (entry_index, i));
        }
        let id = manifest.id.clone();
        self.index.insert(id.clone(), entry_index);
        let settings = effective_settings(&c.settings, &Value::Null);
        self.entries.push(PluginEntry {
            plugin,
            manifest,
            active: false,
            settings,
            failure: None,
        });
        Ok(id)
    }

    /// Checks that every declared dependency is registered and that there are no cycles.
    pub fn validate_dependencies(&self) -> Result<(), CoreError> {
        for entry in &self.entries {
            for dependency in &entry.manifest.dependencies {
                if !self.index.contains_key(dependency) {
                    return Err(CoreError::MissingDependency {
                        plugin: entry.manifest.id.to_string(),
                        dependency: dependency.to_string(),
                    });
                }
            }
        }
        let all: BTreeSet<PluginId> = self.index.keys().cloned().collect();
        self.ordered_closure(&all).map(|_| ())
    }

    /// All manifests in registration order.
    pub fn manifests(&self) -> impl Iterator<Item = &PluginManifest> {
        self.entries.iter().map(|e| &e.manifest)
    }

    /// Manifest of a plugin.
    pub fn manifest(&self, id: &PluginId) -> Option<&PluginManifest> {
        self.index.get(id).map(|&i| &self.entries[i].manifest)
    }

    /// Whether a plugin is registered.
    pub fn contains(&self, id: &PluginId) -> bool {
        self.index.contains_key(id)
    }

    /// Whether a plugin is currently active.
    pub fn is_active(&self, id: &PluginId) -> bool {
        self.index.get(id).is_some_and(|&i| self.entries[i].active)
    }

    /// Active plugin ids in registration order.
    pub fn active_ids(&self) -> Vec<PluginId> {
        self.entries
            .iter()
            .filter(|e| e.active)
            .map(|e| e.manifest.id.clone())
            .collect()
    }

    /// The activation error of a plugin, if any.
    pub fn failure(&self, id: &PluginId) -> Option<&str> {
        self.index
            .get(id)
            .and_then(|&i| self.entries[i].failure.as_deref())
    }

    /// Effective settings of a plugin.
    pub fn settings(&self, id: &PluginId) -> Option<&Value> {
        self.index.get(id).map(|&i| &self.entries[i].settings)
    }

    /// The plugin that owns a pane.
    pub fn owner_of(&self, pane: &PaneRef) -> Option<&PluginId> {
        self.owner_index(pane).map(|i| &self.entries[i].manifest.id)
    }

    pub(crate) fn owner_index(&self, pane: &PaneRef) -> Option<usize> {
        match pane {
            PaneRef::Tool { id, .. } => self.tool_owner.get(id).map(|&(p, _)| p),
            PaneRef::Document { doc_type, .. } => self.doc_owner.get(doc_type).map(|&(p, _)| p),
            PaneRef::DocumentWell => None,
        }
    }

    /// Whether the plugin owning `pane` is active (`true` for the document well).
    pub fn pane_available(&self, pane: &PaneRef) -> bool {
        match pane {
            PaneRef::DocumentWell => true,
            _ => self
                .owner_index(pane)
                .is_some_and(|i| self.entries[i].active),
        }
    }

    /// Descriptor of a tool window.
    pub fn tool_window(&self, id: &ToolWindowId) -> Option<&ToolWindowDescriptor> {
        self.tool_owner
            .get(id)
            .map(|&(p, i)| &self.entries[p].manifest.contributes.tool_windows[i])
    }

    /// Descriptor of a document type.
    pub fn document_type(&self, id: &DocumentTypeId) -> Option<&DocumentTypeDescriptor> {
        self.doc_owner
            .get(id)
            .map(|&(p, i)| &self.entries[p].manifest.contributes.document_types[i])
    }

    /// Descriptor of a plugin command.
    pub fn command(&self, id: &CommandId) -> Option<&CommandDescriptor> {
        self.command_owner
            .get(id)
            .map(|&(p, i)| &self.entries[p].manifest.contributes.commands[i])
    }

    /// Descriptor of an AI tool.
    pub fn ai_tool(&self, id: &AiToolId) -> Option<&AiToolDescriptor> {
        self.ai_tool_owner
            .get(id)
            .map(|&(p, i)| &self.entries[p].manifest.contributes.ai_tools[i])
    }

    /// Index of the plugin owning an AI tool.
    pub(crate) fn ai_tool_owner_index(&self, id: &AiToolId) -> Option<usize> {
        self.ai_tool_owner.get(id).map(|&(p, _)| p)
    }

    /// Index of the plugin owning a command.
    pub(crate) fn command_owner_index(&self, id: &CommandId) -> Option<usize> {
        self.command_owner.get(id).map(|&(p, _)| p)
    }

    /// Computes the plugins to enable for `requested`, adding dependencies, in dependency
    /// order. Unknown ids are ignored.
    pub fn ordered_closure(
        &self,
        requested: &BTreeSet<PluginId>,
    ) -> Result<Vec<PluginId>, CoreError> {
        #[derive(Clone, Copy, PartialEq)]
        enum Mark {
            Visiting,
            Done,
        }
        fn visit(
            host: &PluginHost,
            index: usize,
            marks: &mut HashMap<usize, Mark>,
            out: &mut Vec<PluginId>,
        ) -> Result<(), CoreError> {
            match marks.get(&index) {
                Some(Mark::Done) => return Ok(()),
                Some(Mark::Visiting) => {
                    return Err(CoreError::DependencyCycle(
                        host.entries[index].manifest.id.to_string(),
                    ));
                }
                None => {}
            }
            marks.insert(index, Mark::Visiting);
            for dependency in &host.entries[index].manifest.dependencies {
                if let Some(&dep) = host.index.get(dependency) {
                    visit(host, dep, marks, out)?;
                }
            }
            marks.insert(index, Mark::Done);
            out.push(host.entries[index].manifest.id.clone());
            Ok(())
        }
        let mut marks = HashMap::new();
        let mut out = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if requested.contains(&entry.manifest.id) {
                visit(self, index, &mut marks, &mut out)?;
            }
        }
        Ok(out)
    }

    /// Activates and deactivates plugins so that exactly `requested` (plus dependencies) is
    /// active, passing each plugin the settings returned by `overrides`.
    pub fn apply_enabled(
        &mut self,
        requested: &BTreeSet<PluginId>,
        overrides: &dyn Fn(&PluginId) -> Value,
        theme: &Theme,
        queue: &mut RequestQueue,
    ) -> ActivationReport {
        let mut report = ActivationReport::default();
        let order = match self.ordered_closure(requested) {
            Ok(order) => order,
            Err(error) => {
                report
                    .failed
                    .push((PluginId::new("openstudio"), error.to_string()));
                requested
                    .iter()
                    .filter(|id| self.index.contains_key(*id))
                    .cloned()
                    .collect()
            }
        };
        let target: BTreeSet<PluginId> = order.iter().cloned().collect();
        report.implied = order
            .iter()
            .filter(|id| !requested.contains(*id))
            .cloned()
            .collect();

        let active_order = {
            let all: BTreeSet<PluginId> = self.active_ids().into_iter().collect();
            self.ordered_closure(&all)
                .unwrap_or_else(|_| self.active_ids())
        };
        for id in active_order.iter().rev() {
            if target.contains(id) {
                continue;
            }
            let Some(&index) = self.index.get(id) else {
                continue;
            };
            let PluginEntry {
                plugin,
                manifest,
                active,
                settings,
                ..
            } = &mut self.entries[index];
            if *active {
                let mut cx = PluginCx::new(&manifest.id, settings, theme, queue);
                plugin.deactivate(&mut cx);
                *active = false;
                report.deactivated.push(id.clone());
            }
        }

        for id in &order {
            let Some(&index) = self.index.get(id) else {
                continue;
            };
            let PluginEntry {
                plugin,
                manifest,
                active,
                settings,
                failure,
            } = &mut self.entries[index];
            let effective = effective_settings(&manifest.contributes.settings, &overrides(id));
            let dependencies_ok = manifest
                .dependencies
                .iter()
                .all(|dep| report.failed.iter().all(|(failed, _)| failed != dep));
            if !*active {
                *settings = effective;
                if !dependencies_ok {
                    *failure = Some("a dependency failed to activate".to_owned());
                    report
                        .failed
                        .push((id.clone(), "dependency failed".to_owned()));
                    continue;
                }
                let mut cx = PluginCx::new(&manifest.id, settings, theme, queue);
                match plugin.activate(&mut cx) {
                    Ok(()) => {
                        *active = true;
                        *failure = None;
                        report.activated.push(id.clone());
                    }
                    Err(error) => {
                        *failure = Some(error.to_string());
                        report.failed.push((id.clone(), error.to_string()));
                    }
                }
            } else if *settings != effective {
                *settings = effective;
                let mut cx = PluginCx::new(&manifest.id, settings, theme, queue);
                plugin.settings_changed(&settings.clone(), &mut cx);
                report.reconfigured.push(id.clone());
            }
        }
        report
    }

    /// Replaces a plugin's settings overrides and notifies it if active.
    pub fn set_settings(
        &mut self,
        id: &PluginId,
        overrides: &Value,
        theme: &Theme,
        queue: &mut RequestQueue,
    ) -> bool {
        let Some(&index) = self.index.get(id) else {
            return false;
        };
        let PluginEntry {
            plugin,
            manifest,
            active,
            settings,
            ..
        } = &mut self.entries[index];
        let effective = effective_settings(&manifest.contributes.settings, overrides);
        if *settings == effective {
            return false;
        }
        *settings = effective;
        if *active {
            let current = settings.clone();
            let mut cx = PluginCx::new(&manifest.id, settings, theme, queue);
            plugin.settings_changed(&current, &mut cx);
        }
        true
    }

    /// Deactivates every plugin (used on shutdown).
    pub fn deactivate_all(&mut self, theme: &Theme, queue: &mut RequestQueue) {
        self.apply_enabled(&BTreeSet::new(), &|_| Value::Null, theme, queue);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::plugin::View;
    use crate::{CommandDescriptor, SettingDescriptor};

    #[derive(Default)]
    struct Counters {
        log: Vec<String>,
    }

    struct Fake {
        id: &'static str,
        deps: Vec<&'static str>,
        fail: bool,
        counters: Rc<RefCell<Counters>>,
    }

    impl Plugin for Fake {
        fn manifest(&self) -> PluginManifest {
            let mut manifest = PluginManifest::new(self.id, self.id, "1.0.0")
                .command(CommandDescriptor::new(format!("{}.run", self.id), "Run"))
                .setting(SettingDescriptor::int("level", "Level", 1, None, None));
            for dep in &self.deps {
                manifest = manifest.depends_on(*dep);
            }
            manifest
        }

        fn activate(&mut self, _cx: &mut PluginCx<'_>) -> Result<(), crate::PluginError> {
            self.counters.borrow_mut().log.push(format!("+{}", self.id));
            if self.fail {
                Err(crate::PluginError::new("boom"))
            } else {
                Ok(())
            }
        }

        fn deactivate(&mut self, _cx: &mut PluginCx<'_>) {
            self.counters.borrow_mut().log.push(format!("-{}", self.id));
        }

        fn settings_changed(&mut self, settings: &Value, _cx: &mut PluginCx<'_>) {
            self.counters
                .borrow_mut()
                .log
                .push(format!("~{}={}", self.id, settings["level"]));
        }

        fn create_view(
            &mut self,
            _pane: &PaneRef,
            _init: &Value,
            _cx: &mut PluginCx<'_>,
        ) -> Option<Box<dyn View>> {
            None
        }
    }

    fn host(
        specs: &[(&'static str, Vec<&'static str>, bool)],
    ) -> (PluginHost, Rc<RefCell<Counters>>) {
        let counters = Rc::new(RefCell::new(Counters::default()));
        let mut host = PluginHost::default();
        for (id, deps, fail) in specs {
            host.register(Box::new(Fake {
                id,
                deps: deps.clone(),
                fail: *fail,
                counters: counters.clone(),
            }))
            .unwrap();
        }
        (host, counters)
    }

    fn set(ids: &[&str]) -> BTreeSet<PluginId> {
        ids.iter().map(|id| PluginId::new(*id)).collect()
    }

    #[test]
    fn switching_profiles_only_touches_the_difference() {
        let (mut host, counters) = host(&[
            ("a", vec![], false),
            ("b", vec![], false),
            ("c", vec![], false),
        ]);
        let theme = crate::theme::vs_dark();
        let mut queue = RequestQueue::default();
        host.apply_enabled(&set(&["a", "b"]), &|_| Value::Null, &theme, &mut queue);
        counters.borrow_mut().log.clear();

        let report = host.apply_enabled(&set(&["b", "c"]), &|_| Value::Null, &theme, &mut queue);
        assert_eq!(counters.borrow().log, vec!["-a", "+c"]);
        assert_eq!(report.activated, vec![PluginId::new("c")]);
        assert_eq!(report.deactivated, vec![PluginId::new("a")]);
        assert!(host.is_active(&PluginId::new("b")));
    }

    #[test]
    fn dependencies_are_implied_and_ordered() {
        let (mut host, counters) = host(&[("app", vec!["lib"], false), ("lib", vec![], false)]);
        let theme = crate::theme::vs_dark();
        let mut queue = RequestQueue::default();
        let report = host.apply_enabled(&set(&["app"]), &|_| Value::Null, &theme, &mut queue);
        assert_eq!(counters.borrow().log, vec!["+lib", "+app"]);
        assert_eq!(report.implied, vec![PluginId::new("lib")]);
        counters.borrow_mut().log.clear();
        host.apply_enabled(&set(&[]), &|_| Value::Null, &theme, &mut queue);
        assert_eq!(counters.borrow().log, vec!["-app", "-lib"]);
    }

    #[test]
    fn settings_changes_reach_active_plugins_only_when_different() {
        let (mut host, counters) = host(&[("a", vec![], false)]);
        let theme = crate::theme::vs_dark();
        let mut queue = RequestQueue::default();
        host.apply_enabled(&set(&["a"]), &|_| Value::Null, &theme, &mut queue);
        host.apply_enabled(&set(&["a"]), &|_| Value::Null, &theme, &mut queue);
        host.apply_enabled(
            &set(&["a"]),
            &|_| serde_json::json!({"level": 5}),
            &theme,
            &mut queue,
        );
        assert_eq!(counters.borrow().log, vec!["+a", "~a=5"]);
    }

    #[test]
    fn failed_activation_is_reported() {
        let (mut host, _) = host(&[("bad", vec![], true), ("dep", vec!["bad"], false)]);
        let theme = crate::theme::vs_dark();
        let mut queue = RequestQueue::default();
        let report = host.apply_enabled(&set(&["dep"]), &|_| Value::Null, &theme, &mut queue);
        assert!(!host.is_active(&PluginId::new("bad")));
        assert!(!host.is_active(&PluginId::new("dep")));
        assert_eq!(report.failed.len(), 2);
        assert_eq!(host.failure(&PluginId::new("bad")), Some("boom"));
    }

    #[test]
    fn duplicate_and_missing_dependencies_are_errors() {
        let (mut host, counters) = host(&[("a", vec!["ghost"], false)]);
        assert!(matches!(
            host.validate_dependencies(),
            Err(CoreError::MissingDependency { .. })
        ));
        let duplicate = host.register(Box::new(Fake {
            id: "a",
            deps: vec![],
            fail: false,
            counters,
        }));
        assert!(matches!(duplicate, Err(CoreError::DuplicateId(_))));
    }

    #[test]
    fn cycles_are_detected() {
        let (host, _) = host(&[("a", vec!["b"], false), ("b", vec!["a"], false)]);
        assert!(matches!(
            host.validate_dependencies(),
            Err(CoreError::DependencyCycle(_))
        ));
    }
}
