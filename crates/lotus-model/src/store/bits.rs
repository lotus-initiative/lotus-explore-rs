// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Word-packed bitset over interned dictionary identifiers.

use super::{NO_VALUE, slot_to_id};

/// Word-packed bitset over dictionary IDs.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Bitmask {
    words: Vec<u64>,
}

impl Bitmask {
    /// Creates an empty bitmask with capacity for `len` IDs.
    #[must_use]
    pub fn with_len(len: usize) -> Self {
        Self {
            words: vec![0; len.div_ceil(64)],
        }
    }

    pub(super) fn ensure_len(&mut self, len: usize) {
        let needed = len.div_ceil(64);
        if needed > self.words.len() {
            self.words.resize(needed, 0);
        }
    }

    /// Sets the bit for `id`, ignoring `NO_VALUE` and out-of-range IDs.
    pub fn insert(&mut self, id: u32) {
        if id != NO_VALUE
            && let Some(word) = self.words.get_mut((id / 64) as usize)
        {
            *word |= 1_u64 << (id % 64);
        }
    }

    /// Returns `true` if `id` is set in this mask; `NO_VALUE` always returns `false`.
    #[must_use]
    pub fn contains(&self, id: u32) -> bool {
        id != NO_VALUE
            && self
                .words
                .get((id / 64) as usize)
                .is_some_and(|word| (word & (1_u64 << (id % 64))) != 0)
    }

    /// Number of set bits in the mask.
    #[must_use]
    pub fn len(&self) -> usize {
        self.words
            .iter()
            .map(|word| word.count_ones() as usize)
            .sum()
    }

    /// True if no bit is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&word| word == 0)
    }
}

pub(super) fn build_bitmask(len: usize, mut keep: impl FnMut(usize, u32) -> bool) -> Bitmask {
    let mut mask = Bitmask::with_len(len);
    for slot in 0..len {
        let id = slot_to_id(slot);
        if keep(slot, id) {
            mask.insert(id);
        }
    }
    mask
}
