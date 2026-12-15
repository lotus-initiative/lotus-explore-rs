// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `workflow`, in their own file.

#![allow(clippy::indexing_slicing)]

use super::*;

fn row(name: &str, smiles: &str, deps: Vec<&str>, qs: Vec<&str>) -> CurationResultRow {
    CurationResultRow {
        input: CurationInputRow {
            name: name.to_string(),
            smiles: smiles.to_string(),
            taxon: None,
            doi: None,
            status: None,
        },
        canonical_smiles: None,
        isomeric_smiles: None,
        inchikey: None,
        inchi: None,
        formula: None,
        exact_mass: None,
        mass_warning: None,
        wikidata_qid: None,
        status: if deps.is_empty() {
            CurationStatus::NewCompound
        } else {
            CurationStatus::PendingDependencies
        },
        note: String::new(),
        dependency_blocks: deps.into_iter().map(str::to_string).collect(),
        quickstatements: qs.into_iter().map(str::to_string).collect(),
    }
}

#[test]
fn format_curation_error_maps_rate_limit_messages() {
    let msg = format_curation_error(Locale::En, "HTTP 429 from service");
    assert!(msg.to_ascii_lowercase().contains("rate"));
}

#[test]
fn second_pass_inputs_only_keeps_rows_with_dependencies() {
    let rows = vec![
        CurationResultRow {
            input: CurationInputRow {
                name: "A".into(),
                smiles: "CCO".into(),
                taxon: None,
                doi: None,
                status: None,
            },
            canonical_smiles: None,
            isomeric_smiles: None,
            inchikey: None,
            inchi: None,
            formula: None,
            exact_mass: None,
            mass_warning: None,
            wikidata_qid: None,
            status: CurationStatus::NewCompound,
            note: String::new(),
            dependency_blocks: vec![],
            quickstatements: vec![],
        },
        CurationResultRow {
            input: CurationInputRow {
                name: "B".into(),
                smiles: "CCN".into(),
                taxon: None,
                doi: None,
                status: None,
            },
            canonical_smiles: None,
            isomeric_smiles: None,
            inchikey: None,
            inchi: None,
            formula: None,
            exact_mass: None,
            mass_warning: None,
            wikidata_qid: None,
            status: CurationStatus::PendingDependencies,
            note: String::new(),
            dependency_blocks: vec!["DEP".into()],
            quickstatements: vec![],
        },
    ];

    let inputs = second_pass_inputs(&rows);
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].name, "B");
}

#[test]
fn apply_second_pass_updates_matching_rows_and_keeps_order() {
    let previous = vec![
        row("A", "CCO", vec!["DEP-A"], vec![]),
        row("B", "CCN", vec![], vec!["MAIN-B"]),
    ];
    let updated = vec![
        row("A", "CCO", vec![], vec!["MAIN-A"]),
        row("C", "CCC", vec![], vec!["MAIN-C"]),
    ];

    let outcome = apply_second_pass(Locale::En, &previous, updated);

    assert_eq!(outcome.result_rows.len(), 2);
    assert_eq!(outcome.result_rows[0].input.name, "A");
    assert_eq!(
        outcome.result_rows[0].dependency_blocks.len(),
        0,
        "expected no entries"
    );
    assert_eq!(outcome.result_rows[0].quickstatements, vec!["MAIN-A"]);
    assert_eq!(outcome.result_rows[1].input.name, "B");
}

#[test]
fn apply_second_pass_marks_done_when_dependencies_cleared() {
    let previous = vec![row("A", "CCO", vec!["DEP-A"], vec![])];
    let updated = vec![row("A", "CCO", vec![], vec!["MAIN-A"])];

    let outcome = apply_second_pass(Locale::En, &previous, updated);

    assert!(!outcome.awaiting_second_pass);
    assert_eq!(outcome.status_message, msg_second_pass_done(Locale::En));
    assert_eq!(
        outcome.quickstatements.dependencies.len(),
        0,
        "expected no entries"
    );
    assert_eq!(outcome.quickstatements.main.as_ref(), "MAIN-A");
}

#[test]
fn failed_rows_replace_the_done_notice() {
    let mut failed = row("A", "CCO", vec![], vec![]);
    failed.status = CurationStatus::Error;
    let message = with_failed_rows(Locale::En, &[failed], msg_done_review_copy(Locale::En));
    assert_eq!(message, msg_rows_failed(Locale::En, 1));
}

#[test]
fn failed_rows_keep_the_prerequisites_notice() {
    let mut failed = row("A", "CCO", vec![], vec![]);
    failed.status = CurationStatus::Error;
    let pending = row("B", "CCC", vec!["DEP-B"], vec![]);
    let message = with_failed_rows(
        Locale::En,
        &[failed, pending],
        msg_prerequisites_pending(Locale::En, 1),
    );
    assert_eq!(
        message,
        format!(
            "{} {}",
            msg_rows_failed(Locale::En, 1),
            msg_prerequisites_pending(Locale::En, 1)
        )
    );
}

#[test]
fn no_failed_rows_leave_the_notice_unchanged() {
    let ok = row("A", "CCO", vec![], vec!["MAIN-A"]);
    let message = with_failed_rows(Locale::En, &[ok], msg_done_review_copy(Locale::En));
    assert_eq!(message, msg_done_review_copy(Locale::En));
}

#[test]
fn second_pass_reports_rows_that_failed() {
    let previous = vec![row("A", "CCO", vec!["DEP-A"], vec![])];
    let mut updated = row("A", "CCO", vec![], vec![]);
    updated.status = CurationStatus::Error;

    let outcome = apply_second_pass(Locale::En, &previous, vec![updated]);

    assert_eq!(outcome.status_message, msg_rows_failed(Locale::En, 1));
}

#[test]
fn done_says_when_there_is_nothing_to_copy() {
    assert_eq!(
        done_message(Locale::En, &QuickStatementsBundle::default()),
        msg_done_nothing_to_copy(Locale::En)
    );
    let bundle = QuickStatementsBundle {
        dependencies: std::sync::Arc::from(""),
        main: std::sync::Arc::from("Q1|P235|\"KEY\""),
    };
    assert_eq!(
        done_message(Locale::En, &bundle),
        msg_done_review_copy(Locale::En)
    );
}

#[test]
fn a_failed_row_replaces_the_nothing_to_copy_notice_too() {
    let mut failed = row("A", "CCO", vec![], vec![]);
    failed.status = CurationStatus::Error;
    let message = with_failed_rows(Locale::En, &[failed], msg_done_nothing_to_copy(Locale::En));
    assert_eq!(message, msg_rows_failed(Locale::En, 1));
}
