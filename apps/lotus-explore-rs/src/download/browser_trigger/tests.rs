// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! The tests for `browser_trigger`, in their own file.

use super::sanitize_filename;

#[test]
fn sanitize_removes_path_separators() {
    assert_eq!(
        sanitize_filename("a/b\\c"),
        "a_b_c",
        "path separators must be replaced with underscores"
    );
}

#[test]
fn sanitize_strips_control_chars() {
    assert_eq!(
        sanitize_filename("file\x00name"),
        "filename",
        "control characters must be stripped"
    );
}

#[test]
fn sanitize_strips_leading_dots() {
    assert_eq!(
        sanitize_filename("...file.txt"),
        "file.txt",
        "leading dots must be trimmed"
    );
}

#[test]
fn sanitize_empty_input() {
    assert_eq!(
        sanitize_filename("   "),
        "",
        "whitespace-only input must sanitize to empty"
    );
    assert_eq!(
        sanitize_filename("."),
        "",
        "dot-only input must sanitize to empty"
    );
}

#[test]
fn sanitize_replaces_quotes_with_underscore() {
    assert_eq!(
        sanitize_filename("file\"name"),
        "file_name",
        "double quotes must be replaced with underscores"
    );
    assert_eq!(
        sanitize_filename("file'name"),
        "file_name",
        "single quotes must be replaced with underscores"
    );
}

#[test]
fn sanitize_preserves_safe_names() {
    assert_eq!(
        sanitize_filename("lotus_results.csv"),
        "lotus_results.csv",
        "safe CSV filename must be preserved"
    );
    assert_eq!(
        sanitize_filename("my_file-01.json"),
        "my_file-01.json",
        "safe JSON filename must be preserved"
    );
}

#[test]
fn sanitize_strips_trailing_whitespace() {
    assert_eq!(
        sanitize_filename("file.txt "),
        "file.txt",
        "trailing whitespace must be stripped"
    );
    assert_eq!(
        sanitize_filename(" file.txt"),
        "file.txt",
        "leading whitespace must be stripped"
    );
}

#[test]
fn sanitize_unicode_passthrough() {
    assert_eq!(
        sanitize_filename("résultats.csv"),
        "résultats.csv",
        "accented Latin characters must be preserved"
    );
    assert_eq!(
        sanitize_filename("α-β-γ.rdf"),
        "α-β-γ.rdf",
        "Greek characters must be preserved"
    );
}
