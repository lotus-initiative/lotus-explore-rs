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

#[test]
fn fill_compound_prefers_isomeric_smiles_order_independently() {
    let build = |rows: &[(&str, bool)]| {
        let mut builder = ColumnarBuilder::new();
        for &(smiles, smiles_isomeric) in rows {
            builder.push(RawRow {
                compound_qid: "Q10",
                smiles: Some(smiles),
                smiles_isomeric,
                ..RawRow::default()
            });
        }
        builder.build()
    };

    for rows in [
        [("CCO", false), ("CCO", true)],
        [("CCO", true), ("CCO", false)],
    ] {
        let set = build(&rows);
        assert_eq!(set.smiles(0), Some("CCO"), "rows={rows:?}");
        assert!(
            set.smiles_is_isomeric(0),
            "equal SMILES must keep isomeric=true in order {rows:?}"
        );
    }

    for rows in [
        [("CC(O)C(=O)O", false), ("C[C@H](O)C(=O)O", true)],
        [("C[C@H](O)C(=O)O", true), ("CC(O)C(=O)O", false)],
    ] {
        let set = build(&rows);
        assert_eq!(
            set.smiles(0),
            Some("C[C@H](O)C(=O)O"),
            "isomeric P2017 must outrank canonical P233 in order {rows:?}"
        );
        assert!(
            set.smiles_is_isomeric(0),
            "isomeric flag must stay true in order {rows:?}"
        );
    }

    for rows in [
        [("C[C@@H](O)F", true), ("C[C@H](O)F", true)],
        [("C[C@H](O)F", true), ("C[C@@H](O)F", true)],
    ] {
        let set = build(&rows);
        assert_eq!(
            set.smiles(0),
            Some("C[C@@H](O)F"),
            "equal priority picks least string in order {rows:?}"
        );
        assert!(
            set.smiles_is_isomeric(0),
            "both isomeric keeps true in order {rows:?}"
        );
    }

    for rows in [
        [("CCC", false), ("CC", false)],
        [("CC", false), ("CCC", false)],
    ] {
        let set = build(&rows);
        assert_eq!(
            set.smiles(0),
            Some("CC"),
            "two canonical SMILES pick least string in order {rows:?}"
        );
        assert!(
            !set.smiles_is_isomeric(0),
            "two canonical SMILES stay false in order {rows:?}"
        );
    }
}

#[test]
fn has_untaxonomised_compounds_tracks_missing_taxon_rows() {
    let mut builder = ColumnarBuilder::new();
    builder.push(RawRow {
        compound_qid: "Q10",
        taxon_qid: "Q20",
        ..RawRow::default()
    });
    assert!(!builder.has_untaxonomised_compounds());

    builder.push(RawRow {
        compound_qid: "Q11",
        ..RawRow::default()
    });
    assert!(builder.has_untaxonomised_compounds());
}
