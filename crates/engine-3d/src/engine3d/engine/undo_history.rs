//! Undo/redo stacks with a saved-state marker.
//!
//! The history is a chain of states: every entry points to the state before
//! and after its action. A save records the state id captured by the snapshot;
//! `dirty` compares the current state id against that marker instead of
//! relying on stack depth, so undo/redo, trimming and coalesced actions keep
//! reporting the right dirty flag.

use std::sync::atomic::{AtomicU64, Ordering};

use super::UndoAction;

static NEXT_STATE_ID: AtomicU64 = AtomicU64::new(1);

fn fresh_state_id() -> u64 {
    NEXT_STATE_ID.fetch_add(1, Ordering::Relaxed)
}

struct UndoEntry {
    action: UndoAction,
    before: u64,
    after: u64,
}

pub struct UndoStack {
    entries: Vec<UndoEntry>,
    base_id: u64,
    current_id: u64,
    saved_id: u64,
    replay: Option<(u64, u64)>,
    pending_save_id: Option<u64>,
}

impl Default for UndoStack {
    fn default() -> Self {
        let base = fresh_state_id();
        Self {
            entries: Vec::new(),
            base_id: base,
            current_id: base,
            saved_id: base,
            replay: None,
            pending_save_id: None,
        }
    }
}

impl UndoStack {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_dirty(&self) -> bool {
        self.current_id != self.saved_id
    }

    pub fn set_current(&mut self, id: u64) {
        self.current_id = id;
    }

    pub fn push(&mut self, action: UndoAction) {
        let (before, after) = match self.replay.take() {
            Some(boundary) => boundary,
            None => (self.current_id, fresh_state_id()),
        };
        self.entries.push(UndoEntry {
            action,
            before,
            after,
        });
        self.current_id = after;
    }

    /// Replaces the newest action with its coalesced version. The resulting
    /// state is new, so a save made before the merge is no longer clean.
    pub fn merge_top(&mut self, action: UndoAction) {
        let Some(top) = self.entries.last_mut() else {
            self.push(action);
            return;
        };
        top.action = action;
        top.after = fresh_state_id();
        self.current_id = top.after;
        self.replay = None;
    }

    pub fn pop(&mut self) -> Option<UndoAction> {
        self.pop_with_boundary().map(|(action, _, _)| action)
    }

    pub fn pop_with_boundary(&mut self) -> Option<(UndoAction, u64, u64)> {
        let entry = self.entries.pop()?;
        self.current_id = entry.before;
        Some((entry.action, entry.before, entry.after))
    }

    pub fn set_replay(&mut self, before: u64, after: u64) {
        self.replay = Some((before, after));
    }

    pub fn clear_replay(&mut self) {
        self.replay = None;
    }

    /// Drops every entry and starts a new clean baseline.
    pub fn clear(&mut self) {
        let base = fresh_state_id();
        self.entries.clear();
        self.base_id = base;
        self.current_id = base;
        self.saved_id = base;
        self.replay = None;
        self.pending_save_id = None;
    }

    /// Drops the newest entries (used when leaving preview).
    pub fn truncate(&mut self, len: usize) {
        self.entries.truncate(len);
        self.current_id = self
            .entries
            .last()
            .map_or(self.base_id, |entry| entry.after);
        self.replay = None;
    }

    /// Enforces a bounded history by discarding the oldest entries. The
    /// state ids of the remaining entries stay valid.
    pub fn trim_oldest(&mut self, max_entries: usize) {
        if self.entries.len() <= max_entries {
            return;
        }
        let excess = self.entries.len() - max_entries;
        self.base_id = self.entries[excess].before;
        self.entries.drain(..excess);
        self.replay = None;
    }

    /// Records the state captured by `export_save_snapshot`.
    pub fn capture_save_mark(&mut self) {
        self.pending_save_id = Some(self.current_id);
    }

