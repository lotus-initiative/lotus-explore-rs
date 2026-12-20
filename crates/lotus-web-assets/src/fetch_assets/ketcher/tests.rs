// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project
//! Tests for laying the Ketcher archive out on disk.
//!
//! The panic lints keep library code from panicking on bad input. A test that
//! fails on a bad fixture is reporting, not panicking.
#![allow(clippy::panic, clippy::expect_used, clippy::indexing_slicing)]

use super::*;
use crate::test_support::{
    MockServer, client, err, http_ok, http_status, ketcher_style_zip, temp_dir, zip_of,
};
use std::io::Cursor;

#[test]
fn macos_junk_does_not_hide_the_single_wrapper_directory() {
    // `__MACOSX` is a top-level entry. Counting it makes the archive look like it
    // has two top levels, so nothing is stripped and the editor ends up at
    // `standalone/index.html` instead of `index.html`.
    let names = [
        "__MACOSX/._standalone",
        "standalone/index.html",
        "standalone/static/js/main.js",
    ];
    assert_eq!(
        common_prefix(names.into_iter()),
        Some("standalone".to_owned())
    );
}

#[test]
fn one_top_level_directory_is_stripped_and_several_are_not() {
    let nested = ["standalone/index.html", "standalone/static/js/main.js"];
    assert_eq!(
        common_prefix(nested.into_iter()),
        Some("standalone".to_owned()),
        "a single wrapper directory is stripped so the editor sits at the root"
    );
    // Two top levels: no guess, because the wrong guess writes files to the wrong
    // place and the failure only shows up in the browser.
    assert_eq!(common_prefix(["a/x.js", "b/y.js"].into_iter()), None);
    // Empty and root-only names carry no directory.
    assert_eq!(common_prefix(["/x.js"].into_iter()), None);
    assert_eq!(common_prefix(["/x.js", "/y.js"].into_iter()), None);
    assert_eq!(common_prefix(["index.html"].into_iter()), None);
    assert_eq!(common_prefix(std::iter::empty()), None);
}

#[test]
fn an_archive_entry_cannot_escape_the_target_directory() {
    // The zip-slip cases. Each of these writes outside `ketcher_dir` if it is
    // joined onto the path unchecked.
    for unsafe_path in [
        "..",
        "../outside.js",
        "static/../../outside.js",
        "/etc/passwd",
        "..\\outside.js",
        "C:outside.js",
        "bad\0name.js",
        "",
    ] {
        assert!(
            is_unsafe_entry_path(unsafe_path),
            "{unsafe_path:?} must not be written"
        );
    }
    for safe in ["index.html", "static/js/main.js", "a..b.js", "./x.js"] {
        assert!(
            !is_unsafe_entry_path(safe),
            "{safe:?} is inside the directory and must be written"
        );
    }
}

#[test]
fn an_escaping_entry_name_is_refused_outright() {
    // The same rule as above, at the point the decision is actually made.
    assert!(destination_for("standalone/../../etc/passwd", None).is_err());
    assert!(destination_for("/etc/passwd", None).is_err());
    assert_eq!(
        destination_for("standalone/index.html", None).expect("safe entry"),
        Some("standalone/index.html".to_owned())
    );
    assert_eq!(
        destination_for("standalone/static/main.js", Some("standalone")).expect("safe entry"),
        Some("static/main.js".to_owned())
    );
    assert_eq!(
        destination_for("__MACOSX/._x", None).expect("junk skipped"),
        None,
        "resource forks are not written"
    );
    assert_eq!(
        destination_for("standalone/closable.abc.js", Some("standalone")).expect("unused skipped"),
        None,
        "unused entry bundles are not written"
    );
}

