// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Slot-indexed interned sparse string column storage.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use rustc_hash::FxHasher;

use super::{NO_VALUE, trim_opt};

const EMPTY_ID: u32 = u32::MAX;
const INITIAL_BUCKETS: usize = 16;

#[derive(Debug, Clone, Copy)]
struct Bucket {
    hash: u32,
    id: u32,
}

const EMPTY_BUCKET: Bucket = Bucket {
    hash: 0,
    id: EMPTY_ID,
};

fn hash_u32(text: &str) -> u32 {
    let mut hasher = FxHasher::default();
    text.as_bytes().hash(&mut hasher);
    let [b0, b1, b2, b3, b4, b5, b6, b7] = hasher.finish().to_le_bytes();
    u32::from_le_bytes([b0, b1, b2, b3]) ^ u32::from_le_bytes([b4, b5, b6, b7])
}

fn arena_slice<'a>(arena: &'a str, ends: &[u32], id: usize) -> Option<&'a str> {
    let end = *ends.get(id)? as usize;
    let start = if id == 0 {
        0
    } else {
        *ends.get(id - 1)? as usize
    };
    arena.get(start..end)
}

/// Open-addressed linear-probing index mapping string bytes in a contiguous arena to value IDs.
#[derive(Debug, Default, Clone)]
pub(super) struct StringIndex {
    buckets: Vec<Bucket>,
    count: usize,
}

impl StringIndex {
    #[cfg(test)]
    pub(super) const fn len(&self) -> usize {
        self.count
    }

    #[cfg(test)]
    pub(super) const fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn clear(&mut self) {
        self.buckets = Vec::new();
        self.count = 0;
    }

    fn ensure_capacity(&mut self) {
        if self.buckets.is_empty() {
            self.buckets = vec![EMPTY_BUCKET; INITIAL_BUCKETS];
        } else if self.count.saturating_mul(2) >= self.buckets.len() {
            self.grow(self.buckets.len().saturating_mul(2));
        }
    }

    /// Single-probe lookup returning `Ok(existing_id)` on hit or `Err((slot, hash))`
    /// pointing to the empty bucket where a newly appended string should be placed.
    fn probe_or_slot(&self, arena: &str, ends: &[u32], text: &str) -> Result<u32, (usize, u32)> {
        let cap = self.buckets.len();
        let mask = cap - 1;
        let hash = hash_u32(text);
        let mut slot = (hash as usize) & mask;
        for _ in 0..cap {
            let Some(bucket) = self.buckets.get(slot).copied() else {
                return Err((slot, hash));
            };
            if bucket.id == EMPTY_ID {
                return Err((slot, hash));
            }
            if bucket.hash == hash && arena_slice(arena, ends, bucket.id as usize) == Some(text) {
                return Ok(bucket.id);
            }
            slot = (slot + 1) & mask;
        }
        Err((slot, hash))
    }

    fn set_slot(&mut self, slot: usize, hash: u32, id: u32) {
        if let Some(bucket) = self.buckets.get_mut(slot) {
            *bucket = Bucket { hash, id };
            self.count += 1;
        }
    }

    fn rebuild(&mut self, arena: &str, ends: &[u32]) {
        self.clear();
        if ends.is_empty() {
            return;
        }
        let cap = ends
            .len()
            .saturating_mul(2)
            .max(INITIAL_BUCKETS)
            .next_power_of_two();
        self.buckets = vec![EMPTY_BUCKET; cap];
        for id in 0..ends.len() {
            if let Ok(id_u32) = u32::try_from(id)
                && let Some(text) = arena_slice(arena, ends, id)
            {
                let hash = hash_u32(text);
                self.place_hashed(hash, id_u32);
            }
        }
    }

    fn grow(&mut self, new_cap: usize) {
        let cap = new_cap.max(INITIAL_BUCKETS).next_power_of_two();
        let old = std::mem::replace(&mut self.buckets, vec![EMPTY_BUCKET; cap]);
        self.count = 0;
        for entry in old {
            if entry.id != EMPTY_ID {
                self.place_hashed(entry.hash, entry.id);
            }
        }
    }

    fn place_hashed(&mut self, hash: u32, id: u32) {
        let cap = self.buckets.len();
        if cap == 0 {
            return;
        }
        let mask = cap - 1;
        let mut slot = (hash as usize) & mask;
        for _ in 0..cap {
            let Some(cell) = self.buckets.get_mut(slot) else {
                return;
            };
            if cell.id == EMPTY_ID {
                *cell = Bucket { hash, id };
                self.count += 1;
                return;
            }
            slot = (slot + 1) & mask;
        }
    }
}

