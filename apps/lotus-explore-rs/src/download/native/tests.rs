// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Unit tests for native download orchestration, fallback, and file output.

#![expect(
    clippy::expect_used,
    reason = "test fixtures and file assertions use expect for concise diagnostics"
)]

use super::*;
use crate::download::local_file::{download_text_in, write_rows_export_in};
use lotus_model::{ColumnarResultSet, CompoundEntry};
use std::sync::atomic::{AtomicUsize, Ordering};

fn sample_result_set() -> ColumnarResultSet {
    ColumnarResultSet::from_entries(&[CompoundEntry {
        compound_qid: Arc::from("Q42"),
        name: Arc::from("Quercetin"),
        inchikey: Some(Arc::from("REFJWTPEDVJJIY-UHFFFAOYSA-N")),
        smiles: Some(Arc::from("O=c1c(O)c(-c2ccc(O)c(O)c2)oc2cc(O)cc(O)c12")),
        mass: Some(302.236),
        formula: Some(Arc::from("C15H10O7")),
        taxon_qid: Arc::from("Q16521"),
        taxon_name: Arc::from("Gentiana lutea"),
        reference_qid: Arc::from("Q999"),
        reference_node: Arc::from(""),
        ref_title: Some(Arc::from("Example")),
        ref_doi: Some(Arc::from("10.1000/test")),
        pub_year: Some(2024),
        statement: Some(Arc::from("Q42-S1")),
    }])
}

#[test]
fn execute_download_from_rows_with_writes_all_formats_and_propagates_io_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let set = sample_result_set();

    for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Rdf] {
        let timer = perf::start_timer(export_timer_label(format));
        let filename = format!("out.{}", format.extension());
        let path_msg =
            execute_download_from_rows_with(format, &set, &filename, timer, |fmt, rows, name| {
                write_rows_export_in(dir.path(), fmt, rows, name)
            })
            .expect("row export should succeed");
        let written = std::fs::read_to_string(&path_msg).expect("exported file should exist");
        assert!(
            written.contains("Q42") || written.contains("Quercetin"),
            "written {format:?} export must contain compound data: {written}"
        );
    }

    let timer = perf::start_timer(export_timer_label(ExportFormat::Csv));
    let err =
        execute_download_from_rows_with(ExportFormat::Csv, &set, "fail.csv", timer, |_, _, _| {
            Err(DownloadError::Io("disk full".into()))
        })
        .expect_err("I/O error must propagate");
    assert!(
        err.to_string().contains("disk full"),
        "expected disk full error, got: {err}"
    );
}

#[test]
fn execute_download_with_fallback_using_covers_direct_and_wdqs_fallback() {
    futures::executor::block_on(async {
        let dir = tempfile::tempdir().expect("tempdir");
        let query: Arc<str> = Arc::from("SELECT * WHERE { ?c wdt:P703 ?t }");

        // 1. Direct QLever success writes file without touching WDQS.
        let calls = AtomicUsize::new(0);
        let timer = perf::start_timer(export_timer_label(ExportFormat::Csv));
        let path_str = execute_download_with_fallback_using(
            ExportFormat::Csv,
            Arc::clone(&query),
            "direct.csv".to_string(),
            timer,
            |_fmt, _sparql, wdqs| {
                calls.fetch_add(1, Ordering::SeqCst);
                assert!(
                    wdqs.is_none(),
                    "direct path must not pass a WDQS endpoint override"
                );
                async { Ok("compound,taxon\nQ42,Q16521\n".to_string()) }
            },
            |filename, mime, body| {
                trigger_download_with(filename, mime, body, |content, name| {
                    download_text_in(dir.path(), content, name)
                })
            },
        )
        .await
        .expect("direct download should succeed");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "direct success must call fetch_fn once"
        );
        assert!(
            std::path::Path::new(&path_str).exists(),
            "written file {path_str} must exist"
        );

        // 2. Direct 502 gateway error triggers WDQS fallback.
        let fallback_calls = AtomicUsize::new(0);
        let timer_fb = perf::start_timer(export_timer_label(ExportFormat::Json));
        let fb_path = execute_download_with_fallback_using(
            ExportFormat::Json,
            Arc::clone(&query),
            "fallback.json".to_string(),
            timer_fb,
            |fmt, _sparql, wdqs| {
                let n = fallback_calls.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n == 0 {
                        assert!(wdqs.is_none(), "first call must target direct QLever");
                        Err(DownloadError::Network("HTTP 502 Bad Gateway".into()))
                    } else {
                        let (_, resp_fmt) = wdqs.expect("second call must supply WDQS endpoint");
                        assert_eq!(
                            resp_fmt,
                            super::super::wdqs_response_format(fmt),
                            "WDQS fallback must use format's response format"
                        );
                        Ok("{\"results\":{}}".to_string())
                    }
                }
            },
            |filename, mime, body| {
                trigger_download_with(filename, mime, body, |content, name| {
                    download_text_in(dir.path(), content, name)
                })
            },
        )
        .await
        .expect("502 gateway fallback should succeed via WDQS");
        assert_eq!(
            fallback_calls.load(Ordering::SeqCst),
            2,
            "502 must trigger WDQS fallback"
        );
        assert!(
            std::path::Path::new(&fb_path).exists(),
            "fallback file {fb_path} must exist"
        );
    });
}

#[test]
fn execute_download_with_fallback_using_handles_non_gateway_and_trigger_errors() {
    futures::executor::block_on(async {
        let query: Arc<str> = Arc::from("SELECT * WHERE { ?c wdt:P703 ?t }");

        // Non-gateway error does not fall back to WDQS.
        let calls = AtomicUsize::new(0);
        let timer = perf::start_timer(export_timer_label(ExportFormat::Rdf));
        let err = execute_download_with_fallback_using(
            ExportFormat::Rdf,
            Arc::clone(&query),
            "err.ttl".to_string(),
            timer,
            |_, _, _| {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Err(DownloadError::Network("HTTP 400 Bad Request".into())) }
            },
            |_, _, _| Ok(String::new()),
        )
        .await
        .expect_err("400 must fail without fallback");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "non-gateway error must not retry against WDQS"
        );
        assert!(
            err.to_string().contains("400"),
            "expected 400 error message, got: {err}"
        );

        // Trigger write failure after successful fetch is logged and returned.
        let timer_trig = perf::start_timer(export_timer_label(ExportFormat::Csv));
        let err_trig = execute_download_with_fallback_using(
            ExportFormat::Csv,
            query,
            "fail.csv".to_string(),
            timer_trig,
            |_, _, _| async { Ok("a,b\n1,2\n".to_string()) },
            |filename, mime, body| {
                trigger_download_with(filename, mime, body, |_, _| {
                    Err(DownloadError::Io("permission denied".into()))
                })
            },
        )
        .await
        .expect_err("trigger failure must return Err");
        assert!(
            err_trig.to_string().contains("permission denied"),
            "expected permission denied error, got: {err_trig}"
        );
    });
}
