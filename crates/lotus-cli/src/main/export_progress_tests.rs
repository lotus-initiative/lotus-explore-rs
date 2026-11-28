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
