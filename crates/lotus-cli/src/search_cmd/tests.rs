// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for `lotus search` dispatch, `--explain`, and error exits.

#![expect(
    clippy::expect_used,
    reason = "CLI argument parsing and UTF-8 buffer assertions use expect"
)]
#![expect(
    clippy::panic,
    reason = "matching Command::Search uses panic on impossible subcommand mismatch"
)]

use super::*;
use crate::args::{Cli, Command};
use clap::Parser;
use lotus_search::testing::Scripted;

fn parse_search_args(argv: &[&str]) -> SearchArgs {
    let mut full = vec!["lotus", "search"];
    full.extend_from_slice(argv);
    match Cli::try_parse_from(full)
        .expect("valid search args")
        .command
    {
        Command::Search(parsed) => parsed,
        other => panic!("expected Command::Search, got {other:?}"),
    }
}

const DISPLAY_CSV: &str = "compound,compoundLabel,inchikey,smiles,exact_mass,formula,taxon,taxonLabel,r,reference_node,reference_title,doi,year,statement\n\
http://www.wikidata.org/entity/Q1,Quercetin,REFJWTPEDVJJIY-UHFFFAOYSA-N,O,302.2,C15H10O7,http://www.wikidata.org/entity/Q42,Gentiana lutea,http://www.wikidata.org/entity/Q9,ref1,Study,10.1/a,2024,stmt1\n\
http://www.wikidata.org/entity/Q2,Luteolin,IQPNAANSBPBGFQ-UHFFFAOYSA-N,O,286.2,C15H10O6,http://www.wikidata.org/entity/Q42,Gentiana lutea,http://www.wikidata.org/entity/Q9,ref1,Study,10.1/a,2024,stmt2\n";

const COUNTS_CSV: &str = "n_compounds,n_taxa,n_references,n_entries,n_entries_unique\n2,1,1,2,2\n";

#[tokio::test]
async fn search_with_rejects_invalid_mz_and_ppm() {
    let http = Scripted::new(vec![]);

    for (mz, ppm) in [(0.5, 5.0), (-10.0, 5.0), (181.0, -1.0), (f64::NAN, 5.0)] {
        let mut args = parse_search_args(&["--taxon", "*"]);
        args.mz = Some(mz);
        args.ppm = ppm;
        let mut out = Vec::new();
        let mut err_buf = Vec::new();
        let err = search_with_err(args, &http, &mut out, &mut err_buf)
            .await
            .expect_err("invalid --mz/--ppm must fail");
        assert!(
            err.to_string().contains("--mz"),
            "expected --mz error for mz={mz}, ppm={ppm}, got: {err}"
        );
    }
}

#[tokio::test]
async fn search_with_rejects_invalid_threshold_and_invalid_year_range() {
    let http = Scripted::new(vec![]);

    for bad in [-0.1, 0.0, 1.1, f64::NAN] {
        let mut args = parse_search_args(&["--taxon", "*"]);
        args.threshold = bad;
        let mut out = Vec::new();
        let err = search_with(args, &http, &mut out)
            .await
            .expect_err("out-of-range threshold must fail");
        assert!(
            err.to_string().contains("--threshold"),
            "expected --threshold error for {bad}, got: {err}"
        );
    }

    let mut out = Vec::new();
    let err = search_with(
        parse_search_args(&["--taxon", "*", "--year-min", "2026", "--year-max", "2020"]),
        &http,
        &mut out,
    )
    .await
    .expect_err("inverted year range must fail");
    assert!(
        err.to_string().contains("2026") || err.to_string().contains("year"),
        "expected year validation error, got: {err}"
    );
}

#[tokio::test]
async fn search_with_explain_covers_valid_and_rejected_offline_inputs() {
    let http = Scripted::new(vec![]);

    for argv in [
        vec!["--taxon", "Q21754", "--explain"],
        vec!["--taxon", "*", "--explain"],
        vec!["--taxon", "", "--explain"],
        vec!["--structure", "Q18216", "--explain"],
        vec!["--structure", "CCO", "--explain"],
        vec![
            "--structure",
            "aspirin",
            "--structure-search",
            "similarity",
            "--explain",
        ],
    ] {
        let mut out = Vec::new();
        let code = search_with(parse_search_args(&argv), &http, &mut out)
            .await
            .expect("--explain must succeed offline");
        assert_eq!(
            code,
            ExitCode::SUCCESS,
            "expected EXIT_SUCCESS for {argv:?}"
        );
        let sparql = String::from_utf8(out).expect("utf8 SPARQL");
        assert!(
            sparql.contains("SELECT"),
            "explain output for {argv:?} must contain SELECT: {sparql}"
        );
    }
    assert!(
        http.queries().is_empty(),
        "--explain must not issue any HTTP queries"
    );

    let mut out_name = Vec::new();
    let err_name = search_with(
        parse_search_args(&["--taxon", "Gentiana lutea", "--explain"]),
        &http,
        &mut out_name,
    )
    .await
    .expect_err("--explain must refuse unresolved taxon names");
    assert!(
        err_name.to_string().contains("--explain"),
        "taxon explain refusal must mention --explain: {err_name}"
    );

    let mut out_doi = Vec::new();
    let err_doi = search_with(
        parse_search_args(&[
            "--taxon",
            "*",
            "--reference",
            "10.1021/JF60160A010",
            "--explain",
        ]),
        &http,
        &mut out_doi,
    )
    .await
    .expect_err("--explain must refuse DOI references");
    assert!(
        err_doi.to_string().contains("DOI"),
        "reference explain refusal must mention DOI: {err_doi}"
    );
}

