// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `taxon`, in their own file.

use lotus_model::TaxonNameSource;

use super::*;

fn cand(qid: &str, name: &str, source: TaxonNameSource) -> TaxonMatch {
    TaxonMatch {
        qid: qid.to_owned(),
        name: name.to_owned(),
        source,
    }
}

#[test]
fn a_duplicate_qid_is_replaced_by_the_row_whose_name_matches() {
    let deduped = deduplicate_candidates(
        vec![
            cand("Q1", "Rosa gallica", TaxonNameSource::Scientific),
            cand("Q2", "Rosa", TaxonNameSource::Scientific),
            cand("Q1", "rosa", TaxonNameSource::Common),
        ],
        "Rosa",
    );
    assert_eq!(
        deduped,
        vec![
            cand("Q1", "rosa", TaxonNameSource::Common),
            cand("Q2", "Rosa", TaxonNameSource::Scientific),
        ]
    );
}

#[test]
fn a_matching_row_is_kept_over_a_later_duplicate() {
    let deduped = deduplicate_candidates(
        vec![
            cand("Q1", "Rosa", TaxonNameSource::Scientific),
            cand("Q1", "ROSA", TaxonNameSource::Common),
            cand("Q1", "Rosa gallica", TaxonNameSource::Common),
        ],
        "rosa",
    );
    assert_eq!(
        deduped,
        vec![cand("Q1", "Rosa", TaxonNameSource::Scientific)]
    );
}

#[test]
fn of_two_rows_that_do_not_match_the_first_is_kept() {
    let deduped = deduplicate_candidates(
        vec![
            cand("Q1", "Rosa gallica", TaxonNameSource::Scientific),
            cand("Q1", "French rose", TaxonNameSource::Common),
        ],
        "Rosa",
    );
    assert_eq!(
        deduped,
        vec![cand("Q1", "Rosa gallica", TaxonNameSource::Scientific)]
    );
}