#[test]
fn classifies_macos_junk() {
    assert!(is_macos_junk("__MACOSX"));
    assert!(is_macos_junk("__MACOSX/standalone/._index.html"));
    assert!(is_macos_junk(
        "__MACOSX/standalone/static/js/._duo.546fbaab.js"
    ));
    assert!(is_macos_junk(
        "__MACOSX/standalone/static/js/._asset-manifest.json"
    ));
    assert!(!is_macos_junk("standalone/index.html"));
    assert!(!is_macos_junk("standalone/static/js/main.cb80d824.js"));
    assert!(!is_macos_junk("standalone/static/js/duo.546fbaab.js"));
}

#[test]
fn classifies_unused_entries() {
    assert!(is_unused_entry("standalone/static/js/closable.5cead650.js"));
    assert!(is_unused_entry("standalone/static/js/duo.546fbaab.js"));
    assert!(is_unused_entry("standalone/static/js/popup.ec23766a.js"));
    assert!(is_unused_entry(
        "standalone/static/js/closable.5cead650.js.LICENSE.txt"
    ));
    assert!(is_unused_entry(
        "standalone/static/js/duo.546fbaab.js.LICENSE.txt"
    ));
    assert!(!is_unused_entry("standalone/static/js/main.cb80d824.js"));
    assert!(!is_unused_entry(
        "standalone/static/js/157.7de4e426.chunk.js"
    ));
    assert!(!is_unused_entry(
        "standalone/static/js/622.ed91ac0.chunk.js.LICENSE.txt"
    ));
    assert!(!is_unused_entry("standalone/index.html"));
    assert!(!is_unused_entry("standalone/static/css/main.9cca8bc6.css"));
    assert!(!is_unused_entry("standalone/duo.html"));
    assert!(!is_unused_entry(
        "standalone/static/css/closable.9cca8bc6.css"
    ));
    assert!(!is_unused_entry("standalone/._duo.546fbaab.js"));
}

#[test]
fn the_summary_reports_what_was_written_and_what_was_left_out() {
    let mut tally = Tally::default();
    assert_eq!(
        tally.summary(Path::new("public/assets/ketcher")),
        "  extracted 0 file(s) to public/assets/ketcher",
        "nothing skipped means nothing said about skipping"
    );

    tally.record_extracted();
    tally.record_extracted();
    assert!(
        tally
            .summary(Path::new("out"))
            .contains("extracted 2 file(s)")
    );

    tally.record_skipped(4096);
    let summary = tally.summary(Path::new("out"));
    assert!(summary.contains("skipped 4096 bytes"), "got {summary}");
    assert_eq!(
        summary.lines().count(),
        2,
        "skipped summary must appear on its own line: {summary:?}"
    );
    assert!(
        summary.contains("closable/duo/popup"),
        "names what was skipped: {summary}"
    );

    tally.record_skipped(1);
    assert!(
        tally
            .summary(Path::new("out"))
            .contains("skipped 4097 bytes"),
        "the bytes accumulate rather than being overwritten"
    );
}

#[test]
fn release_url_points_at_github_releases() {
    assert_eq!(
        release_url("3.18.0"),
        "https://github.com/epam/ketcher/releases/download/v3.18.0/ketcher-standalone-3.18.0.zip"
    );
    assert_eq!(
        release_url("3.10.0"),
        "https://github.com/epam/ketcher/releases/download/v3.10.0/ketcher-standalone-3.10.0.zip"
    );
}

/// A target pointed at `dir`, downloading from a mock server.
fn target_for(dir: &std::path::Path, url: String) -> KetcherTarget {
    KetcherTarget {
        dir: dir.to_owned(),
        requested: "9.9.9".to_owned(),
        url: Some(url),
        allow_unpinned: true,
    }
}

