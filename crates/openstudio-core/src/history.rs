//! Undo / redo history shared by every plugin of a workspace.
//!
//! The studio keeps one linear history, like Visual Studio's Edit > Undo. Plugins push an
//! entry for every action the user can take back ([`HostRequest::PushHistory`]); the entry
//! carries whatever the plugin needs to reverse and repeat the action in
//! [`data`](HistoryEntry::data). Edit > Undo hands the newest entry back to the plugin that
//! pushed it, Edit > Redo the most recently undone one.
//!
//! The history is saved with the project (or with the workspace profile when the workspace
//! has no projects), so `data` must be plain JSON that still makes sense after a restart.
//!
//! [`HostRequest::PushHistory`]: crate::HostRequest::PushHistory

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::PluginId;

/// Entries kept when no other limit is configured.
pub const DEFAULT_HISTORY_LIMIT: usize = 100;

/// One action that can be undone and redone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// Unique within the history (assigned by the studio).
    pub id: u64,
    /// The plugin that pushed the entry and undoes / redoes it.
    pub plugin: PluginId,
    /// What the user did, e.g. "Add Event". Shown as "Undo Add Event".
    pub label: String,
    /// Plugin-defined data needed to undo and redo the action.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub data: Value,
    /// When the action happened (seconds since the Unix epoch, 0 if unknown).
    #[serde(default)]
    pub time: u64,
}

/// The undo and redo stacks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    /// Done actions, oldest first; the last one is undone next.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undo: Vec<HistoryEntry>,
    /// Undone actions, oldest undo first; the last one is redone next.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redo: Vec<HistoryEntry>,
}

impl History {
    /// `true` when there is nothing to undo or redo.
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty() && self.redo.is_empty()
    }

    /// Records a new action: it becomes the next one to undo and the redo stack is
    /// discarded. Keeps at most `limit` undo entries (oldest dropped first; 0 = no limit).
    /// Returns the entry's id.
    pub fn push(
        &mut self,
        plugin: PluginId,
        label: impl Into<String>,
        data: Value,
        time: u64,
        limit: usize,
    ) -> u64 {
        let id = self.next_id();
        self.undo.push(HistoryEntry {
            id,
            plugin,
            label: label.into(),
            data,
            time,
        });
        self.redo.clear();
        self.trim(limit);
        id
    }

    /// Drops the oldest undo entries beyond `limit` (0 = no limit).
    pub fn trim(&mut self, limit: usize) {
        if limit > 0 && self.undo.len() > limit {
            let excess = self.undo.len() - limit;
            self.undo.drain(..excess);
        }
    }

    /// The entry Edit > Undo would reverse.
    pub fn next_undo(&self) -> Option<&HistoryEntry> {
        self.undo.last()
    }

    /// The entry Edit > Redo would repeat.
    pub fn next_redo(&self) -> Option<&HistoryEntry> {
        self.redo.last()
    }

    /// Moves the next undo entry to the redo stack and returns it.
    pub fn undo(&mut self) -> Option<&HistoryEntry> {
        let entry = self.undo.pop()?;
        self.redo.push(entry);
        self.redo.last()
    }

    /// Moves the next redo entry back to the undo stack and returns it.
    pub fn redo(&mut self) -> Option<&HistoryEntry> {
        let entry = self.redo.pop()?;
        self.undo.push(entry);
        self.undo.last()
    }

    /// Removes and returns `plugin`'s newest undo entry (for plugins that merge or
    /// withdraw their last action). Entries of other plugins are left alone.
    pub fn pop(&mut self, plugin: &PluginId) -> Option<HistoryEntry> {
        let index = self.undo.iter().rposition(|e| &e.plugin == plugin)?;
        Some(self.undo.remove(index))
    }

    /// Removes and returns `plugin`'s oldest undo entry.
    pub fn dequeue(&mut self, plugin: &PluginId) -> Option<HistoryEntry> {
        let index = self.undo.iter().position(|e| &e.plugin == plugin)?;
        Some(self.undo.remove(index))
    }

    /// Removes every entry of `plugin` (for example after it loaded unrelated data).
    pub fn clear_plugin(&mut self, plugin: &PluginId) {
        self.undo.retain(|e| &e.plugin != plugin);
        self.redo.retain(|e| &e.plugin != plugin);
    }

    /// Removes everything.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// How many undo steps reach entry `id`, or `None` when it is not on the undo stack
    /// (1 = it is the next entry to undo).
    pub fn undo_steps_to(&self, id: u64) -> Option<usize> {
        self.undo
            .iter()
            .rev()
            .position(|e| e.id == id)
            .map(|p| p + 1)
    }

    /// How many redo steps reach entry `id`, or `None` when it is not on the redo stack.
    pub fn redo_steps_to(&self, id: u64) -> Option<usize> {
        self.redo
            .iter()
            .rev()
            .position(|e| e.id == id)
            .map(|p| p + 1)
    }

    fn next_id(&self) -> u64 {
        self.undo
            .iter()
            .chain(&self.redo)
            .map(|e| e.id)
            .max()
            .unwrap_or(0)
            + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn p(id: &str) -> PluginId {
        PluginId::new(id)
    }

    #[test]
    fn push_undo_redo() {
        let mut h = History::default();
        let a = h.push(p("x"), "A", json!(1), 0, 0);
        let b = h.push(p("x"), "B", json!(2), 0, 0);
        assert_ne!(a, b);
        assert_eq!(h.undo().map(|e| e.id), Some(b));
        assert_eq!(h.next_undo().map(|e| e.id), Some(a));
        assert_eq!(h.next_redo().map(|e| e.id), Some(b));
        assert_eq!(h.redo().map(|e| e.id), Some(b));
        assert!(h.redo.is_empty());
        h.undo();
        h.push(p("x"), "C", Value::Null, 0, 0);
        assert!(h.redo.is_empty(), "a new action discards the redo stack");
        assert_eq!(h.undo.len(), 2);
    }

    #[test]
    fn limit_pop_dequeue_clear() {
        let mut h = History::default();
        for i in 0..5 {
            h.push(p(if i % 2 == 0 { "x" } else { "y" }), "E", json!(i), 0, 3);
        }
        assert_eq!(h.undo.len(), 3);
        assert_eq!(h.undo[0].data, json!(2));
        assert_eq!(h.pop(&p("y")).map(|e| e.data), Some(json!(3)));
        assert_eq!(h.dequeue(&p("x")).map(|e| e.data), Some(json!(2)));
        assert_eq!(h.undo.len(), 1);
        h.clear_plugin(&p("x"));
        assert!(h.is_empty());
    }

    #[test]
    fn steps_and_serde() {
        let mut h = History::default();
        let a = h.push(p("x"), "A", json!({ "k": 1 }), 7, 0);
        let b = h.push(p("x"), "B", Value::Null, 8, 0);
        assert_eq!(h.undo_steps_to(a), Some(2));
        assert_eq!(h.undo_steps_to(b), Some(1));
        h.undo();
        h.undo();
        assert_eq!(h.redo_steps_to(b), Some(2));
        let text = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<History>(&text).unwrap(), h);
        assert_eq!(
            serde_json::from_str::<History>("{}").unwrap(),
            History::default()
        );
        // Ids stay unique after a reload.
        let mut loaded: History = serde_json::from_str(&text).unwrap();
        loaded.redo();
        let c = loaded.push(p("x"), "C", Value::Null, 9, 0);
        assert!(c > a && c > b);
    }
}
