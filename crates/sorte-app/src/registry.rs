//! Registry of compiled pickers (`pickers/*`). Adding a new picker only adds an entry here.

use sorte_core::DEFAULT_PICKER;
use sorte_pickers::{Picker, PickerMeta};
use sorte_wheel::WheelPicker;

/// Registered picker constructor + cached metadata.
#[derive(Clone, Debug)]
pub struct PickerEntry {
    factory: fn() -> Box<dyn Picker>,
    meta: PickerMeta,
}

impl PickerEntry {
    fn new(factory: fn() -> Box<dyn Picker>) -> Self {
        let probe = factory();
        let meta = probe.meta().clone();
        Self { factory, meta }
    }

    /// Metadata declared by this picker.
    pub fn meta(&self) -> &PickerMeta {
        &self.meta
    }

    /// Instantiates a fresh unprepared picker instance.
    pub fn instantiate(&self) -> Box<dyn Picker> {
        (self.factory)()
    }
}

/// Ordered list of available pickers (`Ctrl+1` .. `Ctrl+9` follow this order).
#[derive(Clone, Debug)]
pub struct PickerRegistry {
    entries: Vec<PickerEntry>,
}

impl Default for PickerRegistry {
    fn default() -> Self {
        Self { entries: vec![PickerEntry::new(|| Box::new(WheelPicker::new()))] }
    }
}

impl PickerRegistry {
    /// Builds a registry from explicit picker factories (tests only).
    #[cfg(test)]
    pub(crate) fn with_pickers(factories: Vec<fn() -> Box<dyn Picker>>) -> Self {
        Self { entries: factories.into_iter().map(PickerEntry::new).collect() }
    }

    /// All registered pickers in UI display / shortcut order.
    pub fn all(&self) -> &[PickerEntry] {
        &self.entries
    }

    /// Looks up a picker by id (falling back to the default picker if unknown).
    pub fn instantiate_or_default(&self, id: &str) -> Box<dyn Picker> {
        self.find(id).or_else(|| self.find(DEFAULT_PICKER)).unwrap_or(&self.entries[0]).instantiate()
    }

    /// Looks up a picker entry by id.
    pub fn find(&self, id: &str) -> Option<&PickerEntry> {
        self.entries.iter().find(|entry| entry.meta.id == id)
    }

    /// Returns the picker entry at shortcut index `idx` (0-based for `Ctrl+1`).
    pub fn get(&self, idx: usize) -> Option<&PickerEntry> {
        self.entries.get(idx)
    }
}