/// Slot-indexed interned string column backed by a contiguous UTF-8 byte arena:
/// `set` keeps the first non-empty write per slot, `set_least` the least.
#[derive(Debug, Default, Clone)]
pub struct SparseStrings {
    arena: String,
    ends: Vec<u32>,
    pub(super) dedup: StringIndex,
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
        self.assign_slot(slot, id);
        id
    }

    /// Overwrites `slot` with `value` unconditionally.
    pub(super) fn replace(&mut self, slot: usize, value: &str) {
        let id = self.intern_inner(value);
        self.assign_slot(slot, id);
    }

    /// Sets `slot` to the least of its current value and `value`.
    ///
    /// For a property with several values (two labels, two `InChIKey`s, a DOI
    /// written twice), which one a row carries depends on the order the endpoint
    /// returned rows in, and that order is not part of any contract. Keeping the
    /// least makes the stored value the same however the rows arrive.
    ///
    /// Returns whether `value` became the stored one.
    pub fn set_least(&mut self, slot: usize, value: Option<&str>) -> bool {
        let Some(text) = trim_opt(value) else {
            return false;
        };
        if self.get(slot).is_some_and(|current| current <= text) {
            return false;
        }
        let id = self.intern_inner(text);
        self.assign_slot(slot, id);
        true
    }

    fn assign_slot(&mut self, slot: usize, id: u32) {
        if slot >= self.slot_ids.len() {
            self.slot_ids.resize(slot + 1, NO_VALUE);
        }
        if let Some(cell) = self.slot_ids.get_mut(slot) {
            *cell = id;
        }
    }

    /// Releases the build-time deduplication hash index; later writes lazily rebuild it.
    pub fn freeze(&mut self) {
        self.dedup.clear();
        self.frozen = true;
    }

    fn intern_inner(&mut self, text: &str) -> u32 {
        if std::mem::take(&mut self.frozen) {
            self.dedup.rebuild(&self.arena, &self.ends);
        }
        self.dedup.ensure_capacity();
        let (slot, hash) = match self.dedup.probe_or_slot(&self.arena, &self.ends, text) {
            Ok(existing) => return existing,
            Err(slot_and_hash) => slot_and_hash,
        };
        let Ok(id) = u32::try_from(self.ends.len()) else {
            return NO_VALUE;
        };
        if id == NO_VALUE {
            return NO_VALUE;
        }
        let Some(new_end) = self
            .arena
            .len()
            .checked_add(text.len())
            .and_then(|end| u32::try_from(end).ok())
        else {
            return NO_VALUE;
        };
        self.arena.push_str(text);
        self.ends.push(new_end);
        self.dedup.set_slot(slot, hash, id);
        id
    }

    /// Looks up a distinct interned string by value ID.
    #[must_use]
    pub fn value(&self, id: usize) -> Option<&str> {
        arena_slice(&self.arena, &self.ends, id)
    }

    /// Interns `text` directly into the value pool without assigning a slot.
    pub fn intern_text(&mut self, text: &str) -> u32 {
        self.intern_inner(text)
    }

    /// Number of distinct interned strings.
    #[must_use]
    pub const fn distinct_len(&self) -> usize {
        self.ends.len()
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

    /// Borrowed string stored at `slot`, if present.
    #[must_use]
    pub fn get(&self, slot: usize) -> Option<&str> {
        let id = *self.slot_ids.get(slot)?;
        if id == NO_VALUE {
            return None;
        }
        arena_slice(&self.arena, &self.ends, id as usize)
    }

    /// Allocates an `Arc<str>` copy of the string stored at `slot`, if present.
    #[must_use]
    pub fn get_arc(&self, slot: usize) -> Option<Arc<str>> {
        self.get(slot).map(Arc::from)
    }

    #[cfg(feature = "diagnostics")]
    pub(super) const fn byte_footprint(&self) -> usize {
        let u32_sz = std::mem::size_of::<u32>();
        let bucket_sz = std::mem::size_of::<Bucket>();
        self.arena.len()
            + self.ends.len() * u32_sz
            + self.slot_ids.len() * u32_sz
            + self.dedup.buckets.len() * bucket_sz
    }
}

#[cfg(test)]
mod tests;
