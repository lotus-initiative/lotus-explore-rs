// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Shared row fixtures for crate tests.

use std::sync::Arc;

use crate::CompoundEntry;

/// Fixture `CompoundEntry` with every optional column populated.
#[must_use]
pub fn full_row() -> CompoundEntry {
    CompoundEntry {
        compound_qid: Arc::from("Q3613679"),
        name: Arc::from("quercetin"),
        inchikey: Some(Arc::from("ABCDEF-GHIJKL-M")),
        smiles: Some(Arc::from("O=c1cc(-c2ccccc2)oc2cc(O)cc(O)c12")),
        smiles_isomeric: false,
        mass: Some(302.24),
        formula: Some(Arc::from("C15H10O7")),
        taxon_qid: Arc::from("Q128267"),
        taxon_name: Arc::from("Rosa"),
        reference_qid: Arc::from("Q100000001"),
        reference_node: Arc::from(
            "6eff7d028afee42232e3963a2c0f9d3b7e5a41c8d2f60b9e3a7d5c1f8b2e6049a",
        ),
        ref_title: Some(Arc::from("Flavonoid isolation, 1971")),
        ref_doi: Some(Arc::from("10.1000/a, b")),
        pub_year: Some(1971),
        statement: Some(Arc::from("Q200000002")),
    }
}

/// Fixture `CompoundEntry` with only `compound_qid` populated and all optional fields absent.
#[must_use]
pub fn empty_row() -> CompoundEntry {
    CompoundEntry {
        compound_qid: Arc::from("Q42"),
        ..CompoundEntry::default()
    }
}
