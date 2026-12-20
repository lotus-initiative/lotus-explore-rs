// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Slot-indexed interned sparse string column storage.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use super::{NO_VALUE, trim_opt};

/// Slot-indexed interned string column: `set` keeps the first non-empty write
/// per slot, `set_least` the least.
#[derive(Debug, Default, Clone)]
pub struct SparseStrings {
    pool: Vec<Arc<str>>,
    pub(super) dedup: FxHashMap<Arc<str>, u32>,
    slot_ids: Vec<u32>,
    frozen: bool,
}

impl SparseStrings {
    /// Creates an empty sparse string column.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets `slot` if currently unset (first non-empty value wins) and returns its value ID.
    pub fn set(&mut self, slot: usize, value: Option<&str>) -> u32 {
        if let Some(&existing) = self.slot_ids.get(slot)
            && existing != NO_VALUE
        {
            return existing;
        }
        let id = trim_opt(value).map_or(NO_VALUE, |text| self.intern_inner(text));
        if slot >= self.slot_ids.len() {
            self.slot_ids.resize(slot + 1, NO_VALUE);
        }
        if let Some(cell) = self.slot_ids.get_mut(slot) {
            *cell = id;
        }
        id
    }

    /// Sets `slot` to the least of its current value and `value`.
    ///
    /// For a property with several values (two labels, two `InChIKey`s, a DOI
    /// written twice), which one a row carries depends on the order the endpoint
    /// returned rows in, and that order is not part of any contract. Keeping the
    /// least makes the stored value the same however the rows arrive.
    pub fn set_least(&mut self, slot: usize, value: Option<&str>) {
        let Some(text) = trim_opt(value) else {
            return;
        };
        if self.get(slot).is_some_and(|current| current <= text) {
            return;
        }
        let id = self.intern_inner(text);
        if slot >= self.slot_ids.len() {
            self.slot_ids.resize(slot + 1, NO_VALUE);
        }
        if let Some(cell) = self.slot_ids.get_mut(slot) {
            *cell = id;
        }
    }

    /// Releases the build-time deduplication hash index; later writes lazily rebuild it.
    pub fn freeze(&mut self) {
        self.dedup = FxHashMap::default();
        self.frozen = true;
    }

    fn intern_inner(&mut self, text: &str) -> u32 {
        if std::mem::take(&mut self.frozen) {
            self.dedup.reserve(self.pool.len());
            for (idx, item) in self.pool.iter().enumerate() {
                if let Ok(id) = u32::try_from(idx) {
                    self.dedup.insert(Arc::clone(item), id);
                }
            }
        }
        if let Some(&existing) = self.dedup.get(text) {
            return existing;
        }
        let Ok(id) = u32::try_from(self.pool.len()) else {
            return NO_VALUE;
        };
        if id == NO_VALUE {
            return NO_VALUE;
        }
        let shared: Arc<str> = Arc::from(text);
        self.pool.push(Arc::clone(&shared));
        self.dedup.insert(shared, id);
        id
    }

    /// Looks up a distinct interned string by value ID.
    #[must_use]
    pub fn value(&self, id: usize) -> Option<&str> {
        self.pool.get(id).map(AsRef::as_ref)
    }

    /// Interns `text` directly into the value pool without assigning a slot.
    pub fn intern_text(&mut self, text: &str) -> u32 {
        self.intern_inner(text)
    }

    /// Number of distinct interned strings.
    #[must_use]
    pub const fn distinct_len(&self) -> usize {
        self.pool.len()
    }

    /// Number of allocated slots.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.slot_ids.len()
    }

    /// True if no slots have been allocated.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.slot_ids.is_empty()
    }

    fn entry_arc(&self, slot: usize) -> Option<&Arc<str>> {
        let id = *self.slot_ids.get(slot)?;
        if id == NO_VALUE {
            return None;
        }
        self.pool.get(id as usize)
    }

    /// Borrowed string stored at `slot`, if present.
    #[must_use]
    pub fn get(&self, slot: usize) -> Option<&str> {
        self.entry_arc(slot).map(AsRef::as_ref)
    }

    /// Cloned `Arc<str>` stored at `slot`, if present.
    #[must_use]
    pub fn get_arc(&self, slot: usize) -> Option<Arc<str>> {
        self.entry_arc(slot).cloned()
    }

    #[cfg(feature = "diagnostics")]
    pub(super) fn byte_footprint(&self) -> usize {
        let ptr_bytes = std::mem::size_of::<Arc<str>>();
        self.pool.len() * ptr_bytes
            + self.pool.iter().map(|val| val.len()).sum::<usize>()
            + self.slot_ids.len() * std::mem::size_of::<u32>()
            + self.dedup.len() * (ptr_bytes + std::mem::size_of::<u32>() + 8)
    }
}

#[cfg(test)]
mod tests;
