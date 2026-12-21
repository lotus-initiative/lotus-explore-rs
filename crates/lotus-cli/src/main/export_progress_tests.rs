// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The visual progress bar and table count shown while the exporters fetch
//! sequential requests.

use super::ExportProgress;

#[test]
fn the_visible_export_bar_and_count_advance_between_tables() {
    let mut progress =
        ExportProgress::new(Vec::new(), true, lotus_export::pipeline::EXPORT_QUERY_COUNT);

    progress.step("compound_taxon_reference");
    let step_0 = "\r\x1b[2K[\x1b[36m>\x1b[34m----------------------------------------\x1b[0m] 0/4 Fetching compound_taxon_reference";
    assert_eq!(
        String::from_utf8_lossy(&progress.writer),
        step_0,
        "the first request starts with an empty bar and 0/4 completed"
    );

    progress.step("compounds");
    let step_1 = format!(
        "{step_0}\r\x1b[2K[\x1b[36m==========>\x1b[34m------------------------------\x1b[0m] 1/4 Fetching compounds"
    );
    assert_eq!(
        String::from_utf8_lossy(&progress.writer),
        step_1,
        "the bar fills to 10/40 and advances to 1/4 while the second request is active"
    );

    progress.step("taxa");
    let step_2 = format!(
        "{step_1}\r\x1b[2K[\x1b[36m====================>\x1b[34m--------------------\x1b[0m] 2/4 Fetching taxa"
    );
    assert_eq!(
        String::from_utf8_lossy(&progress.writer),
        step_2,
        "the bar fills to 20/40 and advances to 2/4 while the third request is active"
    );

    progress.step("references");
    let step_3 = format!(
        "{step_2}\r\x1b[2K[\x1b[36m==============================>\x1b[34m----------\x1b[0m] 3/4 Fetching references"
    );
    assert_eq!(
        String::from_utf8_lossy(&progress.writer),
        step_3,
        "the bar fills to 30/40 and advances to 3/4 while the fourth request is active"
    );

    progress.finish();
    assert_eq!(
        String::from_utf8_lossy(&progress.writer),
        format!("{step_3}\r\x1b[2K"),
        "finishing clears the transient status line"
    );
}

#[test]
fn non_terminal_stderr_emits_no_progress_escapes() {
    let mut progress = ExportProgress::new(
        Vec::new(),
        false,
        lotus_export::pipeline::EXPORT_QUERY_COUNT,
    );
    progress.step("compound_taxon_reference");
    progress.finish();
    assert!(
        progress.writer.is_empty(),
        "non-TTY stderr must stay quiet so piped logs are not polluted with ANSI escapes"
    );
}

#[test]
fn zero_or_exceeded_total_does_not_divide_by_zero_or_underflow() {
    let mut zero = ExportProgress::new(Vec::new(), true, 0);
    zero.step("t");
    assert_eq!(zero.writer, [] as [u8; 0]);

    let mut small = ExportProgress::new(Vec::new(), true, 1);
    small.step("t1");
    small.step("t2");
    assert_ne!(small.writer, [] as [u8; 0]);
}

#[test]
#[allow(clippy::expect_used)]
fn write_pubchem_trees_writes_all_six_json_files_atomically() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let out_dir = dir.path().join("trees");
    let outputs = lotus_export::pubchem_tree::PubchemTreeOutputs {
        biological_full: "{\"b\":1}".into(),
        chemical_full: "{\"c\":2}".into(),
        npclassifier_full: "{\"n\":3}".into(),
        biological_pubchem: "{\"bp\":4}".into(),
        chemical_pubchem: "{\"cp\":5}".into(),
        npclassifier_pubchem: "{\"np\":6}".into(),
    };

    crate::export_cmd::write_pubchem_trees(&out_dir, &outputs)
        .expect("write_pubchem_trees succeeds");

    let expected = [
        ("lotus_biological_tree.json", "{\"b\":1}"),
        ("lotus_chemical_tree.json", "{\"c\":2}"),
        ("lotus_npclassifier_tree.json", "{\"n\":3}"),
        ("lotus_biological_tree_pubchem.json", "{\"bp\":4}"),
        ("lotus_chemical_tree_pubchem.json", "{\"cp\":5}"),
        ("lotus_npclassifier_tree_pubchem.json", "{\"np\":6}"),
    ];
    for (name, content) in expected {
        assert_eq!(
            std::fs::read_to_string(out_dir.join(name)).expect("tree file readable"),
            content,
            "mismatch for {name}"
        );
    }
    let count = std::fs::read_dir(&out_dir).expect("read trees dir").count();
    assert_eq!(count, 6, "only the 6 tree JSON files may exist");
}

