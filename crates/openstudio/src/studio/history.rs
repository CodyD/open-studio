//! Edit > Undo / Redo / History.
//!
//! The studio owns one linear [`History`] for the whole workspace. Plugins push entries
//! through [`crate::PluginCx::push_history`]; undo and redo hand the entry back to the
//! plugin that pushed it ([`crate::Plugin::undo`] / [`crate::Plugin::redo`]). The history
//! is saved with the project, or with the workspace profile when the workspace has no
//! projects.

use std::time::{SystemTime, UNIX_EPOCH};

use super::Studio;
use crate::plugin::{PluginCx, RequestQueue};
use crate::{History, HistoryEntry, HostRequest, NotifyLevel, PluginId};

impl Studio {
    /// The undo / redo history.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// Whether Edit > Undo can run now (there is an entry and its plugin is active).
    pub fn can_undo(&self) -> bool {
        self.history
            .next_undo()
            .is_some_and(|e| self.host.is_active(&e.plugin))
    }

    /// Whether Edit > Redo can run now.
    pub fn can_redo(&self) -> bool {
        self.history
            .next_redo()
            .is_some_and(|e| self.host.is_active(&e.plugin))
    }

    /// Undoes the newest action. Returns whether it was undone.
    pub fn undo(&mut self) -> bool {
        self.undo_steps(1) == 1
    }

    /// Redoes the most recently undone action. Returns whether it was redone.
    pub fn redo(&mut self) -> bool {
        self.redo_steps(1) == 1
    }

    /// Undoes up to `steps` actions, stopping at the first one that fails. Returns how
    /// many were undone.
    pub fn undo_steps(&mut self, steps: usize) -> usize {
        self.step(steps, false)
    }

    /// Redoes up to `steps` actions. Returns how many were redone.
    pub fn redo_steps(&mut self, steps: usize) -> usize {
        self.step(steps, true)
    }

    /// Forgets every undo and redo entry.
    pub fn clear_history(&mut self) {
        self.history.clear();
        self.menu_dirty = true;
    }

    fn step(&mut self, steps: usize, redo: bool) -> usize {
        let mut done = 0;
        while done < steps {
            let next = if redo {
                self.history.next_redo()
            } else {
                self.history.next_undo()
            };
            let Some(entry) = next.cloned() else { break };
            match self.run_history_entry(&entry, redo) {
                Ok(()) => {
                    if redo {
                        self.history.redo();
                    } else {
                        self.history.undo();
                    }
                    done += 1;
                }
                Err(error) => {
                    let what = if redo { "redo" } else { "undo" };
                    self.notify(
                        NotifyLevel::Error,
                        format!("Could not {what} \"{}\": {error}", entry.label),
                    );
                    break;
                }
            }
        }
        if done > 0 {
            self.menu_dirty = true;
        }
        done
    }

    /// Calls the owning plugin's `undo` / `redo`. History requests it sends meanwhile are
    /// dropped (its own state change must not be recorded as a new action).
    fn run_history_entry(&mut self, entry: &HistoryEntry, redo: bool) -> Result<(), String> {
        let Some(index) = self
            .host
            .entries
            .iter()
            .position(|e| e.manifest.id == entry.plugin)
        else {
            return Err(format!("the plugin `{}` is not installed", entry.plugin));
        };
        let plugin = &mut self.host.entries[index];
        if !plugin.active {
            return Err(format!(
                "the plugin \"{}\" is not enabled in this workspace",
                plugin.manifest.name
            ));
        }
        let mut queue = RequestQueue::default();
        let result = {
            let mut cx = PluginCx::new(
                &plugin.manifest.id,
                &plugin.settings,
                &self.theme,
                &mut queue,
            );
            if redo {
                plugin.plugin.redo(entry, &mut cx)
            } else {
                plugin.plugin.undo(entry, &mut cx)
            }
        };
        for queued in queue.drain() {
            if !is_history_request(&queued.request) {
                self.queue
                    .push_from(queued.source, queued.pane, queued.request);
            }
        }
        result
    }

    /// Handles a history request from `source`.
    pub(crate) fn handle_history_request(
        &mut self,
        source: Option<PluginId>,
        request: HostRequest,
    ) {
        let Some(plugin) = source else {
            // History belongs to plugins; the host application has nothing to undo with.
            return;
        };
        match request {
            HostRequest::PushHistory { label, data } => {
                let limit = self.profile.studio.history_limit;
                self.history.push(plugin, label, data, now(), limit);
            }
            HostRequest::PopHistory => {
                self.history.pop(&plugin);
            }
            HostRequest::DequeueHistory => {
                self.history.dequeue(&plugin);
            }
            HostRequest::ClearHistory => self.history.clear_plugin(&plugin),
            _ => return,
        }
        self.menu_dirty = true;
    }

    /// Display name of the plugin that owns an entry.
    pub(crate) fn history_plugin_name(&self, entry: &HistoryEntry) -> String {
        self.host
            .manifest(&entry.plugin)
            .map_or_else(|| entry.plugin.to_string(), |m| m.name.clone())
    }

    /// Replaces the history (opening a project or switching workspace).
    pub(crate) fn set_history(&mut self, mut history: History) {
        history.trim(self.profile.studio.history_limit);
        self.history = history;
        self.menu_dirty = true;
    }
}

pub(crate) fn is_history_request(request: &HostRequest) -> bool {
    matches!(
        request,
        HostRequest::PushHistory { .. }
            | HostRequest::PopHistory
            | HostRequest::DequeueHistory
            | HostRequest::ClearHistory
    )
}

/// Seconds since the Unix epoch.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// "just now", "5 min ago", "3 h ago", "2 days ago".
pub(crate) fn ago(time: u64, now: u64) -> String {
    if time == 0 {
        return String::new();
    }
    let s = now.saturating_sub(time);
    match s {
        0..=9 => "just now".to_owned(),
        10..=59 => format!("{s} s ago"),
        60..=3599 => format!("{} min ago", s / 60),
        3600..=86_399 => format!("{} h ago", s / 3600),
        86_400..=172_799 => "yesterday".to_owned(),
        _ => format!("{} days ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::ago;

    #[test]
    fn relative_times() {
        assert_eq!(ago(0, 100), "");
        assert_eq!(ago(100, 105), "just now");
        assert_eq!(ago(100, 145), "45 s ago");
        assert_eq!(ago(100, 100 + 600), "10 min ago");
        assert_eq!(ago(100, 100 + 7200), "2 h ago");
        assert_eq!(ago(100, 100 + 90_000), "yesterday");
        assert_eq!(ago(100, 100 + 3 * 86_400), "3 days ago");
    }
}
