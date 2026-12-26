// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `lotus curate`, in their own file.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use super::{
    CurateArgs, CuratedReport, LogLevel, ReportFormat, convertible_smiles,
    should_warn_about_unchecked, unchecked_count,
};
use lotus_curation::{CurationInputRow, CurationResultRow, CurationStatus};

fn finding(smiles: &str) -> CurationInputRow {
    CurationInputRow {
        name: "Quercetin".into(),
        smiles: smiles.into(),
        taxon: None,
        doi: None,
        status: None,
    }
}

fn row(status: &CurationStatus) -> CurationResultRow {
    CurationResultRow {
        input: CurationInputRow {
            name: "Quercetin".into(),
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
        status: status.clone(),
        note: String::new(),
        dependency_blocks: vec![],
        quickstatements: vec![],
    }
}

fn report_with(statuses: &[CurationStatus]) -> CuratedReport {
    CuratedReport {
        rows: statuses.iter().map(row).collect(),
        statements: vec![],
        citation: "citation",
    }
}

#[test]
fn only_the_rows_that_were_not_checked_are_counted() {
    // The statuses a row can end in. Counting the wrong one makes the
    // warning a lie in either direction: silent about rows that were never
    // looked up, or claiming failures that are not.
    let report = report_with(&[
        CurationStatus::ExistingComplete,
        CurationStatus::NotChecked,
        CurationStatus::NewCompound,
        CurationStatus::NotChecked,
    ]);
    assert_eq!(unchecked_count(&report), 2);
}

#[test]
fn a_fully_checked_report_counts_zero() {
    // Which is the case the `> 0` decides: nothing to say, so nothing is
    // printed. A `>= 0` here would announce "0 row(s) were not looked up" on
    // every successful run.
    let report = report_with(&[
        CurationStatus::ExistingComplete,
        CurationStatus::ExistingNeedsUpdates,
        CurationStatus::NewCompound,
        CurationStatus::PendingDependencies,
    ]);
    assert_eq!(unchecked_count(&report), 0);
}

#[test]
fn the_warning_needs_something_to_say_and_permission_to_say_it() {
    // A clean run says nothing, however loud. A quiet run says nothing,
    // however many it skipped. Anything else says so.
    assert!(
        !should_warn_about_unchecked(0, false),
        "nothing was skipped"
    );
    assert!(
        !should_warn_about_unchecked(0, true),
        "nothing was skipped, and quiet"
    );
    assert!(!should_warn_about_unchecked(3, true), "quiet means quiet");
    assert!(
        should_warn_about_unchecked(1, false),
        "one skipped is still one"
    );
    assert!(should_warn_about_unchecked(3, false));
}

#[test]
fn an_empty_report_counts_zero() {
    let empty = CuratedReport {
        rows: vec![],
        statements: vec![],
        citation: "citation",
    };
    assert_eq!(unchecked_count(&empty), 0);
}

#[test]
fn blank_structures_are_not_sent_to_be_converted() {
    // Each of these would be a request the service cannot satisfy, answered
    // with the error that the structure was empty.
    let findings = vec![
        finding("CCO"),
        finding(""),
        finding("   "),
        finding("\t\n"),
        finding("CCC"),
    ];
    assert_eq!(convertible_smiles(&findings), ["CCO", "CCC"]);
}

#[test]
fn a_surrounding_space_is_trimmed_rather_than_sent() {
    // Padded SMILES from a spreadsheet, which is where most of them come
    // from. The service is asked about the structure, not the padding.
    assert_eq!(convertible_smiles(&[finding("  CCO  ")]), ["CCO"]);
    assert_eq!(convertible_smiles(&[finding("\tCCO\n")]), ["CCO"]);
}

#[test]
fn a_batch_with_nothing_convertible_sends_nothing() {
    // A batch of blanks from a spreadsheet is exactly the case where an
    // empty request is the right answer rather than a request that fails.
    assert_eq!(
        convertible_smiles(&[finding(""), finding(" ")]),
        Vec::<&str>::new()
    );
    assert_eq!(convertible_smiles(&[]).len(), 0, "expected no entries");
}

/// The six status keys, all six arms.
///
/// Four of these had no test. They are a wire format: the doc says the strings
/// are what "a person greps for and what a downstream script switches on", which
/// makes a renamed arm a silent break for anything reading the output, and no
/// test could tell. Both `lotus-cli` and `apps/lotus-explore-rs` read the single
/// shared table on [`lotus_curation::CurationStatus::as_key`].
#[test]
fn every_status_has_a_stable_key() {
    use lotus_curation::CurationStatus;
    for (status, expected) in [
        (CurationStatus::ExistingComplete, "existing_complete"),
        (CurationStatus::ExistingNeedsUpdates, "existing_updates"),
        (CurationStatus::NewCompound, "new_compound"),
        (CurationStatus::PendingDependencies, "pending_dependencies"),
        (CurationStatus::NotChecked, "not_checked"),
        (CurationStatus::Error, "error"),
    ] {
        assert_eq!(
            super::status_key(&status),
            expected,
            "{status:?} has the wrong key: a downstream script switching on it breaks"
        );
    }
}

/// The keys are also distinct, so a script can tell two statuses apart.
///
/// Cheap to assert and the thing a rename would actually collide with: two arms
/// agreeing would make `existing_updates` and `existing_complete`
/// indistinguishable in a report, and both are common.
#[test]
fn no_two_statuses_share_a_key() {
    use lotus_curation::CurationStatus;
    let all = [
        CurationStatus::ExistingComplete,
        CurationStatus::ExistingNeedsUpdates,
        CurationStatus::NewCompound,
        CurationStatus::PendingDependencies,
        CurationStatus::NotChecked,
        CurationStatus::Error,
    ];
    for (i, a) in all.iter().enumerate() {
        for b in all.iter().skip(i + 1) {
            assert_ne!(
                super::status_key(a),
                super::status_key(b),
                "{a:?} and {b:?} render identically, so a report cannot distinguish them"
            );
        }
    }
}

/// An input with no usable rows is a failure, not an empty report.
///
/// `parse_tabular` accepts a header it understands, so a file of nothing but the
/// header parses to zero findings. Reporting success with no output would look
/// like "checked your rows, there was nothing to say", which is a different and
/// wrong claim from "I found no rows in what you gave me".
#[tokio::test]
async fn an_input_with_no_usable_rows_fails_rather_than_reporting_nothing() {
    let dir = temp_dir("no-usable-rows");
    let input = dir.join("empty.tsv");
    std::fs::write(&input, "name\tsmiles\ttaxon\tdoi\n").expect("the fixture is writable");

    let args = CurateArgs {
        ledger: None,
        input: Some(input.display().to_string()),
        offline: true,
        quiet: true,
        format: super::ReportFormat::Table,
        output: None,
        log: super::LogLevel::Warn,
    };

    let code = super::run(&args).await.expect("run does not error");
    assert_eq!(
        format!("{code:?}"),
        format!("{:?}", std::process::ExitCode::FAILURE),
        "zero usable rows must be a failure exit"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A path that does not exist is an error naming the path.
///
/// The user needs to know *which* file: `lotus curate typo.tsv` is a typo, and
/// "No such file or directory" alone does not say so.
#[tokio::test]
async fn a_missing_input_file_names_the_path_it_could_not_read() {
    let args = CurateArgs {
        ledger: None,
        input: Some("lotus-nonexistent-input.tsv".to_string()),
        offline: true,
        quiet: true,
        format: super::ReportFormat::Table,
        output: None,
        log: super::LogLevel::Warn,
    };

    let error = super::run(&args).await.expect_err("a missing file errors");
    let rendered = error.to_string();
    assert!(
        rendered.contains("lotus-nonexistent-input.tsv"),
        "the error must name the file: {rendered:?}"
    );
}

#[test]
fn collect_report_statements_emits_all_dependencies_before_main_statements() {
    let mut first = row(&CurationStatus::PendingDependencies);
    first.dependency_blocks = vec!["DEP_1".to_string(), "DEP_SHARED".to_string()];
    first.quickstatements = vec!["MAIN_1".to_string()];

    let mut second = row(&CurationStatus::PendingDependencies);
    second.dependency_blocks = vec!["DEP_SHARED".to_string(), "DEP_2".to_string()];
    second.quickstatements = vec!["MAIN_2".to_string()];

    assert_eq!(
        super::collect_report_statements(&[first, second]),
        vec![
            "DEP_1".to_string(),
            "DEP_SHARED".to_string(),
            "DEP_2".to_string(),
            "MAIN_1".to_string(),
            "MAIN_2".to_string(),
        ]
    );
}

#[tokio::test]
async fn online_revised_row_with_missing_taxon_and_doi_emits_no_create_statements() {
    let empty_http = lotus_search::testing::Scripted::new(vec![
        (200, r#"{"results":{"bindings":[]}}"#),
        (200, r#"{"results":{"bindings":[]}}"#),
        (200, r#"{"results":{"bindings":[]}}"#),
    ]);
    let converted = lotus_curation::ConvertedStructure {
        inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
        canonical_smiles: Some("CCO".into()),
        ..lotus_curation::ConvertedStructure::default()
    };
    let input = CurationInputRow {
        name: "Hyperelodione D".into(),
        smiles: "CCO".into(),
        taxon: Some("Hypericum elodeoides".into()),
        doi: Some("10.1002/anie.202200420".into()),
        status: Some("revised".into()),
    };

    let result = super::curate_row(&empty_http, &input, &converted).await;
    assert_eq!(result.status, CurationStatus::ExistingNeedsUpdates);
    assert!(
        !result.note.contains("live Wikidata"),
        "a revised row creates nothing, so live Wikidata is not asked: {}",
        result.note
    );
    assert_eq!(result.dependency_blocks, Vec::<String>::new());
    let collected = super::collect_report_statements(&[result]);
    let joined = collected.join("\n");
    assert!(
        !joined.contains("CREATE"),
        "online revised row must not emit CREATE dependency blocks: {joined}"
    );
}

#[tokio::test]
async fn curate_row_clears_statements_when_wikidata_lookup_fails() {
    let dead_http = lotus_search::testing::Scripted::new(vec![(0, "")]);
    let converted = lotus_curation::ConvertedStructure {
        inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
        canonical_smiles: Some("CCO".into()),
        ..lotus_curation::ConvertedStructure::default()
    };
    let input = CurationInputRow {
        name: "Ethanol".into(),
        smiles: "CCO".into(),
        taxon: Some("Gentiana lutea".into()),
        doi: Some("10.1000/abc".into()),
        status: None,
    };

    let result = super::curate_row(&dead_http, &input, &converted).await;
    assert_eq!(result.status, CurationStatus::Error);
    assert!(result.note.contains("Wikidata could not be reached"));
    assert_eq!(
        result.dependency_blocks,
        Vec::<String>::new(),
        "failed lookup must not emit dependency CREATE blocks"
    );
    assert_eq!(
        result.quickstatements,
        Vec::<String>::new(),
        "failed lookup must not emit compound CREATE statements"
    );
}

#[test]
fn not_checked_row_populates_canonical_and_isomeric_smiles_and_p31() {
    let achiral = super::not_checked_row(&finding("CCO"));
    assert_eq!(achiral.canonical_smiles.as_deref(), Some("CCO"));
    assert_eq!(achiral.isomeric_smiles, None);
    assert!(achiral.quickstatements[0].contains("LAST|P31|Q113145171"));
    assert!(achiral.quickstatements[0].contains("LAST|P279|Q11173"));

    let chiral = super::not_checked_row(&finding("C[C@H](O)C"));
    assert_eq!(chiral.canonical_smiles.as_deref(), Some("CC(O)C"));
    assert_eq!(chiral.isomeric_smiles.as_deref(), Some("C[C@H](O)C"));

    let blank = super::not_checked_row(&finding("   "));
    assert_eq!(blank.canonical_smiles, None);
    assert_eq!(blank.isomeric_smiles, None);
    assert!(
        !blank.quickstatements[0].contains("CREATE"),
        "blank SMILES must not emit CREATE: {:?}",
        blank.quickstatements
    );
    assert!(
        !blank.quickstatements[0].contains("P233"),
        "blank SMILES must not emit P233: {:?}",
        blank.quickstatements
    );
}

/// `P703` (found in taxon) and `P248` (stated in) take items. Offline, the taxon
/// and the DOI are never resolved to one, so any statement for them is either
/// invalid -- a quoted string where an item belongs -- or a bare `CREATE` that
/// `QuickStatements` runs anyway, leaving an empty item in Wikidata.
#[test]
fn an_offline_row_emits_nothing_for_an_unresolved_taxon_or_reference() {
    let row = super::not_checked_row(&CurationInputRow {
        name: "Quercetin".into(),
        smiles: "CCO".into(),
        taxon: Some("Gentiana lutea".into()),
        doi: Some("10.1/x".into()),
        status: None,
    });

    assert_eq!(row.quickstatements.len(), 1, "{:?}", row.quickstatements);
    let all = row.quickstatements.join("\n");
    assert!(!all.contains("P703"), "{all}");
    assert!(!all.contains("P248"), "{all}");
    assert_eq!(all.matches("CREATE").count(), 1, "{all}");
    assert!(
        row.note.contains("taxon") && row.note.contains("reference"),
        "the note must say what was left out: {}",
        row.note
    );
}

#[test]
fn offline_revised_row_suppresses_create_statements() {
    let row = super::not_checked_row(&CurationInputRow {
        name: "Hyperelodione D".into(),
        smiles: "C[C@H](O)C".into(),
        taxon: Some("Hypericum elodeoides".into()),
        doi: Some("10.1002/anie.202200420".into()),
        status: Some("revised".into()),
    });

    assert_eq!(row.status, CurationStatus::ExistingNeedsUpdates);
    let qs = row.quickstatements.join("\n");
    assert!(
        !qs.contains("CREATE"),
        "offline revised row must not CREATE: {qs}"
    );
    assert!(!qs.contains("P703"), "{qs}");
    assert!(qs.contains("status=revised"), "{qs}");
    assert!(row.note.contains("status=revised"), "{}", row.note);
    assert_eq!(row.canonical_smiles.as_deref(), Some("CC(O)C"));
    assert_eq!(row.isomeric_smiles.as_deref(), Some("C[C@H](O)C"));

    let blank = super::not_checked_row(&CurationInputRow {
        name: "Unknown".into(),
        smiles: "   ".into(),
        taxon: None,
        doi: None,
        status: Some("revised".into()),
    });
    assert!(blank.canonical_smiles.is_none());
    assert!(blank.isomeric_smiles.is_none());
}

/// A scratch directory under the temp dir, removed by the caller.
///
/// Hand-rolled rather than a `tempfile` dev-dependency: the earlier session
/// removed `tempfile` from this crate for having no call site, and three call
/// sites now is not a reason to put a dependency and a transitive graph back.
fn temp_dir(label: &str) -> std::path::PathBuf {
    let mut dir = std::env::temp_dir();
    dir.push(format!("lotus-curate-{label}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the temp directory is creatable");
    dir
}

#[tokio::test]
async fn curate_run_writes_output_file_atomically_in_nested_dir() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let input = dir.path().join("findings.tsv");
    let output = dir.path().join("nested/statements.txt");
    std::fs::write(&input, "name\tsmiles\ttaxon\tdoi\nQuercetin\tCCO\t\t\n")
        .expect("fixture writable");

    let args = CurateArgs {
        ledger: None,
        input: Some(input.display().to_string()),
        offline: true,
        quiet: true,
        format: super::ReportFormat::Tsv,
        output: Some(output.clone()),
        log: super::LogLevel::Error,
    };

    let code = super::run(&args).await.expect("curate run succeeds");
    assert_eq!(
        format!("{code:?}"),
        format!("{:?}", std::process::ExitCode::SUCCESS)
    );
    let written = std::fs::read_to_string(&output).expect("output file readable");
    assert!(written.contains("Quercetin\tCCO"));
}

#[tokio::test]
async fn curate_run_with_err_respects_log_and_quiet_combinations() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let input = dir.path().join("findings.tsv");
    std::fs::write(&input, "name\tsmiles\ttaxon\tdoi\nQuercetin\tCCO\t\t\n")
        .expect("fixture writable");

    for (log, quiet, expect_info, expect_debug) in [
        (super::LogLevel::Info, false, true, false),
        (super::LogLevel::Info, true, false, false),
        (super::LogLevel::Debug, false, true, true),
        (super::LogLevel::Debug, true, false, false),
        (super::LogLevel::Error, false, false, false),
    ] {
        let output = dir.path().join(format!("out-{log:?}-{quiet}.txt"));
        let args = CurateArgs {
            ledger: None,
            input: Some(input.display().to_string()),
            offline: true,
            quiet,
            format: super::ReportFormat::Tsv,
            output: Some(output),
            log,
        };
        let mut err = Vec::new();
        let code = super::run_with_err(&args, &mut err)
            .await
            .expect("curate run_with_err succeeds");
        assert_eq!(
            format!("{code:?}"),
            format!("{:?}", std::process::ExitCode::SUCCESS)
        );
        let stderr = String::from_utf8(err).expect("utf8 stderr");
        assert_eq!(
            stderr.contains("[info] curating"),
            expect_info,
            "log={log:?} quiet={quiet} stderr={stderr:?}"
        );
        assert_eq!(
            stderr.contains("[debug] generated"),
            expect_debug,
            "log={log:?} quiet={quiet} stderr={stderr:?}"
        );
    }
}

#[tokio::test]
async fn curate_findings_online_converts_and_looks_up_rows() {
    let http = lotus_search::testing::Scripted::new(vec![
        (
            200,
            r#"{"results":[{"success":true,"output":"LFQSCWFLJHTTHZ-UHFFFAOYSA-N"}]}"#,
        ),
        (200, r#"{"results":[{"success":true,"output":"CCO"}]}"#),
        (
            200,
            r#"{"results":[{"success":true,"output":"InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3"}]}"#,
        ),
        (200, r#"{"results":{"bindings":[]}}"#),
    ]);
    let rows = super::curate_findings_online(&http, &[finding("CCO")])
        .await
        .expect("online curation succeeds");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].inchikey.as_deref(),
        Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N")
    );
}

#[test]
fn write_report_table_sanitizes_tabs_and_newlines() {
    let report = super::CuratedReport {
        rows: vec![lotus_curation::CurationResultRow {
            input: CurationInputRow {
                name: "Bad\tName\n# INJECT".into(),
                smiles: "CCO".into(),
                taxon: Some("Rosa\rcanina".into()),
                doi: Some("10.1/a\nb".into()),
                status: None,
            },
            canonical_smiles: Some("CCO".into()),
            isomeric_smiles: None,
            inchikey: None,
            inchi: None,
            formula: None,
            exact_mass: None,
            mass_warning: None,
            wikidata_qid: Some("Q1\tQ2".into()),
            status: CurationStatus::NotChecked,
            note: String::new(),
            dependency_blocks: Vec::new(),
            quickstatements: Vec::new(),
        }],
        statements: Vec::new(),
        citation: "https://example.org",
    };
    let mut out = Vec::new();
    super::write_report(&mut out, &report, super::ReportFormat::Table).expect("table writes");
    let rendered = String::from_utf8(out).expect("utf8");
    let first_line = rendered.lines().next().expect("row line");
    assert_eq!(
        first_line,
        "Bad Name # INJECT\tRosa canina\t10.1/a b\tQ1 Q2\tnot_checked"
    );
    assert_eq!(
        rendered
            .lines()
            .filter(|l| l.starts_with('#'))
            .collect::<Vec<_>>(),
        vec!["# cite: https://example.org"]
    );
}

#[test]
fn convertible_smiles_deduplicates_preserving_first_seen_order() {
    let findings = [
        finding("  CCO "),
        finding("CCN"),
        finding("CCO"),
        finding(""),
    ];
    assert_eq!(super::convertible_smiles(&findings), vec!["CCO", "CCN"]);
}

#[tokio::test]
async fn a_compound_live_wikidata_already_has_is_not_created_again() {
    // Three empty index lookups, then live Wikidata: the InChIKey is there,
    // the taxon and the DOI are not.
    let empty = r#"{"results":{"bindings":[]}}"#;
    let http = lotus_search::testing::Scripted::new(vec![
        (200, empty),
        (200, empty),
        (200, empty),
        (200, r#"{"query":{"search":[{"ns":0,"title":"Q42001"}]}}"#),
        (200, r#"{"query":{"search":[]}}"#),
        (200, r#"{"query":{"search":[]}}"#),
    ]);
    let converted = lotus_curation::ConvertedStructure {
        inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
        canonical_smiles: Some("CCO".into()),
        ..lotus_curation::ConvertedStructure::default()
    };
    let input = CurationInputRow {
        name: "Ethanol".into(),
        smiles: "CCO".into(),
        taxon: Some("Gentiana lutea".into()),
        doi: Some("10.1000/abc".into()),
        status: None,
    };

    let result = super::curate_row(&http, &input, &converted).await;
    assert_eq!(result.wikidata_qid.as_deref(), Some("Q42001"));
    let joined = super::collect_report_statements(&[result]).join("\n");
    assert!(!joined.contains("CREATE"), "{joined}");
}

#[test]
fn a_second_run_with_the_ledger_does_not_create_the_same_item() {
    let input = CurationInputRow {
        name: "Ethanol".into(),
        smiles: "CCO".into(),
        taxon: None,
        doi: None,
        status: None,
    };
    let converted = lotus_curation::ConvertedStructure {
        inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
        canonical_smiles: Some("CCO".into()),
        ..lotus_curation::ConvertedStructure::default()
    };
    let report = || {
        let row = lotus_curation::to_result_row(
            &input,
            &converted,
            &lotus_curation::WikidataLookup::default(),
        );
        let statements = super::collect_report_statements(std::slice::from_ref(&row));
        CuratedReport {
            rows: vec![row],
            statements,
            citation: "",
        }
    };
    let dir = tempfile::TempDir::new().expect("tempdir");
    let path = dir.path().join("ledger.json");

    let mut first = report();
    let ledger = super::apply_ledger(&path, &mut first, false).expect("an absent ledger is empty");
    assert!(first.statements.join("\n").contains("CREATE"));
    std::fs::write(&path, ledger.to_json()).expect("the ledger is written");

    let mut second = report();
    super::apply_ledger(&path, &mut second, false).expect("the ledger reads back");
    assert_eq!(second.rows[0].status, CurationStatus::PendingDependencies);
    assert_eq!(second.statements, Vec::<String>::new());
    assert!(
        second.rows[0].note.contains("earlier batch"),
        "{}",
        second.rows[0].note
    );
}

#[test]
fn an_unreadable_ledger_is_an_error_and_an_offline_run_records_nothing() {
    let input = CurationInputRow {
        name: "Ethanol".into(),
        smiles: "CCO".into(),
        taxon: None,
        doi: None,
        status: None,
    };
    let converted = lotus_curation::ConvertedStructure {
        inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
        canonical_smiles: Some("CCO".into()),
        ..lotus_curation::ConvertedStructure::default()
    };
    let report = || CuratedReport {
        rows: vec![lotus_curation::to_result_row(
            &input,
            &converted,
            &lotus_curation::WikidataLookup::default(),
        )],
        statements: Vec::new(),
        citation: "",
    };
    let dir = tempfile::TempDir::new().expect("tempdir");

    // A directory is there but is not a ledger: that is not "no ledger yet".
    assert!(super::apply_ledger(dir.path(), &mut report(), false).is_err());

    let offline = super::apply_ledger(&dir.path().join("ledger.json"), &mut report(), true)
        .expect("an absent ledger is empty");
    assert_eq!(offline, lotus_curation::CreationLedger::default());
}

#[tokio::test]
async fn offline_run_with_ledger_does_not_create_or_overwrite_ledger() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let input_path = dir.path().join("in.tsv");
    std::fs::write(&input_path, "name\tsmiles\nEthanol\tCCO\n").expect("write input");
    let ledger_path = dir.path().join("missing-ledger.json");
    let out_path = dir.path().join("report.tsv");
    let args = CurateArgs {
        input: Some(input_path.to_string_lossy().into_owned()),
        output: Some(out_path),
        format: ReportFormat::Tsv,
        quiet: true,
        log: LogLevel::Error,
        offline: true,
        ledger: Some(ledger_path.clone()),
    };
    let mut err = Vec::new();
    let code = super::run_with_err(&args, &mut err)
        .await
        .expect("offline run succeeds");
    assert_eq!(code, std::process::ExitCode::SUCCESS);
    assert!(
        !ledger_path.exists(),
        "--offline --ledger must not create a ledger file"
    );
}

#[test]
fn two_rows_of_one_run_can_share_a_new_taxon() {
    let row = |name: &str, inchikey: &str| {
        lotus_curation::to_result_row(
            &CurationInputRow {
                name: name.into(),
                smiles: "CCO".into(),
                taxon: Some("Gentiana nova".into()),
                doi: None,
                status: None,
            },
            &lotus_curation::ConvertedStructure {
                inchikey: Some(inchikey.into()),
                canonical_smiles: Some("CCO".into()),
                ..lotus_curation::ConvertedStructure::default()
            },
            &lotus_curation::WikidataLookup::default(),
        )
    };
    let mut report = CuratedReport {
        rows: vec![
            row("Ethanol", "LFQSCWFLJHTTHZ-UHFFFAOYSA-N"),
            row("Methanol", "OKKJLVBELUTLKV-UHFFFAOYSA-N"),
        ],
        statements: Vec::new(),
        citation: "",
    };
    let dir = tempfile::TempDir::new().expect("tempdir");
    super::apply_ledger(&dir.path().join("ledger.json"), &mut report, false)
        .expect("an absent ledger is empty");
    let statements = report.statements.join("\n");
    assert!(
        statements.contains("OKKJLVBELUTLKV-UHFFFAOYSA-N"),
        "the second compound is held back by its own run: {statements}"
    );
}

#[test]
fn rows_sharing_a_new_doi_in_one_batch_are_all_emitted_then_held_back_on_rerun() {
    let make_row = |name: &str, smiles: &str, key: &str| {
        let input = CurationInputRow {
            name: name.into(),
            smiles: smiles.into(),
            taxon: None,
            doi: Some("10.1000/shared-paper".into()),
            status: None,
        };
        let converted = lotus_curation::ConvertedStructure {
            inchikey: Some(key.into()),
            canonical_smiles: Some(smiles.into()),
            ..lotus_curation::ConvertedStructure::default()
        };
        lotus_curation::to_result_row(
            &input,
            &converted,
            &lotus_curation::WikidataLookup::default(),
        )
    };
    let make_report = || {
        let rows = vec![
            make_row("Compound A", "CCO", "LFQSCWFLJHTTHZ-UHFFFAOYSA-N"),
            make_row("Compound B", "CCC", "ATUOYWHBWRKTHZ-UHFFFAOYSA-N"),
        ];
        let statements = super::collect_report_statements(&rows);
        CuratedReport {
            rows,
            statements,
            citation: "",
        }
    };

    let dir = tempfile::TempDir::new().expect("tempdir");
    let path = dir.path().join("ledger.json");

    let mut first = make_report();
    let ledger = super::apply_ledger(&path, &mut first, false).expect("first ledger run");
    assert_eq!(first.rows[0].status, CurationStatus::PendingDependencies);
    assert_eq!(first.rows[1].status, CurationStatus::PendingDependencies);
    assert!(
        first.rows[1]
            .quickstatements
            .iter()
            .any(|s| s.contains("ATUOYWHBWRKTHZ-UHFFFAOYSA-N")),
        "second compound in the same batch must not be held back: {:?}",
        first.rows[1]
    );
    assert!(
        ledger.created.contains_key("P356=10.1000/SHARED-PAPER")
            && ledger
                .created
                .contains_key("P235=LFQSCWFLJHTTHZ-UHFFFAOYSA-N")
            && ledger
                .created
                .contains_key("P235=ATUOYWHBWRKTHZ-UHFFFAOYSA-N"),
        "{ledger:?}"
    );
    std::fs::write(&path, ledger.to_json()).expect("write ledger");

    let mut second = make_report();
    super::apply_ledger(&path, &mut second, false).expect("second ledger run");
    assert!(second.statements.is_empty(), "{:?}", second.statements);
    assert!(second.rows[0].note.contains("earlier batch"));
    assert!(second.rows[1].note.contains("earlier batch"));
}

#[test]
fn ledger_hold_back_precedes_merge_of_new_compound_creates() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let path = dir.path().join("ledger.json");
    let prior = lotus_curation::CreationLedger {
        created: std::collections::BTreeMap::from([(
            "P225=Gentiana nova".into(),
            "run 2026-01-01".into(),
        )]),
    };
    std::fs::write(&path, prior.to_json()).expect("write prior ledger");

    let input_held = CurationInputRow {
        name: "Same".into(),
        smiles: "CCO".into(),
        taxon: Some("Gentiana nova".into()),
        doi: None,
        status: None,
    };
    let input_live = CurationInputRow {
        name: "Same".into(),
        smiles: "CCO".into(),
        taxon: Some("Gentiana lutea".into()),
        doi: None,
        status: None,
    };
    let converted = lotus_curation::ConvertedStructure {
        inchikey: Some("LFQSCWFLJHTTHZ-UHFFFAOYSA-N".into()),
        canonical_smiles: Some("CCO".into()),
        ..lotus_curation::ConvertedStructure::default()
    };
    let row0 = lotus_curation::to_result_row(
        &input_held,
        &converted,
        &lotus_curation::WikidataLookup::default(),
    );
    let row1 = lotus_curation::to_result_row(
        &input_live,
        &converted,
        &lotus_curation::WikidataLookup {
            taxon_qid: Some("Q158572".into()),
            ..lotus_curation::WikidataLookup::default()
        },
    );
    let mut report = CuratedReport {
        rows: vec![row0.clone(), row1.clone()],
        statements: Vec::new(),
        citation: "",
    };

    let ledger = super::finalize_report(&mut report, Some(&path), false)
        .expect("finalize with ledger")
        .expect("ledger returned");
    assert_eq!(ledger.0, &path);
    assert_eq!(report.rows[0].status, CurationStatus::PendingDependencies);
    assert_eq!(report.rows[0].quickstatements, Vec::<String>::new());
    assert_eq!(report.rows[1].status, CurationStatus::NewCompound);
    let joined = report.statements.join("\n");
    assert!(
        joined.contains("CREATE") && joined.contains("LAST|P703|Q158572"),
        "surviving row must retain CREATE and occurrence: {joined}"
    );

    let mut unheld = CuratedReport {
        rows: vec![row0, row1],
        statements: Vec::new(),
        citation: "",
    };
    assert!(
        super::finalize_report(&mut unheld, None, false)
            .expect("finalize without ledger")
            .is_none(),
        "no ledger returns None"
    );
    let merged = unheld.statements.join("\n");
    assert_eq!(
        merged.matches("CREATE\n").count(),
        2,
        "without ledger, shared compound merges into one compound CREATE plus the taxon dependency: {merged}"
    );
}

#[tokio::test]
async fn curate_findings_online_enriches_shared_doi_once_and_records_full_block() {
    let empty = r#"{"results":{"bindings":[]}}"#;
    let live_none = r#"{"query":{"search":[]}}"#;
    let csl_body = serde_json::json!({
        "type": "article-journal",
        "title": "LOTUS Shared Reference",
        "issued": { "date-parts": [[2025, 3, 1]] },
        "author": [{ "given": "Jane", "family": "Doe" }]
    })
    .to_string();

    let http = lotus_search::testing::Scripted::new(vec![
        // Batch structure conversion (inchikey, canonicalsmiles, inchi) for 2 SMILES.
        (
            200,
            r#"{"results":[{"success":true,"output":"LFQSCWFLJHTTHZ-UHFFFAOYSA-N"},{"success":true,"output":"OKKJLVBELUTLKV-UHFFFAOYSA-N"}]}"#,
        ),
        (
            200,
            r#"{"results":[{"success":true,"output":"CCO"},{"success":true,"output":"CO"}]}"#,
        ),
        (
            200,
            r#"{"results":[{"success":true,"output":"InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3"},{"success":true,"output":"InChI=1S/CH4O/c1-2/h2H,1H3"}]}"#,
        ),
        // Row 1: compound, ref lookup, live compound, live ref, then doi.org fetch.
        (200, empty),
        (200, empty),
        (200, live_none),
        (200, live_none),
        (200, csl_body.as_str()),
        // Row 2: compound, ref lookup, live compound, live ref (reuses cached doi.org block!).
        (200, empty),
        (200, empty),
        (200, live_none),
        (200, live_none),
    ]);
    let rows = vec![
        CurationInputRow {
            name: "Ethanol".into(),
            smiles: "CCO".into(),
            taxon: None,
            doi: Some("10.1000/shared".into()),
            status: None,
        },
        CurationInputRow {
            name: "Methanol".into(),
            smiles: "CO".into(),
            taxon: None,
            doi: Some("10.1000/SHARED".into()),
            status: None,
        },
    ];
    let curated = super::curate_findings_online(&http, &rows)
        .await
        .expect("online batch curation succeeds");
    assert_eq!(
        http.call_count(),
        12,
        "shared unresolved DOI must be fetched from doi.org only once"
    );
    let collected = super::collect_report_statements(&curated).join("\n\n");
    assert!(
        collected.contains("LAST|P1476|en:\"LOTUS Shared Reference\""),
        "{collected}"
    );
    assert!(
        collected.contains("LAST|P2093|\"Jane Doe\"|P1545|\"1\""),
        "{collected}"
    );
    assert!(
        collected.contains("LAST|P2067|+46.041865U483261|S887|Q113907573"),
        "ethanol monoisotopic mass P2067 emitted: {collected}"
    );
    assert_eq!(
        collected.matches("LAST|P356|\"10.1000/SHARED\"").count(),
        1,
        "shared reference CREATE block must be deduplicated: {collected}"
    );
}
