//! Structured non-fatal notices shown over the stage.
//!
//! Rust tracks only typed warning data and stable ids; Slint formats and localizes every message.

use std::mem;

/// A non-fatal condition surfaced in the notice stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// One or more list files could not be opened at startup and were left untouched.
    ListsSkipped { count: usize },
}

impl Warning {
    fn same_subject(&self, other: &Self) -> bool {
        mem::discriminant(self) == mem::discriminant(other)
    }
}

/// An active notice identified by a session-unique non-zero `id` (`0` is reserved).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// Stable identifier within the session (`>= 1`).
    pub id: u32,
    /// Structured warning payload.
    pub warning: Warning,
}

/// Active dismissible notices keyed by warning subject.
#[derive(Debug, Default)]
pub struct Notices {
    items: Vec<Notice>,
    next_id: u32,
}

impl Notices {
    /// Pushes `warning`, replacing any existing notice about the same subject in place and keeping its id.
    pub fn push(&mut self, warning: Warning) -> u32 {
        if let Some(existing) = self.items.iter_mut().find(|n| n.warning.same_subject(&warning)) {
            existing.warning = warning;
            return existing.id;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.items.push(Notice { id, warning });
        id
    }

    /// Removes the notice with `id`, returning whether one existed.
    pub fn dismiss(&mut self, id: u32) -> bool {
        let Some(pos) = self.items.iter().position(|n| n.id == id) else {
            return false;
        };
        self.items.remove(pos);
        true
    }

    /// Returns all active notices in display order.
    pub fn as_slice(&self) -> &[Notice] {
        &self.items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushing_the_same_subject_replaces_and_dismiss_removes() {
        let mut notices = Notices::default();
        let id = notices.push(Warning::ListsSkipped { count: 1 });
        assert_eq!(id, 1);

        let replaced_id = notices.push(Warning::ListsSkipped { count: 3 });
        assert_eq!(replaced_id, id);
        assert_eq!(notices.as_slice(), &[Notice { id: 1, warning: Warning::ListsSkipped { count: 3 } }]);

        assert!(notices.dismiss(id));
        assert!(notices.as_slice().is_empty());
        assert!(!notices.dismiss(id));
    }
}
