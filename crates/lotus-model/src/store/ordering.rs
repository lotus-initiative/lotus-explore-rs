// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Counting-sort row index orderings over columnar dictionary columns.

use std::cmp::Ordering as CmpOrdering;
use std::sync::Arc;

use super::slot_to_id;
use super::table::ColumnarResultSet;

impl ColumnarResultSet {
    /// Row indices sorted ascending by compound label (`None` first, ties by row index).
    #[must_use]
    pub fn sort_by_name(&self) -> Arc<[u32]> {
        rank_counting_sort(
            &self.compound_ids,
            self.compounds.len(),
            |slot| self.compound_names.get(slot),
            Ord::cmp,
        )
    }

    /// Row indices sorted ascending by compound mass (`None` first, ties by row index).
    #[must_use]
    pub fn sort_by_mass(&self) -> Arc<[u32]> {
        rank_counting_sort(
            &self.compound_ids,
            self.compounds.len(),
            |slot| self.compound_mass(slot_to_id(slot)),
            f64::total_cmp,
        )
    }

    /// Row indices sorted ascending by molecular formula (`None` first, ties by row index).
    ///
    /// Formulas compare element by element in Hill order (`C6H12O6` before
    /// `C10H16`); text that does not parse as a formula sorts after them.
    #[must_use]
    pub fn sort_by_formula(&self) -> Arc<[u32]> {
        rank_counting_sort(
            &self.compound_ids,
            self.compounds.len(),
            |slot| {
                self.compound_formulas
                    .get(slot)
                    .map(|text| crate::parse_formula(text).ok_or(text))
            },
            Ord::cmp,
        )
    }

    /// Row indices sorted ascending by taxon scientific name (`None` first, ties by row index).
    #[must_use]
    pub fn sort_by_taxon_name(&self) -> Arc<[u32]> {
        rank_counting_sort(
            &self.taxon_ids,
            self.taxa.len(),
            |slot| self.taxon_names.get(slot),
            Ord::cmp,
        )
    }

    /// Row indices sorted ascending by publication year (`None` first, ties by row index).
    #[must_use]
    pub fn sort_by_pub_year(&self) -> Arc<[u32]> {
        rank_counting_sort(
            &self.reference_ids,
            self.references.len(),
            |slot| self.reference_year(slot_to_id(slot)),
            Ord::cmp,
        )
    }

    /// Row indices sorted ascending by reference title (`None` first, ties by row index).
    #[must_use]
    pub fn sort_by_ref_title(&self) -> Arc<[u32]> {
        rank_counting_sort(
            &self.reference_ids,
            self.references.len(),
            |slot| self.reference_titles.get(slot),
            Ord::cmp,
        )
    }
}

fn rank_counting_sort<K>(
    row_ids: &[u32],
    dict_len: usize,
    slot_key: impl Fn(usize) -> Option<K>,
    cmp: impl Fn(&K, &K) -> CmpOrdering,
) -> Arc<[u32]> {
    let mut keyed: Vec<(usize, K)> = (0..dict_len)
        .filter_map(|slot| slot_key(slot).map(|key| (slot, key)))
        .collect();
    keyed.sort_unstable_by(|left, right| cmp(&left.1, &right.1));

    // Rank 0 holds absent / NO_VALUE entries; equal keys share one rank to preserve row order.
    let mut slot_ranks = vec![0usize; dict_len];
    let mut num_buckets = 1usize;
    for group in keyed.chunk_by(|left, right| cmp(&left.1, &right.1).is_eq()) {
        for &(slot, _) in group {
            if let Some(cell) = slot_ranks.get_mut(slot) {
                *cell = num_buckets;
            }
        }
        num_buckets = num_buckets.saturating_add(1);
    }

    let mut bucket_pos = vec![0usize; num_buckets];
    for &id in row_ids {
        let rank = slot_ranks.get(id as usize).copied().unwrap_or(0);
        if let Some(count) = bucket_pos.get_mut(rank) {
            *count = count.saturating_add(1);
        }
    }
    let mut running = 0usize;
    for slot in &mut bucket_pos {
        let start = running;
        running = running.saturating_add(*slot);
        *slot = start;
    }

    let mut sorted = vec![0u32; row_ids.len()];
    for (row, &id) in row_ids.iter().enumerate() {
        let rank = slot_ranks.get(id as usize).copied().unwrap_or(0);
        if let Some(cursor) = bucket_pos.get_mut(rank) {
            if let Some(out) = sorted.get_mut(*cursor) {
                *out = slot_to_id(row);
            }
            *cursor = cursor.saturating_add(1);
        }
    }
    Arc::from(sorted.into_boxed_slice())
}
