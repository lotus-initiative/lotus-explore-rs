// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![allow(clippy::expect_used, clippy::indexing_slicing)]

use lotus_search::testing::Scripted;

use super::*;
use crate::{ConvertedStructure, to_result_row};

const FOUND: &str = r#"{"batchcomplete":true,"query":{"search":[{"ns":0,"title":"Q42001"}]}}"#;
const TWO_FOUND: &str =
    r#"{"query":{"search":[{"ns":0,"title":"Q42001"},{"ns":0,"title":"Q42002"}]}}"#;
const NONE_FOUND: &str =
    r#"{"batchcomplete":true,"query":{"searchinfo":{"totalhits":0},"search":[]}}"#;
const RATE_LIMITED: &str =
    r#"{"error":{"code":"ratelimited","info":"You are making too many requests to the API."}}"#;

fn converted() -> ConvertedStructure {
    ConvertedStructure {
        inchikey: Some("BSYNRYMUTXBXSQ-UHFFFAOYSA-N".into()),
        canonical_smiles: Some("CC(=O)OC1=CC=CC=C1C(=O)O".into()),
        ..ConvertedStructure::default()
    }
}

fn row() -> CurationInputRow {
    CurationInputRow {
        name: "Aspirin".into(),
        smiles: "CC(=O)OC1=CC=CC=C1C(=O)O".into(),
        taxon: Some("Salix alba".into()),
        doi: Some("https://doi.org/10.1/ab".into()),
        status: None,
    }
}

#[test]
fn the_search_asks_for_the_statement_and_quotes_a_value_with_spaces() {
    let key = statement_search_url("P235", "BSYNRYMUTXBXSQ-UHFFFAOYSA-N");
    assert!(key.starts_with(WIKIDATA_ACTION_API), "{key}");
    assert!(
        key.contains("srsearch=haswbstatement%3AP235%3DBSYNRYMUTXBXSQ-UHFFFAOYSA-N&"),
        "{key}"
    );
    let name = statement_search_url("P225", "Salix alba");
    assert!(
        name.contains("srsearch=haswbstatement%3A%22P225%3DSalix%20alba%22&"),
        "{name}"
    );
    let piped = statement_search_url("P225", "A|B");
    assert!(
        piped.contains("srsearch=haswbstatement%3A%22P225%3DA%7CB%22&"),
        "{piped}"
    );
}

#[test]
fn an_api_error_is_not_read_as_no_items() {
    assert_eq!(items_in_search_answer(NONE_FOUND), Ok(Vec::new()));
    assert_eq!(
        items_in_search_answer(FOUND),
        Ok(vec!["Q42001".to_string()])
    );
    assert!(items_in_search_answer(RATE_LIMITED).is_err());
    assert!(items_in_search_answer("<html>").is_err());
}

#[tokio::test]
async fn a_compound_created_since_the_index_was_built_is_not_created_again() {
    // The index found nothing; live Wikidata has the InChIKey, the taxon and
    // the DOI, in that order.
    let http = Scripted::new(vec![(200, FOUND), (200, FOUND), (200, FOUND)]);
    let mut lookup = WikidataLookup::default();
    let check = check_live(&http, &row(), &converted(), &mut lookup).await;

    assert_eq!(check.unindexed_compound.as_deref(), Some("Q42001"));
    assert_eq!(
        check.notes,
        Vec::<String>::new(),
        "one item each: nothing to review"
    );
    assert_eq!(lookup.taxon_qid.as_deref(), Some("Q42001"));
    assert_eq!(lookup.reference_qid.as_deref(), Some("Q42001"));

    let mut result = to_result_row(&row(), &converted(), &lookup);
    assert!(result.quickstatements.iter().any(|s| s.contains("CREATE")));
    check.apply(&mut result);
    assert_eq!(result.status, CurationStatus::PendingDependencies);
    assert_eq!(result.wikidata_qid.as_deref(), Some("Q42001"));
    assert!(
        result.quickstatements.is_empty(),
        "{:?}",
        result.quickstatements
    );
    assert_eq!(result.dependency_blocks, Vec::<String>::new());
    assert!(
        result.note.contains("not in the query index"),
        "{}",
        result.note
    );
}