#[tokio::test]
#[allow(clippy::expect_used)]
async fn run_export_to_dir_streams_frozen_csv_and_metadata_atomically() {
    let replies = vec![
        (
            200,
            "compound_inchikey,compound,taxon,reference\nIK1,http://www.wikidata.org/entity/Q1,http://www.wikidata.org/entity/Q2,http://www.wikidata.org/entity/Q3\n",
        ),
        (
            200,
            "compound,compound_smiles_can,compound_smiles_iso,compound_cid\nhttp://www.wikidata.org/entity/Q1,CCO,,12\n",
        ),
        (
            200,
            "taxon,taxon_name,taxon_ncbi,taxon_ott,taxon_gbif,taxon_parent,taxon_rank,taxon_rank_label\nhttp://www.wikidata.org/entity/Q2,Gentiana lutea,4204,,,,,,\n",
        ),
        (
            200,
            "reference,doi,pmid,pmcid,title,date,journal,journal_label\nhttp://www.wikidata.org/entity/Q3,10.1/a,,,,2026-01-01,,\n",
        ),
    ];
    let http = lotus_search::testing::Scripted::new(replies);
    let options = lotus_export::pipeline::PipelineOptions {
        endpoint: lotus_search::Endpoint::new(lotus_search::Service::Qlever),
        now: "2026-03-04T05:06:07Z",
        year: 2026,
    };
    let dir = tempfile::TempDir::new().expect("tempdir");
    let out_dir = dir.path().join("export");
    let mut progress =
        ExportProgress::new(Vec::new(), true, lotus_export::pipeline::EXPORT_QUERY_COUNT);

    let summary = crate::export_cmd::run_export_to_dir(&http, &options, &out_dir, &mut progress)
        .await
        .expect("streaming export succeeds");

    assert_eq!(summary.rows_written, 1);
    assert_eq!(summary.compounds, 1);
    assert_eq!(summary.taxa, 1);
    assert_eq!(summary.references, 1);
    let frozen = std::fs::read_to_string(out_dir.join("frozen.csv")).expect("frozen.csv readable");
    assert!(frozen.contains("Q1,IK1,CCO,,12,Q2,Gentiana lutea,4204"));
    let meta = std::fs::read_to_string(out_dir.join("frozen_metadata.csv"))
        .expect("frozen_metadata.csv readable");
    assert!(meta.contains("rows_written,1"));
    assert!(
        String::from_utf8_lossy(&progress.writer).contains("3/4 Fetching references"),
        "progress bar must advance across all 4 tables"
    );
    assert_eq!(
        std::fs::read_dir(&out_dir).expect("read dir").count(),
        4,
        "the two exports, their manifest and their checksums, and no temporary file"
    );
    let sums = std::fs::read_to_string(out_dir.join("frozen.SHA256SUMS")).expect("checksums");
    let frozen_digest = lotus_export::pipeline::sha256_hex(frozen.as_bytes());
    assert!(
        sums.contains(&format!("{frozen_digest}  frozen.csv")),
        "{sums}"
    );
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out_dir.join("frozen.manifest.json")).expect("manifest"),
    )
    .expect("the manifest is JSON");
    assert_eq!(
        manifest.pointer("/file_sha256/frozen.csv"),
        Some(&serde_json::Value::from(frozen_digest))
    );
    assert_eq!(
        manifest.pointer("/counts/rows"),
        Some(&serde_json::Value::from(1))
    );
}

#[tokio::test]
#[allow(clippy::expect_used)]
async fn run_export_to_dir_preserves_existing_files_and_cleans_up_on_fetch_error() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let out_dir = dir.path().join("export");
    std::fs::create_dir_all(&out_dir).expect("create export dir");
    std::fs::write(out_dir.join("frozen.csv"), b"existing-frozen").expect("seed frozen");
    std::fs::write(out_dir.join("frozen_metadata.csv"), b"existing-meta").expect("seed meta");

    let http = lotus_search::testing::Scripted::new(vec![(400, "bad query")]);
    let options = lotus_export::pipeline::PipelineOptions {
        endpoint: lotus_search::Endpoint::new(lotus_search::Service::Qlever),
        now: "2026-03-04T05:06:07Z",
        year: 2026,
    };
    let mut progress = ExportProgress::new(
        Vec::new(),
        false,
        lotus_export::pipeline::EXPORT_QUERY_COUNT,
    );

    crate::export_cmd::run_export_to_dir(&http, &options, &out_dir, &mut progress)
        .await
        .expect_err("fetch failure must fail export");

    assert_eq!(
        std::fs::read(out_dir.join("frozen.csv")).expect("frozen preserved"),
        b"existing-frozen"
    );
    assert_eq!(
        std::fs::read(out_dir.join("frozen_metadata.csv")).expect("meta preserved"),
        b"existing-meta"
    );
    assert_eq!(
        std::fs::read_dir(&out_dir).expect("read dir").count(),
        2,
        "failed export must leave zero temporary files behind"
    );

    let missing_dir = dir.path().join("uncreated-export");
    let http_missing = lotus_search::testing::Scripted::new(vec![(400, "bad query")]);
    crate::export_cmd::run_export_to_dir(&http_missing, &options, &missing_dir, &mut progress)
        .await
        .expect_err("fetch failure must fail export");
    assert!(
        !missing_dir.exists(),
        "failed fetch must not create a new output directory"
    );
}

#[test]
#[allow(clippy::expect_used)]
fn hashing_writer_forwards_flush_and_surfaces_flush_errors() {
    use std::io::Write as _;

    struct FailFlush;
    impl std::io::Write for FailFlush {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("flush failed"))
        }
    }

    let mut writer = crate::export_cmd::HashingWriter::new(FailFlush);
    writer.write_all(b"abc").expect("write succeeds");
    assert!(
        writer.flush().is_err(),
        "HashingWriter::flush must propagate inner flush errors"
    );
}
