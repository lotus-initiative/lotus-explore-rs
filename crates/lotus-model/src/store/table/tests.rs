// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `ColumnarResultSet` sparse freezing and diagnostics accounting.

use super::*;
use crate::testing::full_row;

#[test]
fn freeze_sparse_columns_clears_dedup_maps_on_all_sparse_columns() {
    let mut set = ColumnarResultSet::from_entries(&[full_row()]);
    // Calling freeze_sparse_columns explicitly must leave every sparse column frozen & empty-indexed.
    set.compound_names.intern_text("rebuilt");
    assert!(!set.compound_names.dedup.is_empty());

    set.freeze_sparse_columns();
    assert!(set.compound_names.dedup.is_empty());
    assert!(set.compound_inchikeys.dedup.is_empty());
    assert!(set.compound_smiles.dedup.is_empty());
    assert!(set.compound_formulas.dedup.is_empty());
    assert!(set.taxon_names.dedup.is_empty());
    assert!(set.reference_titles.dedup.is_empty());
    assert!(set.reference_dois.dedup.is_empty());
    assert!(set.statement_fallbacks.dedup.is_empty());
    assert!(set.reference_node_hashes.dedup.is_empty());
}

#[cfg(feature = "diagnostics")]
#[test]
fn dictionary_costs_uses_exact_qid_bytes_formula() {
    let set = ColumnarResultSet::from_entries(&[full_row()]);
    let costs = set.dictionary_costs();
    let expected_qid_bytes = std::mem::size_of::<u32>() * 2 + 8;
    assert_eq!(
        costs.first().copied(),
        Some(("compound qids", 1, expected_qid_bytes))
    );
}