#[tokio::test]
async fn a_taxon_and_reference_found_live_are_linked_not_created() {
    let http = Scripted::new(vec![(200, NONE_FOUND), (200, FOUND), (200, FOUND)]);
    let mut lookup = WikidataLookup::default();
    let check = check_live(&http, &row(), &converted(), &mut lookup).await;
    assert_eq!(check.unindexed_compound, None);

    let mut result = to_result_row(&row(), &converted(), &lookup);
    check.apply(&mut result);
    assert_eq!(result.status, CurationStatus::NewCompound);
    assert!(
        result.dependency_blocks.is_empty(),
        "{:?}",
        result.dependency_blocks
    );
    let all = result.quickstatements.join("\n");
    assert!(all.contains("P703|Q42001|S248|Q42001"), "{all}");
}

#[tokio::test]
async fn a_check_that_could_not_run_keeps_the_create_and_says_so() {
    let http = Scripted::new(vec![
        (429, RATE_LIMITED),
        (200, RATE_LIMITED),
        (200, NONE_FOUND),
    ]);
    let mut lookup = WikidataLookup::default();
    let check = check_live(&http, &row(), &converted(), &mut lookup).await;
    let mut result = to_result_row(&row(), &converted(), &lookup);
    let before = result.status.clone();
    check.apply(&mut result);

    assert_eq!(result.status, before, "an unknown answer changes nothing");
    assert!(result.quickstatements.iter().any(|s| s.contains("CREATE")));
    assert_eq!(check.notes.len(), 2, "{:?}", check.notes);
    assert!(result.note.contains("HTTP 429"), "{}", result.note);
    assert!(result.note.contains("ratelimited"), "{}", result.note);
}

#[tokio::test]
async fn several_live_items_are_reported_for_review() {
    let http = Scripted::new(vec![(200, TWO_FOUND), (200, NONE_FOUND), (200, NONE_FOUND)]);
    let mut lookup = WikidataLookup::default();
    let check = check_live(&http, &row(), &converted(), &mut lookup).await;
    assert_eq!(check.unindexed_compound.as_deref(), Some("Q42001"));
    assert!(
        check.notes[0].contains("Q42001, Q42002"),
        "{:?}",
        check.notes
    );
}

#[tokio::test]
async fn nothing_is_asked_when_the_index_already_found_everything() {
    let http = Scripted::new(vec![]);
    let mut lookup = WikidataLookup {
        compound: Some(crate::WikidataCompound {
            qid: "Q1".into(),
            ..crate::WikidataCompound::default()
        }),
        taxon_qid: Some("Q2".into()),
        reference_qid: Some("Q3".into()),
        has_occurrence: Some(true),
    };
    let check = check_live(&http, &row(), &converted(), &mut lookup).await;
    assert_eq!(check, LiveCheck::default());
}

#[tokio::test]
async fn no_hits_is_an_answer_that_nothing_is_there() {
    let http = Scripted::new(vec![(200, NONE_FOUND)]);
    assert_eq!(
        live_items(&http, "P235", "BSYNRYMUTXBXSQ-UHFFFAOYSA-N").await,
        LiveAnswer::Absent
    );
}

#[test]
fn a_live_note_is_appended_after_any_note_already_there() {
    let check = LiveCheck {
        unindexed_compound: None,
        notes: vec!["live Wikidata could not be checked".into()],
    };
    let mut result = to_result_row(&row(), &converted(), &WikidataLookup::default());

    result.note = String::new();
    check.apply(&mut result);
    assert_eq!(result.note, "live Wikidata could not be checked");

    result.note = "earlier".into();
    check.apply(&mut result);
    assert_eq!(result.note, "earlier; live Wikidata could not be checked");
}

