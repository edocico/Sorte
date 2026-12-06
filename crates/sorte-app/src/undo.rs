//! Bounded undo and redo stacks for a single active list.

use std::collections::VecDeque;

use sorte_core::Edit;

/// Maximum number of undo steps kept per list.
pub const UNDO_LIMIT: usize = 100;

/// Undo and redo stacks for the active list, bounded at `limit` undo steps.
#[derive(Debug)]
pub struct UndoHistory {
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    limit: usize,
}

impl Default for UndoHistory {
    fn default() -> Self {
        Self::with_limit(UNDO_LIMIT)
    }
}

impl UndoHistory {
    /// Creates an empty history that keeps at most `limit.max(1)` undo steps.
    pub fn with_limit(limit: usize) -> Self {
        Self { undo: VecDeque::new(), redo: Vec::new(), limit: limit.max(1) }
    }

    /// Records the inverse of a new edit or result action, clearing redo and dropping the oldest step past `limit`.
    pub fn record(&mut self, inverse: Edit) {
        self.redo.clear();
        self.push_undo(inverse);
    }

    /// Pops the newest undo step, if any.
    pub fn take_undo(&mut self) -> Option<Edit> {
        self.undo.pop_back()
    }

    /// Pushes an inverse produced by `undo` onto the redo stack.
    pub fn push_redo(&mut self, edit: Edit) {
        self.redo.push(edit);
    }

    /// Pops the newest redo step, if any.
    pub fn take_redo(&mut self) -> Option<Edit> {
        self.redo.pop()
    }

    /// Pushes an inverse produced by `redo` onto the undo stack, preserving redo and dropping the oldest step past `limit`.
    pub fn push_undo(&mut self, edit: Edit) {
        self.undo.push_back(edit);
        while self.undo.len() > self.limit {
            self.undo.pop_front();
        }
    }

    /// Returns `true` when at least one undo step is available.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Returns `true` when at least one redo step is available.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Drops both stacks, e.g. when switching lists.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_past_the_limit_drops_the_oldest_step() {
        let mut hist = UndoHistory::with_limit(3);
        for title in ["a", "b", "c", "d"] {
            hist.record(Edit::SetTitle(title.to_owned()));
        }
        assert_eq!(hist.take_undo(), Some(Edit::SetTitle("d".to_owned())));
        assert_eq!(hist.take_undo(), Some(Edit::SetTitle("c".to_owned())));
        assert_eq!(hist.take_undo(), Some(Edit::SetTitle("b".to_owned())));
        assert_eq!(hist.take_undo(), None);
    }

    #[test]
    fn recording_clears_redo_but_push_undo_keeps_it() {
        let mut hist = UndoHistory::with_limit(3);
        hist.record(Edit::SetTitle("a".to_owned()));
        let popped = hist.take_undo().expect("undo step");
        hist.push_redo(popped);
        assert!(hist.can_redo());

        hist.push_undo(Edit::SetTitle("x".to_owned()));
        assert!(hist.can_redo(), "push_undo on redo keeps remaining redo steps");

        hist.record(Edit::SetTitle("y".to_owned()));
        assert!(!hist.can_redo(), "new edit clears redo stack");
    }
}