    /// Marks the state captured by the last snapshot as saved. Called only
    /// after the save actually succeeded.
    pub fn commit_pending_save(&mut self) {
        if let Some(id) = self.pending_save_id.take() {
            self.saved_id = id;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(id: u32) -> UndoAction {
        UndoAction::RestoreTransform {
            id,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        }
    }

    fn do_undo(undo: &mut UndoStack, redo: &mut UndoStack) {
        let Some((action, before, after)) = undo.pop_with_boundary() else {
            return;
        };
        redo.set_replay(before, after);
        redo.push(action);
        redo.clear_replay();
    }

    fn do_redo(redo: &mut UndoStack, undo: &mut UndoStack) {
        let Some((action, before, after)) = redo.pop_with_boundary() else {
            return;
        };
        undo.set_replay(before, after);
        undo.push(action);
        undo.clear_replay();
    }

    #[test]
    fn save_keeps_undo_and_redo_usable() {
        let mut undo = UndoStack::default();
        let mut redo = UndoStack::default();
        assert!(!undo.is_dirty());
        undo.push(action(1));
        undo.push(action(2));
        assert!(undo.is_dirty());
        undo.capture_save_mark();
        undo.commit_pending_save();
        assert!(!undo.is_dirty());
        assert_eq!(undo.len(), 2);
        do_undo(&mut undo, &mut redo);
        assert!(undo.is_dirty());
        assert_eq!(undo.len(), 1);
        do_redo(&mut redo, &mut undo);
        assert!(!undo.is_dirty());
        assert_eq!(undo.len(), 2);
        do_redo(&mut redo, &mut undo);
        assert!(redo.is_empty());
        assert!(!undo.is_dirty());
    }

    #[test]
    fn new_action_after_undo_is_dirty_even_with_same_depth() {
        let mut undo = UndoStack::default();
        let mut redo = UndoStack::default();
        undo.push(action(1));
        undo.capture_save_mark();
        undo.commit_pending_save();
        do_undo(&mut undo, &mut redo);
        assert!(undo.is_dirty());
        assert_eq!(undo.len(), 0);
        undo.push(action(2));
        assert_eq!(undo.len(), 1);
        assert!(undo.is_dirty());
    }

    #[test]
    fn snapshot_mark_notify_keeps_later_edits_dirty() {
        let mut undo = UndoStack::default();
        undo.push(action(1));
        undo.capture_save_mark();
        undo.push(action(2));
        undo.commit_pending_save();
        assert!(undo.is_dirty());
        let mut redo = UndoStack::default();
        do_undo(&mut undo, &mut redo);
    }

    #[test]
    fn failed_or_build_snapshot_does_not_mark_clean() {
        let mut undo = UndoStack::default();
        // A notify without any captured snapshot must not mark clean.
        undo.push(action(1));
        undo.commit_pending_save();
        assert!(undo.is_dirty());
        // Failed save or build payload: snapshot captured, notify never arrives.
        undo.capture_save_mark();
        assert!(undo.is_dirty());
        // The next successful save captures and commits its own snapshot.
        undo.capture_save_mark();
        undo.commit_pending_save();
        assert!(!undo.is_dirty());
        // A failed save after a successful one keeps the old marker.
        undo.push(action(2));
        undo.capture_save_mark();
        assert!(undo.is_dirty());
        // Editing after the failed snapshot does not make it clean either.
        undo.push(action(3));
        undo.commit_pending_save();
        assert!(undo.is_dirty());
    }

    #[test]
    fn save_at_undone_state_returns_clean_on_redo_and_dirty_on_undo() {
        let mut undo = UndoStack::default();
        let mut redo = UndoStack::default();
        undo.push(action(1));
        undo.push(action(2));
        undo.push(action(3));
        do_undo(&mut undo, &mut redo);
        undo.capture_save_mark();
        undo.commit_pending_save();
        assert!(!undo.is_dirty());
        do_undo(&mut undo, &mut redo);
        assert!(undo.is_dirty());
        do_redo(&mut redo, &mut undo);
        assert!(!undo.is_dirty());
        do_redo(&mut redo, &mut undo);
        assert!(undo.is_dirty());
    }

    #[test]
    fn merging_into_the_top_entry_after_save_is_dirty() {
        let mut undo = UndoStack::default();
        undo.push(action(1));
        undo.capture_save_mark();
        undo.commit_pending_save();
        assert!(!undo.is_dirty());
        undo.merge_top(action(9));
        assert_eq!(undo.len(), 1);
        assert!(undo.is_dirty());
    }

    #[test]
    fn trimmed_and_truncated_history_keep_the_marker() {
        let mut undo = UndoStack::default();
        let mut redo = UndoStack::default();
        undo.push(action(1));
        undo.push(action(2));
        undo.push(action(3));
        do_undo(&mut undo, &mut redo);
        undo.capture_save_mark();
        undo.commit_pending_save();
        assert!(!undo.is_dirty());

        // Trimming the oldest entries keeps the saved state reachable.
        undo.trim_oldest(1);
        assert_eq!(undo.len(), 1);
        assert!(!undo.is_dirty());
        do_undo(&mut undo, &mut redo);
        assert!(undo.is_dirty());
        do_redo(&mut redo, &mut undo);
        assert!(!undo.is_dirty());
        do_undo(&mut undo, &mut redo);
        do_undo(&mut undo, &mut redo);
        assert!(undo.is_dirty());

        // Truncating away entries past the saved point stays dirty.
        let mut undo = UndoStack::default();
        undo.push(action(1));
        undo.capture_save_mark();
        undo.commit_pending_save();
        undo.push(action(2));
        undo.truncate(1);
        assert!(!undo.is_dirty());
        undo.truncate(0);
        assert!(undo.is_dirty());
    }

    #[test]
    fn clear_starts_a_new_clean_baseline() {
        let mut undo = UndoStack::default();
        let mut redo = UndoStack::default();
        undo.push(action(1));
        undo.capture_save_mark();
        undo.commit_pending_save();
        undo.push(action(2));
        assert!(undo.is_dirty());
        undo.clear();
        redo.clear();
        assert!(undo.is_empty());
        assert!(redo.is_empty());
        assert!(!undo.is_dirty());
        undo.push(action(3));
        assert!(undo.is_dirty());
    }
}