#[test]
fn an_unpinned_version_is_refused_before_anything_is_downloaded() {
    let dir = temp_dir("ketcher-unpinned");
    // No responses queued: a download attempt would fail with a transport error,
    // not the pin error asserted below.
    let server = MockServer::start(vec![]);
    let target = KetcherTarget {
        allow_unpinned: false,
        ..target_for(&dir, server.url("/ketcher.zip"))
    };
    let message = err(fetch_ketcher(&client(300), &target));
    assert!(message.contains("not the pinned version"), "got {message}");
    assert!(!dir.join("index.html").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_custom_archive_url_at_the_pinned_version_still_needs_the_opt_in() {
    let dir = temp_dir("ketcher-custom-url");
    let server = MockServer::start(vec![]);
    let target = KetcherTarget {
        requested: super::super::pins::KETCHER_VERSION.to_owned(),
        allow_unpinned: false,
        ..target_for(&dir, server.url("/ketcher.zip"))
    };
    let message = err(fetch_ketcher(&client(300), &target));
    assert!(message.contains("KETCHER_URL"), "got {message}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ketcher_defaults_to_the_pinned_release() {
    // Run without KETCHER_VERSION in the environment, as CI does.
    if std::env::var_os("KETCHER_VERSION").is_none() {
        assert_eq!(
            KetcherTarget::from_env().requested,
            super::super::pins::KETCHER_VERSION
        );
    }
}

#[test]
fn a_download_that_is_not_found_is_an_error() {
    let dir = temp_dir("ketcher-404");
    let server = MockServer::start(vec![http_status(404, "Not Found")]);
    let message = err(fetch_ketcher(
        &client(3000),
        &target_for(&dir, server.url("/ketcher.zip")),
    ));

    assert!(message.contains("404"), "got {message}");
    assert!(
        !dir.join("index.html").exists(),
        "a 404 must not leave a half-written editor behind"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_index_html_naming_another_version_is_replaced() {
    // The cache check reads the editor's own index.html rather than keeping a
    // separate marker, so a stale tree has to be recognised and removed.
    let dir = temp_dir("ketcher-stale");
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    fs::write(dir.join("index.html"), "<title>Ketcher v1.0.0</title>")
        .unwrap_or_else(|e| panic!("{e}"));

    let server = MockServer::start(vec![http_ok("not a zip at all")]);
    let message = err(fetch_ketcher(
        &client(3000),
        &target_for(&dir, server.url("/ketcher.zip")),
    ));

    assert!(
        message.to_lowercase().contains("zip"),
        "a body that is not an archive is an error, got {message}"
    );
    assert!(
        dir.join("index.html").is_file(),
        "atomic staging must preserve the existing editor when a replacement fails"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_editor_already_present_at_that_version_is_left_alone() {
    let dir = temp_dir("ketcher-current");
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
    fs::write(dir.join("index.html"), "<title>Ketcher v9.9.9</title>")
        .unwrap_or_else(|e| panic!("{e}"));

    // No responses queued, so a download would hang and then fail.
    let server = MockServer::start(vec![]);
    fetch_ketcher(&client(300), &target_for(&dir, server.url("/ketcher.zip")))
        .unwrap_or_else(|e| panic!("a current editor must not be re-downloaded: {e}"));

    assert_eq!(
        fs::read_to_string(dir.join("index.html")).unwrap_or_default(),
        "<title>Ketcher v9.9.9</title>",
        "the existing tree is untouched"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_editor_is_unzipped_with_the_wrapper_directory_removed() {
    let dir = temp_dir("ketcher-extract");
    let bytes = zip_of(&[
        ("standalone/index.html", "<title>Ketcher v3.18.0</title>"),
        ("standalone/static/js/main.abc.js", "console.log(1)"),
    ]);
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("the fixture is a zip");

    let tally = extract(&mut archive, &dir).unwrap_or_else(|e| panic!("extract: {e}"));

    assert_eq!(tally.extracted, 2, "both files are written");
    assert_eq!(
        std::fs::read_to_string(dir.join("index.html")).unwrap_or_default(),
        "<title>Ketcher v3.18.0</title>",
        "the editor sits at the root, not at standalone/index.html"
    );
    assert!(
        dir.join("static/js/main.abc.js").is_file(),
        "nested paths keep their structure"
    );
    assert!(
        !dir.join("standalone").exists(),
        "the wrapper directory is stripped, not created"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_flat_archive_is_unzipped_in_place() {
    // From v3.20 the release zip has no `standalone/` wrapper: the editor's files
    // sit at the archive root, and must land at the root of the target as well.
    let dir = temp_dir("ketcher-flat");
    let bytes = zip_of(&[
        ("index.html", "<title>Ketcher v3.20.0</title>"),
        ("iframe.html", "<title>Document</title>"),
        ("static/js/main.4033e42d.js", "console.log(1)"),
        ("static/css/main.61e68a08.css", "body{}"),
        ("static/js/closable.43eac67b.js", "unused"),
    ]);
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("the fixture is a zip");

    let tally = extract(&mut archive, &dir).unwrap_or_else(|e| panic!("extract: {e}"));

    assert_eq!(tally.extracted, 4, "everything but the unused bundle");
    assert_eq!(
        std::fs::read_to_string(dir.join("index.html")).unwrap_or_default(),
        "<title>Ketcher v3.20.0</title>",
        "the editor sits at the root"
    );
    assert!(dir.join("static/js/main.4033e42d.js").is_file());
    assert!(dir.join("static/css/main.61e68a08.css").is_file());
    assert!(!dir.join("static/js/closable.43eac67b.js").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unused_entry_bundles_and_macos_junk_are_counted_not_written() {
    let dir = temp_dir("ketcher-skips");
    let bytes = ketcher_style_zip();
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("the fixture is a zip");

    let tally = extract(&mut archive, &dir).unwrap_or_else(|e| panic!("extract: {e}"));

    assert_eq!(tally.extracted, 2, "index.html and main.abc.js");
    assert_eq!(
        tally.skipped_bytes,
        u64::try_from("unused".len()).unwrap_or_default(),
        "the unused bundle is counted so the log can say what it dropped"
    );
    assert!(
        !dir.join("static/js/closable.def.js").exists(),
        "a bundle the editor never loads is not written"
    );
    assert!(!dir.join("__MACOSX").exists(), "junk is not written");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_archive_with_several_top_level_directories_keeps_its_layout() {
    // Stripping a guessed prefix writes files to the wrong place and only fails
    // in a browser, so an archive with two roots is left exactly as it is.
    let dir = temp_dir("ketcher-two-roots");
    let bytes = zip_of(&[("a/index.html", "A"), ("b/index.html", "B")]);
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("the fixture is a zip");

    let tally = extract(&mut archive, &dir).unwrap_or_else(|e| panic!("extract: {e}"));

    assert_eq!(tally.extracted, 2);
    assert!(dir.join("a/index.html").is_file(), "got a/index.html");
    assert!(dir.join("b/index.html").is_file(), "got b/index.html");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_escaping_entry_is_not_written_outside_the_destination() {
    let dir = temp_dir("ketcher-escape");
    let marker = dir.join("outside.js");
    let bytes = zip_of(&[
        ("standalone/index.html", "ok"),
        ("standalone/../outside.js", "pwned"),
    ]);
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("the fixture is a zip");

    let failure = err(extract(&mut archive, &dir));
    assert!(
        failure.contains("unsafe archive entry path"),
        "escaping entry must fail loudly: {failure}"
    );
    assert!(
        !marker.exists(),
        "nothing is written outside the destination"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_directory_entry_is_created_but_not_counted_as_a_file() {
    let dir = temp_dir("ketcher-dirs");
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options: zip::write::FileOptions<'_, '_, ()> =
        zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
    writer
        .add_directory("standalone/static", options)
        .unwrap_or_else(|e| panic!("{e}"));
    writer
        .start_file("standalone/static/a.js", options)
        .unwrap_or_else(|e| panic!("{e}"));
    writer.write_all(b"x").unwrap_or_else(|e| panic!("{e}"));
    let bytes = writer
        .finish()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_inner();
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("the fixture is a zip");

    let tally = extract(&mut archive, &dir).unwrap_or_else(|e| panic!("extract: {e}"));

    assert_eq!(tally.extracted, 1, "the directory is not a file");
    assert!(dir.join("static").is_dir(), "but it is created");
    let _ = fs::remove_dir_all(&dir);
}

/// An extraction that fails part way must leave no editor behind. Written
/// straight into the target, the `index.html` already on disk named the
/// version, so the next run's `already_present` accepted the half-written tree
/// and never repaired it.
#[test]
fn an_extraction_that_fails_part_way_leaves_no_editor() {
    let dir = temp_dir("ketcher-partial");
    // `a` is a file, so `a/b.js` cannot be written under it: the failure comes
    // after `index.html` is already out.
    let bytes = zip_of(&[
        ("standalone/index.html", "<title>Ketcher v9.9.9</title>"),
        ("standalone/a", "x"),
        ("standalone/a/b.js", "y"),
    ]);
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("the fixture is a zip");

    assert!(install(&mut archive, &dir).is_err(), "the extraction fails");
    assert!(
        !dir.join("index.html").exists(),
        "no index.html, so the next run downloads again rather than trusting it"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_successful_install_replaces_the_old_editor() {
    let dir = temp_dir("ketcher-replace");
    fs::create_dir_all(&dir).expect("a directory");
    fs::write(dir.join("stale.js"), "old").expect("a stale file");
    let bytes = zip_of(&[("standalone/index.html", "<title>Ketcher v9.9.9</title>")]);
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("the fixture is a zip");

    install(&mut archive, &dir).expect("the install succeeds");

    assert!(dir.join("index.html").is_file());
    assert!(
        !dir.join("stale.js").exists(),
        "nothing of the old tree is kept"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn extract_with_limit_allows_exact_limit_and_rejects_one_byte_over() {
    let dir_under = temp_dir("ketcher-limit-under");
    let mut under = ZipArchive::new(Cursor::new(zip_of(&[("a.js", "12345")]))).expect("zip");
    assert_eq!(
        extract_with_limit(&mut under, &dir_under, 10, MAX_ARCHIVE_ENTRIES)
            .expect("under limit")
            .extracted,
        1
    );
    let _ = fs::remove_dir_all(&dir_under);

    let dir_exact = temp_dir("ketcher-limit-exact");
    let mut exact = ZipArchive::new(Cursor::new(zip_of(&[("a.js", "0123456789")]))).expect("zip");
    assert_eq!(
        extract_with_limit(&mut exact, &dir_exact, 10, MAX_ARCHIVE_ENTRIES)
            .expect("exact limit")
            .extracted,
        1
    );
    let _ = fs::remove_dir_all(&dir_exact);

    let dir_over = temp_dir("ketcher-limit-over");
    let mut over = ZipArchive::new(Cursor::new(zip_of(&[("a.js", "01234567890")]))).expect("zip");
    let message = err(extract_with_limit(
        &mut over,
        &dir_over,
        10,
        MAX_ARCHIVE_ENTRIES,
    ));
    assert!(
        message.contains("extraction limit"),
        "expected limit error, got: {message}"
    );
    let _ = fs::remove_dir_all(&dir_over);

    // Entry-count limit: exact `max_entries` succeeds, +1 and +2 both fail.
    let dir_entries_ok = temp_dir("ketcher-entries-ok");
    let mut entries_ok =
        ZipArchive::new(Cursor::new(zip_of(&[("a.js", "a"), ("b.js", "b")]))).expect("zip");
    assert_eq!(
        extract_with_limit(&mut entries_ok, &dir_entries_ok, 1024, 2)
            .expect("exact entry limit")
            .extracted,
        2
    );
    let _ = fs::remove_dir_all(&dir_entries_ok);

    let dir_entries_over1 = temp_dir("ketcher-entries-over1");
    let mut entries_over1 = ZipArchive::new(Cursor::new(zip_of(&[
        ("a.js", "a"),
        ("b.js", "b"),
        ("c.js", "c"),
    ])))
    .expect("zip");
    assert!(
        err(extract_with_limit(
            &mut entries_over1,
            &dir_entries_over1,
            1024,
            2
        ))
        .contains("exceeding limit of 2")
    );
    let _ = fs::remove_dir_all(&dir_entries_over1);

    let dir_entries_over2 = temp_dir("ketcher-entries-over2");
    let mut entries_over2 = ZipArchive::new(Cursor::new(zip_of(&[
        ("a.js", "a"),
        ("b.js", "b"),
        ("c.js", "c"),
        ("d.js", "d"),
    ])))
    .expect("zip");
    assert!(
        err(extract_with_limit(
            &mut entries_over2,
            &dir_entries_over2,
            1024,
            2
        ))
        .contains("exceeding limit of 2")
    );
    let _ = fs::remove_dir_all(&dir_entries_over2);
}

#[test]
fn empty_ketcher_url_env_treats_url_as_unset() {
    assert_eq!(
        non_empty_setting(Some("  ".to_owned())),
        None,
        "whitespace-only setting is treated as unset"
    );
    assert_eq!(
        non_empty_setting(Some(String::new())),
        None,
        "empty setting is treated as unset"
    );
    assert_eq!(
        non_empty_setting(Some("https://example.invalid/k.zip".to_owned())),
        Some("https://example.invalid/k.zip".to_owned()),
        "non-empty URL setting is preserved"
    );
}

#[test]
fn already_present_rejects_version_prefix_collisions() {
    let dir = temp_dir("ketcher-version-boundary");
    fs::write(dir.join("index.html"), "<title>Ketcher v3.20.0</title>").expect("write index");

    let target_prefix = KetcherTarget {
        dir: dir.clone(),
        requested: "3.2".to_owned(),
        url: None,
        allow_unpinned: false,
    };
    assert!(
        !already_present(&target_prefix, "3.2").expect("check 3.2"),
        "3.2 must not match Ketcher v3.20.0"
    );
    assert!(
        !already_present(&target_prefix, "3.20").expect("check 3.20"),
        "3.20 must not match Ketcher v3.20.0"
    );
    assert!(
        already_present(&target_prefix, "3.20.0").expect("check 3.20.0"),
        "exact version 3.20.0 must match"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn install_handles_trailing_slash_on_fresh_and_existing_target() {
    let parent = temp_dir("ketcher-trailing-slash");
    let target = parent.join("ketcher");
    let with_slash = std::path::PathBuf::from(format!("{}/", target.display()));

    let mut first = ZipArchive::new(Cursor::new(ketcher_style_zip())).expect("zip");
    install(&mut first, &with_slash).expect("fresh install with trailing slash succeeds");
    assert!(
        target.join("index.html").is_file(),
        "index.html must be extracted into normalized target dir"
    );

    let mut second = ZipArchive::new(Cursor::new(ketcher_style_zip())).expect("zip");
    install(&mut second, &with_slash).expect("overwrite install with trailing slash succeeds");
    assert!(
        target.join("index.html").is_file(),
        "index.html must exist after atomic overwrite with trailing slash"
    );

    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn only_the_pinned_release_from_its_own_url_is_checked_against_the_digest() {
    use super::super::pins::{KETCHER_VERSION, KETCHER_ZIP_SHA256};
    assert_eq!(
        expected_ketcher_digest(KETCHER_VERSION, None, false),
        Ok(Some(KETCHER_ZIP_SHA256))
    );
    assert_eq!(expected_ketcher_digest("0.0.1", None, true), Ok(None));
    assert_eq!(
        expected_ketcher_digest(KETCHER_VERSION, Some("https://example.org/k.zip"), true),
        Ok(None)
    );
    let refused =
        expected_ketcher_digest(KETCHER_VERSION, Some("https://example.org/k.zip"), false);
    assert!(
        refused.is_err_and(|message| message.contains("LOTUS_ALLOW_UNPINNED_ASSETS")),
        "a custom URL needs the opt-in"
    );
}