#[tokio::test]
async fn search_with_executes_formats_truncation_notes_logging_and_errors() {
    // 1. Taxon lookup + truncated limit=1 + Info/Debug logs + CSV output.
    let taxon_lookup_csv =
        "taxon,taxon_name,matched_by\nhttp://www.wikidata.org/entity/Q42,Gentiana lutea,common\n";
    let http = Scripted::new(vec![
        (200, taxon_lookup_csv),
        (200, DISPLAY_CSV),
        (200, COUNTS_CSV),
    ]);
    let mut csv_out = Vec::new();
    let code = search_with(
        parse_search_args(&[
            "--taxon",
            "Gentiana lutea",
            "--limit",
            "1",
            "--format",
            "csv",
            "--log",
            "debug",
        ]),
        &http,
        &mut csv_out,
    )
    .await
    .expect("search_with csv must succeed");
    assert_eq!(code, ExitCode::SUCCESS, "expected EXIT_SUCCESS");
    let csv_text = String::from_utf8(csv_out).expect("utf8 csv");
    assert!(
        csv_text.contains("compound_qid") && csv_text.contains("Q1") && !csv_text.contains("Q2"),
        "truncated limit=1 CSV must keep header + 1 row: {csv_text}"
    );

    // 2. JSON, Turtle, and JSONL output with Info log level.
    for (fmt, expected_fragment) in [("json", "\"rows\""), ("ttl", "P703"), ("jsonl", "\"Q1\"")] {
        let http_fmt = Scripted::new(vec![(200, DISPLAY_CSV), (200, COUNTS_CSV)]);
        let mut buf = Vec::new();
        let code = search_with(
            parse_search_args(&["--taxon", "Q42", "--format", fmt, "--log", "info"]),
            &http_fmt,
            &mut buf,
        )
        .await
        .expect("formatted search must succeed");
        assert_eq!(code, ExitCode::SUCCESS, "expected EXIT_SUCCESS for {fmt}");
        let text = String::from_utf8(buf).expect("utf8 output");
        assert!(
            text.contains(expected_fragment),
            "format {fmt} output missing {expected_fragment}: {text}"
        );
    }

    // 3. Upstream failure propagates cleanly as Err.
    let http_err = Scripted::new(vec![(400, "Invalid SPARQL query")]);
    let mut err_out = Vec::new();
    let err = search_with(
        parse_search_args(&["--taxon", "Q42", "--format", "table"]),
        &http_err,
        &mut err_out,
    )
    .await
    .expect_err("HTTP 400 must fail search_with");
    assert!(
        !err.to_string().is_empty(),
        "upstream search failure must yield descriptive error"
    );
}

#[tokio::test]
async fn search_with_err_emits_debug_sparql_only_at_debug_level() {
    let http_debug = Scripted::new(vec![(200, DISPLAY_CSV), (200, COUNTS_CSV)]);
    let mut out_debug = Vec::new();
    let mut err_debug = Vec::new();
    let code = search_with_err(
        parse_search_args(&["--taxon", "*", "--log", "debug"]),
        &http_debug,
        &mut out_debug,
        &mut err_debug,
    )
    .await
    .expect("debug search_with_err must succeed");
    assert_eq!(code, ExitCode::SUCCESS);
    let stderr_debug = String::from_utf8(err_debug).expect("utf8 stderr");
    assert!(
        stderr_debug.contains("[debug] SPARQL:"),
        "debug log must include SPARQL: {stderr_debug}"
    );

    let http_info = Scripted::new(vec![(200, DISPLAY_CSV), (200, COUNTS_CSV)]);
    let mut out_info = Vec::new();
    let mut err_info = Vec::new();
    let code = search_with_err(
        parse_search_args(&["--taxon", "*", "--log", "info"]),
        &http_info,
        &mut out_info,
        &mut err_info,
    )
    .await
    .expect("info search_with_err must succeed");
    assert_eq!(code, ExitCode::SUCCESS);
    let stderr_info = String::from_utf8(err_info).expect("utf8 stderr");
    assert!(
        stderr_info.contains("[info] returned"),
        "info log must include returned count: {stderr_info}"
    );
    assert!(
        !stderr_info.contains("[debug] SPARQL:"),
        "info log must not include debug SPARQL: {stderr_info}"
    );
}

#[tokio::test]
async fn search_with_err_captures_explain_pre_resolution_notice() {
    let http = Scripted::new(vec![]);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = search_with_err(
        parse_search_args(&["--structure", "aspirin", "--explain"]),
        &http,
        &mut out,
        &mut err,
    )
    .await
    .expect("explain must succeed offline");
    assert_eq!(code, ExitCode::SUCCESS);
    let notice = String::from_utf8(err).expect("utf8 err");
    assert!(
        notice.contains("before the structure is resolved"),
        "expected pre-resolution explain warning on err writer, got: {notice}"
    );
}

#[tokio::test]
async fn a_note_about_the_inputs_reaches_stderr() {
    let http = Scripted::new(vec![
        (
            200,
            "ref\nhttp://www.wikidata.org/entity/Q9\nhttp://www.wikidata.org/entity/Q10\n",
        ),
        (200, DISPLAY_CSV),
        (200, COUNTS_CSV),
    ]);
    let mut err = Vec::new();
    let code = search_with_err(
        parse_search_args(&["--reference", "10.1000/twice"]),
        &http,
        &mut Vec::new(),
        &mut err,
    )
    .await
    .expect("the search succeeds");
    assert_eq!(code, ExitCode::SUCCESS);
    let stderr = String::from_utf8(err).expect("utf8 stderr");
    assert!(
        stderr.contains("lotus: several references have this DOI"),
        "{stderr}"
    );
}
