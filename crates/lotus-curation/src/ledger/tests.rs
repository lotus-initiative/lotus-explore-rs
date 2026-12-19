// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
#![allow(clippy::expect_used)]

use super::*;
use crate::{ConvertedStructure, CurationInputRow, WikidataLookup, to_result_row};

fn new_row() -> CurationResultRow {
    let input = CurationInputRow {
        name: "Ethanol".into(),
        smiles: "CCO".into(),
        taxon: Some("Gentiana lutea".into()),
        doi: Some("10.1000/abc".into()),
        status: None,
    };
    let converted = ConvertedStructure {
        inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
        canonical_smiles: Some("CCO".into()),
        ..ConvertedStructure::default()
    };
    to_result_row(&input, &converted, &WikidataLookup::default())
}

#[test]
fn every_creation_a_row_emits_is_recognised() {
    let keys = creation_keys(&new_row());
    assert!(
        keys.contains(&"P235=LFQSCWFLJHTTHZ-UHFFFAOYSA-N".to_owned()),
        "{keys:?}"
    );
    assert!(keys.contains(&"P225=Gentiana lutea".to_owned()), "{keys:?}");
    assert!(keys.contains(&"P356=10.1000/ABC".to_owned()), "{keys:?}");
}

#[test]
fn a_second_run_holds_back_what_the_first_created() {
    let mut ledger = CreationLedger::default();
    let first = new_row();
    assert!(!ledger.hold_back(&mut first.clone()));
    ledger.record(&first, "batch-1");

    let mut second = new_row();
    assert!(ledger.hold_back(&mut second));
    assert_eq!(second.status, CurationStatus::PendingDependencies);
    assert_eq!(second.quickstatements, Vec::<String>::new());
    assert_eq!(second.dependency_blocks, Vec::<String>::new());
    assert!(second.note.contains("batch-1"), "{}", second.note);
}

#[test]
fn the_first_batch_is_kept_and_the_ledger_round_trips() {
    let mut ledger = CreationLedger::default();
    ledger.record(&new_row(), "batch-1");
    ledger.record(&new_row(), "batch-2");
    assert!(ledger.created.values().all(|batch| batch == "batch-1"));

    let read = CreationLedger::from_json(&ledger.to_json()).expect("the ledger reads back");
    assert_eq!(read, ledger);
    assert!(CreationLedger::from_json("[1, 2]").is_err());
}

#[test]
fn a_row_that_creates_nothing_is_never_held_back() {
    let mut ledger = CreationLedger::default();
    ledger.record(&new_row(), "batch-1");
    let mut row = new_row();
    row.quickstatements = vec!["Q1|P703|Q2|S248|Q3".into()];
    row.dependency_blocks.clear();
    assert_eq!(creation_keys(&row), Vec::<String>::new());
    assert!(!ledger.hold_back(&mut row));
}
