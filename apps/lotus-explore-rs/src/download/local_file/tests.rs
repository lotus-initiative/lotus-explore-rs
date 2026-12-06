// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `local_file`, in their own file.

// A test that fails to make its temp dir is reporting, not panicking.
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use super::{decode_base64, download_bytes_in, download_text_in, save_png_data_url, unique_path};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lotus-local-file-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// A second export of the same file must not overwrite the first, and the
/// extension has to survive the counter.
#[test]
fn a_repeated_export_does_not_overwrite_the_first() {
    let dir = scratch("repeat");
    assert_eq!(unique_path(&dir, "results.csv"), dir.join("results.csv"));

    std::fs::write(dir.join("results.csv"), b"first").expect("write");
    assert_eq!(
        unique_path(&dir, "results.csv"),
        dir.join("results (2).csv")
    );

    std::fs::write(dir.join("results (2).csv"), b"second").expect("write");
    assert_eq!(
        unique_path(&dir, "results.csv"),
        dir.join("results (3).csv")
    );

    // A name that is already a counter is still checked, not assumed free.
    std::fs::write(dir.join("results (3).csv"), b"third").expect("write");
    assert_eq!(
        unique_path(&dir, "results (3).csv"),
        dir.join("results (3) (2).csv"),
    );

    // No extension: the counter goes after the whole name.
    std::fs::write(dir.join("export"), b"x").expect("write");
    assert_eq!(unique_path(&dir, "export"), dir.join("export (2)"));

    // A dotfile has no stem, so it is treated as a bare name.
    assert_eq!(unique_path(&dir, ".gitignore"), dir.join(".gitignore"));

    assert_eq!(
        std::fs::read(dir.join("results.csv")).expect("read"),
        b"first",
        "the first export must be left intact"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// The end-to-end path: a written file exists, holds the content, and the
/// caller is told where it went.
#[test]
fn a_written_export_reports_its_path_and_keeps_its_content() {
    let dir = scratch("write");

    let path = download_text_in(&dir, "id,name\nQ153,Ethanol\n", "results.csv").expect("write");
    assert_eq!(path, dir.join("results.csv"), "the path is reported back");
    assert_eq!(
        std::fs::read_to_string(&path).expect("read"),
        "id,name\nQ153,Ethanol\n"
    );

    let again = download_text_in(&dir, "second", "results.csv").expect("write");
    assert_eq!(again, dir.join("results (2).csv"), "the first is kept");

    let _ = std::fs::remove_dir_all(&dir);
}

/// A name is chosen by the server, and a name containing a path separator
/// must not be able to write outside the download directory.
#[test]
fn a_traversal_in_the_filename_cannot_escape_the_download_directory() {
    let dir = scratch("traversal");

    let path = download_text_in(&dir, "x", "../../escaped.csv").expect("write");
    assert_eq!(
        path.parent().expect("a parent"),
        dir,
        "{path:?} escaped the download directory"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// A non-http URL would be handed to an external program, so it is refused.
#[test]
fn only_web_urls_are_handed_to_the_system_opener() {
    for bad in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/html,<script>",
        "",
    ] {
        let err = super::open_externally(bad)
            .expect_err("should refuse")
            .to_string();
        assert!(err.contains("non-http"), "{bad:?} was not refused: {err}");
    }
}

#[test]
fn open_externally_rejects_control_characters_and_avoids_windows_shell() {
    for bad in [
        "https://example.org/\nfoo",
        "https://example.org/\rfoo",
        "https://example.org/\0foo",
    ] {
        let err = super::open_externally(bad)
            .expect_err("control characters must be rejected")
            .to_string();
        assert!(
            err.contains("control characters"),
            "{bad:?} produced unexpected error: {err}"
        );
    }

    let (win_prog, win_args) =
        super::open_externally_command("https://example.org/?a=1&b=2", "windows");
    assert_eq!(win_prog, "rundll32");
    assert_eq!(
        win_args,
        vec![
            "url.dll,FileProtocolHandler",
            "https://example.org/?a=1&b=2"
        ]
    );
}

#[test]
fn base64_png_decoding_and_byte_writes_handle_valid_and_invalid_inputs() {
    let dir = scratch("bytes");
    let decoded = decode_base64("iVBORw0KGgo=").expect("valid base64");
    assert_eq!(
        decoded, b"\x89PNG\r\n\x1a\n",
        "PNG header must decode cleanly"
    );
    let written = download_bytes_in(&dir, &decoded, "network.png").expect("write png bytes");
    assert_eq!(
        std::fs::read(&written).expect("read png"),
        b"\x89PNG\r\n\x1a\n",
        "written bytes must match input"
    );
    assert!(
        decode_base64("bad!").is_err(),
        "invalid base64 byte must return Err"
    );
    assert!(
        save_png_data_url("data:text/plain;base64,QQ==", "x.png").is_err(),
        "non-PNG data URL must be rejected"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn write_rows_export_matches_row_exporter_bytes_across_all_formats() {
    use lotus_model::{ColumnarResultSet, CompoundEntry};
    use lotus_query::{ExportFormat, RowExporter};
    use std::sync::Arc;

    let dir = scratch("rows-parity");
    let entries = vec![CompoundEntry {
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
        ref_title: Some(Arc::from("Example title")),
        ref_doi: Some(Arc::from("10.1000/test")),
        pub_year: Some(2024),
        statement: Some(Arc::from("Q42-S1")),
    }];

    for (label, set) in [
        ("populated", ColumnarResultSet::from_entries(&entries)),
        ("empty", ColumnarResultSet::default()),
    ] {
        for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Rdf] {
            let mut expected = Vec::new();
            let mut exporter = RowExporter::new(format, &set);
            while let Some(chunk) = exporter.next_chunk() {
                expected.extend_from_slice(chunk.as_bytes());
            }
            let filename = format!("{label}.{}", format.extension());
            let written = super::write_rows_export_in(&dir, format, &set, &filename)
                .expect("write rows export");
            let actual = std::fs::read(&written).expect("read exported file");
            assert_eq!(
                actual, expected,
                "native rows export ({label}, {format:?}) must match RowExporter byte-for-byte"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