#[tokio::test]
async fn live_resolved_taxon_or_reference_emits_occurrence_for_indexed_compound() {
    // Existing compound + unindexed taxon found live -> has_occurrence must be Some(false).
    let http_taxon = Scripted::new(vec![(200, FOUND), (200, FOUND)]);
    let mut lookup_taxon = WikidataLookup {
        compound: Some(crate::WikidataCompound {
            qid: "Q18216".into(),
            canonical_smiles: Some("CC(=O)OC1=CC=CC=C1C(=O)O".into()),
            inchi: Some(
                "InChI=1S/C9H8O4/c1-6(10)13-8-5-3-2-4-7(8)9(11)12/h2-5H,1H3,(H,11,12)".into(),
            ),
            formula: Some("C₉H₈O₄".into()),
            ..crate::WikidataCompound::default()
        }),
        taxon_qid: None,
        reference_qid: None,
        has_occurrence: None,
    };
    let check_taxon = check_live(&http_taxon, &row(), &converted(), &mut lookup_taxon).await;
    assert_eq!(lookup_taxon.taxon_qid.as_deref(), Some("Q42001"));
    assert_eq!(lookup_taxon.reference_qid.as_deref(), Some("Q42001"));
    assert_eq!(lookup_taxon.has_occurrence, Some(false));
    let mut result_taxon = to_result_row(&row(), &converted(), &lookup_taxon);
    check_taxon.apply(&mut result_taxon);
    assert_eq!(result_taxon.status, CurationStatus::ExistingNeedsUpdates);
    assert!(
        result_taxon
            .quickstatements
            .join("\n")
            .contains("Q18216|P703|Q42001|S248|Q42001"),
        "{:?}",
        result_taxon.quickstatements
    );

    // Existing compound + indexed taxon with prior occurrence under another paper + live-resolved new DOI.
    let http_ref = Scripted::new(vec![(200, FOUND)]);
    let mut lookup_ref = WikidataLookup {
        compound: Some(crate::WikidataCompound {
            qid: "Q18216".into(),
            canonical_smiles: Some("CC(=O)OC1=CC=CC=C1C(=O)O".into()),
            inchi: Some(
                "InChI=1S/C9H8O4/c1-6(10)13-8-5-3-2-4-7(8)9(11)12/h2-5H,1H3,(H,11,12)".into(),
            ),
            formula: Some("C₉H₈O₄".into()),
            ..crate::WikidataCompound::default()
        }),
        taxon_qid: Some("Q158572".into()),
        reference_qid: None,
        has_occurrence: Some(true),
    };
    let check_ref = check_live(&http_ref, &row(), &converted(), &mut lookup_ref).await;
    assert_eq!(lookup_ref.reference_qid.as_deref(), Some("Q42001"));
    assert_eq!(lookup_ref.has_occurrence, Some(false));
    let mut result_ref = to_result_row(&row(), &converted(), &lookup_ref);
    check_ref.apply(&mut result_ref);
    assert_eq!(result_ref.status, CurationStatus::ExistingNeedsUpdates);
    assert!(
        result_ref
            .quickstatements
            .join("\n")
            .contains("Q18216|P703|Q158572|S248|Q42001"),
        "{:?}",
        result_ref.quickstatements
    );
}

#[tokio::test]
async fn live_check_preserves_existing_occurrence_and_missing_taxon_state() {
    // Nothing resolved live: existing occurrence must stay Some(true).
    let http_none = Scripted::new(vec![]);
    let mut already_indexed = WikidataLookup {
        compound: Some(crate::WikidataCompound {
            qid: "Q18216".into(),
            ..crate::WikidataCompound::default()
        }),
        taxon_qid: Some("Q158572".into()),
        reference_qid: Some("Q999".into()),
        has_occurrence: Some(true),
    };
    let _ = check_live(&http_none, &row(), &converted(), &mut already_indexed).await;
    assert_eq!(already_indexed.has_occurrence, Some(true));

    // Reference resolved live without a taxon: has_occurrence must stay None.
    let http_ref_only = Scripted::new(vec![(200, FOUND)]);
    let mut no_taxon_row = row();
    no_taxon_row.taxon = None;
    let mut no_taxon_lookup = WikidataLookup {
        compound: Some(crate::WikidataCompound {
            qid: "Q18216".into(),
            ..crate::WikidataCompound::default()
        }),
        taxon_qid: None,
        reference_qid: None,
        has_occurrence: None,
    };
    let _ = check_live(
        &http_ref_only,
        &no_taxon_row,
        &converted(),
        &mut no_taxon_lookup,
    )
    .await;
    assert_eq!(no_taxon_lookup.reference_qid.as_deref(), Some("Q42001"));
    assert_eq!(no_taxon_lookup.has_occurrence, None);
}
